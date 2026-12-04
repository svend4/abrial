use actix_web::{web, HttpRequest, HttpResponse};
use crate::auth::revocation::TokenRevocation;
use crate::auth::audit::{AuditLogger, AuditAction, AuditResult};
use crate::auth::jwt::JwtManager;

/// Logout endpoint - revokes the current token
pub async fn logout(
    req: HttpRequest,
    jwt_manager: web::Data<JwtManager>,
    revocation: web::Data<TokenRevocation>,
    audit_logger: web::Data<AuditLogger>,
) -> HttpResponse {
    // Extract token from Authorization header
    let token = match extract_bearer_token(&req) {
        Some(t) => t,
        None => {
            // Log failed logout attempt
            let ip = extract_ip(&req);
            audit_logger.log_event(
                None,
                AuditAction::Logout,
                None,
                AuditResult::Failure,
                ip,
                Some(serde_json::json!({ "reason": "No token provided" })),
            ).await;

            return HttpResponse::BadRequest().json(serde_json::json!({
                "error": "No token provided"
            }));
        }
    };

    // Validate token to get user info
    let user_id = match jwt_manager.validate_token(&token) {
        Ok(claims) => Some(claims.user_id),
        Err(_) => {
            // Log invalid token logout attempt
            let ip = extract_ip(&req);
            audit_logger.log_event(
                None,
                AuditAction::Logout,
                None,
                AuditResult::Failure,
                ip,
                Some(serde_json::json!({ "reason": "Invalid token" })),
            ).await;

            return HttpResponse::Unauthorized().json(serde_json::json!({
                "error": "Invalid token"
            }));
        }
    };

    // Extract token expiration
    if let Ok(claims) = jwt_manager.validate_token(&token) {
        let expires_at = chrono::DateTime::<chrono::Utc>::from_timestamp(claims.exp, 0)
            .unwrap_or(chrono::Utc::now() + chrono::Duration::hours(24));

        // Revoke the token
        revocation.revoke_token(&token, expires_at, user_id.clone()).await;

        // Log successful logout
        let ip = extract_ip(&req);
        audit_logger.log_event(
            user_id,
            AuditAction::Logout,
            None,
            AuditResult::Success,
            ip,
            None,
        ).await;

        HttpResponse::Ok().json(serde_json::json!({
            "message": "Logged out successfully"
        }))
    } else {
        // Log failed logout
        let ip = extract_ip(&req);
        audit_logger.log_event(
            user_id,
            AuditAction::Logout,
            None,
            AuditResult::Failure,
            ip,
            Some(serde_json::json!({ "reason": "Token validation failed" })),
        ).await;

        HttpResponse::Unauthorized().json(serde_json::json!({
            "error": "Failed to logout"
        }))
    }
}

/// Extract bearer token from request
fn extract_bearer_token(req: &HttpRequest) -> Option<String> {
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

/// Extract client IP address from request
fn extract_ip(req: &HttpRequest) -> Option<String> {
    req.connection_info()
        .peer_addr()
        .map(|addr| addr.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_bearer_token() {
        let req = actix_web::test::TestRequest::with_header(
            "Authorization",
            "Bearer test_token_123",
        )
        .to_http_request();

        assert_eq!(
            extract_bearer_token(&req),
            Some("test_token_123".to_string())
        );
    }

    #[test]
    fn test_extract_bearer_token_invalid() {
        let req = actix_web::test::TestRequest::with_header(
            "Authorization",
            "Invalid test_token_123",
        )
        .to_http_request();

        assert_eq!(extract_bearer_token(&req), None);
    }

    #[test]
    fn test_extract_bearer_token_missing() {
        let req = actix_web::test::TestRequest::default().to_http_request();

        assert_eq!(extract_bearer_token(&req), None);
    }
}
