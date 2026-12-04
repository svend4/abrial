use actix_web::{web, HttpResponse, HttpRequest, HttpMessage};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use crate::auth::AuthUser;

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct Relationship {
    pub id: Uuid,
    pub kb_id: Uuid,
    pub relation_type: String,
    pub entities: serde_json::Value,
    pub properties: Option<serde_json::Value>,
    pub confidence: f64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRelationshipRequest {
    pub kb_id: Uuid,
    pub relation_type: String,
    pub entities: Vec<String>,
    pub properties: Option<serde_json::Value>,
    pub confidence: f64,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRelationshipRequest {
    pub relation_type: Option<String>,
    pub entities: Option<Vec<String>>,
    pub properties: Option<serde_json::Value>,
    pub confidence: Option<f64>,
}

pub async fn create_relationship(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    req: web::Json<CreateRelationshipRequest>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "write_relationships") {
            return HttpResponse::Forbidden().json(json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to create relationships"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let id = Uuid::new_v4();
    let now = Utc::now();
    let entities_json = json!(req.entities);

    let result = sqlx::query_as::<_, Relationship>(
        r#"
        INSERT INTO relationships (id, kb_id, relation_type, entities, properties, confidence, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, kb_id, relation_type, entities, properties, confidence, created_at, updated_at
        "#
    )
    .bind(id)
    .bind(req.kb_id)
    .bind(&req.relation_type)
    .bind(&entities_json)
    .bind(&req.properties)
    .bind(req.confidence)
    .bind(now)
    .bind(now)
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(rel) => HttpResponse::Created().json(rel),
        Err(e) => {
            tracing::error!("Failed to create relationship: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to create relationship"
            }))
        }
    }
}

pub async fn read_relationship(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "read_relationships") {
            return HttpResponse::Forbidden().json(json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to read relationships"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let result = sqlx::query_as::<_, Relationship>(
        "SELECT id, kb_id, relation_type, entities, properties, confidence, created_at, updated_at FROM relationships WHERE id = $1"
    )
    .bind(id.into_inner())
    .fetch_one(pool.get_ref())
    .await;

    match result {
        Ok(rel) => HttpResponse::Ok().json(rel),
        Err(sqlx::Error::RowNotFound) => {
            HttpResponse::NotFound().json(json!({
                "error": "Relationship not found"
            }))
        }
        Err(e) => {
            tracing::error!("Failed to read relationship: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to read relationship"
            }))
        }
    }
}

pub async fn list_relationships(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "read_relationships") {
            return HttpResponse::Forbidden().json(json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to list relationships"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let kb_id_str = query.get("kb_id");

    let result = if let Some(kb_id_str) = kb_id_str {
        if let Ok(kb_id) = Uuid::parse_str(kb_id_str) {
            sqlx::query_as::<_, Relationship>(
                "SELECT id, kb_id, relation_type, entities, properties, confidence, created_at, updated_at FROM relationships WHERE kb_id = $1 LIMIT 100"
            )
            .bind(kb_id)
            .fetch_all(pool.get_ref())
            .await
        } else {
            return HttpResponse::BadRequest().json(json!({
                "error": "Invalid kb_id format"
            }));
        }
    } else {
        sqlx::query_as::<_, Relationship>(
            "SELECT id, kb_id, relation_type, entities, properties, confidence, created_at, updated_at FROM relationships LIMIT 100"
        )
        .fetch_all(pool.get_ref())
        .await
    };

    match result {
        Ok(rels) => HttpResponse::Ok().json(json!({
            "relationships": rels,
            "count": rels.len()
        })),
        Err(e) => {
            tracing::error!("Failed to list relationships: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to list relationships"
            }))
        }
    }
}

pub async fn update_relationship(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
    req: web::Json<UpdateRelationshipRequest>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "write_relationships") {
            return HttpResponse::Forbidden().json(json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to update relationships"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let rel_id = id.into_inner();
    let now = Utc::now();

    let existing = sqlx::query("SELECT id FROM relationships WHERE id = $1")
        .bind(rel_id)
        .fetch_optional(pool.get_ref())
        .await;

    match existing {
        Ok(Some(_)) => {
            let entities_json = req.entities.as_ref().map(|e| json!(e));

            let result = sqlx::query_as::<_, Relationship>(
                r#"
                UPDATE relationships
                SET relation_type = COALESCE($1, relation_type),
                    entities = COALESCE($2, entities),
                    properties = COALESCE($3, properties),
                    confidence = COALESCE($4, confidence),
                    updated_at = $5
                WHERE id = $6
                RETURNING id, kb_id, relation_type, entities, properties, confidence, created_at, updated_at
                "#
            )
            .bind(&req.relation_type)
            .bind(&entities_json)
            .bind(&req.properties)
            .bind(req.confidence)
            .bind(now)
            .bind(rel_id)
            .fetch_one(pool.get_ref())
            .await;

            match result {
                Ok(rel) => HttpResponse::Ok().json(rel),
                Err(e) => {
                    tracing::error!("Failed to update relationship: {}", e);
                    HttpResponse::InternalServerError().json(json!({
                        "error": "Failed to update relationship"
                    }))
                }
            }
        }
        Ok(None) => {
            HttpResponse::NotFound().json(json!({
                "error": "Relationship not found"
            }))
        }
        Err(e) => {
            tracing::error!("Database error: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Database error"
            }))
        }
    }
}

pub async fn delete_relationship(
    pool: web::Data<PgPool>,
    http_req: HttpRequest,
    id: web::Path<Uuid>,
) -> HttpResponse {
    // Check permission
    if let Some(user) = http_req.extensions().get::<AuthUser>() {
        if !user.permissions.iter().any(|p| p == "delete_relationships") {
            return HttpResponse::Forbidden().json(json!({
                "code": "FORBIDDEN",
                "message": "You do not have permission to delete relationships"
            }));
        }
    } else {
        return HttpResponse::Unauthorized().json(json!({
            "code": "UNAUTHORIZED",
            "message": "Authentication required"
        }));
    }

    let result = sqlx::query("DELETE FROM relationships WHERE id = $1")
        .bind(id.into_inner())
        .execute(pool.get_ref())
        .await;

    match result {
        Ok(res) if res.rows_affected() > 0 => {
            HttpResponse::NoContent().finish()
        }
        Ok(_) => {
            HttpResponse::NotFound().json(json!({
                "error": "Relationship not found"
            }))
        }
        Err(e) => {
            tracing::error!("Failed to delete relationship: {}", e);
            HttpResponse::InternalServerError().json(json!({
                "error": "Failed to delete relationship"
            }))
        }
    }
}
