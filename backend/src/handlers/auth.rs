use actix_web::{web, HttpResponse, HttpRequest};
use serde::{Deserialize, Serialize};
use crate::auth::jwt::JwtManager;
use crate::auth::{LoginRequest, TokenResponse, AuditLogger, AuditAction, AuditResult};

#[derive(Debug, Serialize, Deserialize)]
pub struct RegisterPayload {
    pub username: String,
    pub password: String,
    pub email: Option<String>,
}

/// Login endpoint - returns JWT token
pub async fn login(
    jwt_manager: web::Data<JwtManager>,
    audit_logger: web::Data<AuditLogger>,
    req: HttpRequest,
    payload: web::Json<LoginRequest>,
) -> HttpResponse {
    let ip = extract_ip(&req);

    // Validate credentials (simplified - in production, check database)
    if payload.username.is_empty() || payload.password.is_empty() {
        // Log failed login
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

    // Generate token with 24 hour expiration
    match jwt_manager.generate_token(payload.username.clone(), 24) {
        Ok(token) => {
            // Log successful login
            audit_logger.log_event(
                Some(payload.username.clone()),
                AuditAction::Login,
                None,
                AuditResult::Success,
                ip,
                None,
            ).await;

            HttpResponse::Ok().json(TokenResponse {
                access_token: token,
                token_type: "Bearer".to_string(),
                expires_in: 86400, // 24 hours in seconds
            })
        }
        Err(e) => {
            eprintln!("Token generation error: {}", e);

            // Log failed login
            audit_logger.log_event(
                Some(payload.username.clone()),
                AuditAction::Login,
                None,
                AuditResult::Failure,
                ip,
                Some(serde_json::json!({ "reason": format!("Token generation error: {}", e) })),
            ).await;

            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to generate token"
            }))
        }
    }
}

/// Register endpoint - creates user and returns JWT token
pub async fn register(
    jwt_manager: web::Data<JwtManager>,
    audit_logger: web::Data<AuditLogger>,
    req: HttpRequest,
    payload: web::Json<RegisterPayload>,
) -> HttpResponse {
    let ip = extract_ip(&req);

    // Validate input
    if payload.username.is_empty() || payload.password.is_empty() {
        // Log failed registration
        audit_logger.log_event(
            Some(payload.username.clone()),
            AuditAction::Register,
            None,
            AuditResult::Failure,
            ip,
            Some(serde_json::json!({ "reason": "Empty username or password" })),
        ).await;

        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Username and password required"
        }));
    }

    if payload.username.len() < 3 {
        audit_logger.log_event(
            Some(payload.username.clone()),
            AuditAction::Register,
            None,
            AuditResult::Failure,
            ip,
            Some(serde_json::json!({ "reason": "Username too short" })),
        ).await;

        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Username must be at least 3 characters"
        }));
    }

    if payload.password.len() < 6 {
        audit_logger.log_event(
            Some(payload.username.clone()),
            AuditAction::Register,
            None,
            AuditResult::Failure,
            ip,
            Some(serde_json::json!({ "reason": "Password too short" })),
        ).await;

        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "Password must be at least 6 characters"
        }));
    }

    // In production, would:
    // 1. Check if user already exists
    // 2. Hash password
    // 3. Store in database

    // Generate token
    match jwt_manager.generate_token(payload.username.clone(), 24) {
        Ok(token) => {
            // Log successful registration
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
                "access_token": token,
                "token_type": "Bearer",
                "expires_in": 86400,
            }))
        }
        Err(e) => {
            eprintln!("Token generation error: {}", e);

            // Log failed registration
            audit_logger.log_event(
                Some(payload.username.clone()),
                AuditAction::Register,
                None,
                AuditResult::Failure,
                ip,
                Some(serde_json::json!({ "reason": format!("Token generation error: {}", e) })),
            ).await;

            HttpResponse::InternalServerError().json(serde_json::json!({
                "error": "Failed to register user"
            }))
        }
    }
}

/// Get current user info
pub async fn get_current_user(req: HttpRequest) -> HttpResponse {
    // Extract from Authorization header
    if let Some(auth_header) = req.headers().get("Authorization") {
        if let Ok(auth_str) = auth_header.to_str() {
            if auth_str.starts_with("Bearer ") {
                let token = &auth_str[7..];
                // Extract user_id from token (simplified)
                // In production, would validate the token properly
                return HttpResponse::Ok().json(serde_json::json!({
                    "user_id": "current_user",
                    "message": "User info retrieved"
                }));
            }
        }
    }

    HttpResponse::Unauthorized().json(serde_json::json!({
        "error": "No token provided"
    }))
}

/// Refresh token endpoint
pub async fn refresh_token(
    jwt_manager: web::Data<JwtManager>,
    req: HttpRequest,
) -> HttpResponse {
    // Extract token from header
    if let Some(auth_header) = req.headers().get("Authorization") {
        if let Ok(auth_str) = auth_header.to_str() {
            if auth_str.starts_with("Bearer ") {
                let token = &auth_str[7..];
                // Validate current token
                match jwt_manager.validate_token(token) {
                    Ok(claims) => {
                        // Generate new token
                        match jwt_manager.generate_token(claims.user_id, 24) {
                            Ok(new_token) => {
                                return HttpResponse::Ok().json(TokenResponse {
                                    access_token: new_token,
                                    token_type: "Bearer".to_string(),
                                    expires_in: 86400,
                                });
                            }
                            Err(_) => {
                                return HttpResponse::InternalServerError().json(serde_json::json!({
                                    "error": "Failed to generate new token"
                                }));
                            }
                        }
                    }
                    Err(_) => {
                        return HttpResponse::Unauthorized().json(serde_json::json!({
                            "error": "Invalid token"
                        }));
                    }
                }
            }
        }
    }

    HttpResponse::Unauthorized().json(serde_json::json!({
        "error": "No token provided"
    }))
}

/// Helper function to extract client IP address
fn extract_ip(req: &HttpRequest) -> Option<String> {
    req.connection_info()
        .peer_addr()
        .map(|addr| addr.to_string())
}
