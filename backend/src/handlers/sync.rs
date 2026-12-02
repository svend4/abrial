use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::errors::ApiError;

#[derive(Debug, Serialize, Deserialize)]
pub struct SyncRequest {
    pub fact_id: Uuid,
    pub replica_id: String,
    pub operation: String, // 'insert', 'update', 'delete'
    pub timestamp_ms: i64,
    pub data: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct SyncResponse {
    pub id: Uuid,
    pub fact_id: Uuid,
    pub replica_id: String,
    pub operation: String,
    pub timestamp_ms: i64,
    pub data: serde_json::Value,
    pub created_at: String,
}

pub async fn sync_state(
    pool: web::Data<PgPool>,
    req: web::Json<SyncRequest>,
) -> Result<HttpResponse, ApiError> {
    let id = Uuid::new_v4();
    let now = chrono::Utc::now().to_rfc3339();

    if !["insert", "update", "delete"].contains(&req.operation.as_str()) {
        return Err(ApiError::BadRequest("Operation must be insert, update, or delete".to_string()));
    }

    // Insert CRDT state
    sqlx::query(
        "INSERT INTO crdt_state (id, fact_id, operation, timestamp_ms, replica_id, data, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)"
    )
    .bind(&id)
    .bind(&req.fact_id)
    .bind(&req.operation)
    .bind(req.timestamp_ms)
    .bind(&req.replica_id)
    .bind(&req.data)
    .bind(&now)
    .execute(pool.get_ref())
    .await
    .map_err(|e| {
        tracing::error!("Failed to sync state: {}", e);
        ApiError::DatabaseError(e.to_string())
    })?;

    // If it's a delete operation, don't update facts
    if req.operation != "delete" {
        // Merge the data into facts table
        // For update: update the fact with the new data
        // For insert: create a new fact with the data
        sqlx::query(
            "INSERT INTO facts (id, kb_id, entity_id, property, value, confidence, created_at, updated_at)
             SELECT $1::uuid, $2::uuid, $3::text, $4::text, $5::jsonb, $6::numeric, NOW(), NOW()
             WHERE NOT EXISTS (SELECT 1 FROM facts WHERE id = $1::uuid)
             ON CONFLICT (kb_id, entity_id, property) DO UPDATE SET value = $5::jsonb, updated_at = NOW()"
        )
        .bind(&req.fact_id)
        .bind(&Uuid::nil()) // Placeholder kb_id - will be set by user
        .bind("") // Placeholder entity_id
        .bind("") // Placeholder property
        .bind(&req.data)
        .bind(1.0) // Default confidence
        .execute(pool.get_ref())
        .await
        .map_err(|e| {
            tracing::error!("Failed to merge CRDT data: {}", e);
            ApiError::DatabaseError(e.to_string())
        })?;
    }

    Ok(HttpResponse::Created().json(SyncResponse {
        id,
        fact_id: req.fact_id,
        replica_id: req.replica_id.clone(),
        operation: req.operation.clone(),
        timestamp_ms: req.timestamp_ms,
        data: req.data.clone(),
        created_at: now,
    }))
}
