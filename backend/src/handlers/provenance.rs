use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use sha2::{Sha256, Digest};

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct ProvenanceChain {
    pub id: Uuid,
    pub fact_id: Uuid,
    pub level: i32,
    pub source: String,
    pub reasoning: String,
    pub confidence: f64,
    pub hash: String,
    pub previous_hash: Option<String>,
    pub created_by: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct AddProvenanceRequest {
    pub fact_id: Uuid,
    pub level: i32,
    pub source: String,
    pub reasoning: String,
    pub confidence: f64,
    pub created_by: Option<String>,
}

pub async fn get_provenance_chain(
    pool: web::Data<PgPool>,
    fact_id: web::Path<Uuid>,
) -> HttpResponse {
    let result = sqlx::query_as::<_, ProvenanceChain>(
        "SELECT id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_by, created_at FROM provenance_chains WHERE fact_id = $1 ORDER BY level ASC"
    )
    .bind(fact_id.into_inner())
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(chains) => HttpResponse::Ok().json(json!({
            "provenance_chain": chains,
            "count": chains.len()
        })),
        Err(e) => {
            tracing::error!("Failed to get provenance chain: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to get provenance chain"
            }))
        }
    }
}

pub async fn add_provenance_level(
    pool: web::Data<PgPool>,
    req: web::Json<AddProvenanceRequest>,
) -> HttpResponse {
    if req.level < 1 || req.level > 5 {
        return HttpResponse::BadRequest().json(json!({
            "error": "Level must be between 1 and 5"
        }));
    }

    let id = Uuid::new_v4();
    let now = Utc::now();

    // Get the previous hash in this chain (highest level for this fact_id)
    let previous_hash: Option<String> = sqlx::query_scalar(
        "SELECT hash FROM provenance_chains WHERE fact_id = $1 ORDER BY level DESC LIMIT 1"
    )
    .bind(req.fact_id)
    .fetch_optional(pool.get_ref())
    .await
    .unwrap_or(None);

    // Compute real SHA256 hash of the content, chaining to previous
    let content = format!(
        "{}:{}:{}:{:.6}:{}",
        req.level,
        req.source,
        req.reasoning,
        req.confidence,
        previous_hash.as_deref().unwrap_or("genesis")
    );
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    let hash = format!("{:x}", hasher.finalize());

    let result = sqlx::query_as::<_, ProvenanceChain>(
        r#"
        INSERT INTO provenance_chains (id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_by, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_by, created_at
        "#
    )
    .bind(id)
    .bind(req.fact_id)
    .bind(req.level)
    .bind(&req.source)
    .bind(&req.reasoning)
    .bind(req.confidence)
    .bind(&hash)
    .bind(&previous_hash)
    .bind(&req.created_by)
    .bind(now)
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(chain) => HttpResponse::Created().json(chain),
        Err(e) => {
            tracing::error!("Failed to add provenance level: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to add provenance level"
            }))
        }
    }
}

pub async fn trace_provenance(
    pool: web::Data<PgPool>,
    fact_id: web::Path<Uuid>,
) -> HttpResponse {
    let fact_id_val = fact_id.into_inner();
    let result = sqlx::query_as::<_, ProvenanceChain>(
        "SELECT id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_by, created_at FROM provenance_chains WHERE fact_id = $1 ORDER BY level ASC"
    )
    .bind(fact_id_val)
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(chains) => {
            let trace = json!({
                "fact_id": fact_id_val,
                "trace": chains.iter().map(|c| json!({
                    "level": c.level,
                    "source": c.source,
                    "reasoning": c.reasoning,
                    "confidence": c.confidence,
                    "hash": c.hash
                })).collect::<Vec<_>>(),
                "total_levels": chains.len()
            });
            HttpResponse::Ok().json(trace)
        }
        Err(e) => {
            tracing::error!("Failed to trace provenance: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to trace provenance"
            }))
        }
    }
}

pub async fn verify_provenance_chain(
    pool: web::Data<PgPool>,
    fact_id: web::Path<Uuid>,
) -> HttpResponse {
    let fact_id_val = fact_id.into_inner();
    let result = sqlx::query_as::<_, ProvenanceChain>(
        "SELECT id, fact_id, level, source, reasoning, confidence, hash, previous_hash, created_by, created_at FROM provenance_chains WHERE fact_id = $1 ORDER BY level ASC"
    )
    .bind(fact_id_val)
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(chains) => {
            let mut valid = true;
            for i in 1..chains.len() {
                if chains[i].previous_hash != Some(chains[i-1].hash.clone()) {
                    valid = false;
                    break;
                }
            }

            HttpResponse::Ok().json(json!({
                "fact_id": fact_id_val,
                "valid": valid,
                "chain_length": chains.len()
            }))
        }
        Err(e) => {
            tracing::error!("Failed to verify provenance chain: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to verify provenance chain"
            }))
        }
    }
}
