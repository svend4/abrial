use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::errors::ApiError;

#[derive(Debug, Serialize, Deserialize)]
pub struct ProvenanceRequest {
    pub fact_id: Uuid,
    pub level: i32,
    pub source: Option<String>,
    pub reasoning: Option<String>,
    pub confidence: Option<f32>,
    pub created_by: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProvenanceResponse {
    pub id: Uuid,
    pub fact_id: Uuid,
    pub level: i32,
    pub source: Option<String>,
    pub reasoning: Option<String>,
    pub confidence: Option<f32>,
    pub hash: String,
    pub previous_hash: Option<String>,
    pub created_at: String,
    pub created_by: Option<String>,
}

pub async fn get_provenance(
    pool: web::Data<PgPool>,
    path: web::Path<Uuid>,
) -> Result<HttpResponse, ApiError> {
    let fact_id = path.into_inner();

    let result = sqlx::query_as::<_, (Uuid, Uuid, i32, Option<String>, Option<String>, Option<f32>, Option<String>, Option<String>, String, Option<String>)>(
        "SELECT id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_at::text, created_by
         FROM provenance_chains WHERE fact_id = $1 ORDER BY level ASC"
    )
    .bind(&fact_id)
    .fetch_all(pool.get_ref())
    .await
    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

    if result.is_empty() {
        return Err(ApiError::NotFound);
    }

    let provenances: Vec<ProvenanceResponse> = result
        .into_iter()
        .map(|(id, fact_id, level, source, reasoning, confidence, hash, prev_hash, created_at, created_by)| {
            ProvenanceResponse {
                id,
                fact_id,
                level,
                source,
                reasoning,
                confidence,
                hash: hash.unwrap_or_default(),
                previous_hash: prev_hash,
                created_at,
                created_by,
            }
        })
        .collect();

    Ok(HttpResponse::Ok().json(provenances))
}

pub async fn create_provenance(
    pool: web::Data<PgPool>,
    req: web::Json<ProvenanceRequest>,
) -> Result<HttpResponse, ApiError> {
    if req.level < 1 || req.level > 5 {
        return Err(ApiError::BadRequest("Level must be between 1 and 5".to_string()));
    }

    let id = Uuid::new_v4();
    let now = chrono::Utc::now().to_rfc3339();
    let hash = generate_hash(&format!("{:?}{}", req.fact_id, req.level));

    // Get previous hash if this is not the first level
    let previous_hash = if req.level > 1 {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT hash FROM provenance_chains WHERE fact_id = $1 AND level = $2"
        )
        .bind(&req.fact_id)
        .bind(req.level - 1)
        .fetch_optional(pool.get_ref())
        .await
        .map_err(|e| ApiError::DatabaseError(e.to_string()))?
        .flatten()
    } else {
        None
    };

    sqlx::query(
        "INSERT INTO provenance_chains (id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_at, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)"
    )
    .bind(&id)
    .bind(&req.fact_id)
    .bind(req.level)
    .bind(&req.source)
    .bind(&req.reasoning)
    .bind(req.confidence)
    .bind(&hash)
    .bind(&previous_hash)
    .bind(&now)
    .bind(&req.created_by)
    .execute(pool.get_ref())
    .await
    .map_err(|e| {
        tracing::error!("Failed to create provenance: {}", e);
        ApiError::DatabaseError(e.to_string())
    })?;

    Ok(HttpResponse::Created().json(ProvenanceResponse {
        id,
        fact_id: req.fact_id,
        level: req.level,
        source: req.source.clone(),
        reasoning: req.reasoning.clone(),
        confidence: req.confidence,
        hash,
        previous_hash,
        created_at: now,
        created_by: req.created_by.clone(),
    }))
}

fn generate_hash(input: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    input.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}
