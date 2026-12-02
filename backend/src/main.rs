use actix_web::{
    error::InternalError, middleware, web, App, HttpResponse, HttpServer, ResponseError,
};
use anyhow::Context;
use serde_json::json;
use sqlx::{postgres::PgPoolOptions, Connection, PgConnection, PgPool};
use std::{env, io, time::Duration};

mod auth;
mod db;
mod errors;
mod handlers;
mod models;

use auth::Keys;
use errors::Error;
use handlers::{facts, kb};

pub fn routes(cfg: &mut web::ServiceConfig) {
    cfg.app_data(web::JsonConfig::default().error_handler(|err, _| {
        let response = HttpResponse::build(err.status_code())
            .json(json!({"error":"Invalid JSON request body"}));
        InternalError::from_response(err, response).into()
    }))
    .app_data(
        web::QueryConfig::default()
            .error_handler(|_, _| Error::BadRequest("Invalid query parameters").into()),
    )
    .app_data(
        web::PathConfig::default()
            .error_handler(|_, _| Error::BadRequest("Invalid resource identifier").into()),
    )
    .service(
        web::scope("/api/v1")
            .route("/health", web::get().to(health))
            .service(
                web::scope("/kb")
                    .route("", web::get().to(kb::list))
                    .route("", web::post().to(kb::create))
                    .route("/{id}", web::get().to(kb::read)),
            )
            .service(
                web::scope("/facts")
                    .route("", web::get().to(facts::list))
                    .route("", web::post().to(facts::create))
                    .route("/{id}", web::get().to(facts::read))
                    .route("/{id}", web::put().to(facts::update))
                    .route("/{id}", web::delete().to(facts::delete))
                    .route("/{id}/provenance", web::get().to(facts::history)),
            ),
    );
}

#[derive(serde::Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
    #[serde(with = "time::serde::rfc3339")]
    timestamp: time::OffsetDateTime,
}

async fn health(pool: web::Data<PgPool>) -> HttpResponse {
    let ready = matches!(
        actix_web::rt::time::timeout(
            Duration::from_secs(2),
            sqlx::query("SELECT 1").execute(pool.get_ref())
        )
        .await,
        Ok(Ok(_))
    );
    let (mut response, state) = if ready {
        (HttpResponse::Ok(), "healthy")
    } else {
        (HttpResponse::ServiceUnavailable(), "unavailable")
    };
    response.json(Health {
        status: state,
        version: env!("CARGO_PKG_VERSION"),
        timestamp: time::OffsetDateTime::now_utc(),
    })
}

async fn start() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let database_url = env::var("DATABASE_URL").context("DATABASE_URL is required")?;
    let host = env::var("API_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port: u16 = env::var("API_PORT")
        .unwrap_or_else(|_| "8000".into())
        .parse()
        .context("invalid API_PORT")?;
    let keys = web::Data::new(Keys::parse(
        &env::var("ABRIAL_API_KEYS").unwrap_or_default(),
    )?);
    let mut connection = PgConnection::connect(&database_url)
        .await
        .context("connecting for migrations")?;
    db::migrate(&mut connection)
        .await
        .context("applying database migrations")?;
    connection.close().await?;
    let pool = web::Data::new(
        PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect(&database_url)
            .await?,
    );
    let server = HttpServer::new(move || {
        App::new()
            .app_data(pool.clone())
            .app_data(keys.clone())
            .wrap(middleware::Logger::default())
            .configure(routes)
    })
    .bind((host.as_str(), port))?;
    tracing::info!(%host, port, "API listening");
    server.run().await?;
    Ok(())
}

#[actix_web::main]
async fn main() -> io::Result<()> {
    start().await.map_err(io::Error::other)
}

#[cfg(test)]
mod tests;
