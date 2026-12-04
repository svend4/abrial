use actix_web::{web, App, HttpServer, HttpResponse};
use sqlx::postgres::PgPoolOptions;
use std::env;
use tracing_subscriber;

mod handlers;
mod models;
mod db;
mod errors;
mod auth;
mod cache;
mod middleware;
mod search;
mod ws;

use handlers::*;
use auth::jwt::JwtManager;
use auth::middleware::JwtMiddleware;
use auth::{AuditLogger, TokenRevocation};
use middleware::{RateLimiter, RateLimitConfig, RateLimitMiddleware};
use search::ElasticsearchClient;
use ws::EventBus;
use std::sync::Arc;

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt::init();

    // Load environment variables
    dotenv::dotenv().ok();

    let database_url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgresql://abrial_dev:dev_password_123@localhost:5432/abrial".to_string());

    let jwt_secret = env::var("JWT_SECRET")
        .unwrap_or_else(|_| "dev_secret_key_change_in_production".to_string());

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

    // Initialize JWT manager
    let jwt_manager = JwtManager::new(jwt_secret);

    // Initialize rate limiter
    let rate_limit_config = RateLimitConfig {
        ip_requests_per_minute: 100,
        user_requests_per_hour: 1000,
    };
    let rate_limiter = RateLimiter::new(rate_limit_config);

    // Initialize audit logger
    let audit_logger = AuditLogger::new(pool.clone(), 100);

    // Initialize token revocation
    let token_revocation = Arc::new(TokenRevocation::new());
    TokenRevocation::start_cleanup_task(token_revocation.clone());

    // Initialize WebSocket event bus
    let event_bus = EventBus::new();

    // Initialize Elasticsearch client
    let es_url = env::var("ELASTICSEARCH_URL")
        .unwrap_or_else(|_| "http://localhost:9200".to_string());
    let es_client = ElasticsearchClient::new(&es_url);

    // Check Elasticsearch health and create indices
    match es_client.health_check().await {
        Ok(_) => {
            println!("✓ Elasticsearch connected at {}", es_url);
            if let Err(e) = es_client.create_indices().await {
                eprintln!("Warning: Failed to create indices: {}", e);
            } else {
                println!("✓ Elasticsearch indices created");
            }
        }
        Err(e) => {
            eprintln!("Warning: Elasticsearch connection failed: {}", e);
            eprintln!("Search functionality will be limited");
        }
    }

    println!("✓ Database connected");
    println!("✓ JWT authentication enabled");
    println!("✓ Audit logging enabled");
    println!("✓ Token revocation enabled");
    println!("✓ Rate limiting enabled (100 req/min per IP, 1000 req/hour per user)");
    println!("✓ Elasticsearch search enabled");
    println!("✓ WebSocket real-time events enabled");
    println!("✓ Starting Abrial API server on http://0.0.0.0:8000");

    // Start HTTP server
    HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(pool.clone()))
            .app_data(web::Data::new(jwt_manager.clone()))
            .app_data(web::Data::new(rate_limiter.clone()))
            .app_data(web::Data::new(audit_logger.clone()))
            .app_data(web::Data::new(token_revocation.clone()))
            .app_data(web::Data::new(es_client.clone()))
            .app_data(web::Data::new(event_bus.clone()))
            .wrap(actix_web::middleware::Logger::default())
            .wrap(RateLimitMiddleware::new(rate_limiter.clone()))
            .service(
                web::scope("/api/v1")
                    // Health check (public)
                    .route("/health", web::get().to(health_check))

                    // WebSocket real-time events (public endpoint)
                    .route("/ws", web::get().to(ws::handler::ws_handler))

                    // Authentication endpoints (public)
                    .service(
                        web::scope("/auth")
                            .route("/login", web::post().to(handlers::auth::login))
                            .route("/register", web::post().to(handlers::auth::register))
                            .route("/logout", web::post().to(auth::logout))
                            .route("/refresh", web::post().to(handlers::auth::refresh_token))
                            .route("/me", web::get().to(handlers::auth::get_current_user))
                    )

                    // Facts endpoints (protected)
                    .service(
                        web::scope("/facts")
                            .wrap(JwtMiddleware)
                            .route("", web::post().to(facts::create_fact))
                            .route("", web::get().to(facts::list_facts))
                            .route("/{id}", web::get().to(facts::read_fact))
                            .route("/{id}", web::put().to(facts::update_fact))
                            .route("/{id}", web::delete().to(facts::delete_fact))
                    )

                    // Knowledge bases endpoints (protected)
                    .service(
                        web::scope("/kb")
                            .wrap(JwtMiddleware)
                            .route("", web::post().to(kb::create_kb))
                            .route("", web::get().to(kb::list_kb))
                            .route("/{id}", web::get().to(kb::read_kb))
                            .route("/{id}", web::put().to(kb::update_kb))
                            .route("/{id}", web::delete().to(kb::delete_kb))
                    )

                    // Relationships endpoints (protected)
                    .service(
                        web::scope("/relationships")
                            .wrap(JwtMiddleware)
                            .route("", web::post().to(relationships::create_relationship))
                            .route("", web::get().to(relationships::list_relationships))
                            .route("/{id}", web::get().to(relationships::read_relationship))
                            .route("/{id}", web::put().to(relationships::update_relationship))
                            .route("/{id}", web::delete().to(relationships::delete_relationship))
                    )

                    // Provenance endpoints (protected)
                    .service(
                        web::scope("/provenance")
                            .wrap(JwtMiddleware)
                            .route("/{fact_id}", web::get().to(provenance::get_provenance_chain))
                            .route("", web::post().to(provenance::add_provenance_level))
                            .route("/{fact_id}/trace", web::get().to(provenance::trace_provenance))
                            .route("/{fact_id}/verify", web::get().to(provenance::verify_provenance_chain))
                    )

                    // CRDT/Sync endpoints (protected)
                    .service(
                        web::scope("/sync")
                            .wrap(JwtMiddleware)
                            .route("/state", web::get().to(sync::get_sync_state))
                            .route("/apply", web::post().to(sync::apply_crdt_operation))
                            .route("/changes", web::get().to(sync::get_changes_since))
                            .route("/resolve", web::post().to(sync::resolve_conflict))
                    )

                    // Search endpoints
                    .service(
                        web::scope("/search")
                            .route("", web::post().to(full_text_search))
                            .route("/semantic", web::post().to(semantic_search))
                            .route("/entity", web::get().to(search_by_entity))
                            .route("/property", web::get().to(search_by_property))
                    )

                    // Semantic/NLP endpoints
                    .service(
                        web::scope("/semantic")
                            .route("/parse", web::post().to(semantic::parse_text))
                            .route("/classify", web::post().to(semantic::classify_semantic))
                            .route("/rules", web::post().to(semantic::apply_nlp_rules))
                            .route("/morphology", web::get().to(semantic::morphological_analysis))
                            .route("/similarity", web::get().to(semantic::semantic_similarity))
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
