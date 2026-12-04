use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use std::collections::HashMap;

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
    /// Optional vector clock for causal ordering: { "replica_id": lamport_clock }
    pub vector_clock: Option<HashMap<String, i64>>,
}

#[derive(Debug, Deserialize)]
pub struct ResolveConflictRequest {
    pub fact_id: Uuid,
    pub replica_id: String,
}

#[derive(Debug, Serialize)]
pub struct ConflictAnalysis {
    pub fact_id: Uuid,
    pub concurrent_ops: Vec<CRDTState>,
    pub resolved_state: Option<serde_json::Value>,
    pub strategy: String,
    pub conflict_detected: bool,
}

/// Detect if two operations are causally concurrent using vector clocks.
/// Two ops are concurrent if neither happened-before the other.
fn are_concurrent(vc1: &HashMap<String, i64>, vc2: &HashMap<String, i64>) -> bool {
    let r1_dominates = vc1.iter().any(|(k, v)| vc2.get(k).map_or(true, |v2| v > v2));
    let r2_dominates = vc2.iter().any(|(k, v)| vc1.get(k).map_or(true, |v2| v > v2));
    r1_dominates && r2_dominates
}

/// Last-write-wins merge: return the operation with the highest timestamp_ms.
/// For equal timestamps, prefer the lexicographically larger replica_id (deterministic).
fn lww_merge(ops: &[CRDTState]) -> Option<&CRDTState> {
    ops.iter().max_by(|a, b| {
        a.timestamp_ms
            .cmp(&b.timestamp_ms)
            .then_with(|| a.replica_id.cmp(&b.replica_id))
    })
}

pub async fn get_sync_state(
    pool: web::Data<PgPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let replica_id = match query.get("replica_id") {
        Some(r) => r.clone(),
        None => return HttpResponse::BadRequest().json(json!({
            "error": "replica_id query parameter required"
        })),
    };

    let result = sqlx::query_as::<_, CRDTState>(
        "SELECT id, fact_id, operation, timestamp_ms, replica_id, data, created_at \
         FROM crdt_state WHERE replica_id = $1 ORDER BY timestamp_ms DESC LIMIT 100"
    )
    .bind(&replica_id)
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(states) => HttpResponse::Ok().json(json!({
            "crdt_state": states,
            "count": states.len(),
            "replica_id": replica_id
        })),
        Err(e) => {
            tracing::error!("Failed to get sync state: {}", e);
            HttpResponse::InternalServerError().json(json!({ "error": "Failed to get sync state" }))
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

    // Advance Lamport clock: use max(incoming, local_max) + 1
    let local_max: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(timestamp_ms), 0) FROM crdt_state WHERE fact_id = $1"
    )
    .bind(req.fact_id)
    .fetch_one(pool.get_ref())
    .await
    .unwrap_or(0);

    let lamport_ts = req.timestamp_ms.max(local_max) + 1;

    // Enrich data with vector clock if provided
    let mut data = req.data.clone();
    if let Some(vc) = &req.vector_clock {
        if let serde_json::Value::Object(ref mut map) = data {
            map.insert("_vector_clock".to_string(), json!(vc));
            map.insert("_lamport_ts".to_string(), json!(lamport_ts));
        }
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
    .bind(lamport_ts)
    .bind(&req.replica_id)
    .bind(&data)
    .bind(now)
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(state) => HttpResponse::Created().json(json!({
            "state": state,
            "lamport_ts": lamport_ts,
            "note": "Lamport clock advanced to ensure causal ordering"
        })),
        Err(e) => {
            tracing::error!("Failed to apply CRDT operation: {}", e);
            HttpResponse::InternalServerError().json(json!({ "error": "Failed to apply CRDT operation" }))
        }
    }
}

pub async fn get_changes_since(
    pool: web::Data<PgPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let replica_id = match query.get("replica_id") {
        Some(r) => r.clone(),
        None => return HttpResponse::BadRequest().json(json!({
            "error": "replica_id and since query parameters required"
        })),
    };
    let since_str = match query.get("since") {
        Some(s) => s.clone(),
        None => return HttpResponse::BadRequest().json(json!({
            "error": "replica_id and since query parameters required"
        })),
    };

    let since_ms = match since_str.parse::<i64>() {
        Ok(v) => v,
        Err(_) => return HttpResponse::BadRequest().json(json!({
            "error": "Invalid since timestamp — must be integer milliseconds"
        })),
    };

    // Return all operations after `since` from ALL replicas except the requesting one
    // so it can catch up with concurrent changes
    let result = sqlx::query_as::<_, CRDTState>(
        "SELECT id, fact_id, operation, timestamp_ms, replica_id, data, created_at \
         FROM crdt_state \
         WHERE timestamp_ms > $1 AND replica_id != $2 \
         ORDER BY timestamp_ms ASC \
         LIMIT 1000"
    )
    .bind(since_ms)
    .bind(&replica_id)
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(changes) => HttpResponse::Ok().json(json!({
            "changes": changes,
            "count": changes.len(),
            "since_ms": since_ms,
            "requesting_replica": replica_id
        })),
        Err(e) => {
            tracing::error!("Failed to get changes: {}", e);
            HttpResponse::InternalServerError().json(json!({ "error": "Failed to get changes" }))
        }
    }
}

pub async fn resolve_conflict(
    pool: web::Data<PgPool>,
    req: web::Json<ResolveConflictRequest>,
) -> HttpResponse {
    // Fetch all ops for this fact across all replicas
    let ops = sqlx::query_as::<_, CRDTState>(
        "SELECT id, fact_id, operation, timestamp_ms, replica_id, data, created_at \
         FROM crdt_state WHERE fact_id = $1 ORDER BY timestamp_ms ASC"
    )
    .bind(req.fact_id)
    .fetch_all(pool.get_ref())
    .await;

    match ops {
        Ok(all_ops) if !all_ops.is_empty() => {
            // Check for concurrent operations (same lamport tick, different replicas)
            let max_ts = all_ops.iter().map(|o| o.timestamp_ms).max().unwrap_or(0);
            let concurrent: Vec<&CRDTState> = all_ops
                .iter()
                .filter(|o| o.timestamp_ms == max_ts)
                .collect();

            let conflict_detected = concurrent.len() > 1;

            // Apply LWW merge to get the winning state
            let winner = lww_merge(&all_ops);

            HttpResponse::Ok().json(json!({
                "fact_id": req.fact_id,
                "conflict_detected": conflict_detected,
                "concurrent_ops": concurrent.len(),
                "total_ops": all_ops.len(),
                "winning_state": winner,
                "strategy": if conflict_detected { "last_write_wins_with_replica_tiebreak" } else { "causal_ordering" },
                "resolved": true
            }))
        }
        Ok(_) => HttpResponse::NotFound().json(json!({
            "error": "No operations found for this fact"
        })),
        Err(e) => {
            tracing::error!("Failed to resolve conflict: {}", e);
            HttpResponse::InternalServerError().json(json!({ "error": "Failed to resolve conflict" }))
        }
    }
}
