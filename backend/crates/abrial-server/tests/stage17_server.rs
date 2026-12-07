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
fn stage17_formal_audit_faithfulness_and_lean4_export_http_api() {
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

    // 1. OpenAPI 3.1 lists all 3 Stage 17 routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/formal/audit",
        "/kb/{id}/formal/faithfulness",
        "/kb/{id}/formal/export-lean4",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 17 path {p}"
        );
    }

    // 2. Create empty workspace & install `formal-paper-audit` cartridge
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage 17 Formal KB","preset":"empty"}"#),
        Some("admin-tok"),
    );
    assert_eq!(st, 201);
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, inst_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(r#"{"cartridge_id":"formal-paper-audit","dry_run":false}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "install failed: {inst_raw}");

    // 3. Viewer can run POST /formal/audit (both whole-KB and scoped VIRT query)
    let (st, audit_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/formal/audit"),
        Some(r#"{"expr":"PaperDependsOn(A, B)","open_scan":true}"#),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "audit failed: {audit_raw}");
    let audit_j = parse_json(&audit_raw).unwrap();
    assert_eq!(
        audit_j.get("kernel_status").and_then(|v| v.as_str()),
        Some("KERNEL_VALID_WITH_AXIOMS")
    );
    assert_eq!(
        audit_j
            .get("source_faithfulness_status")
            .and_then(|v| v.as_str()),
        Some("PARTIAL_OR_DISCREPANCY")
    );
    assert_eq!(
        audit_j.get("discrepancy_count").and_then(|v| v.as_u64()),
        Some(1)
    );

    // 4. RBAC: Viewer is forbidden from recording faithfulness reviews
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/formal/faithfulness"),
        Some(
            r#"{"claim_id":"Claim_X","source_file":"paper.pdf","source_anchor":"sec-2","author_id":"bot","auditor_id":"human","verdict":"aligned_human_verified","note":"ok"}"#,
        ),
        Some("viewer-tok"),
    );
    assert_eq!(st, 403);

    // 5. Self-audit (`author_id == auditor_id`) is rolled back by RuleFormalIndepAuditor (409 Conflict)
    let (st, self_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/formal/faithfulness"),
        Some(
            r#"{"claim_id":"Claim_Self","source_file":"paper.pdf","source_anchor":"sec-2","author_id":"same_ai","auditor_id":"same_ai","verdict":"aligned_human_verified","note":"self"}"#,
        ),
        Some("editor-tok"),
    );
    assert_eq!(st, 409, "self-audit must return 409 Conflict: {self_raw}");

    // 6. Independent human auditor succeeds (201 Created)
    let (st, ok_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/formal/faithfulness"),
        Some(
            r#"{"claim_id":"Claim_Lemma1","source_file":"paper.pdf","source_anchor":"lem-2.1","author_id":"ai_formalizer","auditor_id":"prof_maria","verdict":"specialized_case","note":"Restricted to compact domains"}"#,
        ),
        Some("editor-tok"),
    );
    assert_eq!(st, 201, "independent review failed: {ok_raw}");
    let ok_j = parse_json(&ok_raw).unwrap();
    assert_eq!(
        ok_j.get("audit")
            .and_then(|a| a.get("discrepancy_count"))
            .and_then(|v| v.as_u64()),
        Some(2)
    );

    // 7. Viewer can export Lean 4 JSON (Ed25519 signed), raw .lean (no sorry), and formalization.yaml
    let (st, lean_json) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/formal/export-lean4?format=json&signer_id=prof_maria&signing_passphrase=lean-key"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "export json failed: {lean_json}");
    let lj = parse_json(&lean_json).unwrap();
    assert_eq!(lj.get("no_sorry").and_then(|v| v.as_bool()), Some(true));
    assert!(lj.get("signature_hex").and_then(|v| v.as_str()).is_some());

    let (st, lean_code) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/formal/export-lean4?format=lean"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    assert!(lean_code.contains("theorem abrial_export_well_formed : True := trivial"));
    assert!(!lean_code.contains("sorry"));

    let (st, yaml_txt) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/formal/export-lean4?format=yaml"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    assert!(yaml_txt.contains("schema: abrial-formalization-v1"));
    assert!(yaml_txt.contains("specialized_case"));

    srv.stop();
}
