use abrial_core::{parse_json, verify_auditor_bundle_json};
use abrial_server::security::parse_api_keys;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{SystemTime, UNIX_EPOCH};

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    auth_token: Option<&str>,
) -> (u16, String, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let auth_header = match auth_token {
        Some(tok) => format!("Authorization: Bearer {tok}\r\n"),
        None => String::new(),
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{auth_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
fn stage11_trust_lifecycle_5level_provenance_and_persistence() {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let data_dir = std::env::temp_dir().join(format!("abrial_stage11_test_{ts}"));
    std::fs::create_dir_all(&data_dir).unwrap();

    // 1. Boot persistent server with RBAC enabled!
    let auth_tokens = parse_api_keys("tok_view:viewer,tok_edit:editor,tok_adm:admin").unwrap();
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: Some(data_dir.clone()),
        auth_tokens: auth_tokens.clone(),
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 2. OpenAPI 3.1 advertises all Stage 11 routes (public endpoint)
    let (st, _, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/trust/actors",
        "/kb/{id}/trust/actors/{actor_id}/revoke",
        "/kb/{id}/trust/proposals",
        "/kb/{id}/trust/proposals/{pid}/review",
        "/kb/{id}/trust/proposals/{pid}/appeal",
        "/kb/{id}/trust/proposals/{pid}/appeal/resolve",
        "/kb/{id}/trust/audit",
        "/kb/{id}/trust/demo-seed",
        "/kb/{id}/provenance/levels",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 11 path {p}"
        );
    }

    // 3. Create doc-cartridge workspace (Admin)
    let (st, _, body) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Trust KB","preset":"doc-cartridge"}"#),
        Some("tok_adm"),
    );
    assert_eq!(st, 201, "create kb failed: {body}");
    let created = parse_json(&body).unwrap();
    let kb_id = created
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();
    assert_eq!(kb_id, "trust-kb");

    // 4. Demo seed (Editor allowed, Viewer forbidden)
    let (st_v, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/demo-seed",
        Some("{}"),
        Some("tok_view"),
    );
    assert_eq!(st_v, 403);

    let (st, _, seed_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/demo-seed",
        Some("{}"),
        Some("tok_edit"),
    );
    assert_eq!(st, 200, "demo-seed failed: {seed_raw}");
    let seed_json = parse_json(&seed_raw).unwrap();
    assert_eq!(
        seed_json
            .get("verification")
            .and_then(|v| v.get("valid"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    let ai_seed = seed_json
        .get("demo_seeds")
        .and_then(|d| d.get("ai_extractor"))
        .and_then(|s| s.as_str())
        .unwrap()
        .to_string();
    let bob_seed = seed_json
        .get("demo_seeds")
        .and_then(|d| d.get("guardian_bob"))
        .and_then(|s| s.as_str())
        .unwrap()
        .to_string();
    let alice_seed = seed_json
        .get("demo_seeds")
        .and_then(|d| d.get("analyst_alice"))
        .and_then(|s| s.as_str())
        .unwrap()
        .to_string();
    let carol_seed = seed_json
        .get("demo_seeds")
        .and_then(|d| d.get("steward_carol"))
        .and_then(|s| s.as_str())
        .unwrap()
        .to_string();

    // 5. Machine actor is blocked from approving prop-0002 (AI Draft) -> 403 MACHINE_CANNOT_APPROVE_CANON
    let (st, _, err_body) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/proposals/prop-0002/review",
        Some(&format!(
            r#"{{"reviewer_id":"ai_extractor","approve":true,"note":"AI self approve","signing_seed_hex":"{ai_seed}"}}"#
        )),
        Some("tok_edit"),
    );
    assert_eq!(st, 403, "expected 403 for machine approve: {err_body}");
    assert!(err_body.contains("MACHINE_CANNOT_APPROVE_CANON"));

    // 6. Independent Human Guardian approves prop-0002 -> Canon!
    let (st, _, canon_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/proposals/prop-0002/review",
        Some(&format!(
            r#"{{"reviewer_id":"guardian_bob","approve":true,"note":"Verified awake night watch criteria","signing_seed_hex":"{bob_seed}"}}"#
        )),
        Some("tok_edit"),
    );
    assert_eq!(st, 200, "guardian approve failed: {canon_raw}");
    let canon_json = parse_json(&canon_raw).unwrap();
    assert_eq!(
        canon_json
            .get("proposal")
            .and_then(|p| p.get("status"))
            .and_then(|s| s.as_str()),
        Some("canon")
    );
    let applied_fid = canon_json
        .get("proposal")
        .and_then(|p| p.get("applied_fact_ids"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_u64())
        .expect("applied_fact_ids must contain new fact");

    // 7. Viewer queries 5-Level Provenance for the new Canon fact with signed Auditor bundle!
    let (st, _, prov_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/provenance/levels",
        Some(&format!(
            r#"{{"fact_id":{applied_fid},"locale":"ru","bundle_signing_seed_hex":"{carol_seed}","bundle_signer_id":"steward_carol"}}"#
        )),
        Some("tok_view"),
    );
    assert_eq!(st, 200, "provenance levels failed: {prov_raw}");
    let prov_json = parse_json(&prov_raw).unwrap();
    assert_eq!(
        prov_json.get("verdict").and_then(|v| v.as_str()),
        Some("VERIFIED_CANON")
    );
    let check = verify_auditor_bundle_json(&prov_json);
    assert!(check.valid, "bundle check failed: {:?}", check.errors);
    assert_eq!(check.bundle_signature_valid, Some(true));

    // 8. Appeal on prop-0001 + Resolve by Steward Carol
    let (st, _, app_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/proposals/prop-0001/appeal",
        Some(&format!(
            r#"{{"appellant_id":"analyst_alice","rationale":"Need updated statutory quote","signing_seed_hex":"{alice_seed}"}}"#
        )),
        Some("tok_edit"),
    );
    assert_eq!(st, 200, "appeal failed: {app_raw}");

    let (st, _, res_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/proposals/prop-0001/appeal/resolve",
        Some(&format!(
            r#"{{"resolver_id":"steward_carol","uphold":false,"note":"Quote confirmed valid","signing_seed_hex":"{carol_seed}"}}"#
        )),
        Some("tok_edit"),
    );
    assert_eq!(st, 200, "resolve appeal failed: {res_raw}");

    // 9. RBAC check on revoke: Editor gets 403, Admin gets 200!
    let revoke_body = format!(
        r#"{{"revoked_by":"steward_carol","reason":"Rotate bot key","signing_seed_hex":"{carol_seed}"}}"#
    );
    let (st_ed, _, _) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/actors/ai_extractor/revoke",
        Some(&revoke_body),
        Some("tok_edit"),
    );
    assert_eq!(st_ed, 403);
    let (st_adm, _, rev_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb/trust-kb/trust/actors/ai_extractor/revoke",
        Some(&revoke_body),
        Some("tok_adm"),
    );
    assert_eq!(st_adm, 200, "admin revoke failed: {rev_raw}");

    // 10. Filtered audit query (Viewer allowed)
    let (st, _, aud_raw) = send_http(
        srv.addr,
        "GET",
        "/api/v1/kb/trust-kb/trust/audit?performed_by=guardian_bob",
        None,
        Some("tok_view"),
    );
    assert_eq!(st, 200, "audit failed: {aud_raw}");
    let aud_json = parse_json(&aud_raw).unwrap();
    assert_eq!(
        aud_json
            .get("trust_verification")
            .and_then(|v| v.get("valid"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    assert!(
        aud_json
            .get("events_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 2
    );

    // 11. Restart server from the same DiskStore and verify `trust.json` persisted & verifies!
    drop(srv);
    let srv2 = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: Some(data_dir.clone()),
        auth_tokens,
        ..ServerConfig::default()
    })
    .expect("respawn server from disk");

    let (st2, _, aud2_raw) = send_http(
        srv2.addr,
        "GET",
        "/api/v1/kb/trust-kb/trust/audit",
        None,
        Some("tok_view"),
    );
    assert_eq!(st2, 200, "post-restart audit failed: {aud2_raw}");
    let aud2 = parse_json(&aud2_raw).unwrap();
    assert_eq!(
        aud2.get("trust_verification")
            .and_then(|v| v.get("valid"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        aud2.get("trust_verification")
            .and_then(|v| v.get("actors_count"))
            .and_then(|v| v.as_u64()),
        Some(4)
    );
    assert_eq!(
        aud2.get("trust_verification")
            .and_then(|v| v.get("proposals_count"))
            .and_then(|v| v.as_u64()),
        Some(2)
    );

    drop(srv2);
    let _ = std::fs::remove_dir_all(&data_dir);
}
