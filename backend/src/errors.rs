use actix_web::{HttpResponse, ResponseError};
use serde::Serialize;
use std::fmt;

#[derive(Debug, Serialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    pub details: Option<String>,
}

#[derive(Debug)]
pub enum Error {
    NotFound(String),
    BadRequest(String),
    Conflict(String),
    Internal(String),
    Forbidden(String),
    TooManyRequests(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(msg) => write!(f, "Not found: {}", msg),
            Error::BadRequest(msg) => write!(f, "Bad request: {}", msg),
            Error::Conflict(msg) => write!(f, "Conflict: {}", msg),
            Error::Internal(msg) => write!(f, "Internal error: {}", msg),
            Error::Forbidden(msg) => write!(f, "Forbidden: {}", msg),
            Error::TooManyRequests(msg) => write!(f, "Too many requests: {}", msg),
        }
    }
}

impl ResponseError for Error {
    fn error_response(&self) -> HttpResponse {
        match self {
            Error::NotFound(msg) => {
                HttpResponse::NotFound().json(ApiError {
                    code: "NOT_FOUND".to_string(),
                    message: msg.clone(),
                    details: None,
                })
            }
            Error::BadRequest(msg) => {
                HttpResponse::BadRequest().json(ApiError {
                    code: "BAD_REQUEST".to_string(),
                    message: msg.clone(),
                    details: None,
                })
            }
            Error::Conflict(msg) => {
                HttpResponse::Conflict().json(ApiError {
                    code: "CONFLICT".to_string(),
                    message: msg.clone(),
                    details: None,
                })
            }
            Error::Internal(msg) => {
                HttpResponse::InternalServerError().json(ApiError {
                    code: "INTERNAL_ERROR".to_string(),
                    message: msg.clone(),
                    details: None,
                })
            }
            Error::Forbidden(msg) => {
                HttpResponse::Forbidden().json(ApiError {
                    code: "FORBIDDEN".to_string(),
                    message: msg.clone(),
                    details: None,
                })
            }
            Error::TooManyRequests(msg) => {
                HttpResponse::TooManyRequests().json(ApiError {
                    code: "RATE_LIMIT_EXCEEDED".to_string(),
                    message: msg.clone(),
                    details: None,
                })
            }
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => Error::NotFound("Resource not found".to_string()),
            _ => Error::Internal(err.to_string()),
        }
    }
}
