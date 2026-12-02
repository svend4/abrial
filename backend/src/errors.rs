use actix_web::{
    http::{header, StatusCode},
    HttpResponse, ResponseError,
};
use serde_json::json;
use std::fmt;

#[derive(Debug)]
pub enum Error {
    Unauthorized,
    NotFound,
    BadRequest(&'static str),
    Conflict,
    Internal,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unauthorized => "A valid bearer token is required",
            Self::NotFound => "Resource not found",
            Self::BadRequest(message) => message,
            Self::Conflict => {
                "A fact with this entity and property already exists in this knowledge base"
            }
            Self::Internal => "Internal server error",
        })
    }
}

impl ResponseError for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Conflict => StatusCode::CONFLICT,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        let mut response = HttpResponse::build(self.status_code());
        if matches!(self, Self::Unauthorized) {
            response.insert_header((header::WWW_AUTHENTICATE, "Bearer"));
        }
        response.json(json!({"error": self.to_string()}))
    }
}

impl From<sqlx::Error> for Error {
    fn from(err: sqlx::Error) -> Self {
        match &err {
            sqlx::Error::RowNotFound => return Self::NotFound,
            sqlx::Error::Database(db) => match db.code().as_deref() {
                Some("23505") => return Self::Conflict,
                Some("23503") => return Self::NotFound,
                Some("23514" | "22001" | "22P05" | "22P02" | "22003" | "22021") => {
                    return Self::BadRequest("A field value is outside its supported range")
                }
                _ => {}
            },
            _ => {}
        }
        tracing::error!(error = %err, "database operation failed");
        Self::Internal
    }
}
