use serde::{Deserialize, Serialize};
use actix_web::dev::ServiceRequest;
use base64::Engine;
use super::jwt::JwtManager;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AuthUser {
    pub user_id: String,
    pub permissions: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
}

pub fn extract_bearer_token(req: &ServiceRequest) -> Option<String> {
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

pub fn extract_bearer_token_from_str(auth_header: &str) -> Option<String> {
    if auth_header.starts_with("Bearer ") {
        Some(auth_header[7..].to_string())
    } else {
        None
    }
}

pub fn validate_token(token: &str, jwt_manager: &JwtManager) -> Option<AuthUser> {
    match jwt_manager.validate_token(token) {
        Ok(claims) => {
            Some(AuthUser {
                user_id: claims.user_id.clone(),
                permissions: vec![
                    "read_facts".to_string(),
                    "read_kb".to_string(),
                    "write_facts".to_string(),
                    "write_kb".to_string(),
                    "delete_facts".to_string(),
                    "delete_kb".to_string(),
                    "read_relationships".to_string(),
                    "write_relationships".to_string(),
                    "delete_relationships".to_string(),
                    "read_provenance".to_string(),
                    "write_provenance".to_string(),
                    "delete_provenance".to_string(),
                    "read_sync".to_string(),
                    "write_sync".to_string(),
                    "manage_users".to_string(),
                ],
            })
        }
        Err(_) => None,
    }
}

pub fn has_permission(user: &AuthUser, permission: &str) -> bool {
    user.permissions.iter().any(|p| p == permission)
}

pub fn get_basic_auth(req: &ServiceRequest) -> Option<(String, String)> {
    req.headers()
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| {
            if s.starts_with("Basic ") {
                let encoded = &s[6..];
                if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(encoded) {
                    if let Ok(creds) = String::from_utf8(decoded) {
                        let parts: Vec<&str> = creds.split(':').collect();
                        if parts.len() == 2 {
                            return Some((parts[0].to_string(), parts[1].to_string()));
                        }
                    }
                }
            }
            None
        })
}

pub fn validate_basic_auth(username: &str, password: &str) -> bool {
    // Simple validation: non-empty username and password
    // In production, would validate against database
    !username.is_empty() && !password.is_empty()
}

// Helper function to extract user from request
pub fn extract_user(req: &ServiceRequest, jwt_manager: &JwtManager) -> Option<AuthUser> {
    // Try Bearer token first
    if let Some(token) = extract_bearer_token(req) {
        if let Some(user) = validate_token(&token, jwt_manager) {
            return Some(user);
        }
    }

    None
}
