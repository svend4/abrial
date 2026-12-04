use abrial_core::parse_json;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    if_match: Option<&str>,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).expect("connect to test server");
    let body_bytes = body.unwrap_or("").as_bytes();
    let mut headers = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body_bytes.len()
    );
    if let Some(im) = if_match {
        headers.push_str(&format!("If-Match: {im}\r\n"));
    }
    headers.push_str("Connection: close\r\n\r\n");
    stream.write_all(headers.as_bytes()).unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).unwrap();
    }
    stream.flush().unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").expect("valid HTTP response");
    let status_line = head.lines().next().expect("status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .unwrap();
    (status, head.to_string(), resp_body.to_string())
}

fn extract_etag(head: &str) -> Option<String> {
    head.lines()
        .find_map(|l| l.strip_prefix("ETag: ").map(|v| v.trim().to_string()))
}

#[test]
fn delete_fact_triggers_retraction_rules_and_rolls_back_on_violation() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        cors_origin: "*".to_string(),
        static_dir: None,
        load_demos: false,
        roget_path: None,
        data_dir: None,
        ..ServerConfig::default()
    })
    .expect("spawn abrial-server");
    let addr = srv.addr;

    let ddl = r#"
        Node:CLASS()
        Active:LINK(N:{&Node})
        Backup:LINK(N:{&Node})
        Alert:LINK(N:{&Node}, Msg:STR)
        Pinned:LINK(N:{&Node})

        RuleAlertOnNoBackup: RULE(Active(N), ~Backup(N) => Alert(N, "no_backup"))
        RuleBlockUnpin: RULE(~Pinned(N) => NE(N, N))

        N1:Node
        Active(N1)
        Backup(N1)
        Pinned(N1)
    "#;
    let create_body = format!(
        r#"{{"name":"Stage8A Retract","preset":"empty","ddl":{}}}"#,
        abrial_core::json::json_str(ddl)
    );
    let (st, head, body) = send_http(addr, "POST", "/api/v1/kb", Some(&create_body), None);
    assert_eq!(st, 201, "body={body}");
    let ws_id = parse_json(&body)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();
    let etag = extract_etag(&head).unwrap();

    // Find fact IDs for `Backup(N1)` and `Pinned(N1)`.
    let (st, _, b_body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/facts?relation=Backup"),
        None,
        None,
    );
    assert_eq!(st, 200);
    let backup_fid = parse_json(&b_body)
        .unwrap()
        .get("facts")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|f| f.get("id"))
        .and_then(|v| v.as_u64())
        .unwrap();

    let (st, _, p_body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/facts?relation=Pinned"),
        None,
        None,
    );
    assert_eq!(st, 200);
    let pinned_fid = parse_json(&p_body)
        .unwrap()
        .get("facts")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|f| f.get("id"))
        .and_then(|v| v.as_u64())
        .unwrap();

    // 1. DELETE Backup(N1) triggers `RuleAlertOnNoBackup` -> 204 + Alert(N1, "no_backup") created!
    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/facts/{backup_fid}"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 204, "body={body}");
    let etag2 = extract_etag(&head).unwrap();

    let (st, _, q_body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/query"),
        Some(r#"{"expr":"Alert(N1, M)","trace":false}"#),
        None,
    );
    assert_eq!(st, 200, "q_body={q_body}");
    assert!(q_body.contains("no_backup"), "q_body={q_body}");

    // 2. DELETE Pinned(N1) triggers `RuleBlockUnpin` -> 409 TRANSACTION_ROLLBACK and fact remains!
    let (st, _, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/facts/{pinned_fid}"),
        None,
        Some(&etag2),
    );
    assert_eq!(st, 409, "body={body}");
    assert!(body.contains("TRANSACTION_ROLLBACK"), "body={body}");

    let (st, _, p_after) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/facts?relation=Pinned"),
        None,
        None,
    );
    assert_eq!(st, 200);
    assert_eq!(
        parse_json(&p_after)
            .unwrap()
            .get("count")
            .and_then(|v| v.as_u64()),
        Some(1)
    );
}
