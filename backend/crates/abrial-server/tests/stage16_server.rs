use abrial_core::parse_json;
use abrial_server::security::Role;
use abrial_server::{spawn_server, ServerConfig};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> (u16, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let auth_hdr = match token {
        Some(t) => format!("Authorization: Bearer {t}\r\n"),
        None => String::new(),
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{auth_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        body_bytes.len(),
        body.unwrap_or("")
    );
    let mut stream = TcpStream::connect(addr).expect("connect server");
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
    (status, resp_body.to_string())
}

#[test]
fn stage16_pipeline_presets_dry_run_apply_db_macro_and_rbac() {
    let mut auth_tokens = BTreeMap::new();
    auth_tokens.insert("viewer-tok".to_string(), Role::Viewer);
    auth_tokens.insert("editor-tok".to_string(), Role::Editor);
    auth_tokens.insert("admin-tok".to_string(), Role::Admin);

    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: None,
        auth_tokens,
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI lists both Stage 16 routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in ["/pipelines/presets", "/kb/{id}/pipeline/run"] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 16 path {p}"
        );
    }

    // 2. Viewer lists 3 built-in demo pipelines
    let (st, presets_raw) = send_http(
        srv.addr,
        "GET",
        "/api/v1/pipelines/presets",
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "presets failed: {presets_raw}");
    let pj = parse_json(&presets_raw).unwrap();
    assert_eq!(pj.get("count").and_then(|v| v.as_u64()), Some(7));

    // 3. Create empty workspace (Admin)
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage 16 Pipeline KB","preset":"empty"}"#),
        Some("admin-tok"),
    );
    assert_eq!(st, 201);
    let kb_j = parse_json(&kb_raw).unwrap();
    let kb_id = kb_j.get("id").and_then(|v| v.as_str()).unwrap().to_string();
    let rev0 = kb_j.get("revision").and_then(|v| v.as_u64()).unwrap_or(1);

    // 4. Viewer forbidden from POST /pipeline/run
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/pipeline/run"),
        Some(r#"{"pipeline_id":"ecom-4stage-rest-kafka","dry_run":true}"#),
        Some("viewer-tok"),
    );
    assert_eq!(st, 403);

    // 5. Editor runs Dry-Run -> all_ok=true, revision unchanged, Abris macro rendered!
    let (st, dry_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/pipeline/run"),
        Some(r#"{"pipeline_id":"ecom-4stage-rest-kafka","dry_run":true}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "dry-run failed: {dry_raw}");
    let dry_j = parse_json(&dry_raw).unwrap();
    assert_eq!(dry_j.get("revision").and_then(|v| v.as_u64()), Some(rev0));
    assert_eq!(
        dry_j
            .get("report")
            .and_then(|r| r.get("all_ok"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    assert!(dry_raw.contains("E-com 4-Stage Pipeline"));

    // 6. Editor runs Apply -> bumps revision, persists DB macro `Ecom4StageAuditDoc`, derives CodeEventFlow
    let (st, app_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/pipeline/run"),
        Some(r#"{"pipeline_id":"ecom-4stage-rest-kafka","dry_run":false}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "apply run failed: {app_raw}");
    let app_j = parse_json(&app_raw).unwrap();
    assert!(app_j.get("revision").and_then(|v| v.as_u64()).unwrap() > rev0);
    assert_eq!(
        app_j
            .get("report")
            .and_then(|r| r.get("mutated_kb"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );

    // Check persisted DB macro via GET /macros
    let (st, mac_raw) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/macros"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    assert!(
        mac_raw.contains("Ecom4StageAuditDoc"),
        "expected persisted pipeline macro in DB: {mac_raw}"
    );

    srv.stop();
}
