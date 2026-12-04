use actix_web::{web, HttpResponse, HttpRequest, HttpMessage};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use crate::auth::AuthUser;
use crate::search::{ElasticsearchClient, IndexedDocument};
use crate::ws::{EventBus, WsEvent};

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct KnowledgeBase {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateKBRequest {
    pub name: String,
    pub description: Option<String>,
    pub is_public: Option<bool>,
}

pub async fn create_kb(
    pool: web::Data<PgPool>,
    es_client: web::Data<ElasticsearchClient>,
    event_bus: web::Data<EventBus>,
    http_req: HttpRequest,
    req: web::Json<CreateKBRequest>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "write_kb") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to create knowledge bases"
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
    let is_public = req.is_public.unwrap_or(false);

    let result = sqlx::query_as::<_, KnowledgeBase>(
        r#"
        INSERT INTO knowledge_bases (id, name, description, is_public, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id, name, description, is_public, created_at, updated_at
        "#
    )
    .bind(id)
    .bind(&req.name)
    .bind(&req.description)
    .bind(is_public)
    .bind(now)
    .bind(now)
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(kb) => {
            // Index to Elasticsearch
            let content = format!(
                "{} {} {}",
                kb.name,
                kb.description.as_deref().unwrap_or(""),
                if kb.is_public { "public" } else { "private" }
            );

            let doc = IndexedDocument {
                id: kb.id.to_string(),
                entity_id: kb.name.clone(),
                property: "knowledge_base".to_string(),
                value: serde_json::json!({"name": kb.name, "description": kb.description, "is_public": kb.is_public}),
                confidence: 1.0,
                provenance: None,
                kb_id: kb.id.to_string(),
                content,
                timestamp: kb.created_at.to_rfc3339(),
            };

            if let Err(e) = es_client.index_document("kb", &kb.id.to_string(), &doc).await {
                tracing::warn!("Failed to index KB in Elasticsearch: {}", e);
            }

            event_bus.publish(WsEvent::KbCreated { id: kb.id, name: kb.name.clone() });

            HttpResponse::Created().json(kb)
        }
        Err(e) => {
            tracing::error!("Failed to create knowledge base: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to create knowledge base"
            }))
        }
    }
}

pub async fn read_kb(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "read_kb") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to read knowledge bases"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let result = sqlx::query_as::<_, KnowledgeBase>(
        "SELECT id, name, description, is_public, created_at, updated_at FROM knowledge_bases WHERE id = $1"
    )
    .bind(id.into_inner())
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(kb) => HttpResponse::Ok().json(kb),
        Err(sqlx::Error::RowNotFound) => {
            HttpResponse::NotFound().json(serde_json::json!({
                "error": "Knowledge base not found"
            }))
        }
        Err(e) => {
            tracing::error!("Failed to read knowledge base: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to read knowledge base"
            }))
        }
    }
}

pub async fn list_kb(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "read_kb") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to list knowledge bases"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let result = sqlx::query_as::<_, KnowledgeBase>(
        "SELECT id, name, description, is_public, created_at, updated_at FROM knowledge_bases LIMIT 100"
    )
    .fetch_all(pool.get_ref())
    .await;

    match result {
        Ok(kbs) => HttpResponse::Ok().json(serde_json::json!({
            "knowledge_bases": kbs,
            "count": kbs.len()
        })),
        Err(e) => {
            tracing::error!("Failed to list knowledge bases: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to list knowledge bases"
            }))
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateKBRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub is_public: Option<bool>,
}

pub async fn update_kb(
    pool: web::Data<PgPool>,
    es_client: web::Data<ElasticsearchClient>,
    event_bus: web::Data<EventBus>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
    req: web::Json<UpdateKBRequest>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "write_kb") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to update knowledge bases"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let kb_id = id.into_inner();
    let now = Utc::now();

    let existing = sqlx::query("SELECT id FROM knowledge_bases WHERE id = $1")
        .bind(kb_id)
        .fetch_optional(pool.get_ref())
        .await;

    match existing {
        Ok(Some(_)) => {
            let result = sqlx::query_as::<_, KnowledgeBase>(
                r#"
                UPDATE knowledge_bases
                SET name = COALESCE($1, name),
                    description = COALESCE($2, description),
                    is_public = COALESCE($3, is_public),
                    updated_at = $4
                WHERE id = $5
                RETURNING id, name, description, is_public, created_at, updated_at
                "#
            )
            .bind(&req.name)
            .bind(&req.description)
            .bind(req.is_public)
            .bind(now)
            .bind(kb_id)
            .fetch_one(pool.get_ref())
            .await;

            match result {
                Ok(kb) => {
                    // Update index in Elasticsearch
                    let content = format!(
                        "{} {} {}",
                        kb.name,
                        kb.description.as_deref().unwrap_or(""),
                        if kb.is_public { "public" } else { "private" }
                    );

                    let doc = IndexedDocument {
                        id: kb.id.to_string(),
                        entity_id: kb.name.clone(),
                        property: "knowledge_base".to_string(),
                        value: serde_json::json!({"name": kb.name, "description": kb.description, "is_public": kb.is_public}),
                        confidence: 1.0,
                        provenance: None,
                        kb_id: kb.id.to_string(),
                        content,
                        timestamp: kb.updated_at.to_rfc3339(),
                    };

                    if let Err(e) = es_client.index_document("kb", &kb.id.to_string(), &doc).await {
                        tracing::warn!("Failed to update KB in Elasticsearch: {}", e);
                    }

                    event_bus.publish(WsEvent::KbUpdated { id: kb.id });

                    HttpResponse::Ok().json(kb)
                }
                Err(e) => {
                    tracing::error!("Failed to update knowledge base: {}", e);
                    HttpResponse::InternalServerError().json(serde_json::json!({
                        "error": "Failed to update knowledge base"
                    }))
                }
            }
        }
        Ok(None) => {
            HttpResponse::NotFound().json(serde_json::json!({
                "error": "Knowledge base not found"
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

pub async fn delete_kb(
    pool: web::Data<PgPool>,
    es_client: web::Data<ElasticsearchClient>,
    event_bus: web::Data<EventBus>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "delete_kb") {
            return HttpResponse::Forbidden().json(serde_json::json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to delete knowledge bases"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let kb_id = id.into_inner();

    let result = sqlx::query("DELETE FROM knowledge_bases WHERE id = $1")
        .bind(kb_id)
        .execute(pool.get_ref())
        .await;

    match result {
        Ok(res) if res.rows_affected() > 0 => {
            if let Err(e) = es_client.delete_document("kb", &kb_id.to_string()).await {
                tracing::warn!("Failed to delete KB from Elasticsearch: {}", e);
            }
            event_bus.publish(WsEvent::KbDeleted { id: kb_id });
            HttpResponse::NoContent().finish()
        }
        Ok(_) => {
            HttpResponse::NotFound().json(serde_json::json!({
                "error": "Knowledge base not found"
            }))
        }
        Err(e) => {
            tracing::error!("Failed to delete knowledge base: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to delete knowledge base"
            }))
        }
    }
}
