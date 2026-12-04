use abrial_core::parse_json;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
}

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
fn end_to_end_http_api_covers_all_abrial_capabilities() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        cors_origin: "*".to_string(),
        static_dir: None,
        load_demos: true,
        roget_path: Some(repo_root().join("class1.AB")),
        data_dir: None,
        ..ServerConfig::default()
    })
    .expect("spawn abrial-server");
    let addr = srv.addr;

    // 1. Health & CORS preflight
    let (st, head, body) = send_http(addr, "GET", "/api/v1/health", None);
    assert_eq!(st, 200);
    assert!(head.contains("Access-Control-Allow-Origin: *"));
    let j = parse_json(&body).unwrap();
    assert_eq!(j.get("status").and_then(|v| v.as_str()), Some("healthy"));
    assert_eq!(j.get("workspaces").and_then(|v| v.as_u64()), Some(4));

    let (opt_st, opt_head, _) = send_http(addr, "OPTIONS", "/api/v1/kb", None);
    assert_eq!(opt_st, 204);
    assert!(opt_head.contains("Access-Control-Allow-Methods:"));

    // 2. List KBs & inspect `roget` (class1.AB)
    let (st, _, body) = send_http(addr, "GET", "/api/v1/kb", None);
    assert_eq!(st, 200);
    let list = parse_json(&body).unwrap();
    assert_eq!(list.get("count").and_then(|v| v.as_u64()), Some(4));

    let (st, _, body) = send_http(addr, "GET", "/api/v1/kb/roget", None);
    assert_eq!(st, 200);
    let roget = parse_json(&body).unwrap();
    assert_eq!(
        roget
            .get("stats")
            .and_then(|s| s.get("user_links"))
            .and_then(|v| v.as_u64()),
        Some(16)
    );

    // 3. Bidirectional VR query + provenance trace + 422 UnboundAssociation guard on `family`
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/query",
        Some(r#"{"expr":"Брат(Анна, B)","trace":true}"#),
    );
    assert_eq!(st, 200, "body={body}");
    let qr = parse_json(&body).unwrap();
    assert_eq!(
        qr.get("rows").and_then(|r| r.as_array()).map(|a| a.len()),
        Some(2)
    );
    assert!(body.contains("\"kind\":\"VIRT\""));

    // Unbound VR rejected with 422
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/query",
        Some(r#"{"expr":"Брат(X, Y)","open_scan":false}"#),
    );
    assert_eq!(st, 422, "body={body}");
    assert!(body.contains("UNBOUND_ASSOCIATION"));

    // 4. Active rules cascade & rollback trace on `calendar`
    // Shift W1 start from 1 -> 10 (cascades W1=[10..14], W2=[15..17], W3=[18..19])
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/calendar/facts",
        Some(r#"{"expr":"Beg(W1, 10)"}"#),
    );
    assert_eq!(st, 201, "body={body}");
    assert!(body.contains("\"committed\":true"));

    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/calendar/query",
        Some(r#"{"expr":"End(W3, E)","trace":false}"#),
    );
    assert_eq!(st, 200);
    assert!(body.contains("\"E\":19"), "body={body}");

    // Violating Rule0 (`Beg(W1, 0)`) returns 409 with full rollback trace
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/calendar/facts",
        Some(r#"{"expr":"Beg(W1, 0)"}"#),
    );
    assert_eq!(st, 409, "body={body}");
    assert!(body.contains("TRANSACTION_ROLLBACK"));
    assert!(body.contains("backtrack"));

    // 5. Transient event on `banking` (`Transfer(Alice, Bob, 40)` succeeds, `Transfer(Alice, Bob, 500)` rolls back 409)
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/banking/events",
        Some(r#"{"expr":"Transfer(Alice, Bob, 40)"}"#),
    );
    assert_eq!(st, 200, "body={body}");
    assert!(body.contains("\"committed\":true"));

    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/banking/events",
        Some(r#"{"expr":"Transfer(Alice, Bob, 500)"}"#),
    );
    assert_eq!(st, 409, "body={body}");
    assert!(body.contains("TRANSACTION_ROLLBACK"));

    // 6. Graph & object navigation
    let (st, _, body) = send_http(addr, "GET", "/api/v1/kb/calendar/graph?mode=data", None);
    assert_eq!(st, 200);
    let g = parse_json(&body).unwrap();
    let nodes = g.get("nodes").and_then(|n| n.as_array()).unwrap();
    assert!(!nodes.is_empty());
    let first_obj_id = nodes
        .iter()
        .find(|n| n.get("kind").and_then(|k| k.as_str()) == Some("object"))
        .and_then(|n| n.get("object_id"))
        .and_then(|v| v.as_u64())
        .expect("object node in calendar graph");

    let (st, _, nav_body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/calendar/nav/{first_obj_id}"),
        None,
    );
    assert_eq!(st, 200, "nav={nav_body}");
    assert!(nav_body.contains("\"aspects\":["));

    // 7. Create custom KB, load DDL, export canonical DDL, delete KB
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Sandbox KB","preset":"empty"}"#),
    );
    assert_eq!(st, 201, "body={body}");
    let created = parse_json(&body).unwrap();
    let kb_id = created
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let (st, _, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ddl"),
        Some(
            r#"{"ddl":"Node:CLASS()\nEdge:LINK(A:{&Node},B:{&Node})\nEdge(N1,N2)\n","run_rules":false}"#,
        ),
    );
    assert_eq!(st, 200, "body={body}");
    assert!(body.contains("\"facts_loaded\":1"));

    let (st, _, export_text) = send_http(addr, "GET", &format!("/api/v1/kb/{kb_id}/export"), None);
    assert_eq!(st, 200);
    assert!(export_text.contains("Edge(N1,N2)"), "export={export_text}");

    let (st, _, _) = send_http(addr, "DELETE", &format!("/api/v1/kb/{kb_id}"), None);
    assert_eq!(st, 204);

    let (st, _, _) = send_http(addr, "GET", &format!("/api/v1/kb/{kb_id}"), None);
    assert_eq!(st, 404);

    srv.stop();
}

#[test]
fn stage5_etag_headers_and_isa_categ_sync_via_facts_endpoint() {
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

    // 1. Create KB -> emits `ETag: "1"`
    let (st, head, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage5 KB","preset":"empty"}"#),
    );
    assert_eq!(st, 201, "body={body}");
    assert!(head.contains("ETag: \"1\""), "head={head}");
    let kb_id = parse_json(&body)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // 2. Load base classes -> bumps revision to 2 and emits `ETag: "2"`
    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ddl"),
        Some(r#"{"ddl":"Animal:CLASS()\nDog:CLASS()\n","run_rules":false}"#),
    );
    assert_eq!(st, 200, "body={body}");
    assert!(head.contains("ETag: \"2\""), "head={head}");

    // 3. Assert `CATEG(Animal, SUPER)` and `ISA(Dog, Animal)` via `POST /facts`
    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/facts"),
        Some(r#"{"expr":"CATEG(Animal, SUPER)"}"#),
    );
    assert_eq!(st, 201, "body={body}");
    assert!(head.contains("ETag: \"3\""), "head={head}");

    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/facts"),
        Some(r#"{"expr":"ISA(Dog, Animal)"}"#),
    );
    assert_eq!(st, 201, "body={body}");
    assert!(head.contains("ETag: \"4\""), "head={head}");

    // 4. Inspect KB -> emits `ETag: "4"`, Animal has categ SUPER, Dog has parent Animal!
    let (st, head, body) = send_http(addr, "GET", &format!("/api/v1/kb/{kb_id}"), None);
    assert_eq!(st, 200, "body={body}");
    assert!(head.contains("ETag: \"4\""), "head={head}");
    let detail = parse_json(&body).unwrap();
    let classes = detail.get("classes").and_then(|v| v.as_array()).unwrap();
    let animal = classes
        .iter()
        .find(|c| c.get("name").and_then(|v| v.as_str()) == Some("Animal"))
        .expect("Animal class");
    assert_eq!(
        animal.get("categ").and_then(|v| v.as_str()),
        Some("SUPER"),
        "CATEG via POST /facts must sync ClassDef.categ"
    );
    let dog = classes
        .iter()
        .find(|c| c.get("name").and_then(|v| v.as_str()) == Some("Dog"))
        .expect("Dog class");
    let parents = dog.get("parents").and_then(|v| v.as_array()).unwrap();
    assert!(
        parents.iter().any(|p| p.as_str() == Some("Animal")),
        "ISA via POST /facts must sync ClassDef.parents: {dog:?}"
    );

    srv.stop();
}

#[test]
fn stage6_nav_endpoint_exposes_virtual_aspects_with_etag() {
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

    // Locate `Анна` in the `family` preset graph.
    let (st, _, body) = send_http(
        addr,
        "GET",
        "/api/v1/kb/family/graph?search=%D0%90%D0%BD%D0%BD%D0%B0",
        None,
    );
    assert_eq!(st, 200, "body={body}");
    let g = parse_json(&body).unwrap();
    let anna_id = g
        .get("nodes")
        .and_then(|v| v.as_array())
        .unwrap()
        .iter()
        .find(|n| n.get("label").and_then(|v| v.as_str()) == Some("Анна"))
        .and_then(|n| n.get("object_id"))
        .and_then(|v| v.as_u64())
        .expect("Анна node in family graph");

    // Inspect `Анна` via `/nav/{id}` -> must include virtual aspect `Брат` (`is_virtual: true`, 2 rows) and `ETag`.
    let (st, head, nav_body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/family/nav/{anna_id}"),
        None,
    );
    assert_eq!(st, 200, "nav={nav_body}");
    assert!(head.contains("ETag: \"1\""), "head={head}");
    let nav = parse_json(&nav_body).unwrap();
    let aspects = nav.get("aspects").and_then(|v| v.as_array()).unwrap();
    let virt_group = aspects
        .iter()
        .find(|g| {
            g.get("summary")
                .and_then(|s| s.get("link_name"))
                .and_then(|v| v.as_str())
                == Some("Брат")
        })
        .expect("virtual aspect Брат must appear in /nav/{anna_id}");
    assert_eq!(
        virt_group
            .get("summary")
            .and_then(|s| s.get("is_virtual"))
            .and_then(|v| v.as_bool()),
        Some(true)
    );
    let virt_facts = virt_group.get("facts").and_then(|v| v.as_array()).unwrap();
    assert_eq!(virt_facts.len(), 2);
    assert_eq!(
        virt_facts[0].get("is_virtual").and_then(|v| v.as_bool()),
        Some(true)
    );

    srv.stop();
}
