use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct CRDTState {
    pub id: Uuid,
    pub fact_id: Uuid,
    pub operation: String,
    pub timestamp_ms: i64,
    pub replica_id: String,
    pub data: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ApplyCRDTOperationRequest {
    pub fact_id: Uuid,
    pub operation: String,
    pub timestamp_ms: i64,
    pub replica_id: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct ResolveConflictRequest {
    pub fact_id: Uuid,
    pub replica_id: String,
}

pub async fn get_sync_state(
    pool: web::Data<PgPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let replica_id = query.get("replica_id").cloned();

    if replica_id.is_none() {
        return HttpResponse::BadRequest().json(json!({
            "error": "replica_id query parameter required"
        }));
    }

    let result = sqlx::query_as::<_, CRDTState>(
        "SELECT id, fact_id, operation, timestamp_ms, replica_id, data, created_at FROM crdt_state WHERE replica_id = $1 LIMIT 100"
    )
    .bind(replica_id.unwrap())
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(states) => HttpResponse::Ok().json(json!({
            "crdt_state": states,
            "count": states.len()
        })),
        Err(e) => {
            tracing::error!("Failed to get sync state: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to get sync state"
            }))
        }
    }
}

pub async fn apply_crdt_operation(
    pool: web::Data<PgPool>,
    req: web::Json<ApplyCRDTOperationRequest>,
) -> HttpResponse {
    if !["insert", "update", "delete"].contains(&req.operation.as_str()) {
        return HttpResponse::BadRequest().json(json!({
            "error": "Operation must be insert, update, or delete"
        }));
    }

    let id = Uuid::new_v4();
    let now = Utc::now();

    let result = sqlx::query_as::<_, CRDTState>(
        r#"
        INSERT INTO crdt_state (id, fact_id, operation, timestamp_ms, replica_id, data, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id, fact_id, operation, timestamp_ms, replica_id, data, created_at
        "#
    )
    .bind(id)
    .bind(req.fact_id)
    .bind(&req.operation)
    .bind(req.timestamp_ms)
    .bind(&req.replica_id)
    .bind(&req.data)
    .bind(now)
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(state) => HttpResponse::Created().json(state),
        Err(e) => {
            tracing::error!("Failed to apply CRDT operation: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to apply CRDT operation"
            }))
        }
    }
}

pub async fn get_changes_since(
    pool: web::Data<PgPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let replica_id = query.get("replica_id").cloned();
    let since_str = query.get("since").cloned();

    if replica_id.is_none() || since_str.is_none() {
        return HttpResponse::BadRequest().json(json!({
            "error": "replica_id and since query parameters required"
        }));
    }

    if let Ok(since_ms) = since_str.unwrap().parse::<i64>() {
        let result = sqlx::query_as::<_, CRDTState>(
            "SELECT id, fact_id, operation, timestamp_ms, replica_id, data, created_at FROM crdt_state WHERE replica_id = $1 AND timestamp_ms > $2 LIMIT 1000"
        )
        .bind(replica_id.unwrap())
        .bind(since_ms)
        .fetch_all(pool.get_ref())
        .await;

        match result {
            Ok(changes) => HttpResponse::Ok().json(json!({
                "changes": changes,
                "count": changes.len()
            })),
            Err(e) => {
                tracing::error!("Failed to get changes: {}", e);
                HttpResponse::InternalServerError().json(json!({
                    "error": "Failed to get changes"
                }))
            }
        }
    } else {
        HttpResponse::BadRequest().json(json!({
            "error": "Invalid since timestamp format"
        }))
    }
}

pub async fn resolve_conflict(
    pool: web::Data<PgPool>,
    req: web::Json<ResolveConflictRequest>,
) -> HttpResponse {
    // Placeholder for semantic conflict resolution
    // In real implementation, this would apply rules to merge operations

    let result = sqlx::query_as::<_, CRDTState>(
        "SELECT id, fact_id, operation, timestamp_ms, replica_id, data, created_at FROM crdt_state WHERE fact_id = $1 ORDER BY timestamp_ms DESC LIMIT 1"
    )
    .bind(req.fact_id)
    .fetch_optional(pool.get_ref())
    .await;

    match result {
        Ok(Some(state)) => HttpResponse::Ok().json(json!({
            "resolved": true,
            "winning_state": state,
            "strategy": "last_write_wins"
        })),
        Ok(None) => HttpResponse::NotFound().json(json!({
            "error": "No conflicts to resolve"
        })),
        Err(e) => {
            tracing::error!("Failed to resolve conflict: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to resolve conflict"
            }))
        }
    }
}
