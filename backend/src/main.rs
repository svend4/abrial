use actix_web::{web, App, HttpServer, middleware, HttpResponse};
use actix_cors::Cors;
use sqlx::postgres::PgPoolOptions;
use std::env;
use tracing_subscriber;

mod handlers;
mod models;
mod db;
mod errors;

use handlers::*;

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt::init();

    // Load environment variables
    dotenv::dotenv().ok();

    let database_url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://abrial_dev:dev_password_123@localhost:5432/abrial".to_string());

    // Create database pool
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await
        .expect("Failed to create pool");

    // Run migrations
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");

    println!("✓ Database connected");
    println!("✓ Starting Abrial API server on http://0.0.0.0:8000");

    // Start HTTP server
    HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(pool.clone()))
            .wrap(middleware::Logger::default())
            .wrap(Cors::default()
                .allow_any_origin()
                .allow_any_method()
                .allow_any_header())
            .service(
                web::scope("/api/v1")
                    // Health check
                    .route("/health", web::get().to(health_check))

                    // Facts endpoints
                    .service(
                        web::scope("/facts")
                            .route("", web::post().to(facts::create_fact))
                            .route("", web::get().to(facts::list_facts))
                            .route("/{id}", web::get().to(facts::read_fact))
                            .route("/{id}", web::put().to(facts::update_fact))
                            .route("/{id}", web::delete().to(facts::delete_fact))
                    )

                    // Knowledge bases endpoints
                    .service(
                        web::scope("/kb")
                            .route("", web::post().to(kb::create_kb))
                            .route("", web::get().to(kb::list_kb))
                            .route("/{id}", web::get().to(kb::read_kb))
                    )

                    // Relationships endpoints
                    .service(
                        web::scope("/relationships")
                            .route("", web::post().to(relationships::create_relationship))
                            .route("", web::get().to(relationships::list_relationships))
                            .route("/{id}", web::get().to(relationships::read_relationship))
                            .route("/{id}", web::put().to(relationships::update_relationship))
                            .route("/{id}", web::delete().to(relationships::delete_relationship))
                    )

                    // Provenance endpoints
                    .service(
                        web::scope("/provenance")
                            .route("/{fact_id}", web::get().to(provenance::get_provenance))
                            .route("", web::post().to(provenance::create_provenance))
                    )

                    // Semantic search/query
                    .service(
                        web::scope("/knowledge")
                            .route("/query", web::post().to(search::semantic_query))
                            .route("/sync", web::post().to(sync::sync_state))
                    )
            )
    })
    .bind("0.0.0.0:8000")?
    .run()
    .await
}

async fn health_check() -> HttpResponse {
    HttpResponse::Ok().json(serde_json::json!({
        "status": "healthy",
        "version": "0.1.0",
        "timestamp": chrono::Utc::now().to_rfc3339()
    }))
}
