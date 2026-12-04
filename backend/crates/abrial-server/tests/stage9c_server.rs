use abrial_core::parse_json;
use abrial_server::security::parse_api_keys;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (u16, String, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let mut hdrs = String::new();
    for (k, v) in extra_headers {
        hdrs.push_str(&format!("{k}: {v}\r\n"));
    }
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{hdrs}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        body_bytes.len(),
        body.unwrap_or("")
    );
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").expect("valid HTTP response");
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, head.to_string(), resp_body.to_string())
}

#[test]
fn stage9c_views_primitives_ukif_openapi_and_metrics() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: true,
        roget_path: None,
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI 3.1 + offline docs HTML
    let (st, _, openapi_body) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, &[]);
    assert_eq!(st, 200);
    let spec = parse_json(&openapi_body).expect("valid OpenAPI JSON");
    assert_eq!(spec.get("openapi").and_then(|v| v.as_str()), Some("3.1.0"));
    assert!(spec
        .get("paths")
        .and_then(|p| p.get("/kb/{id}/ukif"))
        .is_some());

    let (st, _, docs_body) = send_http(srv.addr, "GET", "/api/v1/docs", None, &[]);
    assert_eq!(st, 200);
    assert!(docs_body.contains("Abrial Semantic Active Database API"));

    // 2. CQRS Hypertable & Auto-Form on `banking` workspace
    let (st, _, view_body) = send_http(
        srv.addr,
        "GET",
        "/api/v1/kb/banking/views/class/Account?limit=10",
        None,
        &[],
    );
    assert_eq!(st, 200, "views response: {view_body}");
    let view = parse_json(&view_body).unwrap();
    assert_eq!(
        view.get("class_name").and_then(|v| v.as_str()),
        Some("Account")
    );
    let rows = view.get("rows").and_then(|v| v.as_array()).unwrap();
    assert!(!rows.is_empty());
    let first_oid = rows[0].get("object_id").and_then(|v| v.as_u64()).unwrap();

    let (st, _, form_body) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/banking/views/object/{first_oid}/form"),
        None,
        &[],
    );
    assert_eq!(st, 200, "form response: {form_body}");
    let form = parse_json(&form_body).unwrap();
    assert_eq!(
        form.get("object_id").and_then(|v| v.as_u64()),
        Some(first_oid)
    );

    // 3. DB-stored CUSTOM_PRIMITIVE CRUD + live query
    let prim_payload = r#"{
      "name": "HalfVal",
      "inputs": [{"name": "X", "domain": "INT"}],
      "output": {"name": "Y", "domain": "INT"},
      "expr": "floor(X / 2)",
      "doc": "Integer half"
    }"#;
    let (st, _, cp_body) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/banking/primitives",
        Some(prim_payload),
        &[],
    );
    assert_eq!(st, 201, "create primitive: {cp_body}");

    let (st, _, q_body) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/banking/query",
        Some(r#"{"expr":"HalfVal(42, R)"}"#),
        &[],
    );
    assert_eq!(st, 200, "query custom prim: {q_body}");
    assert!(q_body.contains("21"), "expected 21 in {q_body}");

    let (st, _, list_body) = send_http(srv.addr, "GET", "/api/v1/kb/banking/primitives", None, &[]);
    assert_eq!(st, 200);
    assert!(list_body.contains("\"HalfVal\""));

    // 4. UKIF v1.0 export & import into a newly created KB
    let (st, _, ukif_body) = send_http(srv.addr, "GET", "/api/v1/kb/banking/ukif", None, &[]);
    assert_eq!(st, 200);
    let ukif_doc = parse_json(&ukif_body).expect("valid UKIF JSON");
    assert_eq!(
        ukif_doc.get("ukif_version").and_then(|v| v.as_str()),
        Some("1.0")
    );

    let (st, _, kb_body) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"UKIF Clone"}"#),
        &[],
    );
    assert_eq!(st, 201, "create kb: {kb_body}");
    let clone_id = parse_json(&kb_body)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, _, imp_body) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{clone_id}/ukif"),
        Some(&ukif_body),
        &[],
    );
    assert_eq!(st, 200, "import UKIF: {imp_body}");
    let imp = parse_json(&imp_body).unwrap();
    assert_eq!(
        imp.get("report")
            .and_then(|r| r.get("custom_primitives_imported"))
            .and_then(|v| v.as_u64()),
        Some(1)
    );

    // 5. Delete custom primitive
    let (st, _, _) = send_http(
        srv.addr,
        "DELETE",
        "/api/v1/kb/banking/primitives/HalfVal",
        None,
        &[],
    );
    assert_eq!(st, 200);

    // 6. Prometheus /metrics exposition
    let (st, head, metrics_body) = send_http(srv.addr, "GET", "/metrics", None, &[]);
    assert_eq!(st, 200);
    assert!(head.contains("text/plain; version=0.0.4"));
    assert!(metrics_body.contains("abrial_http_requests_total{status_class=\"2xx\"}"));
    assert!(metrics_body.contains("abrial_workspaces_count"));

    srv.stop();
}

#[test]
fn stage9c_auth_rbac_and_rate_limiting() {
    let tokens = parse_api_keys("adm_tok:admin,ed_tok:editor,view_tok:viewer").unwrap();
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: true,
        roget_path: None,
        auth_tokens: tokens,
        rate_limit_rps: None,
        ..ServerConfig::default()
    })
    .expect("spawn auth server");

    // Public endpoints work without token
    let (st, _, _) = send_http(srv.addr, "GET", "/api/v1/health", None, &[]);
    assert_eq!(st, 200);
    let (st, _, _) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, &[]);
    assert_eq!(st, 200);

    // Anonymous protected request -> 401 + WWW-Authenticate
    let (st, head, _) = send_http(srv.addr, "GET", "/api/v1/kb", None, &[]);
    assert_eq!(st, 401);
    assert!(head.contains("WWW-Authenticate: Bearer"));

    // Viewer can read & query, but gets 403 on write or Admin ops
    let (st, _, _) = send_http(
        srv.addr,
        "GET",
        "/api/v1/kb",
        None,
        &[("Authorization", "Bearer view_tok")],
    );
    assert_eq!(st, 200);
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/banking/query",
        Some(r#"{"expr":"Balance(Alice, B)"}"#),
        &[("X-API-Key", "view_tok")],
    );
    assert_eq!(st, 200);
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/banking/primitives",
        Some(
            r#"{"name":"P","inputs":[{"name":"X","domain":"INT"}],"output":{"name":"Y","domain":"INT"},"expr":"X+1"}"#,
        ),
        &[("X-API-Key", "view_tok")],
    );
    assert_eq!(st, 403);

    // Editor can write inside existing KB, but gets 403 creating a new KB (Admin-only)
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/banking/primitives",
        Some(
            r#"{"name":"P","inputs":[{"name":"X","domain":"INT"}],"output":{"name":"Y","domain":"INT"},"expr":"X+1"}"#,
        ),
        &[("Authorization", "Bearer ed_tok")],
    );
    assert_eq!(st, 201);
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"id":"blocked_kb","name":"Blocked KB"}"#),
        &[("Authorization", "Bearer ed_tok")],
    );
    assert_eq!(st, 403);

    // Admin can create KB and scrape /metrics
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"id":"admin_kb","name":"Admin KB"}"#),
        &[("Authorization", "Bearer adm_tok")],
    );
    assert_eq!(st, 201);
    let (st, _, metrics_body) = send_http(
        srv.addr,
        "GET",
        "/metrics",
        None,
        &[("Authorization", "Bearer adm_tok")],
    );
    assert_eq!(st, 200);
    assert!(metrics_body.contains("abrial_http_auth_rejected_total 3"));

    srv.stop();

    // Rate-limit test: 1 req/s, burst 2 -> 3rd immediate request gets 429 + Retry-After
    let rl_srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        rate_limit_rps: Some(1),
        rate_limit_burst: 2,
        ..ServerConfig::default()
    })
    .expect("spawn rate-limited server");

    let (s1, _, _) = send_http(rl_srv.addr, "GET", "/api/v1/kb", None, &[]);
    let (s2, _, _) = send_http(rl_srv.addr, "GET", "/api/v1/kb", None, &[]);
    let (s3, h3, _) = send_http(rl_srv.addr, "GET", "/api/v1/kb", None, &[]);
    assert_eq!(s1, 200);
    assert_eq!(s2, 200);
    assert_eq!(s3, 429);
    assert!(h3.contains("Retry-After: 1"));
    rl_srv.stop();
}
