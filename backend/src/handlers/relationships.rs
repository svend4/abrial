use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::errors::ApiError;

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateRelationshipRequest {
    pub kb_id: Uuid,
    pub relation_type: String,
    pub entities: Vec<String>,
    pub properties: Option<serde_json::Value>,
    pub confidence: Option<f32>,
}

#[derive(Debug, Serialize)]
pub struct RelationshipResponse {
    pub id: Uuid,
    pub kb_id: Uuid,
    pub relation_type: String,
    pub entities: Vec<String>,
    pub properties: Option<serde_json::Value>,
    pub confidence: f32,
    pub created_at: String,
}

pub async fn create_relationship(
    pool: web::Data<PgPool>,
    req: web::Json<CreateRelationshipRequest>,
) -> Result<HttpResponse, ApiError> {
    let id = Uuid::new_v4();
    let confidence = req.confidence.unwrap_or(1.0).min(1.0).max(0.0);
    let entities_json = serde_json::to_value(&req.entities).unwrap();
    let now = chrono::Utc::now().to_rfc3339();

    sqlx::query(
        "INSERT INTO relationships (id, kb_id, relation_type, entities, properties, confidence, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)"
    )
    .bind(&id)
    .bind(&req.kb_id)
    .bind(&req.relation_type)
    .bind(&entities_json)
    .bind(&req.properties)
    .bind(confidence)
    .bind(&now)
    .execute(pool.get_ref())
    .await
    .map_err(|e| {
        tracing::error!("Failed to create relationship: {}", e);
        ApiError::DatabaseError(e.to_string())
    })?;

    Ok(HttpResponse::Created().json(RelationshipResponse {
        id,
        kb_id: req.kb_id,
        relation_type: req.relation_type.clone(),
        entities: req.entities.clone(),
        properties: req.properties.clone(),
        confidence,
        created_at: now,
    }))
}

pub async fn list_relationships(
    pool: web::Data<PgPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> Result<HttpResponse, ApiError> {
    let kb_id = query
        .get("kb_id")
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or(ApiError::BadRequest("kb_id required".to_string()))?;

    let rel_type = query.get("relation_type").map(|s| s.as_str());

    let relationships = if let Some(rel_type) = rel_type {
        sqlx::query_as::<_, (Uuid, Uuid, String, serde_json::Value, Option<serde_json::Value>, f32, String)>(
            "SELECT id, kb_id, relation_type, entities, properties, confidence, created_at::text
             FROM relationships WHERE kb_id = $1 AND relation_type = $2"
        )
        .bind(&kb_id)
        .bind(rel_type)
        .fetch_all(pool.get_ref())
        .await
    } else {
        sqlx::query_as::<_, (Uuid, Uuid, String, serde_json::Value, Option<serde_json::Value>, f32, String)>(
            "SELECT id, kb_id, relation_type, entities, properties, confidence, created_at::text
             FROM relationships WHERE kb_id = $1"
        )
        .bind(&kb_id)
        .fetch_all(pool.get_ref())
        .await
    }
    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

    let result: Vec<RelationshipResponse> = relationships
        .into_iter()
        .map(|(id, kb_id, rel_type, entities, props, conf, created_at)| RelationshipResponse {
            id,
            kb_id,
            relation_type: rel_type,
            entities: serde_json::from_value(entities).unwrap_or_default(),
            properties: props,
            confidence: conf,
            created_at,
        })
        .collect();

    Ok(HttpResponse::Ok().json(result))
}

pub async fn read_relationship(
    pool: web::Data<PgPool>,
    path: web::Path<Uuid>,
) -> Result<HttpResponse, ApiError> {
    let id = path.into_inner();

    let result = sqlx::query_as::<_, (Uuid, Uuid, String, serde_json::Value, Option<serde_json::Value>, f32, String)>(
        "SELECT id, kb_id, relation_type, entities, properties, confidence, created_at::text
         FROM relationships WHERE id = $1"
    )
    .bind(&id)
    .fetch_optional(pool.get_ref())
    .await
    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
    .ok_or(ApiError::NotFound)?;

    Ok(HttpResponse::Ok().json(RelationshipResponse {
        id: result.0,
        kb_id: result.1,
        relation_type: result.2,
        entities: serde_json::from_value(result.3).unwrap_or_default(),
        properties: result.4,
        confidence: result.5,
        created_at: result.6,
    }))
}

pub async fn update_relationship(
    pool: web::Data<PgPool>,
    path: web::Path<Uuid>,
    req: web::Json<CreateRelationshipRequest>,
) -> Result<HttpResponse, ApiError> {
    let id = path.into_inner();
    let confidence = req.confidence.unwrap_or(1.0).min(1.0).max(0.0);
    let entities_json = serde_json::to_value(&req.entities).unwrap();

    let result = sqlx::query_as::<_, (Uuid, Uuid, String, serde_json::Value, Option<serde_json::Value>, f32, String)>(
        "UPDATE relationships SET relation_type = $1, entities = $2, properties = $3, confidence = $4, updated_at = CURRENT_TIMESTAMP
         WHERE id = $5
         RETURNING id, kb_id, relation_type, entities, properties, confidence, created_at::text"
    )
    .bind(&req.relation_type)
    .bind(&entities_json)
    .bind(&req.properties)
    .bind(confidence)
    .bind(&id)
    .fetch_optional(pool.get_ref())
    .await
    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
    .ok_or(ApiError::NotFound)?;

    Ok(HttpResponse::Ok().json(RelationshipResponse {
        id: result.0,
        kb_id: result.1,
        relation_type: result.2,
        entities: serde_json::from_value(result.3).unwrap_or_default(),
        properties: result.4,
        confidence: result.5,
        created_at: result.6,
    }))
}

pub async fn delete_relationship(
    pool: web::Data<PgPool>,
    path: web::Path<Uuid>,
) -> Result<HttpResponse, ApiError> {
    let id = path.into_inner();

    let result = sqlx::query("DELETE FROM relationships WHERE id = $1")
        .bind(&id)
        .execute(pool.get_ref())
        .await
        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }

    Ok(HttpResponse::NoContent().finish())
}
