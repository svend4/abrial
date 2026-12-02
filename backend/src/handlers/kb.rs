use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;
use chrono::{DateTime, Utc};

#[derive(Debug, Serialize, Deserialize, Clone)]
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
    req: web::Json<CreateKBRequest>,
) -> HttpResponse {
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
        Ok(kb) => HttpResponse::Created().json(kb),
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
    id: web::Path<Uuid>,
) -> HttpResponse {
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

pub async fn list_kb(pool: web::Data<PgPool>) -> HttpResponse {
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
