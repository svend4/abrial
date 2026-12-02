use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::errors::ApiError;

#[derive(Debug, Serialize, Deserialize)]
pub struct SemanticQueryRequest {
    pub kb_id: Uuid,
    pub entity: Option<String>,
    pub property: Option<String>,
    pub value: Option<serde_json::Value>,
    pub confidence_min: Option<f32>,
    pub limit: Option<i64>,
    pub include_provenance: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct SemanticQueryResult {
    pub id: Uuid,
    pub entity_id: String,
    pub property: String,
    pub value: serde_json::Value,
    pub confidence: f32,
    pub provenance: Option<Vec<serde_json::Value>>,
}

pub async fn semantic_query(
    pool: web::Data<PgPool>,
    req: web::Json<SemanticQueryRequest>,
) -> Result<HttpResponse, ApiError> {
    let confidence_min = req.confidence_min.unwrap_or(0.0).max(0.0).min(1.0);
    let limit = req.limit.unwrap_or(10).min(1000).max(1) as i64;
    let include_provenance = req.include_provenance.unwrap_or(false);

    let mut query_string = "SELECT id, entity_id, property, value, confidence FROM facts WHERE kb_id = $1 AND confidence >= $2".to_string();
    let mut bind_count = 3;

    if let Some(entity) = &req.entity {
        query_string.push_str(&format!(" AND entity_id ILIKE ${}", bind_count));
        bind_count += 1;
    }

    if let Some(property) = &req.property {
        query_string.push_str(&format!(" AND property ILIKE ${}", bind_count));
        bind_count += 1;
    }

    query_string.push_str(" ORDER BY confidence DESC LIMIT $");
    query_string.push_str(&(bind_count).to_string());

    // Execute base query
    let results = if let (Some(entity), Some(property)) = (&req.entity, &req.property) {
        sqlx::query_as::<_, (Uuid, String, String, serde_json::Value, f32)>(&query_string)
            .bind(&req.kb_id)
            .bind(confidence_min)
            .bind(format!("%{}%", entity))
            .bind(format!("%{}%", property))
            .bind(limit)
            .fetch_all(pool.get_ref())
            .await
    } else if let Some(entity) = &req.entity {
        sqlx::query_as::<_, (Uuid, String, String, serde_json::Value, f32)>(&query_string)
            .bind(&req.kb_id)
            .bind(confidence_min)
            .bind(format!("%{}%", entity))
            .bind(limit)
            .fetch_all(pool.get_ref())
            .await
    } else if let Some(property) = &req.property {
        sqlx::query_as::<_, (Uuid, String, String, serde_json::Value, f32)>(&query_string)
            .bind(&req.kb_id)
            .bind(confidence_min)
            .bind(format!("%{}%", property))
            .bind(limit)
            .fetch_all(pool.get_ref())
            .await
    } else {
        sqlx::query_as::<_, (Uuid, String, String, serde_json::Value, f32)>(&query_string)
            .bind(&req.kb_id)
            .bind(confidence_min)
            .bind(limit)
            .fetch_all(pool.get_ref())
            .await
    }
    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

    let mut semantic_results = Vec::new();

    for (id, entity_id, property, value, confidence) in results {
        let provenance = if include_provenance {
            let prov_data = sqlx::query_as::<_, (serde_json::Value,)>(
                "SELECT jsonb_build_object('level', level, 'source', source, 'reasoning', reasoning, 'confidence', confidence)
                 FROM provenance_chains WHERE fact_id = $1 ORDER BY level ASC"
            )
            .bind(&id)
            .fetch_all(pool.get_ref())
            .await
            .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            Some(prov_data.into_iter().map(|(v,)| v).collect())
        } else {
            None
        };

        semantic_results.push(SemanticQueryResult {
            id,
            entity_id,
            property,
            value,
            confidence,
            provenance,
        });
    }

    Ok(HttpResponse::Ok().json(serde_json::json!({
        "results": semantic_results,
        "count": semantic_results.len(),
    })))
}
