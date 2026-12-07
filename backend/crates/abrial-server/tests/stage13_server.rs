use abrial_core::json::{dataflow_graph_to_json, json_str};
use abrial_core::{parse_json, verify_signature_hex, Ed25519Keypair};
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
) -> (u16, String, String) {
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
fn stage13_dataflow_living_docs_and_rbac() {
    let mut auth_tokens = BTreeMap::new();
    auth_tokens.insert("viewer-tok".to_string(), Role::Viewer);
    auth_tokens.insert("editor-tok".to_string(), Role::Editor);
    auth_tokens.insert("admin-tok".to_string(), Role::Admin);

    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        auth_tokens,
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI 3.1 includes all 6 Stage 13 routes
    let (st, _, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/dataflow",
        "/kb/{id}/dataflow/parse",
        "/kb/{id}/dataflow/compile",
        "/kb/{id}/dataflow/apply",
        "/kb/{id}/docs/generate",
        "/kb/{id}/docs/living",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 13 path {p}"
        );
    }

    // 2. Create banking KB as Admin
    let (st, _, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage13 Studio","preset":"banking"}"#),
        Some("admin-tok"),
    );
    assert_eq!(st, 201, "create kb failed: {kb_raw}");
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // 3. Viewer can list dataflow graphs
    let (st, _, df_raw) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/dataflow"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "list dataflow failed: {df_raw}");
    let df_json = parse_json(&df_raw).unwrap();
    let graphs = df_json.get("graphs").and_then(|v| v.as_array()).unwrap();
    assert!(graphs.len() >= 2, "expected banking rules in dataflow list");

    // 4. Viewer can parse custom DDL into visual DataflowGraph
    let parse_body = format!(
        "{{\"ddl\":{}}}",
        json_str("RuleAudit:RULE(PRIORITY=5; Balance(A, V) => GE(V, 0))")
    );
    let (st, _, parsed_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dataflow/parse"),
        Some(&parse_body),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "parse dataflow failed: {parsed_raw}");
    let parsed_json = parse_json(&parsed_raw).unwrap();
    let parsed_graphs = parsed_json
        .get("graphs")
        .and_then(|v| v.as_array())
        .unwrap();
    assert_eq!(parsed_graphs.len(), 1);

    // Extract RuleTransfer graph from GET /dataflow for compile/dry-run & apply
    let rt_val = graphs
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("RuleTransfer"))
        .expect("RuleTransfer present");
    let mut rt_graph = abrial_core::json::parse_dataflow_graph_json(rt_val).unwrap();
    rt_graph.priority = 77;
    let rt_json = dataflow_graph_to_json(&rt_graph);

    // 5. Viewer can run Dry-Run compile + simulate valid & overdraft Transfer events
    let ok_compile = format!(
        "{{\"graph\":{rt_json},\"trigger_expr\":\"Transfer(Alice, Bob, 20)\",\"is_event\":true}}"
    );
    let (st, _, ok_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dataflow/compile"),
        Some(&ok_compile),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "compile valid failed: {ok_raw}");
    let ok_j = parse_json(&ok_raw).unwrap();
    assert_eq!(
        ok_j.get("preview")
            .and_then(|p| p.get("committed"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );

    let fail_compile = format!(
        "{{\"graph\":{rt_json},\"trigger_expr\":\"Transfer(Alice, Bob, 999)\",\"is_event\":true}}"
    );
    let (st, _, fail_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dataflow/compile"),
        Some(&fail_compile),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "compile rollback failed: {fail_raw}");
    let fail_j = parse_json(&fail_raw).unwrap();
    assert_eq!(
        fail_j
            .get("preview")
            .and_then(|p| p.get("committed"))
            .and_then(|v| v.as_bool()),
        Some(false)
    );

    // 6. RBAC: Viewer is FORBIDDEN from POST /dataflow/apply
    let apply_body = format!("{{\"graph\":{rt_json},\"replace_existing\":true}}");
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dataflow/apply"),
        Some(&apply_body),
        Some("viewer-tok"),
    );
    assert_eq!(st, 403, "viewer must be forbidden from apply");

    // 7. Editor applies edited RuleTransfer (PRIORITY=77)
    let (st, _, applied_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dataflow/apply"),
        Some(&apply_body),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "editor apply failed: {applied_raw}");
    assert!(applied_raw.contains("PRIORITY=77"));

    // 8. Register Ed25519 actor and submit visual rule as Stage 11 Trust Draft (`as_draft: true`)
    let alice_kp = Ed25519Keypair::from_passphrase("alice_dev", "studio-pass");
    let reg_body = format!(
        "{{\"actor_id\":\"alice_dev\",\"display_name\":\"Alice Dev\",\"kind\":\"human\",\"role\":\"author\",\"public_key_hex\":{},\"seed_hex\":{}}}",
        json_str(&alice_kp.public_key_hex()),
        json_str(&alice_kp.seed_hex())
    );
    let (st, _, reg_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/trust/actors"),
        Some(&reg_body),
        Some("editor-tok"),
    );
    assert_eq!(st, 201, "register actor failed: {reg_raw}");

    let draft_body = format!(
        "{{\"graph\":{rt_json},\"as_draft\":true,\"actor_id\":\"alice_dev\",\"author_passphrase\":\"studio-pass\"}}"
    );
    let (st, _, draft_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dataflow/apply"),
        Some(&draft_body),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "apply as_draft failed: {draft_raw}");
    let draft_j = parse_json(&draft_raw).unwrap();
    assert_eq!(
        draft_j.get("mode").and_then(|v| v.as_str()),
        Some("trust_draft")
    );
    assert_eq!(
        draft_j
            .get("proposal")
            .and_then(|p| p.get("status"))
            .and_then(|v| v.as_str()),
        Some("draft")
    );

    // 9. Viewer can generate cryptographically signed Living Documentation
    let (st, _, doc_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/docs/generate"),
        Some(r#"{"locale":"ru","signer_id":"doc_bot","signing_passphrase":"sign-me-2026"}"#),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "generate docs failed: {doc_raw}");
    let doc_j = parse_json(&doc_raw).unwrap();
    let digest = doc_j.get("doc_sha256").and_then(|v| v.as_str()).unwrap();
    let pubkey = doc_j
        .get("signer_pubkey_hex")
        .and_then(|v| v.as_str())
        .unwrap();
    let sig = doc_j.get("signature_hex").and_then(|v| v.as_str()).unwrap();
    verify_signature_hex(pubkey, digest.as_bytes(), sig)
        .expect("server living docs Ed25519 signature must verify");

    // 10. GET /docs/living in HTML (with CSP), Markdown, and JSON
    let (st, head, html_body) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/docs/living?format=html&locale=en"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    assert!(head.contains("text/html"));
    assert!(head.contains("Content-Security-Policy"));
    assert!(html_body.contains("<!doctype html>"));
    assert!(html_body.contains("RuleTransfer"));

    let (st, _, md_body) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/docs/living?format=md&locale=ru"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    assert!(md_body.contains("```mermaid"));
    assert!(md_body.contains("Document SHA-256"));

    srv.stop();
}
