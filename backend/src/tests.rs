use actix_web::{
    http::{header, Method, StatusCode},
    test, web, App,
};
use serde_json::{json, Value};
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    ConnectOptions, Connection, PgConnection,
};
use std::str::FromStr;
use uuid::Uuid;

use super::*;

const ALICE: &str = "11111111111111111111111111111111";
const BOB: &str = "22222222222222222222222222222222";

#[actix_web::test]
async fn token_configuration_rejects_weak_ambiguous_or_malformed_keys() {
    assert!(Keys::parse("").is_ok());
    assert!(Keys::parse(&format!("alice:{ALICE},bob:{BOB}")).is_ok());
    for bad in [
        "alice:short",
        "missing-token",
        ":abcdefgh",
        "bad user:token",
    ] {
        assert!(Keys::parse(bad).is_err());
    }
    assert!(Keys::parse(&format!("alice:{ALICE},bob:{ALICE}")).is_err());
}

async fn schema(admin: &mut PgConnection, base: &PgConnectOptions) -> (String, PgConnectOptions) {
    let name = format!("abrial_test_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(&format!("CREATE SCHEMA {name}"))
        .execute(admin)
        .await
        .unwrap();
    let options = base
        .clone()
        .options([("search_path", format!("{name},public"))]);
    (name, options)
}

#[actix_web::test]
#[ignore = "requires disposable PostgreSQL via TEST_DATABASE_URL"]
async fn migrations_permissions_and_fact_lifecycle() {
    let url = env::var("TEST_DATABASE_URL")
        .expect("set TEST_DATABASE_URL to a disposable PostgreSQL database");
    let base = PgConnectOptions::from_str(&url).unwrap();
    let mut admin = base.connect().await.unwrap();
    sqlx::raw_sql("CREATE EXTENSION IF NOT EXISTS \"uuid-ossp\" WITH SCHEMA public; CREATE EXTENSION IF NOT EXISTS pgcrypto WITH SCHEMA public")
        .execute(&mut admin).await.unwrap();

    let (fresh_schema, fresh_options) = schema(&mut admin, &base).await;
    let mut fresh = fresh_options.connect().await.unwrap();
    db::migrate(&mut fresh).await.unwrap();
    db::migrate(&mut fresh).await.unwrap();
    fresh.close().await.unwrap();

    for ddl in [
        "CREATE TABLE unrelated(n integer)",
        "CREATE TABLE facts(id uuid)",
    ] {
        let (name, options) = schema(&mut admin, &base).await;
        let mut partial = options.connect().await.unwrap();
        sqlx::raw_sql(ddl).execute(&mut partial).await.unwrap();
        assert!(db::migrate(&mut partial).await.is_err());
        partial.close().await.unwrap();
        sqlx::raw_sql(&format!("DROP SCHEMA {name} CASCADE"))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    let (legacy_schema, legacy_options) = schema(&mut admin, &base).await;
    let mut legacy = legacy_options.connect().await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/001_initial_schema.sql"))
        .execute(&mut legacy)
        .await
        .unwrap();
    let old: Uuid = sqlx::query_scalar(
        "INSERT INTO knowledge_bases(name) VALUES('older private base') RETURNING id",
    )
    .fetch_one(&mut legacy)
    .await
    .unwrap();
    let old_fact: Uuid = sqlx::query_scalar("INSERT INTO facts(kb_id,entity_id,property,value) VALUES($1,'old','item','1') RETURNING id")
        .bind(old).fetch_one(&mut legacy).await.unwrap();
    sqlx::query(
        "INSERT INTO provenance_chains(fact_id,level,source,created_at)
        VALUES($1,5,'newer','2025-01-02'),($1,5,'older','2025-01-01')",
    )
    .bind(old_fact)
    .execute(&mut legacy)
    .await
    .unwrap();
    db::migrate(&mut legacy).await.unwrap();
    db::migrate(&mut legacy).await.unwrap();
    let imported: (String, Option<String>) = sqlx::query_as(
        "SELECT action,created_by FROM provenance_chains WHERE fact_id=$1 AND action='import'",
    )
    .bind(old_fact)
    .fetch_one(&mut legacy)
    .await
    .unwrap();
    assert_eq!(imported, ("import".to_owned(), None));
    let prior: Vec<String> = sqlx::query_scalar("SELECT source FROM provenance_chains WHERE fact_id=$1 AND action='legacy' ORDER BY event_order")
        .bind(old_fact).fetch_all(&mut legacy).await.unwrap();
    assert_eq!(prior, ["older", "newer"]);
    legacy.close().await.unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(legacy_options)
        .await
        .unwrap();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(pool.clone()))
            .app_data(web::Data::new(
                Keys::parse(&format!("alice:{ALICE},bob:{BOB}")).unwrap(),
            ))
            .configure(routes),
    )
    .await;

    macro_rules! request {
        ($method:ident, $uri:expr, $token:expr, $body:expr) => {{
            let mut req = test::TestRequest::default()
                .method(Method::$method)
                .uri(&format!("/api/v1{}", $uri));
            let token: Option<&str> = $token;
            if let Some(key) = token {
                req = req.insert_header((header::AUTHORIZATION, format!("Bearer {key}")));
            }
            let body: Option<Value> = $body;
            if let Some(value) = body {
                req = req.set_json(value);
            }
            let response = test::call_service(&app, req.to_request()).await;
            let status = response.status();
            let bytes = test::read_body(response).await;
            let data = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice::<Value>(&bytes).unwrap()
            };
            (status, data)
        }};
    }
    assert_eq!(request!(GET, "/health", None, None).1["status"], "healthy");
    assert_eq!(
        request!(GET, "/kb", Some("invalid"), None).0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request!(GET, format!("/kb/{old}"), Some(ALICE), None).0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request!(POST, "/kb", None, Some(json!({"name":"unauthorized"}))).0,
        StatusCode::UNAUTHORIZED
    );
    let (status, kb) = request!(
        POST,
        "/kb",
        Some(ALICE),
        Some(json!({"name":"Alice's notes"}))
    );
    assert_eq!(status, StatusCode::CREATED, "{kb}");
    assert_eq!(kb["can_write"], true);
    let id = kb["id"].as_str().unwrap();
    let public = request!(
        POST,
        "/kb",
        Some(BOB),
        Some(json!({"name":"Public notes","is_public":true}))
    )
    .1;
    let other = public["id"].as_str().unwrap();
    assert_eq!(
        request!(GET, format!("/kb/{other}"), None, None).1["can_write"],
        false
    );
    assert_eq!(request!(GET, "/kb", None, None).1["count"], 1);
    let data = json!({"kb_id":id,"entity_id":"e","property":"text","value":{"term":"needle"},"confidence":0.86,"provenance":"note"});
    assert_eq!(
        request!(POST, "/facts", Some(BOB), Some(data.clone())).0,
        StatusCode::NOT_FOUND
    );
    let (status, fact) = request!(POST, "/facts", Some(ALICE), Some(data.clone()));
    assert_eq!(status, StatusCode::CREATED, "{fact}");
    assert_eq!(fact["confidence"], 0.86);
    let fid = fact["id"].as_str().unwrap();
    assert_eq!(
        request!(POST, "/facts", Some(ALICE), Some(data)).0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request!(GET, format!("/facts/{fid}"), Some(BOB), None).0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request!(
            GET,
            format!("/facts?kb_id={id}&q=needle"),
            Some(ALICE),
            None
        )
        .1["count"],
        1
    );
    assert_eq!(
        request!(
            GET,
            format!("/facts?kb_id={other}&q=needle"),
            Some(ALICE),
            None
        )
        .1["count"],
        0
    );
    assert_eq!(
        request!(
            PUT,
            format!("/facts/{fid}"),
            Some(ALICE),
            Some(json!({"confidence":1.1}))
        )
        .0,
        StatusCode::BAD_REQUEST
    );
    let (status, changed) = request!(
        PUT,
        format!("/facts/{fid}"),
        Some(ALICE),
        Some(json!({"value":null,"provenance":null}))
    );
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["value"], Value::Null);
    assert_eq!(changed["provenance"], Value::Null);
    assert_eq!(changed["confidence"], 0.86);

    sqlx::query(
        "INSERT INTO facts(kb_id,entity_id,property,value)
        SELECT $1,'bulk-'||n,'label',to_jsonb(n) FROM generate_series(1,100) n",
    )
    .bind(Uuid::parse_str(id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    for (offset, size) in [(0, 100), (100, 1), (105, 0)] {
        let page = request!(
            GET,
            format!("/facts?kb_id={id}&offset={offset}"),
            Some(ALICE),
            None
        )
        .1;
        assert_eq!(page["count"], 101);
        assert_eq!(page["facts"].as_array().unwrap().len(), size);
    }
    assert_eq!(
        request!(DELETE, format!("/facts/{fid}"), Some(BOB), None).0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request!(DELETE, format!("/facts/{fid}"), Some(ALICE), None).0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request!(
            PUT,
            format!("/facts/{fid}"),
            Some(ALICE),
            Some(json!({"value":1}))
        )
        .0,
        StatusCode::NOT_FOUND
    );
    let events = request!(GET, format!("/facts/{fid}/provenance"), Some(ALICE), None).1;
    assert_eq!(events["count"], 3);
    assert_eq!(events["entries"][0]["action"], "delete");
    assert_eq!(events["entries"][0]["performed_by"], "alice");
    assert_eq!(events["entries"][2]["source"], "note");
    assert_eq!(
        request!(GET, format!("/facts/{fid}/provenance"), Some(BOB), None).0,
        StatusCode::NOT_FOUND
    );
    let log_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE record_id=$1 AND performed_by='alice'",
    )
    .bind(Uuid::parse_str(fid).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(log_count, 3);
    let base_id = Uuid::parse_str(id).unwrap();
    sqlx::query("INSERT INTO permissions(kb_id,user_id,permission_level) VALUES($1,'bob','read')")
        .bind(base_id)
        .execute(&pool)
        .await
        .unwrap();
    let kb = request!(GET, format!("/kb/{id}"), Some(BOB), None).1;
    assert_eq!(kb["can_write"], false);
    assert_eq!(
        request!(GET, format!("/facts/{fid}/provenance"), Some(BOB), None).1["count"],
        3
    );
    let allowed = json!({"kb_id":id,"entity_id":"member","property":"score","value":"example","confidence":0.0});
    assert_eq!(
        request!(POST, "/facts", Some(BOB), Some(allowed.clone())).0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("UPDATE permissions SET permission_level='write' WHERE kb_id=$1 AND user_id='bob'")
        .bind(base_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, member_fact) = request!(POST, "/facts", Some(BOB), Some(allowed));
    assert_eq!(status, StatusCode::CREATED, "{member_fact}");
    assert_eq!(member_fact["confidence"], 0.0);
    let member_id = member_fact["id"].as_str().unwrap();
    let (status, max) = request!(
        PUT,
        format!("/facts/{member_id}"),
        Some(BOB),
        Some(json!({"confidence":1.0}))
    );
    assert_eq!(status, StatusCode::OK, "{max}");
    assert_eq!(max["confidence"], 1.0);
    assert_eq!(
        request!(GET, format!("/facts/{member_id}"), Some(ALICE), None).1["confidence"],
        1.0
    );

    pool.close().await;
    assert_eq!(
        request!(GET, "/health", None, None).0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    drop(app);
    for name in [fresh_schema, legacy_schema] {
        sqlx::raw_sql(&format!("DROP SCHEMA {name} CASCADE"))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
