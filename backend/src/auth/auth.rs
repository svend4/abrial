use serde::{Deserialize, Serialize};
use actix_web::dev::ServiceRequest;
use base64::Engine;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AuthUser {
    pub user_id: String,
    pub permissions: Vec<String>,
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

pub fn validate_token(token: &str) -> Option<AuthUser> {
    // Placeholder for JWT validation
    // Real implementation would:
    // 1. Decode JWT token
    // 2. Verify signature
    // 3. Check expiration
    // 4. Extract user_id and permissions

    // For now, accept any token and assign basic permissions
    if !token.is_empty() {
        Some(AuthUser {
            user_id: format!("user_{}", token[..8].to_lowercase()),
            permissions: vec![
                "read_facts".to_string(),
                "read_kb".to_string(),
                "write_facts".to_string(),
                "write_kb".to_string(),
            ],
        })
    } else {
        None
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
                // Simple base64 decode (placeholder)
                // Format: "username:password" base64 encoded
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

pub fn validate_basic_auth(username: &str, password: &str) -> Option<AuthUser> {
    // Placeholder for password validation
    // Real implementation would query database or authentication service

    // For now, accept any non-empty credentials
    if !username.is_empty() && !password.is_empty() {
        Some(AuthUser {
            user_id: username.to_string(),
            permissions: vec![
                "read_facts".to_string(),
                "read_kb".to_string(),
            ],
        })
    } else {
        None
    }
}

// Helper function to extract user from request
pub fn extract_user(req: &ServiceRequest) -> Option<AuthUser> {
    // Try Bearer token first
    if let Some(token) = extract_bearer_token(req) {
        if let Some(user) = validate_token(&token) {
            return Some(user);
        }
    }

    // Fall back to Basic auth
    if let Some((username, password)) = get_basic_auth(req) {
        if let Some(user) = validate_basic_auth(&username, &password) {
            return Some(user);
        }
    }

    None
}
