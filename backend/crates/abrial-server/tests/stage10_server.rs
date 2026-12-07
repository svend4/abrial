use abrial_core::parse_json;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, String, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
fn stage10_presets_matrix_graph_verify_impact_and_branch_compare() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI 3.1 advertises all 4 Stage 10 endpoints
    let (st, _, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/matrix-graph/project",
        "/kb/{id}/matrix-graph/verify",
        "/kb/{id}/matrix-graph/impact",
        "/kb/{id}/matrix-graph/compare",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 10 path {p}"
        );
    }

    // 2. Create `spec-matrix` pilot cartridge workspace
    let (st, _, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Spec Pilot","preset":"spec-matrix"}"#),
    );
    assert_eq!(st, 201, "create spec-matrix: {kb_raw}");
    let spec_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // 3. Project synchronized Graph-Matrix (Component x Component, including ReachesVia derived paths)
    let (st, _, proj_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{spec_id}/matrix-graph/project"),
        Some(r#"{"row_class":"Component","col_class":"Component","include_derived":true}"#),
    );
    assert_eq!(st, 200, "project: {proj_raw}");
    assert!(
        proj_raw.contains("ReachesVia"),
        "expected derived path: {proj_raw}"
    );
    assert!(proj_raw.contains("UI_SaveBtn"), "proj: {proj_raw}");
    assert!(proj_raw.contains("D_DbRecord"), "proj: {proj_raw}");

    // 4. Verify gate passes cleanly (reversible, unique IDs, paths compatible, independent review)
    let (st, _, ver_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{spec_id}/matrix-graph/verify"),
        Some(r#"{"row_class":"Component","col_class":"Component","include_derived":true}"#),
    );
    assert_eq!(st, 200, "verify: {ver_raw}");
    assert!(ver_raw.contains("\"all_ok\":true"), "verify: {ver_raw}");
    assert!(
        ver_raw.contains("\"reversible_ok\":true"),
        "verify: {ver_raw}"
    );

    // 5. Create & checkout branch `v2_stale`, then trigger anchor impact (`cases_db.py`) with `mark_stale: true`
    let (st, _, br_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{spec_id}/branches"),
        Some(r#"{"name":"v2_stale"}"#),
    );
    assert_eq!(st, 201, "create branch: {br_raw}");

    let (st, _, co_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{spec_id}/branches/v2_stale/checkout"),
        Some("{}"),
    );
    assert_eq!(st, 200, "checkout branch: {co_raw}");

    let (st, _, imp_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{spec_id}/matrix-graph/impact"),
        Some(
            r#"{"row_class":"Component","col_class":"Component","include_derived":true,"file":"cases_db.py","anchor":"add_deadline","new_hash":"sha_db_2","mark_stale":true}"#,
        ),
    );
    assert_eq!(st, 200, "impact: {imp_raw}");
    // Both parallel edges C_SaveOp -> D_DbRecord (StepFlow + TestCheck) are marked stale!
    assert!(
        imp_raw.contains("\"marked_stale_count\":2"),
        "impact: {imp_raw}"
    );

    // 6. Pairwise compare `main` vs `v2_stale` detects regression on C_SaveOp -> D_DbRecord!
    let (st, _, cmp_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{spec_id}/matrix-graph/compare"),
        Some(
            r#"{"row_class":"Component","col_class":"Component","include_derived":true,"left_branch":"main","right_branch":"v2_stale"}"#,
        ),
    );
    assert_eq!(st, 200, "compare: {cmp_raw}");
    assert!(
        cmp_raw.contains("\"regression\""),
        "expected regression verdict: {cmp_raw}"
    );

    // 7. Create `doc-cartridge` pilot workspace & verify Material x Norm separation
    let (st, _, doc_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Doc Cartridge","preset":"doc-cartridge"}"#),
    );
    assert_eq!(st, 201, "create doc-cartridge: {doc_raw}");
    let doc_id = parse_json(&doc_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, _, dproj_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{doc_id}/matrix-graph/project"),
        Some(r#"{"row_class":"Material","col_class":"Norm","include_derived":true}"#),
    );
    assert_eq!(st, 200, "doc project: {dproj_raw}");
    assert!(dproj_raw.contains("MentionsNorm"), "doc proj: {dproj_raw}");
    assert!(
        dproj_raw.contains("NormApplicable"),
        "doc proj: {dproj_raw}"
    );
    assert!(
        dproj_raw.contains("\"mentioned\":3"),
        "doc proj: {dproj_raw}"
    );
    assert!(
        dproj_raw.contains("\"human_verified\":1"),
        "doc proj: {dproj_raw}"
    );

    srv.stop();
}
