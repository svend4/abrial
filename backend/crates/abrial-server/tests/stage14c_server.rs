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
fn stage14c_document_ingest_drift_and_signed_cartridges_http_api() {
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

    // 1. OpenAPI lists all 5 Stage 14C routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/ingest/document",
        "/cartridges/catalog",
        "/cartridges/verify",
        "/kb/{id}/cartridges/export",
        "/kb/{id}/cartridges/install",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 14C path {p}"
        );
    }

    // 2. Create empty workspace (Admin)
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage 14C Doc & Cartridge KB","preset":"empty"}"#),
        Some("admin-tok"),
    );
    assert_eq!(st, 201, "create failed: {kb_raw}");
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // 3. Viewer can list catalog (3 signed reference cartridges)
    let (st, cat_raw) = send_http(
        srv.addr,
        "GET",
        "/api/v1/cartridges/catalog",
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "catalog failed: {cat_raw}");
    let cat_j = parse_json(&cat_raw).unwrap();
    assert_eq!(cat_j.get("count").and_then(|v| v.as_u64()), Some(5));
    let first_pack = cat_j
        .get("cartridges")
        .and_then(|v| v.as_array())
        .unwrap()
        .first()
        .unwrap();
    assert!(first_pack
        .get("signature_hex")
        .and_then(|v| v.as_str())
        .is_some());

    // 4. RBAC: Viewer is forbidden from ingesting documents or installing cartridges
    let ingest_v1_body = r##"{
        "filename": "architecture_spec.md",
        "format": "md",
        "version": "v1",
        "mode": "assert_direct",
        "content": "# Security Controls\nAll endpoints enforce `RBAC_Gate` and `REQ-01` audit logging.\n"
    }"##;
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ingest/document"),
        Some(ingest_v1_body),
        Some("viewer-tok"),
    );
    assert_eq!(st, 403, "viewer must be forbidden from ingesting documents");

    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(r#"{"cartridge_id":"regulatory-compliance","dry_run":true}"#),
        Some("viewer-tok"),
    );
    assert_eq!(
        st, 403,
        "viewer must be forbidden from installing cartridges"
    );

    // 5. Editor ingests MD v1 (assert_direct -> mentioned + SourceAnchor)
    let (st, ing1_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ingest/document"),
        Some(ingest_v1_body),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "ingest v1 failed: {ing1_raw}");
    let ing1 = parse_json(&ing1_raw).unwrap();
    let rep1 = ing1.get("report").unwrap();
    assert_eq!(
        rep1.get("detected_format").and_then(|v| v.as_str()),
        Some("markdown")
    );
    assert!(
        rep1.get("asserted_facts_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 2
    );
    assert_eq!(
        rep1.get("changed_anchors_count").and_then(|v| v.as_u64()),
        Some(0)
    );

    // 6. Editor re-ingests modified MD v2 (draft_l2 -> detects Anchor Impact drift & plants L2 Machine drafts)
    let ingest_v2_body = r##"{
        "filename": "architecture_spec.md",
        "format": "md",
        "version": "v2",
        "mode": "draft_l2",
        "content": "# Security Controls\nUpdated: endpoints now require `RBAC_Gate`, `REQ-01`, and `REQ-99` Ed25519 checks.\n"
    }"##;
    let (st, ing2_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ingest/document"),
        Some(ingest_v2_body),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "ingest v2 failed: {ing2_raw}");
    let ing2 = parse_json(&ing2_raw).unwrap();
    let rep2 = ing2.get("report").unwrap();
    assert!(
        rep2.get("changed_anchors_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 1,
        "expected Anchor Impact drift on modified MD v2: {ing2_raw}"
    );
    assert!(
        rep2.get("total_marked_stale")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 1,
        "expected stale marks on drifted anchor: {ing2_raw}"
    );
    assert!(
        rep2.get("planted_l2_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 2,
        "expected L2 Machine draft cells planted: {ing2_raw}"
    );
    let rev_before_dry_run = ing2.get("revision").and_then(|v| v.as_u64()).unwrap();

    // 7. Editor dry-run installs built-in regulatory-compliance cartridge (revision must not change)
    let (st, dry_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(r#"{"cartridge_id":"regulatory-compliance","dry_run":true}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "dry-run install failed: {dry_raw}");
    let dry_j = parse_json(&dry_raw).unwrap();
    assert_eq!(dry_j.get("dry_run").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        dry_j.get("revision").and_then(|v| v.as_u64()),
        Some(rev_before_dry_run)
    );
    assert_eq!(
        dry_j
            .get("report")
            .and_then(|r| r.get("tests"))
            .and_then(|t| t.get("failed"))
            .and_then(|v| v.as_u64()),
        Some(0)
    );

    // 8. Real install of regulatory-compliance -> bumps revision & passes embedded :TEST
    let (st, inst_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(r#"{"cartridge_id":"regulatory-compliance","dry_run":false}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "install failed: {inst_raw}");
    let inst_j = parse_json(&inst_raw).unwrap();
    assert_eq!(inst_j.get("dry_run").and_then(|v| v.as_bool()), Some(false));
    assert!(inst_j.get("revision").and_then(|v| v.as_u64()).unwrap() > rev_before_dry_run);
    assert_eq!(
        inst_j
            .get("report")
            .and_then(|r| r.get("ed25519_verified"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    assert!(
        inst_j
            .get("report")
            .and_then(|r| r.get("tests"))
            .and_then(|t| t.get("passed"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 1
    );

    // 9. Viewer exports live workspace as Ed25519-signed cartridge pack and verifies it
    let (st, exp_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/export"),
        Some(
            r#"{"cartridge_id":"custom-export-1","name":"Custom Exported Pack","domain":"compliance","signer_id":"steward_anna","signing_passphrase":"export-secret-14c"}"#,
        ),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "export failed: {exp_raw}");
    let exp_j = parse_json(&exp_raw).unwrap();
    assert_eq!(
        exp_j.get("format").and_then(|v| v.as_str()),
        Some("abrial-cartridge-v1")
    );
    assert!(exp_j
        .get("signature_hex")
        .and_then(|v| v.as_str())
        .is_some());

    // Verify valid pack (Viewer allowed)
    let verify_payload = format!("{{\"pack\":{exp_raw}}}");
    let (st, ver_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/cartridges/verify",
        Some(&verify_payload),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "verify failed: {ver_raw}");
    let ver_j = parse_json(&ver_raw).unwrap();
    assert_eq!(ver_j.get("valid").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        ver_j.get("ed25519_verified").and_then(|v| v.as_bool()),
        Some(true)
    );

    // Tamper pack -> verify and install MUST fail with 400 CARTRIDGE_INTEGRITY_FAILED
    let tampered = exp_raw.replace("Custom Exported Pack", "Tampered Exported Pack");
    let tampered_payload = format!("{{\"pack\":{tampered}}}");
    let (st, bad_ver) = send_http(
        srv.addr,
        "POST",
        "/api/v1/cartridges/verify",
        Some(&tampered_payload),
        Some("viewer-tok"),
    );
    assert_eq!(st, 400, "tampered verify must fail 400: {bad_ver}");
    assert!(bad_ver.contains("CARTRIDGE_INTEGRITY_FAILED"));

    let (st, bad_inst) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(&tampered_payload),
        Some("editor-tok"),
    );
    assert_eq!(st, 400, "tampered install must fail 400: {bad_inst}");
    assert!(bad_inst.contains("CARTRIDGE_INTEGRITY_FAILED"));

    srv.stop();
}
