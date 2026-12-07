use abrial_core::json::json_str;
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

const SAMPLE_KT: &str = r#"package com.ecom.orders
/** Javadoc: @GetMapping("/fake") */
@RestController
class OrdersController(private val kafkaTemplate: KafkaTemplate<String, String>) {
    @PostMapping("/api/v1/orders")
    fun createOrder(id: String) {
        kafkaTemplate.send("orders.created", id)
    }
}
"#;

const SAMPLE_GO: &str = r#"package billing
func Register(router *gin.Engine) {
    // router.GET("/fake-go", Fake)
    router.GET("/api/v1/invoices", ListInvoices)
}
func Run(consumer Consumer) {
    consumer.Subscribe("orders.created")
}
"#;

#[test]
fn stage15_two_stage_code_scan_rest_api_rbac_and_virt_event_flow() {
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

    // 1. OpenAPI lists all 3 Stage 15 routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None, None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/code/grep-scope",
        "/code/structural-match",
        "/kb/{id}/ingest/code",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 15 path {p}"
        );
    }

    // 2. Create empty workspace (Admin)
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage 15 Code Scan KB","preset":"empty"}"#),
        Some("admin-tok"),
    );
    assert_eq!(st, 201);
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let files_json = format!(
        "[{{\"path\":\"OrdersController.kt\",\"content\":{}}},{{\"path\":\"billing.go\",\"content\":{}}}]",
        json_str(SAMPLE_KT),
        json_str(SAMPLE_GO)
    );

    // 3. Viewer can run Stage 1 grep-scope and Stage 2 structural-match
    let grep_req = format!(
        "{{\"pattern\":\"@GetMapping|@PostMapping|router\\\\.GET\",\"files\":{files_json}}}"
    );
    let (st, s1_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/code/grep-scope",
        Some(&grep_req),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "stage 1 failed: {s1_raw}");
    let s1 = parse_json(&s1_raw).unwrap();
    assert_eq!(s1.get("files_matched").and_then(|v| v.as_u64()), Some(2));
    assert!(
        s1.get("false_positive_comment_hits")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 2
    );

    let struct_req = format!("{{\"files\":{files_json}}}");
    let (st, s2_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/code/structural-match",
        Some(&struct_req),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "stage 2 failed: {s2_raw}");
    let s2 = parse_json(&s2_raw).unwrap();
    assert_eq!(
        s2.get("stage2_confirmed_matches").and_then(|v| v.as_u64()),
        Some(4),
        "expected 4 real matches (POST, kafka send, GET, kafka subscribe): {s2_raw}"
    );
    assert!(
        s2.get("rejected_false_positives")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 2
    );

    // 4. Viewer is forbidden (403) from mutating KB via /ingest/code
    let ingest_v1 =
        format!("{{\"mode\":\"assert_direct\",\"version\":\"v1\",\"files\":{files_json}}}");
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ingest/code"),
        Some(&ingest_v1),
        Some("viewer-tok"),
    );
    assert_eq!(st, 403);

    // 5. Editor ingests code v1 -> derives transitive VIRT CodeEventFlow(OrdersController, Topic_orders_created, billing)!
    let (st, ing_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ingest/code"),
        Some(&ingest_v1),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "ingest code v1 failed: {ing_raw}");

    let (st, q_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/query"),
        Some(r#"{"expr":"CodeEventFlow(P, T, C)","open_scan":true}"#),
        Some("viewer-tok"),
    );
    assert_eq!(st, 200, "query CodeEventFlow failed: {q_raw}");
    assert!(
        q_raw.contains("OrdersController") && q_raw.contains("billing"),
        "expected derived CodeEventFlow row: {q_raw}"
    );

    // 6. Install 4th built-in cartridge `microservice-api-kafka-audit` in dry-run -> passes embedded :TEST!
    let (st, dry_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/cartridges/install"),
        Some(r#"{"cartridge_id":"microservice-api-kafka-audit","dry_run":true}"#),
        Some("editor-tok"),
    );
    assert_eq!(st, 200, "4th cartridge dry-run failed: {dry_raw}");
    assert!(dry_raw.contains("TestMsEndToEndTrace"));

    srv.stop();
}
