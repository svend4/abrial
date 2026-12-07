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
fn stage7_rest_api_objects_rename_value_swap_clear_schema_and_scoped_export() {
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

    // 1. CORS preflight advertises PATCH
    let (st, head, _) = send_http(addr, "OPTIONS", "/api/v1/kb", None, None);
    assert_eq!(st, 204);
    assert!(
        head.contains("PATCH"),
        "Access-Control-Allow-Methods must include PATCH: {head}"
    );

    // 2. Create custom workspace with SUPER, DATA, GENLK, HOLD, unary, VR, and RULE
    let ddl = r#"
        Abstract:CLASS()
        CATEG(Abstract, SUPER)
        Country:CLASS()
        City:CLASS()
        ISA(Country, Abstract)
        PartOf:LINK(C:{&Country}, N:STR, City:(&City))
        GENLK(City, PartOf)
        Payload:CLASS()
        CATEG(Payload, DATA)
        Owns:LINK(Owner:{&Country}, Pay:{Payload})
        Tag:LINK(C:{&Country})
        HasNeighbor:LINK(A:{&Country}, B:{&Country})
        VirtNeighbor:LINK(A:{&Country}, B:{&Country})
        VirtNeighbor(X, Y) :- HasNeighbor(X, Y).
        RuleNoSelf:RULE(HasNeighbor(X, X) => NE(X, X))
        Unused:CLASS()
    "#;
    let create_body = format!(
        r#"{{"name":"Stage7 Lab","preset":"empty","ddl":{}}}"#,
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
    let mut etag = extract_etag(&head).expect("ETag on create");

    // 3. POST /objects: named ITEM, local GENLK path, anonymous DATA, and SUPER rejection
    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/objects"),
        Some(r#"{"class":"Country","name":"Russia"}"#),
        Some(&etag),
    );
    assert_eq!(st, 201, "body={body}");
    etag = extract_etag(&head).unwrap();
    let russia_id = parse_json(&body)
        .unwrap()
        .get("object_id")
        .and_then(|v| v.as_u64())
        .unwrap();

    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/objects"),
        Some(r#"{"class":"City","path":["Russia","Leningrad"]}"#),
        Some(&etag),
    );
    assert_eq!(st, 201, "body={body}");
    etag = extract_etag(&head).unwrap();
    let city_id = parse_json(&body)
        .unwrap()
        .get("object_id")
        .and_then(|v| v.as_u64())
        .unwrap();

    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/objects"),
        Some(r#"{"class":"Payload","anonymous":true}"#),
        Some(&etag),
    );
    assert_eq!(st, 201, "body={body}");
    etag = extract_etag(&head).unwrap();
    let payload_id = parse_json(&body)
        .unwrap()
        .get("object_id")
        .and_then(|v| v.as_u64())
        .unwrap();

    // Creating in SUPER class fails with 400
    let (st, _, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/objects"),
        Some(r#"{"class":"Abstract","name":"Forbidden"}"#),
        Some(&etag),
    );
    assert_eq!(st, 400, "body={body}");

    // 4. GET /objects with class + include_subclasses + search filters
    let (st, _, body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/objects?class=Abstract&include_subclasses=true"),
        None,
        None,
    );
    assert_eq!(st, 200, "body={body}");
    let list = parse_json(&body).unwrap();
    assert_eq!(list.get("count").and_then(|v| v.as_u64()), Some(1));
    assert!(body.contains("Russia"));

    // 5. PATCH /objects/{oid} with {name} (RENAME local GENLK city)
    let (st, head, body) = send_http(
        addr,
        "PATCH",
        &format!("/api/v1/kb/{ws_id}/objects/{city_id}"),
        Some(r#"{"name":"Spb"}"#),
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();
    assert!(body.contains("Russia\\\\Spb"), "body={body}");

    // 6. POST /unary/toggle (_SWAP)
    let toggle_body = format!(r#"{{"link_name":"Tag","object_id":{russia_id}}}"#);
    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/unary/toggle"),
        Some(&toggle_body),
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();
    assert_eq!(
        parse_json(&body)
            .unwrap()
            .get("present")
            .and_then(|v| v.as_bool()),
        Some(true)
    );

    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/unary/toggle"),
        Some(&toggle_body),
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();
    assert_eq!(
        parse_json(&body)
            .unwrap()
            .get("present")
            .and_then(|v| v.as_bool()),
        Some(false)
    );

    // 7. GET /nav/{oid}?include_empty=true (FORALLASP)
    let (st, _, body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/nav/{russia_id}?include_empty=true"),
        None,
        None,
    );
    assert_eq!(st, 200, "body={body}");
    assert!(
        body.contains("\"Tag\""),
        "FORALLASP must expose empty Tag aspect: {body}"
    );
    assert!(body.contains("\"HasNeighbor\""), "body={body}");
    assert!(body.contains("\"categ\":\"ITEM\""), "body={body}");

    // 8. Assert non-HOLD neighbor & HOLD ownership, then test DELETE /nav/{oid}/aspects/{link}/{aspect} (_DELA)
    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/facts"),
        Some(r#"{"expr":"HasNeighbor(Russia, Finland)"}"#),
        Some(&etag),
    );
    assert_eq!(st, 201, "body={body}");
    etag = extract_etag(&head).unwrap();

    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/facts"),
        Some(r#"{"expr":"Owns(Russia, #1)"}"#),
        Some(&etag),
    );
    assert_eq!(st, 201, "body={body}");
    etag = extract_etag(&head).unwrap();

    // Look up the owned Payload object ID from the asserted Owns fact.
    let (st, _, owns_body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/facts?relation=Owns"),
        None,
        None,
    );
    assert_eq!(st, 200, "owns_body={owns_body}");
    let owned_payload_id = parse_json(&owns_body)
        .unwrap()
        .get("facts")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|f| f.get("args"))
        .and_then(|a| a.as_array())
        .and_then(|args| args.get(1))
        .and_then(|arg| arg.get("object_id"))
        .and_then(|id| id.as_u64())
        .expect("owned Payload OID");
    assert_ne!(owned_payload_id, payload_id);

    // Clearing non-HOLD aspect succeeds
    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/nav/{russia_id}/aspects/HasNeighbor/A"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();
    assert_eq!(
        parse_json(&body)
            .unwrap()
            .get("deleted")
            .and_then(|v| v.as_u64()),
        Some(1)
    );

    // Clearing HOLD aspect on Payload (`Owns.Pay`) returns 409 HOLDING_ASPECT_PROTECTED!
    let (st, _, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/nav/{owned_payload_id}/aspects/Owns/Pay"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 409, "body={body}");
    assert!(body.contains("HOLDING_ASPECT_PROTECTED"), "body={body}");

    // 9. DELETE /objects/{oid} (_DELI) + Undo restores deleted object!
    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/objects/{city_id}"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 204, "body={body}");
    etag = extract_etag(&head).unwrap();

    let (st, _, _) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/nav/{city_id}"),
        None,
        None,
    );
    assert_eq!(st, 404);

    let (st, head, body) = send_http(
        addr,
        "POST",
        &format!("/api/v1/kb/{ws_id}/undo"),
        Some("{}"),
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();
    let (st, _, body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/objects?class=City"),
        None,
        None,
    );
    assert_eq!(st, 200);
    assert!(
        body.contains("Spb"),
        "Undo must restore renamed city: {body}"
    );

    // 10. DELETE /schema/{kind}/{name} (rule, association, link, class, isa, plus Nucleo 409)
    let (st, _, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/schema/class/TOBJ"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 409, "Nucleo class delete must be 409: {body}");

    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/schema/rule/RuleNoSelf"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();

    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/schema/association/VirtNeighbor"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();

    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/schema/link/VirtNeighbor"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();

    let (st, head, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/schema/class/Unused"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");
    etag = extract_etag(&head).unwrap();

    let (st, _, body) = send_http(
        addr,
        "DELETE",
        &format!("/api/v1/kb/{ws_id}/schema/isa/Country/Abstract"),
        None,
        Some(&etag),
    );
    assert_eq!(st, 200, "body={body}");

    // 11. GET /export?scope=... (struct vs data vs invalid)
    let (st, _, body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/export?scope=struct&format=json"),
        None,
        None,
    );
    assert_eq!(st, 200, "body={body}");
    assert!(body.contains("\"scope\":\"struct\""));
    assert!(body.contains("Country:CLASS()"));
    assert!(!body.contains("Russia:Country"));

    let (st, _, body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/export?scope=data&format=json"),
        None,
        None,
    );
    assert_eq!(st, 200, "body={body}");
    assert!(body.contains("Russia:Country"));
    assert!(!body.contains("Country:CLASS()"));

    let (st, _, body) = send_http(
        addr,
        "GET",
        &format!("/api/v1/kb/{ws_id}/export?scope=bogus"),
        None,
        None,
    );
    assert_eq!(st, 400, "body={body}");
    assert!(body.contains("INVALID_SCOPE"));

    // 12. PATCH /objects/{oid} with {value} (_TEXT) triggers active rules on `calendar`!
    let (st, _, body) = send_http(
        addr,
        "GET",
        "/api/v1/kb/calendar/facts?relation=Beg",
        None,
        None,
    );
    assert_eq!(st, 200, "body={body}");
    let facts_json = parse_json(&body).unwrap();
    let w1_beg_val_oid = facts_json
        .get("facts")
        .and_then(|v| v.as_array())
        .unwrap()
        .iter()
        .find(|f| {
            f.get("args")
                .and_then(|a| a.as_array())
                .and_then(|arr| arr.first())
                .and_then(|arg| arg.get("display"))
                .and_then(|d| d.as_str())
                == Some("W1")
        })
        .and_then(|f| f.get("args"))
        .and_then(|a| a.as_array())
        .and_then(|arr| arr.get(1))
        .and_then(|arg| arg.get("object_id"))
        .and_then(|id| id.as_u64())
        .expect("W1 Beg value OID");

    // Updating W1's Beg value from 1 -> 10 triggers rules cascading W3.End = 19!
    let (st, _, body) = send_http(
        addr,
        "PATCH",
        &format!("/api/v1/kb/calendar/objects/{w1_beg_val_oid}"),
        Some(r#"{"value":10}"#),
        None,
    );
    assert_eq!(st, 200, "body={body}");
    assert!(body.contains("\"committed\":true"), "body={body}");

    let (st, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/kb/calendar/query",
        Some(r#"{"expr":"End(W3, E)","trace":false}"#),
        None,
    );
    assert_eq!(st, 200);
    assert!(
        body.contains("\"E\":19"),
        "cascade via PATCH value failed: {body}"
    );

    // Violating Rule0 (`Beg(W1, 0)`) via PATCH value rolls back cleanly with 409!
    let (st, _, body) = send_http(
        addr,
        "PATCH",
        &format!("/api/v1/kb/calendar/objects/{w1_beg_val_oid}"),
        Some(r#"{"value":0}"#),
        None,
    );
    assert_eq!(st, 409, "body={body}");
    assert!(body.contains("TRANSACTION_ROLLBACK"), "body={body}");
}
