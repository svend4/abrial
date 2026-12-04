pub mod auth;
pub mod jwt;
pub mod middleware;
pub mod permissions;
pub mod audit;
pub mod revocation;
pub mod logout_handler;

pub use auth::{AuthUser, LoginRequest, TokenResponse, extract_bearer_token, validate_token, has_permission};
pub use jwt::JwtManager;
pub use middleware::JwtMiddleware;
pub use permissions::{Permission, UserRole, ResourceType, ActionType};
pub use audit::{AuditLogger, AuditAction, AuditResult, AuditLogEntry};
pub use revocation::TokenRevocation;
pub use logout_handler::logout;
