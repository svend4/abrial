use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;
use crate::search::ElasticsearchClient;

#[derive(Debug, Deserialize)]
pub struct SearchRequest {
    pub q: String,
    pub kb_id: Option<Uuid>,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct SemanticSearchRequest {
    pub query: String,
    pub kb_id: Option<Uuid>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub id: String,
    pub entity_id: Option<String>,
    pub property: Option<String>,
    pub value: Option<serde_json::Value>,
    pub score: f64,
    pub highlight: Option<std::collections::HashMap<String, Vec<String>>>,
}

pub async fn full_text_search(
    es_client: web::Data<ElasticsearchClient>,
    req: web::Json<SearchRequest>,
) -> HttpResponse {
    let limit = req.limit.unwrap_or(10);
    let index = "facts";

    match es_client.full_text_search(index, &req.q, limit).await {
        Ok(response) => {
            let results: Vec<SearchResult> = response
                .hits
                .iter()
                .map(|hit| SearchResult {
                    id: hit.id.clone(),
                    entity_id: hit.source.get("entity_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    property: hit.source.get("property").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    value: hit.source.get("value").cloned(),
                    score: hit.score,
                    highlight: hit.highlight.clone(),
                })
                .collect();

            HttpResponse::Ok().json(json!({
                "query": req.q,
                "kb_id": req.kb_id,
                "limit": limit,
                "results": results,
                "total_hits": response.total,
                "search_time_ms": response.took_ms
            }))
        }
        Err(e) => {
            tracing::error!("Full-text search error: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "search_failed",
                "message": e
            }))
        }
    }
}

pub async fn semantic_search(
    es_client: web::Data<ElasticsearchClient>,
    req: web::Json<SemanticSearchRequest>,
) -> HttpResponse {
    let limit = req.limit.unwrap_or(10);
    let index = "facts";

    match es_client.semantic_search(index, &req.query, limit).await {
        Ok(response) => {
            let results: Vec<SearchResult> = response
                .hits
                .iter()
                .map(|hit| SearchResult {
                    id: hit.id.clone(),
                    entity_id: hit.source.get("entity_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    property: hit.source.get("property").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    value: hit.source.get("value").cloned(),
                    score: hit.score,
                    highlight: hit.highlight.clone(),
                })
                .collect();

            HttpResponse::Ok().json(json!({
                "query": req.query,
                "kb_id": req.kb_id,
                "limit": limit,
                "results": results,
                "total_hits": response.total,
                "search_time_ms": response.took_ms
            }))
        }
        Err(e) => {
            tracing::error!("Semantic search error: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "search_failed",
                "message": e
            }))
        }
    }
}

pub async fn search_by_entity(
    es_client: web::Data<ElasticsearchClient>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let entity = query.get("entity").cloned();
    let kb_id = query.get("kb_id").cloned();
    let limit = query.get("limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(10);

    if entity.is_none() {
        return HttpResponse::BadRequest().json(json!({
            "error": "entity query parameter required"
        }));
    }

    let entity_name = entity.unwrap();
    let index = "facts";

    match es_client.search_by_entity(index, &entity_name, limit).await {
        Ok(response) => {
            let results: Vec<SearchResult> = response
                .hits
                .iter()
                .map(|hit| SearchResult {
                    id: hit.id.clone(),
                    entity_id: hit.source.get("entity_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    property: hit.source.get("property").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    value: hit.source.get("value").cloned(),
                    score: hit.score,
                    highlight: hit.highlight.clone(),
                })
                .collect();

            HttpResponse::Ok().json(json!({
                "entity": entity_name,
                "kb_id": kb_id,
                "limit": limit,
                "results": results,
                "total_hits": response.total
            }))
        }
        Err(e) => {
            tracing::error!("Entity search error: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "search_failed",
                "message": e
            }))
        }
    }
}

pub async fn search_by_property(
    es_client: web::Data<ElasticsearchClient>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    let property = query.get("property").cloned();
    let value = query.get("value").cloned();
    let kb_id = query.get("kb_id").cloned();
    let limit = query.get("limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(10);

    if property.is_none() {
        return HttpResponse::BadRequest().json(json!({
            "error": "property query parameter required"
        }));
    }

    let property_name = property.unwrap();
    let index = "facts";

    match es_client.search_by_property(index, &property_name, value.as_deref(), limit).await {
        Ok(response) => {
            let results: Vec<SearchResult> = response
                .hits
                .iter()
                .map(|hit| SearchResult {
                    id: hit.id.clone(),
                    entity_id: hit.source.get("entity_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    property: hit.source.get("property").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    value: hit.source.get("value").cloned(),
                    score: hit.score,
                    highlight: hit.highlight.clone(),
                })
                .collect();

            HttpResponse::Ok().json(json!({
                "property": property_name,
                "value": value,
                "kb_id": kb_id,
                "limit": limit,
                "results": results,
                "total_hits": response.total
            }))
        }
        Err(e) => {
            tracing::error!("Property search error: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "search_failed",
                "message": e
            }))
        }
    }
}
