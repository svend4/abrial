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
    let mut stream = TcpStream::connect(addr).expect("connect to test server");
    let body_bytes = body.unwrap_or("").as_bytes();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    );
    stream.write_all(req.as_bytes()).unwrap();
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

#[test]
fn stage8b_meta_queries_over_rest_api_keep_user_endpoints_clean() {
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

    // 1. Meta-query VR variables (`VNAME`) on `family` preset via POST /query!
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/query",
        Some(r#"{"expr":"VNAME(Брат, VarName, V)","trace":false}"#),
    );
    assert_eq!(st, 200, "body={body}");
    let j = parse_json(&body).unwrap();
    assert_eq!(
        j.get("rows").and_then(|v| v.as_array()).map(|a| a.len()),
        Some(3),
        "body={body}"
    );
    assert!(body.contains("X") && body.contains("Y") && body.contains("Z"));

    // 2. Meta-query RULE alternatives (`RALTS`) on `calendar` preset via POST /query!
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/calendar/query",
        Some(r#"{"expr":"RALTS(Rule3, Alt)","trace":false}"#),
    );
    assert_eq!(st, 200, "body={body}");
    let j = parse_json(&body).unwrap();
    assert_eq!(
        j.get("rows").and_then(|v| v.as_array()).map(|a| a.len()),
        Some(2),
        "Rule3 has 2 `|` alternatives: {body}"
    );

    // 3. Default `GET /objects` and `GET /facts` on `family` stay 100% spotless (7 objects, 7 facts)!
    let (st, _, objs_body) = send_http(addr, "GET", "/api/v1/kb/family/objects", None);
    assert_eq!(st, 200, "objs_body={objs_body}");
    assert_eq!(
        parse_json(&objs_body)
            .unwrap()
            .get("total")
            .and_then(|v| v.as_u64()),
        Some(7),
        "objs_body={objs_body}"
    );

    let (st, _, facts_body) = send_http(addr, "GET", "/api/v1/kb/family/facts", None);
    assert_eq!(st, 200, "facts_body={facts_body}");
    assert_eq!(
        parse_json(&facts_body)
            .unwrap()
            .get("total")
            .and_then(|v| v.as_u64()),
        Some(7),
        "facts_body={facts_body}"
    );

    // 4. `GET /facts?include_nucleo=true&relation=RPRED` exposes materialized rule AST facts!
    let (st, _, rpred_body) = send_http(
        addr,
        "GET",
        "/api/v1/kb/calendar/facts?include_nucleo=true&relation=RPRED",
        None,
    );
    assert_eq!(st, 200, "rpred_body={rpred_body}");
    assert!(
        parse_json(&rpred_body)
            .unwrap()
            .get("total")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            > 5,
        "calendar rules must materialize RPRED meta-facts: {rpred_body}"
    );
}
