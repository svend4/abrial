use actix_web::{web, HttpResponse, HttpRequest, HttpMessage};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use crate::auth::AuthUser;
use crate::search::{ElasticsearchClient, IndexedDocument};
use crate::ws::{EventBus, WsEvent};

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct Fact {
    pub id: Uuid,
    pub kb_id: Uuid,
    pub entity_id: String,
    pub property: String,
    pub value: serde_json::Value,
    pub confidence: f64,
    pub provenance: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateFactRequest {
    pub kb_id: Uuid,
    pub entity_id: String,
    pub property: String,
    pub value: serde_json::Value,
    pub confidence: f64,
    pub provenance: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateFactRequest {
    pub value: Option<serde_json::Value>,
    pub confidence: Option<f64>,
    pub provenance: Option<String>,
}

pub async fn create_fact(
    pool: web::Data<PgPool>,
    es_client: web::Data<ElasticsearchClient>,
    event_bus: web::Data<EventBus>,
    http_req: HttpRequest,
    req: web::Json<CreateFactRequest>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "write_facts") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to create facts"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let id = Uuid::new_v4();
    let now = Utc::now();

    let result = sqlx::query_as::<_, Fact>(
        r#"
        INSERT INTO facts (id, kb_id, entity_id, property, value, confidence, provenance, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, kb_id, entity_id, property, value, confidence, provenance, created_at, updated_at
        "#
    )
    .bind(id)
    .bind(req.kb_id)
    .bind(&req.entity_id)
    .bind(&req.property)
    .bind(&req.value)
    .bind(req.confidence)
    .bind(&req.provenance)
    .bind(now)
    .bind(now)
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(fact) => {
            // Index to Elasticsearch
            let content = format!(
                "{} {} {}",
                fact.entity_id, fact.property,
                fact.value.to_string()
            );

            let doc = IndexedDocument {
                id: fact.id.to_string(),
                entity_id: fact.entity_id.clone(),
                property: fact.property.clone(),
                value: fact.value.clone(),
                confidence: fact.confidence,
                provenance: fact.provenance.clone(),
                kb_id: fact.kb_id.to_string(),
                content,
                timestamp: fact.created_at.to_rfc3339(),
            };

            if let Err(e) = es_client.index_document("facts", &fact.id.to_string(), &doc).await {
                tracing::warn!("Failed to index fact in Elasticsearch: {}", e);
            }

            event_bus.publish(WsEvent::FactCreated {
                id: fact.id,
                kb_id: fact.kb_id,
                entity_id: fact.entity_id.clone(),
            });

            HttpResponse::Created().json(fact)
        }
        Err(e) => {
            tracing::error!("Failed to create fact: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to create fact"
            }))
        }
    }
}

pub async fn read_fact(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "read_facts") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to read facts"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let result = sqlx::query_as::<_, Fact>(
        "SELECT id, kb_id, entity_id, property, value, confidence, provenance, created_at, updated_at FROM facts WHERE id = $1"
    )
    .bind(id.into_inner())
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(fact) => HttpResponse::Ok().json(fact),
        Err(sqlx::Error::RowNotFound) => {
            HttpResponse::NotFound().json(serde_json::json!({
                "error": "Fact not found"
            }))
        }
        Err(e) => {
            tracing::error!("Failed to read fact: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to read fact"
            }))
        }
    }
}

pub async fn list_facts(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "read_facts") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to list facts"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let kb_id_str = query.get("kb_id");

    let result = if let Some(kb_id_str) = kb_id_str {
        if let Ok(kb_id) = Uuid::parse_str(kb_id_str) {
            sqlx::query_as::<_, Fact>(
                "SELECT id, kb_id, entity_id, property, value, confidence, provenance, created_at, updated_at FROM facts WHERE kb_id = $1 LIMIT 100"
            )
            .bind(kb_id)
            .fetch_all(pool.get_ref())
            .await
        } else {
            return HttpResponse::BadRequest().json(serde_json::json!({
                "error": "Invalid kb_id format"
            }));
        }
    } else {
        sqlx::query_as::<_, Fact>(
            "SELECT id, kb_id, entity_id, property, value, confidence, provenance, created_at, updated_at FROM facts LIMIT 100"
        )
        .fetch_all(pool.get_ref())
        .await
    };

    match result {
        Ok(facts) => HttpResponse::Ok().json(serde_json::json!({
            "facts": facts,
            "count": facts.len()
        })),
        Err(e) => {
            tracing::error!("Failed to list facts: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to list facts"
            }))
        }
    }
}

pub async fn update_fact(
    pool: web::Data<PgPool>,
    es_client: web::Data<ElasticsearchClient>,
    event_bus: web::Data<EventBus>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
    req: web::Json<UpdateFactRequest>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "write_facts") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to update facts"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let fact_id = id.into_inner();
    let now = Utc::now();

    // First check if fact exists
    let existing = sqlx::query("SELECT id FROM facts WHERE id = $1")
        .bind(fact_id)
        .fetch_optional(pool.get_ref())
        .await;

    match existing {
        Ok(Some(_)) => {
            let result = sqlx::query_as::<_, Fact>(
                r#"
                UPDATE facts
                SET value = COALESCE($1, value),
                    confidence = COALESCE($2, confidence),
                    provenance = COALESCE($3, provenance),
                    updated_at = $4
                WHERE id = $5
                RETURNING id, kb_id, entity_id, property, value, confidence, provenance, created_at, updated_at
                "#
            )
            .bind(&req.value)
            .bind(req.confidence)
            .bind(&req.provenance)
            .bind(now)
            .bind(fact_id)
            .fetch_one(pool.get_ref())
            .await;

            match result {
                Ok(fact) => {
                    // Update index in Elasticsearch
                    let content = format!(
                        "{} {} {}",
                        fact.entity_id, fact.property,
                        fact.value.to_string()
                    );

                    let doc = IndexedDocument {
                        id: fact.id.to_string(),
                        entity_id: fact.entity_id.clone(),
                        property: fact.property.clone(),
                        value: fact.value.clone(),
                        confidence: fact.confidence,
                        provenance: fact.provenance.clone(),
                        kb_id: fact.kb_id.to_string(),
                        content,
                        timestamp: fact.updated_at.to_rfc3339(),
                    };

                    if let Err(e) = es_client.index_document("facts", &fact.id.to_string(), &doc).await {
                        tracing::warn!("Failed to update fact in Elasticsearch: {}", e);
                    }

                    event_bus.publish(WsEvent::FactUpdated { id: fact.id });

                    HttpResponse::Ok().json(fact)
                }
                Err(e) => {
                    tracing::error!("Failed to update fact: {}", e);
                    HttpResponse::InternalServerError().json(serde_json::json!({
                        "error": "Failed to update fact"
                    }))
                }
            }
        }
        Ok(None) => {
            HttpResponse::NotFound().json(serde_json::json!({
                "error": "Fact not found"
            }))
        }
        Err(e) => {
            tracing::error!("Database error: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Database error"
            }))
        }
    }
}

pub async fn delete_fact(
    pool: web::Data<PgPool>,
    es_client: web::Data<ElasticsearchClient>,
    event_bus: web::Data<EventBus>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "delete_facts") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to delete facts"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let fact_id = id.into_inner();

    let result = sqlx::query("DELETE FROM facts WHERE id = $1")
        .bind(fact_id)
        .execute(pool.get_ref())
        .await;

    match result {
        Ok(res) if res.rows_affected() > 0 => {
            if let Err(e) = es_client.delete_document("facts", &fact_id.to_string()).await {
                tracing::warn!("Failed to delete fact from Elasticsearch: {}", e);
            }
            event_bus.publish(WsEvent::FactDeleted { id: fact_id });
            HttpResponse::NoContent().finish()
        }
        Ok(_) => {
            HttpResponse::NotFound().json(serde_json::json!({
                "error": "Fact not found"
            }))
        }
        Err(e) => {
            tracing::error!("Failed to delete fact: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to delete fact"
            }))
        }
    }
}
