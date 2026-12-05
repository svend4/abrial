use abrial_core::json::json_str;
use abrial_core::parse_json;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

fn send_http(addr: SocketAddr, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let body_bytes = body.unwrap_or("").as_bytes();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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

/// Spawns a single-request mock OpenAI-compatible HTTP server on an ephemeral localhost port.
fn spawn_mock_llm_server(assistant_content: String) -> (SocketAddr, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock llm");
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 8192];
            let _ = stream.read(&mut buf);
            let body = format!(
                "{{\"id\":\"chatcmpl-mock\",\"choices\":[{{\"index\":0,\"message\":{{\"role\":\"assistant\",\"content\":{}}}}}]}}",
                json_str(&assistant_content)
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });
    (addr, handle)
}

#[test]
fn stage14a_mcp_http_and_llm_distill_with_safety_and_fallback() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI 3.1 includes all Stage 14A routes
    let (st, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).unwrap();
    for p in [
        "/mcp/config",
        "/mcp",
        "/kb/{id}/mcp",
        "/kb/{id}/llm/status",
        "/kb/{id}/dialog4/distill-llm",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 14A path {p}"
        );
    }

    // 2. Create banking KB
    let (st, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage14A MCP Pilot","preset":"banking"}"#),
    );
    assert_eq!(st, 201, "create kb: {kb_raw}");
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // 3. GET /api/v1/mcp/config & /llm/status
    let (st, cfg_raw) = send_http(srv.addr, "GET", "/api/v1/mcp/config", None);
    assert_eq!(st, 200);
    assert!(cfg_raw.contains("abrial_dialog4_plant"));

    let (st, llm_st_raw) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/llm/status"),
        None,
    );
    assert_eq!(st, 200);
    assert!(llm_st_raw.contains("opt_in_draft_only"));

    // 4. Streamable HTTP MCP: initialize, query, plant L2 draft, and block accept_canon
    let (st, init_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/mcp"),
        Some(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert!(init_raw.contains("abrial-mcp"));

    let (st, q_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/mcp"),
        Some(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"abrial_query","arguments":{"expr":"Balance(Alice, V)"}}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert!(q_raw.contains("100"));

    let (st, plant_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/mcp"),
        Some(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"abrial_dialog4_plant","arguments":{"row_label":"Dave","col_label":"Balance","candidate_ddl":"Dave:Account\nBalance(Dave, 80)","actor_id":"cursor_mcp"}}}"#,
        ),
    );
    assert_eq!(st, 200, "mcp plant: {plant_raw}");
    assert!(plant_raw.contains("\"dry_run_ok\":true"));

    let (st, block_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/mcp"),
        Some(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"accept_canon","arguments":{}}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert!(block_raw.contains("MACHINE_CANNOT_APPROVE_CANON"));

    // 5. Add L1 message & distill via live mock OpenAI-compatible HTTP LLM (with safety filter check)
    let (st, _) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/command"),
        Some(
            r#"{"command":"SAY Add Eve:Account with Balance(Eve, 42)","actor_id":"analyst_alice"}"#,
        ),
    );
    assert_eq!(st, 200);

    let mock_reply = r#"```json
[
  {
    "row_label": "Eve",
    "col_label": "Balance",
    "title": "Add Eve account with 42",
    "candidate_ddl": "Eve:Account\nBalance(Eve, 42)",
    "note": "Extracted from L1 message",
    "source_l1_ids": ["m-0001"]
  },
  {
    "row_label": "Malicious",
    "col_label": "Shell",
    "title": "Injected command",
    "candidate_ddl": "--exec rm -rf /",
    "note": "Should be rejected"
  }
]
```"#
        .to_string();
    let (mock_addr, mock_handle) = spawn_mock_llm_server(mock_reply);

    let distill_req = format!(
        "{{\"endpoint_url\":\"http://{mock_addr}\",\"model\":\"mock-qwen2.5\",\"actor_id\":\"ollama_bot\",\"fallback_offline\":false}}"
    );
    let (st, distill_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/distill-llm"),
        Some(&distill_req),
    );
    assert_eq!(st, 200, "distill-llm failed: {distill_raw}");
    let _ = mock_handle.join();
    let dj = parse_json(&distill_raw).unwrap();
    assert_eq!(dj.get("provider").and_then(|v| v.as_str()), Some("llm"));
    assert_eq!(dj.get("planted_count").and_then(|v| v.as_u64()), Some(1));
    assert!(distill_raw.contains("command-injection safety filter"));
    assert!(distill_raw.contains("\"author_kind\":\"machine\""));

    // 6. Unreachable LLM with fallback_offline=true gracefully uses built-in offline distiller
    let fallback_req =
        r#"{"endpoint_url":"http://127.0.0.1:1","model":"unreachable","fallback_offline":true}"#;
    let (st, fb_raw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/dialog4/distill-llm"),
        Some(fallback_req),
    );
    assert_eq!(st, 200, "fallback distill failed: {fb_raw}");
    let fj = parse_json(&fb_raw).unwrap();
    assert_eq!(
        fj.get("provider").and_then(|v| v.as_str()),
        Some("offline_fallback")
    );
    assert_eq!(
        fj.get("fallback_used").and_then(|v| v.as_bool()),
        Some(true)
    );

    srv.stop();
}
