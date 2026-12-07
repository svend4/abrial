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
    accept: Option<&str>,
) -> (u16, String, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let auth_hdr = match token {
        Some(t) => format!("Authorization: Bearer {t}\r\n"),
        None => String::new(),
    };
    let accept_hdr = match accept {
        Some(a) => format!("Accept: {a}\r\n"),
        None => String::new(),
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{auth_hdr}{accept_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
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
    (status, head.to_string(), resp_body.to_string())
}

#[test]
fn stage18_a2ui_v1_catalogs_surface_validation_rpc_and_rbac_http_api() {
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

    // 1. OpenAPI lists all 4 Stage 18 routes
    let (st, _, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/a2ui/catalogs",
        "/a2ui/validate",
        "/kb/{id}/a2ui/surface",
        "/kb/{id}/a2ui/rpc",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 18 path {p}"
        );
    }

    // 2. Viewer lists v1.0 catalogs (`a2ui.basic` + `abrial.semantic`)
    let (st, head, cat_raw) = send_http(
        srv.addr,
        "GET",
        "/api/v1/a2ui/catalogs",
        None,
        Some("viewer-tok"),
        None,
    );
    assert_eq!(st, 200);
    assert!(head.contains("X-A2UI-Protocol-Version: 1.0"));
    let cat_j = parse_json(&cat_raw).unwrap();
    assert_eq!(cat_j.get("count").and_then(|v| v.as_u64()), Some(2));
    assert_eq!(
        cat_j.get("mimeType").and_then(|v| v.as_str()),
        Some("application/a2ui+json")
    );

    // 3. Create workspace & install formal-paper-audit
    let (st, _, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage 18 A2UI KB","preset":"empty"}"#),
        Some("admin-tok"),
        None,
    );
    assert_eq!(st, 201);
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(r#"{"cartridge_id":"formal-paper-audit","dry_run":false}"#),
        Some("editor-tok"),
        None,
    );
    assert_eq!(st, 200);

    // 4. Viewer generates signed multi-catalog A2UI 1.0 surface (JSON & raw `application/a2ui+json`)
    let (st, _, surf_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/a2ui/surface"),
        Some(
            r#"{"preset":"formal_audit","signer_id":"abrial_kernel","signing_passphrase":"seal"}"#,
        ),
        Some("viewer-tok"),
        None,
    );
    assert_eq!(st, 200, "surface failed: {surf_raw}");
    let surf_j = parse_json(&surf_raw).unwrap();
    assert_eq!(
        surf_j.get("protocolVersion").and_then(|v| v.as_str()),
        Some("1.0")
    );
    assert!(surf_j
        .get("signatureHex")
        .and_then(|v| v.as_str())
        .is_some());

    let (st, raw_head, raw_a2ui) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/a2ui/surface?mime=a2ui"),
        Some(r#"{"preset":"overview"}"#),
        Some("viewer-tok"),
        Some("application/a2ui+json"),
    );
    assert_eq!(st, 200);
    assert!(
        raw_head.contains("application/a2ui+json"),
        "expected normative A2UI 1.0 MIME type in headers: {raw_head}"
    );
    assert!(raw_a2ui.contains("\"createSurface\""));

    // 5. Viewer validates malicious agent payload -> catches INVALID_FUNCTION_CALL & UNSAFE_CODE_IN_UI
    let (st, _, val_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/a2ui/validate",
        Some(
            r#"{"caller":"agent","messages":[{"version":"1.0","callRendererFunction":{"surfaceId":"s1","callId":"c1","name":"abrial.acceptL3Canon","arguments":{"cell_id":"c-0001"}}}]}"#,
        ),
        Some("viewer-tok"),
        None,
    );
    assert_eq!(st, 200);
    let val_j = parse_json(&val_raw).unwrap();
    assert_eq!(val_j.get("valid").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(
        val_j.get("blockedFunctionCalls").and_then(|v| v.as_u64()),
        Some(1)
    );

    // 6. RBAC: Viewer forbidden from POST /a2ui/rpc
    let (st, _, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/a2ui/rpc"),
        Some(
            r#"{"caller":"renderer","callAgentFunction":{"surfaceId":"s1","callId":"c1","name":"abrial.queryKb","arguments":{"expr":"PaperDependsOn(A, B)"}}}"#,
        ),
        Some("viewer-tok"),
        None,
    );
    assert_eq!(st, 403);

    // 7. Editor executing agent attack (`caller=agent` calling `abrial.acceptL3Canon`) -> HTTP 403 INVALID_FUNCTION_CALL!
    let (st, _, atk_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/a2ui/rpc"),
        Some(
            r#"{"caller":"agent","callRendererFunction":{"surfaceId":"s1","callId":"atk-1","name":"abrial.acceptL3Canon","arguments":{"cell_id":"c-0001"}}}"#,
        ),
        Some("editor-tok"),
        None,
    );
    assert_eq!(
        st, 403,
        "agent calling rendererOnly fn must be 403: {atk_raw}"
    );
    assert!(atk_raw.contains("INVALID_FUNCTION_CALL"));

    // 8. Editor executing renderer live dry-run & human-activated faithfulness commit -> HTTP 200!
    let (st, _, dry_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/a2ui/rpc"),
        Some(
            r#"{"caller":"renderer","callAgentFunction":{"surfaceId":"s1","callId":"v1","name":"abrial.validateFaithfulness","arguments":{"claim_id":"Claim_X","author_id":"bot","auditor_id":"bot","verdict":"aligned_human_verified"}}}"#,
        ),
        Some("editor-tok"),
        None,
    );
    assert_eq!(st, 200, "dry-run rpc failed: {dry_raw}");
    assert!(dry_raw.contains("RuleFormalIndepAuditor VIOLATION"));

    let (st, _, commit_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/a2ui/rpc"),
        Some(
            r#"{"caller":"renderer","callAgentFunction":{"surfaceId":"s1","callId":"h1","name":"abrial.recordHumanFaithfulness","userActivated":true,"arguments":{"claim_id":"Claim_HttpA2UI","source_file":"paper.pdf","source_anchor":"sec-7","author_id":"ai_bot","auditor_id":"prof_sergey","verdict":"specialized_case","note":"Confirmed by human via A2UI 1.0"}}}"#,
        ),
        Some("editor-tok"),
        None,
    );
    assert_eq!(st, 200, "human commit rpc failed: {commit_raw}");
    assert!(commit_raw.contains("\"mutated\":true"));

    srv.stop();
}
