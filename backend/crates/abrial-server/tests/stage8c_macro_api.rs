use abrial_core::parse_json;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    if_match: Option<u64>,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).expect("connect to test server");
    let body_bytes = body.unwrap_or("").as_bytes();
    let if_match_hdr = match if_match {
        Some(rev) => format!("If-Match: \"{rev}\"\r\n"),
        None => String::new(),
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{if_match_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n",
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
fn stage8c_macro_eval_db_library_oop_dispatch_and_atomic_mutations() {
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

    // 1. Evaluate an Abris 1 macro traversing VIRT `Брат\Брат` on `family` preset
    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/macro/eval",
        Some(
            r#"{"template":"<#FOREACH \"Брат\\Брат\" N=\"Анна\" C=\"Личность\"><#NAME><#BREAK>, <#/>"}"#,
        ),
        None,
    );
    assert_eq!(st, 200, "body={body}");
    let j = parse_json(&body).unwrap();
    let out = j.get("output").and_then(|v| v.as_str()).unwrap_or("");
    assert!(
        out.contains("Иван") && out.contains("Пётр"),
        "expected virtual brothers in output, got: {body}"
    );
    assert_eq!(j.get("mutated").and_then(|v| v.as_bool()), Some(false));

    // 2. Save two OOP macros into DB `MACRO\MACRO` library via PUT /macros/{name}
    let (st, _, body) = send_http(
        addr,
        "PUT",
        "/api/v1/kb/family/macros/Bio",
        Some(r#"{"body":"Person:<#NAME>"}"#),
        Some(1),
    );
    assert_eq!(st, 200, "body={body}");
    let rev2 = parse_json(&body)
        .unwrap()
        .get("revision")
        .and_then(|v| v.as_u64())
        .unwrap();
    assert_eq!(rev2, 2);

    // Stale `If-Match` rejected with 409 Conflict!
    let (st, _, _) = send_http(
        addr,
        "PUT",
        "/api/v1/kb/family/macros/Stale",
        Some(r#"{"body":"nope"}"#),
        Some(1),
    );
    assert_eq!(st, 409);

    let (st, _, body) = send_http(
        addr,
        "PUT",
        "/api/v1/kb/family/macros/%D0%9B%D0%B8%D1%87%D0%BD%D0%BE%D1%81%D1%82%D1%8C_%D0%98%D0%B2%D0%B0%D0%BD_Bio",
        Some(r#"{"body":"VIP:<#NAME>"}"#),
        Some(rev2),
    );
    assert_eq!(st, 200, "body={body}");
    let rev3 = parse_json(&body)
        .unwrap()
        .get("revision")
        .and_then(|v| v.as_u64())
        .unwrap();

    // GET /macros lists both saved DB macros
    let (st, _, list_body) = send_http(addr, "GET", "/api/v1/kb/family/macros", None, None);
    assert_eq!(st, 200, "list_body={list_body}");
    assert_eq!(
        parse_json(&list_body)
            .unwrap()
            .get("count")
            .and_then(|v| v.as_u64()),
        Some(2)
    );

    // Invoke `macro_name: "Bio"` with `object_name: "Иван", class_name: "Личность"` -> OOP dispatches to `Личность_Иван_Bio`!
    let (st, _, eval_body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/macro/eval",
        Some(r#"{"macro_name":"Bio","object_name":"Иван","class_name":"Личность"}"#),
        None,
    );
    assert_eq!(st, 200, "eval_body={eval_body}");
    let ej = parse_json(&eval_body).unwrap();
    assert_eq!(ej.get("output").and_then(|v| v.as_str()), Some("VIP:Иван"));
    assert_eq!(
        ej.get("resolved_method").and_then(|v| v.as_str()),
        Some("Личность_Иван_Bio")
    );

    // 3. Mutation blocked by default (403)
    let (st, _, _) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/macro/eval",
        Some(r#"{"template":"<#_NITM N=\"Сергей\" C=\"Личность\">"}"#),
        None,
    );
    assert_eq!(st, 403);

    // 4. Atomic rollback on failing mutating macro: `_NITM` followed by infinite loop must NOT persist `Ghost`!
    let (st, _, _) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/macro/eval",
        Some(
            r#"{"template":"<#_NITM N=\"Ghost\" C=\"Личность\"><#WHILE \"1\">x<#/>","allow_mutations":true,"max_steps":100}"#,
        ),
        Some(rev3),
    );
    assert_eq!(st, 422);
    let (st, _, check_ghost) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/macro/eval",
        Some(r#"{"template":"<#OBJ Ghost Личность>"}"#),
        None,
    );
    assert_eq!(st, 200);
    assert_eq!(
        parse_json(&check_ghost)
            .unwrap()
            .get("output")
            .and_then(|v| v.as_str()),
        Some("0"),
        "failed mutating macro must roll back completely"
    );

    // 5. Committed mutating macro bumps revision & creates object
    let (st, _, mut_body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/family/macro/eval",
        Some(r#"{"template":"<#_NITM N=\"Сергей\" C=\"Личность\">","allow_mutations":true}"#),
        Some(rev3),
    );
    assert_eq!(st, 200, "mut_body={mut_body}");
    let mj = parse_json(&mut_body).unwrap();
    assert_eq!(mj.get("mutated").and_then(|v| v.as_bool()), Some(true));
    let rev4 = mj.get("revision").and_then(|v| v.as_u64()).unwrap();
    assert_eq!(rev4, rev3 + 1);

    // 6. DELETE /macros/{name} removes macro cleanly
    let (st, _, del_body) = send_http(
        addr,
        "DELETE",
        "/api/v1/kb/family/macros/Bio",
        None,
        Some(rev4),
    );
    assert_eq!(st, 200, "del_body={del_body}");
    let (st, _, list2) = send_http(addr, "GET", "/api/v1/kb/family/macros", None, None);
    assert_eq!(st, 200);
    assert_eq!(
        parse_json(&list2)
            .unwrap()
            .get("count")
            .and_then(|v| v.as_u64()),
        Some(1)
    );
}
