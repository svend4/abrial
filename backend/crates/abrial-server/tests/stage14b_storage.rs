use abrial_core::parse_json;
use abrial_server::security::Role;
use abrial_server::{spawn_server, ServerConfig};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{SystemTime, UNIX_EPOCH};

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
fn stage14b_wal_crash_recovery_checkpoint_sql_export_and_signed_backup() {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let data_dir = std::env::temp_dir().join(format!("abrial_s14b_wal_{ts}"));
    fs::create_dir_all(&data_dir).unwrap();

    let mut auth_tokens = BTreeMap::new();
    auth_tokens.insert("viewer-tok".to_string(), Role::Viewer);
    auth_tokens.insert("editor-tok".to_string(), Role::Editor);
    auth_tokens.insert("admin-tok".to_string(), Role::Admin);

    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: Some(data_dir.clone()),
        auth_tokens: auth_tokens.clone(),
        ..ServerConfig::default()
    })
    .expect("spawn server 1");

    // 1. OpenAPI lists all 5 Stage 14B routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/kb/{id}/storage/status",
        "/kb/{id}/storage/checkpoint",
        "/kb/{id}/storage/export-sql",
        "/kb/{id}/storage/backup",
        "/kb/{id}/storage/restore-backup",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 14B path {p}"
        );
    }

    // 2. Create banking KB and assert a new fact -> WAL appends fsync'd frames
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"WAL Durability KB","preset":"banking"}"#),
        Some("admin-tok"),
    );
    assert_eq!(st, 201, "create failed: {kb_raw}");
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ddl"),
        Some(r#"{"ddl":"Dave:Account\nBalance(Dave, 777)\n"}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200);

    // 3. Check WAL telemetry as Viewer
    let (st, st_raw) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/storage/status"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "storage status: {st_raw}");
    let st_json = parse_json(&st_raw).unwrap();
    assert_eq!(
        st_json.get("backend").and_then(|v| v.as_str()),
        Some("wal_disk")
    );
    assert_eq!(
        st_json.get("chain_valid").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert!(st_json.get("wal_frames").and_then(|v| v.as_u64()).unwrap() >= 2);

    // 4. SQLite WAL & PostgreSQL SQL export
    let (st, sqlite_sql) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/storage/export-sql?dialect=sqlite"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    assert!(sqlite_sql.contains("PRAGMA journal_mode = WAL;"));
    assert!(sqlite_sql.contains("CREATE TABLE IF NOT EXISTS abrial_trust_events"));
    assert!(sqlite_sql.contains("Dave"));

    let (st, pg_raw) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/storage/export-sql?dialect=postgres&format=json"),
        None,
        Some("viewer-tok"),
    );
    assert_eq!(st, 200);
    let pg_j = parse_json(&pg_raw).unwrap();
    assert_eq!(
        pg_j.get("dialect").and_then(|v| v.as_str()),
        Some("postgres")
    );
    assert!(pg_j
        .get("sql")
        .and_then(|v| v.as_str())
        .unwrap()
        .contains("JSONB"));

    // 5. Export cryptographically signed Ed25519 backup bundle
    let (st, backup_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/storage/backup"),
        Some(r#"{"signer_id":"ops_lead","signing_passphrase":"vault-2026"}"#),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "backup failed: {backup_raw}");
    assert!(backup_raw.contains("\"format\":\"abrial-backup-v1\""));
    assert!(backup_raw.contains("\"signature_hex\":\""));

    // Mutate workspace to remove Dave's balance via new object / different state, then test tamper rejection & restore
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ddl"),
        Some(r#"{"ddl":"TempExtra:Account\nBalance(TempExtra, 999)\n"}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200);

    // RBAC: Viewer cannot restore backup
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/storage/restore-backup"),
        Some(&backup_raw),
        Some("viewer-tok"),
    );
    assert_eq!(st, 403);

    // Tampered backup MUST be rejected with 400 BACKUP_INTEGRITY_FAILED
    let tampered = backup_raw.replace("777", "888");
    let (st, tamp_resp) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/storage/restore-backup"),
        Some(&tampered),
        Some("admin-tok"),
    );
    assert_eq!(st, 400, "tampered backup must fail: {tamp_resp}");
    assert!(tamp_resp.contains("BACKUP_INTEGRITY_FAILED"));

    // Valid signed backup restores cleanly as Admin and checkpoints WAL
    let (st, rest_resp) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/storage/restore-backup"),
        Some(&backup_raw),
        Some("admin-tok"),
    );
    assert_eq!(st, 200, "restore backup failed: {rest_resp}");
    assert!(rest_resp.contains("\"ed25519_verified\":true"));

    // Add one more mutation so WAL has a live frame, then simulate sudden crash!
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ddl"),
        Some(r#"{"ddl":"Survivor:Account\nBalance(Survivor, 555)\n"}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200);
    srv.stop();

    // 6. Simulate power loss mid-write:
    //    - Corrupt `snapshot.ab` completely
    //    - Wipe `revisions/` so ONLY `wal.jsonl` can save Survivor(555)!
    //    - Append a torn half-written JSON line to `wal.jsonl`!
    let kb_dir = data_dir.join(&kb_id);
    fs::write(kb_dir.join("snapshot.ab"), "CORRUPTED{{{SYNTAX_ERROR").unwrap();
    let _ = fs::remove_dir_all(kb_dir.join("revisions"));
    {
        let mut wf = OpenOptions::new()
            .append(true)
            .open(kb_dir.join("wal.jsonl"))
            .unwrap();
        write!(wf, "{{\"lsn\":999,\"truncated_power_loss").unwrap();
    }

    // 7. Restart server -> must recover `Survivor` (555) directly from SHA-256 WAL ignoring torn tail!
    let srv2 = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir: Some(data_dir.clone()),
        auth_tokens,
        ..ServerConfig::default()
    })
    .expect("spawn server 2 after crash");

    let (st, q_raw) = send_http(
        srv2.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/query"),
        Some(r#"{"expr":"Balance(Survivor, V)"}"#),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "query after WAL crash recovery failed: {q_raw}");
    assert!(
        q_raw.contains("555"),
        "WAL crash recovery lost Survivor! {q_raw}"
    );

    // 8. Manual checkpoint compacts WAL frames to 0 and clears torn tail
    let (st, ck_raw) = send_http(
        srv2.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/storage/checkpoint"),
        Some("{}"),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "checkpoint failed: {ck_raw}");
    let ck_j = parse_json(&ck_raw).unwrap();
    assert_eq!(
        ck_j.get("status")
            .and_then(|s| s.get("wal_frames"))
            .and_then(|v| v.as_u64()),
        Some(0)
    );
    assert_eq!(
        ck_j.get("status")
            .and_then(|s| s.get("torn_tail_bytes"))
            .and_then(|v| v.as_u64()),
        Some(0)
    );

    srv2.stop();
    let _ = fs::remove_dir_all(&data_dir);
}
