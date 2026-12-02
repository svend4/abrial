use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth::Actor,
    db,
    errors::Error,
    models::{validate_label, Page},
};

#[derive(Serialize, FromRow)]
struct KnowledgeBase {
    id: Uuid,
    name: String,
    description: Option<String>,
    is_public: bool,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
    can_write: bool,
}

#[derive(Deserialize)]
pub struct Create {
    name: String,
    description: Option<String>,
    is_public: Option<bool>,
}

pub async fn create(
    pool: web::Data<PgPool>,
    actor: Actor,
    body: web::Json<Create>,
) -> Result<HttpResponse, Error> {
    let user = actor.required()?;
    let name = validate_label(&body.name)?;
    let mut tx = db::write_transaction(&pool, user).await?;
    let kb: KnowledgeBase = sqlx::query_as(
        "INSERT INTO knowledge_bases(name,description,is_public) VALUES ($1,$2,$3)
         RETURNING *, true AS can_write",
    )
    .bind(name)
    .bind(&body.description)
    .bind(body.is_public.unwrap_or(false))
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO permissions(kb_id,user_id,permission_level) VALUES($1,$2,'admin')")
        .bind(kb.id)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(HttpResponse::Created().json(kb))
}

pub async fn read(
    pool: web::Data<PgPool>,
    actor: Actor,
    id: web::Path<Uuid>,
) -> Result<HttpResponse, Error> {
    let kb: KnowledgeBase = sqlx::query_as(
        "SELECT kb.*, abrial_can_write(kb.id, $2) AS can_write FROM knowledge_bases kb
         WHERE kb.id=$1 AND abrial_can_read(kb.id, $2)",
    )
    .bind(*id)
    .bind(&actor.0)
    .fetch_one(pool.get_ref())
    .await?;
    Ok(HttpResponse::Ok().json(kb))
}

pub async fn list(
    pool: web::Data<PgPool>,
    actor: Actor,
    page: web::Query<Page>,
) -> Result<HttpResponse, Error> {
    let (limit, offset) = page.bounds()?;
    let (rows, count): (Value, i64) = sqlx::query_as(
        "WITH visible AS NOT MATERIALIZED (
            SELECT kb.*, abrial_can_write(kb.id,$1) AS can_write FROM knowledge_bases kb
            WHERE abrial_can_read(kb.id,$1)
         ), page AS (SELECT * FROM visible ORDER BY created_at DESC,id DESC LIMIT $2 OFFSET $3)
         SELECT COALESCE((SELECT jsonb_agg(to_jsonb(page) ORDER BY created_at DESC,id DESC) FROM page),'[]'),
                (SELECT count(*) FROM visible)"
    ).bind(&actor.0).bind(limit).bind(offset).fetch_one(pool.get_ref()).await?;
    Ok(HttpResponse::Ok().json(json!({"knowledge_bases": rows, "count": count})))
}
