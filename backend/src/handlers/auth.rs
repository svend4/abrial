use actix_web::{web, HttpResponse, HttpRequest};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, FromRow};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use crate::auth::jwt::JwtManager;
use crate::auth::{LoginRequest, TokenResponse, AuditLogger, AuditAction, AuditResult};

#[derive(Debug, Serialize, Deserialize)]
pub struct RegisterPayload {
    pub username: String,
    pub password: String,
    pub email: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserInfo {
    pub user_id: String,
    pub username: String,
    pub email: Option<String>,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct UserRow {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
    pub email: Option<String>,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

/// Login — verify credentials against DB, issue JWT
pub async fn login(
    pool: web::Data<PgPool>,
    jwt_manager: web::Data<JwtManager>,
    audit_logger: web::Data<AuditLogger>,
    req: HttpRequest,
    payload: web::Json<LoginRequest>,
) -> HttpResponse {
    let ip = extract_ip(&req);

    if payload.username.is_empty() || payload.password.is_empty() {
        audit_logger.log_event(
            Some(payload.username.clone()),
            AuditAction::Login,
            None,
            AuditResult::Failure,
            ip,
            Some(serde_json::json!({ "reason": "Empty credentials" })),
        ).await;
        return HttpResponse::Unauthorized().json(serde_json::json!({
            "error": "Invalid credentials"
        }));
    }

    let user_result = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, password_hash, email, role, created_at \
         FROM users WHERE username = $1 AND is_active = true"
    )
    .bind(&payload.username)
    .fetch_optional(pool.get_ref())
    .await;

    match user_result {
        Ok(Some(user)) => {
            let parsed_hash = match PasswordHash::new(&user.password_hash) {
                Ok(h) => h,
                Err(_) => {
                    return HttpResponse::InternalServerError().json(serde_json::json!({
                        "error": "Authentication error"
                    }));
                }
            };

            if Argon2::default().verify_password(payload.password.as_bytes(), &parsed_hash).is_ok() {
                match jwt_manager.generate_token(user.username.clone(), 24) {
                    Ok(token) => {
                        audit_logger.log_event(
                            Some(user.username.clone()),
                            AuditAction::Login,
                            None,
                            AuditResult::Success,
                            ip,
                            None,
                        ).await;
                        HttpResponse::Ok().json(TokenResponse {
                            access_token: token,
                            token_type: "Bearer".to_string(),
                            expires_in: 86400,
                        })
                    }
                    Err(e) => {
                        tracing::error!("Token generation error: {}", e);
                        HttpResponse::InternalServerError().json(serde_json::json!({
                            "error": "Failed to generate token"
                        }))
                    }
                }
            } else {
                audit_logger.log_event(
                    Some(payload.username.clone()),
                    AuditAction::Login,
                    None,
                    AuditResult::Failure,
                    ip,
                    Some(serde_json::json!({ "reason": "Wrong password" })),
                ).await;
                HttpResponse::Unauthorized().json(serde_json::json!({
                    "error": "Invalid credentials"
                }))
            }
        }
        Ok(None) => {
            // Don't reveal whether the user exists
            audit_logger.log_event(
                Some(payload.username.clone()),
                AuditAction::Login,
                None,
                AuditResult::Failure,
                ip,
                Some(serde_json::json!({ "reason": "User not found" })),
            ).await;
            HttpResponse::Unauthorized().json(serde_json::json!({
                "error": "Invalid credentials"
            }))
        }
        Err(e) => {
            tracing::error!("DB error on login: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Authentication error"
            }))
        }
    }
}

/// Register — hash password with Argon2, store in DB, issue JWT
pub async fn register(
    pool: web::Data<PgPool>,
    jwt_manager: web::Data<JwtManager>,
    audit_logger: web::Data<AuditLogger>,
    req: HttpRequest,
    payload: web::Json<RegisterPayload>,
) -> HttpResponse {
    let ip = extract_ip(&req);

    if payload.username.is_empty() || payload.password.is_empty() {
        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Username and password required"
        }));
    }
    if payload.username.len() < 3 {
        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Username must be at least 3 characters"
        }));
    }
    if payload.password.len() < 8 {
        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Password must be at least 8 characters"
        }));
    }

    // Check for existing username
    let username_count: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM users WHERE username = $1"
    )
    .bind(&payload.username)
    .fetch_one(pool.get_ref())
    .await
    .unwrap_or(0);

    if username_count > 0 {
        return HttpResponse::Conflict().json(serde_json::json!({
            "error": "Username already taken"
        }));
    }

    // Check for existing email
    if let Some(ref email) = payload.email {
        let email_count: i64 = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM users WHERE email = $1"
        )
        .bind(email)
        .fetch_one(pool.get_ref())
        .await
        .unwrap_or(0);

        if email_count > 0 {
            return HttpResponse::Conflict().json(serde_json::json!({
                "error": "Email already registered"
            }));
        }
    }

    // Hash password with Argon2id
    let salt = SaltString::generate(&mut OsRng);
    let password_hash = match Argon2::default().hash_password(payload.password.as_bytes(), &salt) {
        Ok(hash) => hash.to_string(),
        Err(_) => {
            return HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Password hashing failed"
            }));
        }
    };

    let user_id = Uuid::new_v4();
    let now = Utc::now();

    let insert_result = sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, role, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, 'viewer', $5, $6)"
    )
    .bind(user_id)
    .bind(&payload.username)
    .bind(&payload.email)
    .bind(&password_hash)
    .bind(now)
    .bind(now)
    .execute(pool.get_ref())
    .await;

    match insert_result {
        Ok(_) => {
            match jwt_manager.generate_token(payload.username.clone(), 24) {
                Ok(token) => {
                    audit_logger.log_event(
                        Some(payload.username.clone()),
                        AuditAction::Register,
                        None,
                        AuditResult::Success,
                        ip,
                        None,
                    ).await;
                    HttpResponse::Created().json(serde_json::json!({
                        "message": "User registered successfully",
                        "user_id": user_id.to_string(),
                        "access_token": token,
                        "token_type": "Bearer",
                        "expires_in": 86400,
                    }))
                }
                Err(e) => {
                    tracing::error!("Token generation error: {}", e);
                    HttpResponse::InternalServerError().json(serde_json::json!({
                        "error": "Failed to generate token"
                    }))
                }
            }
        }
        Err(e) => {
            tracing::error!("Failed to register user: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to register user"
            }))
        }
    }
}

/// Get current user — decode JWT, fetch user info from DB
pub async fn get_current_user(
    pool: web::Data<PgPool>,
    jwt_manager: web::Data<JwtManager>,
    req: HttpRequest,
) -> HttpResponse {
    let token = match extract_bearer(&req) {
        Some(t) => t,
        None => {
            return HttpResponse::Unauthorized().json(serde_json::json!({
                "error": "No token provided"
            }));
        }
    };

    let claims = match jwt_manager.validate_token(&token) {
        Ok(c) => c,
        Err(_) => {
            return HttpResponse::Unauthorized().json(serde_json::json!({
                "error": "Invalid or expired token"
            }));
        }
    };

    let user = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, password_hash, email, role, created_at \
         FROM users WHERE username = $1 AND is_active = true"
    )
    .bind(&claims.user_id)
    .fetch_optional(pool.get_ref())
    .await;

    match user {
        Ok(Some(u)) => HttpResponse::Ok().json(UserInfo {
            user_id: u.id.to_string(),
            username: u.username,
            email: u.email,
            role: u.role,
            created_at: u.created_at,
        }),
        Ok(None) => HttpResponse::Unauthorized().json(serde_json::json!({
            "error": "User not found"
        })),
        Err(e) => {
            tracing::error!("DB error in get_current_user: {}", e);
            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to fetch user info"
            }))
        }
    }
}

/// Refresh token — validate existing token, issue a new one
pub async fn refresh_token(
    jwt_manager: web::Data<JwtManager>,
    req: HttpRequest,
) -> HttpResponse {
    let token = match extract_bearer(&req) {
        Some(t) => t,
        None => {
            return HttpResponse::Unauthorized().json(serde_json::json!({
                "error": "No token provided"
            }));
        }
    };

    match jwt_manager.validate_token(&token) {
        Ok(claims) => {
            match jwt_manager.generate_token(claims.user_id, 24) {
                Ok(new_token) => HttpResponse::Ok().json(TokenResponse {
                    access_token: new_token,
                    token_type: "Bearer".to_string(),
                    expires_in: 86400,
                }),
                Err(_) => HttpResponse::InternalServerError().json(serde_json::json!({
                    "error": "Failed to generate new token"
                })),
            }
        }
        Err(_) => HttpResponse::Unauthorized().json(serde_json::json!({
            "error": "Invalid token"
        })),
    }
}

fn extract_bearer(req: &HttpRequest) -> Option<String> {
    req.headers()
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| {
            if s.starts_with("Bearer ") {
                Some(s[7..].to_string())
            } else {
                None
            }
        })
}

fn extract_ip(req: &HttpRequest) -> Option<String> {
    req.connection_info()
        .peer_addr()
        .map(|addr| addr.to_string())
}
