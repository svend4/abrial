use actix_web::{web, App, HttpServer, middleware, HttpResponse};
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
