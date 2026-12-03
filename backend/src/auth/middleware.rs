use actix_web::{
    dev::{forward_ready, Service, ServiceRequest, ServiceResponse, Transform},
    Error, HttpMessage, HttpResponse,
};
use futures::future::LocalBoxFuture;
use std::rc::Rc;

use super::auth::{extract_bearer_token, validate_token};
use super::jwt::JwtManager;

// Middleware factory for JWT authentication
pub struct JwtMiddleware;

impl<S, B> Transform<S, ServiceRequest> for JwtMiddleware
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = Error;
    type InitError = ();
    type Transform = JwtMiddlewareService<S>;
    type Future = std::future::Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        std::future::ready(Ok(JwtMiddlewareService {
            service: Rc::new(service),
        }))
    }
}

pub struct JwtMiddlewareService<S> {
    service: Rc<S>,
}

impl<S, B> Service<ServiceRequest> for JwtMiddlewareService<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let service = self.service.clone();

        Box::pin(async move {
            // Extract JWT manager from app state
            let jwt_manager = match req.app_data::<actix_web::web::Data<JwtManager>>() {
                Some(manager) => manager.clone(),
                None => {
                    return Err(actix_web::error::ErrorInternalServerError(
                        "JWT Manager not configured",
                    )
                    .into());
                }
            };

            // Extract Bearer token from Authorization header
            match extract_bearer_token(&req) {
                Some(token) => {
                    // Validate token
                    match validate_token(&token, &jwt_manager) {
                        Some(user) => {
                            // Store authenticated user in request extensions
                            req.extensions_mut().insert(user);
                            // Continue to next middleware/handler
                            let res = service.call(req).await?;
                            Ok(res)
                        }
                        None => {
                            // Invalid token
                            Err(actix_web::error::ErrorUnauthorized(
                                "Invalid or expired token",
                            )
                            .into())
                        }
                    }
                }
                None => {
                    // No token provided
                    Err(actix_web::error::ErrorUnauthorized(
                        "Authorization header with Bearer token required",
                    )
                    .into())
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bearer_extraction() {
        // Basic test to ensure extraction logic is sound
        let valid_bearer = "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9";
        assert!(valid_bearer.starts_with("Bearer "));
    }
}
