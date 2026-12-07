use abrial_core::parse_json;
use abrial_server::persistence::{DiskStore, JournalEntry, MAX_JOURNAL_ENTRIES};
use abrial_server::state::WorkspaceManager;
use abrial_server::{spawn_server, ServerConfig};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

fn send_raw_http(addr: SocketAddr, raw_request: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).expect("connect to test server");
    stream.write_all(raw_request.as_bytes()).unwrap();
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

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    if_match: Option<u64>,
) -> (u16, String, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let if_match_hdr = match if_match {
        Some(rev) => format!("If-Match: \"{rev}\"\r\n"),
        None => String::new(),
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{if_match_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        body_bytes.len(),
        body.unwrap_or("")
    );
    send_raw_http(addr, &req)
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nanos));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn thread_pool_concurrency_etag_consistency_if_match_delete_and_plus_macro_names() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        cors_origin: "*".to_string(),
        static_dir: None,
        load_demos: true,
        roget_path: None,
        data_dir: None,
        ..ServerConfig::default()
    })
    .expect("spawn abrial-server");
    let addr = srv.addr;

    // 1. Concurrent fan-out across ThreadPool workers (32 simultaneous GETs).
    let mut handles = Vec::new();
    for _ in 0..32 {
        handles.push(thread::spawn(move || {
            let (st, _, body) = send_http(addr, "GET", "/api/v1/health", None, None);
            assert_eq!(st, 200);
            assert!(body.contains("\"healthy\""));
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    // 2. `ETag` header present on BOTH `GET /diff` and `POST /query`.
    let (st, head, _) = send_http(addr, "GET", "/api/v1/kb/family/diff", None, None);
    assert_eq!(st, 200);
    assert!(
        head.lines().any(|l| l.starts_with("ETag: \"1\"")),
        "GET /diff must include ETag header: {head}"
    );
    let (st, head, _) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/query",
        Some(r#"{"expr":"Брат(Анна, X)"}"#),
        None,
    );
    assert_eq!(st, 200);
    assert!(
        head.lines().any(|l| l.starts_with("ETag: \"1\"")),
        "POST /query must include ETag header: {head}"
    );

    // 3. Macro names containing `+` (`C++_Card`) preserved without turning `+` into space!
    let (st, _, body) = send_http(
        addr,
        "PUT",
        "/api/v1/kb/family/macros/C++_Card",
        Some(r#"{"body":"Hello <#NAME>"}"#),
        Some(1),
    );
    assert_eq!(st, 200, "body={body}");
    let j = parse_json(&body).unwrap();
    assert_eq!(
        j.get("macro")
            .and_then(|m| m.get("name"))
            .and_then(|v| v.as_str()),
        Some("C++_Card")
    );
    let (st, _, del_body) = send_http(
        addr,
        "DELETE",
        "/api/v1/kb/family/macros/C++_Card",
        None,
        Some(2),
    );
    assert_eq!(st, 200, "del_body={del_body}");

    // 4. `DELETE /api/v1/kb/{id}` enforces `If-Match` (409 on stale revision, 204 on matching)!
    let (st, _, _) = send_http(addr, "DELETE", "/api/v1/kb/family", None, Some(1));
    assert_eq!(
        st, 409,
        "stale If-Match on DELETE /kb/{{id}} must return 409"
    );
    let (st, _, _) = send_http(addr, "DELETE", "/api/v1/kb/family", None, Some(3));
    assert_eq!(st, 204);

    // 5. TOCTOU protection in `/macro/eval` without `If-Match`: concurrent mutating macros MUST
    //    never silently overwrite each other (every 200 commit is preserved, conflicts return 409).
    let mut toctou_handles = Vec::new();
    for idx in 0..6usize {
        toctou_handles.push(thread::spawn(move || {
            let payload = format!(
                r#"{{"template":"<#FOR (i=0) (LT (i) 1500) (ADD i 1)><#/><#_NITM N=\"RaceObj_{idx}\" C=\"Account\">","allow_mutations":true}}"#
            );
            let (st, _, body) = send_http(
                addr,
                "POST",
                "/api/v1/kb/banking/macro/eval",
                Some(&payload),
                None,
            );
            (idx, st, body)
        }));
    }
    let mut committed_indices = Vec::new();
    for h in toctou_handles {
        let (idx, st, body) = h.join().unwrap();
        assert!(
            st == 200 || st == 409,
            "expected 200 or 409 Conflict on concurrent macro eval, got {st}: {body}"
        );
        if st == 200 {
            committed_indices.push(idx);
        } else {
            assert!(
                body.contains("REVISION_CONFLICT"),
                "409 must report REVISION_CONFLICT, got: {body}"
            );
        }
    }
    assert!(!committed_indices.is_empty());
    let (st, _, objs_body) = send_http(
        addr,
        "GET",
        "/api/v1/kb/banking/objects?class=Account",
        None,
        None,
    );
    assert_eq!(st, 200);
    for idx in committed_indices {
        let needle = format!("\"RaceObj_{idx}\"");
        assert!(
            objs_body.contains(&needle),
            "committed macro object {needle} was silently lost in TOCTOU race! body={objs_body}"
        );
    }

    srv.stop();
}

#[test]
fn http_header_limits_and_serve_static_windows_traversal_blocked() {
    let static_dir = unique_temp_dir("abrial_static_9a");
    let secret_file = static_dir.parent().unwrap().join("abrial_secret_9a.txt");
    fs::write(&secret_file, "TOP_SECRET").unwrap();
    fs::write(static_dir.join("index.html"), "<html>ok</html>").unwrap();

    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        cors_origin: "*".to_string(),
        static_dir: Some(static_dir.clone()),
        load_demos: false,
        roget_path: None,
        data_dir: None,
        ..ServerConfig::default()
    })
    .expect("spawn server with static_dir");
    let addr = srv.addr;

    // 1. Valid index works
    let (st, _, body) = send_http(addr, "GET", "/", None, None);
    assert_eq!(st, 200);
    assert_eq!(body, "<html>ok</html>");

    // 2. Both POSIX `../` and Windows `..\` traversal attempts are blocked with 400!
    let (st, _, _) = send_http(addr, "GET", "/../abrial_secret_9a.txt", None, None);
    assert_eq!(st, 400);
    let (st, _, _) = send_http(addr, "GET", "/..%5Cabrial_secret_9a.txt", None, None);
    assert_eq!(st, 400);

    // 3. Oversized request line (>16 KiB) rejected with 414 URI Too Long!
    let huge_path = "/".to_string() + &"a".repeat(20_000);
    let (st, _, _) = send_raw_http(
        addr,
        &format!("GET {huge_path} HTTP/1.1\r\nHost: x\r\n\r\n"),
    );
    assert_eq!(st, 414);

    // 4. Too many headers (>100) rejected with 431 Request Header Fields Too Large!
    let mut many_headers = String::from("GET /api/v1/health HTTP/1.1\r\nHost: x\r\n");
    for i in 0..110 {
        many_headers.push_str(&format!("X-H-{i}: val\r\n"));
    }
    many_headers.push_str("\r\n");
    let (st, _, _) = send_raw_http(addr, &many_headers);
    assert_eq!(st, 431);

    srv.stop();
    let _ = fs::remove_file(&secret_file);
    let _ = fs::remove_dir_all(&static_dir);
}

#[test]
fn diskstore_corruption_recovery_and_journal_compaction() {
    let data_dir = unique_temp_dir("abrial_disk_9a");

    // Create two persisted workspaces and apply a mutation to `alpha`.
    {
        let mut mgr = WorkspaceManager::with_persistence(false, None, Some(data_dir.clone()))
            .expect("open disk mgr");
        mgr.create_with_id(
            "alpha",
            "Alpha",
            "",
            "empty",
            Default::default(),
            Some("Thing:CLASS()\nA1:Thing\n"),
        )
        .unwrap();
        mgr.create_with_id(
            "beta",
            "Beta",
            "",
            "empty",
            Default::default(),
            Some("Other:CLASS()\nB1:Other\n"),
        )
        .unwrap();
        let mut staged = mgr.workspaces["alpha"].network.clone();
        abrial_core::load_ddl(&mut staged, "A2:Thing\n", false).unwrap();
        mgr.commit_staged_mutation("alpha", staged, "add_a2", "Add A2", 0, 0)
            .unwrap();
    }

    // Corrupt `alpha/snapshot.ab` and `alpha/revisions/rev-2.ab` with invalid syntax!
    fs::write(data_dir.join("alpha").join("snapshot.ab"), ":::BROKEN:::").unwrap();
    fs::write(
        data_dir.join("alpha").join("revisions").join("rev-2.ab"),
        ":::BROKEN:::",
    )
    .unwrap();

    // Tier 1 (Stage 14B WAL recovery): with intact SHA-256 `wal.jsonl`, rev #2 survives with zero data loss!
    let mgr_wal = WorkspaceManager::with_persistence(false, None, Some(data_dir.clone()))
        .expect("startup must recover from WAL");
    assert!(mgr_wal.workspaces.contains_key("beta"));
    let alpha_wal = mgr_wal
        .workspaces
        .get("alpha")
        .expect("alpha should recover from WAL");
    assert_eq!(alpha_wal.revision, 2);
    assert!(alpha_wal
        .network
        .find_item(alpha_wal.network.class_id("Thing").unwrap(), "A2")
        .is_some());

    // Tier 2 (Revision fallback): when `wal.jsonl` AND `snapshot.ab` AND `rev-2.ab` are ALL corrupted,
    // startup still isolates corruption and falls back cleanly to rev #1 (`A1`).
    fs::write(data_dir.join("alpha").join("snapshot.ab"), ":::BROKEN:::").unwrap();
    fs::write(data_dir.join("alpha").join("wal.jsonl"), ":::BROKEN_WAL:::").unwrap();
    let mgr2 = WorkspaceManager::with_persistence(false, None, Some(data_dir.clone()))
        .expect("startup must isolate corruption");
    assert!(mgr2.workspaces.contains_key("beta"));
    let alpha = mgr2
        .workspaces
        .get("alpha")
        .expect("alpha should recover from rev-1");
    assert_eq!(alpha.revision, 1);
    assert!(alpha
        .network
        .find_item(alpha.network.class_id("Thing").unwrap(), "A1")
        .is_some());

    // Verify `DiskStore::compact_journal` trims to `MAX_JOURNAL_ENTRIES`.
    let disk = DiskStore::open(data_dir.clone()).unwrap();
    let entries: Vec<JournalEntry> = (1..=650)
        .map(|i| JournalEntry::signed(i, i, 1000 + i, "test", format!("entry {i}"), 0, 0, "", ""))
        .collect();
    disk.compact_journal("beta", &entries).unwrap();
    let read_back = disk.read_journal("beta").unwrap();
    assert_eq!(read_back.len(), MAX_JOURNAL_ENTRIES);
    assert_eq!(read_back.first().unwrap().seq, 151);
    assert_eq!(read_back.last().unwrap().seq, 650);

    let _ = fs::remove_dir_all(&data_dir);
}
