use abrial_core::parse_json;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{SystemTime, UNIX_EPOCH};

fn send_http(addr: SocketAddr, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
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
    (status, resp_body.to_string())
}

#[test]
fn stage12_dialog4_rest_api_trust_gate_and_disk_persistence() {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let data_dir = std::env::temp_dir().join(format!("abrial_stage12_test_{ts}"));
    std::fs::create_dir_all(&data_dir).unwrap();

    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: Some(data_dir.clone()),
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI lists all 6 Stage 12 routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/dialog4",
        "/kb/{id}/dialog4/command",
        "/kb/{id}/dialog4/distill",
        "/kb/{id}/dialog4/cells/{cell_id}/accept",
        "/kb/{id}/dialog4/run",
        "/kb/{id}/dialog4/demo-seed",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 12 path {p}"
        );
    }

    // 2. Create spec-matrix KB and seed dialog4 demo
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Dialog Pilot","preset":"spec-matrix"}"#),
    );
    assert_eq!(st, 201, "create failed: {kb_raw}");
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, seed_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/demo-seed"),
        Some("{}"),
    );
    assert_eq!(st, 200, "demo-seed failed: {seed_raw}");
    let seed = parse_json(&seed_raw).unwrap();
    let ai_seed = seed
        .get("demo_seeds")
        .and_then(|d| d.get("ai_extractor"))
        .and_then(|s| s.as_str())
        .unwrap()
        .to_string();
    let bob_seed = seed
        .get("demo_seeds")
        .and_then(|d| d.get("guardian_bob"))
        .and_then(|s| s.as_str())
        .unwrap()
        .to_string();

    // 3. Reject unsafe --file command with 403 UNSAFE_DIALOG_COMMAND
    let (st_unsafe, body_unsafe) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/command"),
        Some(r#"{"command":"PLANT --file /etc/hosts | A | B"}"#),
    );
    assert_eq!(st_unsafe, 403, "expected 403: {body_unsafe}");
    assert!(body_unsafe.contains("UNSAFE_DIALOG_COMMAND"));

    // 4. SAY + Distill L1 -> L2
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/command"),
        Some(
            r#"{"command":"SAY human analyst_alice: Add audit test TestCheck(C_SaveOp, E_AuditLog, \"assert_audit_append\", \"v2\", \"measured_pass\")"}"#,
        ),
    );
    assert_eq!(st, 200);

    let (st, dist_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/distill"),
        Some(r#"{"actor_id":"ai_extractor"}"#),
    );
    assert_eq!(st, 200, "distill failed: {dist_raw}");
    let dist = parse_json(&dist_raw).unwrap();
    assert!(
        dist.get("report")
            .and_then(|r| r.get("planted_count"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 1
    );

    // 5. ACCEPT c-0001: AI blocked from approving Canon -> then Human Guardian approves Canon!
    let (st_bad, body_bad) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/cells/c-0001/accept"),
        Some(&format!(
            r#"{{"author_seed_hex":"{ai_seed}","reviewer_id":"ai_extractor","reviewer_seed_hex":"{ai_seed}"}}"#
        )),
    );
    assert_eq!(st_bad, 403, "AI canon approve must fail: {body_bad}");
    assert!(body_bad.contains("MACHINE_CANNOT_APPROVE_CANON"));

    let (st_ok, acc_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/cells/c-0001/accept"),
        Some(&format!(
            r#"{{"author_seed_hex":"{ai_seed}","reviewer_id":"guardian_bob","reviewer_seed_hex":"{bob_seed}","review_note":"Verified CSRF retry check"}}"#
        )),
    );
    assert_eq!(st_ok, 200, "guardian accept failed: {acc_raw}");
    assert!(acc_raw.contains("\"accepted_canon\""));

    // 6. Restart server from disk -> dialog4.json persists cleanly!
    drop(srv);
    let srv2 = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: Some(data_dir.clone()),
        ..ServerConfig::default()
    })
    .expect("respawn server");
    let (st2, d4_raw) = send_http(
        srv2.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/dialog4"),
        None,
    );
    assert_eq!(st2, 200, "post-restart dialog4 failed: {d4_raw}");
    assert!(d4_raw.contains("\"accepted_canon\""));

    drop(srv2);
    let _ = std::fs::remove_dir_all(&data_dir);
}
