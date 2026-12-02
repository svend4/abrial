use actix_web::{web, HttpResponse};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::Actor,
    db,
    errors::Error,
    models::{validate_confidence, validate_label, Page},
};

#[derive(Serialize, FromRow)]
struct Fact {
    id: Uuid,
    kb_id: Uuid,
    entity_id: String,
    property: String,
    value: Value,
    confidence: f64,
    provenance: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
}

const FIELDS: &str = "id, kb_id, entity_id, property, value, confidence::float8 AS confidence, provenance, created_at, updated_at";

#[derive(Deserialize)]
pub struct Create {
    kb_id: Uuid,
    entity_id: String,
    property: String,
    value: Value,
    confidence: Option<f64>,
    provenance: Option<String>,
}

// Called only when the JSON member exists. Preserve a supplied null separately from absence.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    #[serde(default, deserialize_with = "present")]
    value: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    confidence: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    provenance: Option<Option<String>>,
}

#[derive(Deserialize)]
pub struct List {
    kb_id: Option<Uuid>,
    q: Option<String>,
    confidence_min: Option<f64>,
    limit: Option<i64>,
    offset: Option<i64>,
}

pub async fn create(
    pool: web::Data<PgPool>,
    actor: Actor,
    body: web::Json<Create>,
) -> Result<HttpResponse, Error> {
    let user = actor.required()?;
    let entity = validate_label(&body.entity_id)?;
    let property = validate_label(&body.property)?;
    let confidence = validate_confidence(body.confidence.unwrap_or(1.0))?;
    let mut tx = db::write_transaction(&pool, user).await?;
    let fact: Fact = sqlx::query_as(&format!(
        "INSERT INTO facts(kb_id,entity_id,property,value,confidence,provenance)
         SELECT $1,$2,$3,$4,$5::float8,$6 WHERE abrial_can_write($1,$7) RETURNING {FIELDS}"
    ))
    .bind(body.kb_id)
    .bind(entity)
    .bind(property)
    .bind(&body.value)
    .bind(confidence)
    .bind(&body.provenance)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(HttpResponse::Created().json(fact))
}

pub async fn read(
    pool: web::Data<PgPool>,
    actor: Actor,
    id: web::Path<Uuid>,
) -> Result<HttpResponse, Error> {
    let fact: Fact = sqlx::query_as(&format!(
        "SELECT {FIELDS} FROM facts WHERE id=$1 AND abrial_can_read(kb_id,$2)"
    ))
    .bind(*id)
    .bind(&actor.0)
    .fetch_one(pool.get_ref())
    .await?;
    Ok(HttpResponse::Ok().json(fact))
}

pub async fn list(
    pool: web::Data<PgPool>,
    actor: Actor,
    filters: web::Query<List>,
) -> Result<HttpResponse, Error> {
    let (limit, offset) = Page {
        limit: filters.limit,
        offset: filters.offset,
    }
    .bounds()?;
    let term = filters
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if term.is_some_and(|s| s.chars().count() > 512) || (term.is_some() && filters.kb_id.is_none())
    {
        return Err(Error::BadRequest(
            "Search requires kb_id and a query of up to 512 characters",
        ));
    }
    let minimum = validate_confidence(filters.confidence_min.unwrap_or(0.0))?;
    let (rows, count): (Value, i64) = sqlx::query_as(
        "WITH visible AS NOT MATERIALIZED (
            SELECT f.* FROM facts f WHERE ($1::uuid IS NULL OR f.kb_id=$1)
            AND abrial_can_read(f.kb_id,$2) AND f.confidence >= $4::float8
            AND ($3::text IS NULL OR strpos(lower(concat_ws(' ',f.entity_id,f.property,f.value::text,f.provenance)),lower($3))>0)
         ), page AS (SELECT * FROM visible ORDER BY created_at DESC,id DESC LIMIT $5 OFFSET $6)
         SELECT COALESCE((SELECT jsonb_agg(to_jsonb(page) ORDER BY created_at DESC,id DESC) FROM page),'[]'),
                (SELECT count(*) FROM visible)
         WHERE $1::uuid IS NULL OR abrial_can_read($1,$2)"
    ).bind(filters.kb_id).bind(&actor.0).bind(term).bind(minimum)
        .bind(limit).bind(offset).fetch_one(pool.get_ref()).await?;
    Ok(HttpResponse::Ok().json(json!({"facts": rows, "count": count})))
}

pub async fn update(
    pool: web::Data<PgPool>,
    actor: Actor,
    id: web::Path<Uuid>,
    body: web::Json<Update>,
) -> Result<HttpResponse, Error> {
    let user = actor.required()?;
    if body.value.is_none() && body.confidence.is_none() && body.provenance.is_none() {
        return Err(Error::BadRequest("Provide value, confidence or provenance"));
    }
    let confidence = body.confidence.map(validate_confidence).transpose()?;
    let mut tx = db::write_transaction(&pool, user).await?;
    let fact: Fact = sqlx::query_as(&format!(
        "UPDATE facts SET value=COALESCE($1,value), confidence=COALESCE($2::float8,confidence),
             provenance=CASE WHEN $3 THEN $4 ELSE provenance END
         WHERE id=$5 AND abrial_can_write(kb_id,$6) RETURNING {FIELDS}"
    ))
    .bind(&body.value)
    .bind(confidence)
    .bind(body.provenance.is_some())
    .bind(body.provenance.as_ref().and_then(|v| v.as_deref()))
    .bind(*id)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(HttpResponse::Ok().json(fact))
}

pub async fn delete(
    pool: web::Data<PgPool>,
    actor: Actor,
    id: web::Path<Uuid>,
) -> Result<HttpResponse, Error> {
    let user = actor.required()?;
    let mut tx = db::write_transaction(&pool, user).await?;
    sqlx::query("DELETE FROM facts WHERE id=$1 AND abrial_can_write(kb_id,$2) RETURNING id")
        .bind(*id)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(HttpResponse::NoContent().finish())
}

pub async fn history(
    pool: web::Data<PgPool>,
    actor: Actor,
    id: web::Path<Uuid>,
    page: web::Query<Page>,
) -> Result<HttpResponse, Error> {
    let (limit, offset) = page.bounds()?;
    let (entries, count): (Value,i64) = sqlx::query_as(
        "WITH visible AS NOT MATERIALIZED (
            SELECT event_order,action,created_by AS performed_by,created_at,source,confidence
            FROM provenance_chains WHERE fact_id=$1 AND abrial_can_read(kb_id,$2)
         ), page AS (SELECT * FROM visible ORDER BY event_order DESC LIMIT $3 OFFSET $4)
         SELECT COALESCE((SELECT jsonb_agg(to_jsonb(page)-'event_order' ORDER BY event_order DESC) FROM page),'[]'),
                (SELECT count(*) FROM visible) WHERE EXISTS(SELECT FROM visible)"
    ).bind(*id).bind(&actor.0).bind(limit).bind(offset).fetch_one(pool.get_ref()).await?;
    Ok(HttpResponse::Ok().json(json!({"entries": entries, "count": count})))
}
