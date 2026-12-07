use abrial_core::{parse_json, JsonValue};
use abrial_server::{spawn_server, ServerConfig};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).expect("connect to test server");
    let body_bytes = body.map(str::as_bytes).unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\n\
         Host: 127.0.0.1\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n",
        body_bytes.len()
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).unwrap();
    }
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

fn json_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (u16, JsonValue) {
    let (status, text) = http_req(addr, method, path, body, extra_headers);
    let parsed =
        parse_json(&text).unwrap_or_else(|e| panic!("invalid JSON ({status}): {e}\n{text}"));
    (status, parsed)
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("abrial_test_{tag}_{}_{nanos}", std::process::id()))
}

#[test]
fn disk_persistence_survives_restart_with_undo_redo_reset_and_if_match() {
    let data_dir = unique_temp_dir("stage3");

    // -------------------------------------------------------------------------
    // Phase 1: Start persistent server, mutate banking + create custom KB
    // -------------------------------------------------------------------------
    {
        let srv = spawn_server(ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            load_demos: true,
            roget_path: None,
            data_dir: Some(data_dir.clone()),
            ..Default::default()
        })
        .expect("spawn server phase 1");

        // 1. Health reports persistent=true
        let (st, health) = json_req(srv.addr, "GET", "/api/v1/health", None, &[]);
        assert_eq!(st, 200);
        assert_eq!(
            health.get("persistent").and_then(|v| v.as_bool()),
            Some(true)
        );

        // 2. Create custom workspace with 3-ary Supply link & fact
        let (st, created) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb",
            Some(
                r#"{"name":"Supply Chain","preset":"empty","ddl":"Supplier:CLASS()\nPart:CLASS()\nProject:CLASS()\nSupply:LINK(S:{&Supplier},P:{&Part},J:{&Project})\nAcme:Supplier\nBolt:Part\nBridge:Project\nSupply(Acme, Bolt, Bridge)"}"#,
            ),
            &[],
        );
        assert_eq!(st, 201);
        assert_eq!(
            created.get("id").and_then(|v| v.as_str()),
            Some("supply-chain")
        );

        // 3. Fire valid transient event on banking -> rev becomes 2, events[] non-empty
        let (st, tx_ok) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/events",
            Some(r#"{"expr":"Transfer(Alice, Bob, 30)"}"#),
            &[("If-Match", "\"1\"")],
        );
        assert_eq!(st, 200);
        assert_eq!(tx_ok.get("revision").and_then(|v| v.as_f64()), Some(2.0));
        let evs = tx_ok
            .get("tx")
            .and_then(|v| v.get("events"))
            .and_then(|v| v.as_array())
            .expect("structured tx.events");
        assert!(evs.len() >= 3);
        assert_eq!(
            evs.last()
                .and_then(|e| e.get("kind"))
                .and_then(|v| v.as_str()),
            Some("commit")
        );

        // 4. Stale If-Match returns 409 REVISION_CONFLICT
        let (st, conflict) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/events",
            Some(r#"{"expr":"Transfer(Alice, Bob, 10)"}"#),
            &[("If-Match", "\"1\"")],
        );
        assert_eq!(st, 409);
        assert_eq!(
            conflict
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(|v| v.as_str()),
            Some("REVISION_CONFLICT")
        );

        // 5. Overdraft returns 409 TRANSACTION_ROLLBACK with structured error.events
        let (st, rb) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/events",
            Some(r#"{"expr":"Transfer(Alice, Bob, 999)"}"#),
            &[("If-Match", "\"2\"")],
        );
        assert_eq!(st, 409);
        let rb_events = rb
            .get("error")
            .and_then(|e| e.get("events"))
            .and_then(|v| v.as_array())
            .expect("structured rollback events");
        assert!(rb_events
            .iter()
            .any(|e| e.get("kind").and_then(|v| v.as_str()) == Some("backtrack")));
        assert_eq!(
            rb_events
                .last()
                .and_then(|e| e.get("kind"))
                .and_then(|v| v.as_str()),
            Some("rollback")
        );

        // 6. Undo -> Alice returns to 100 (rev 3), then Redo -> Alice returns to 70 (rev 4)
        let (st, undone) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/undo",
            Some("{}"),
            &[("If-Match", "\"2\"")],
        );
        assert_eq!(st, 200);
        assert_eq!(
            undone
                .get("workspace")
                .and_then(|w| w.get("revision"))
                .and_then(|v| v.as_f64()),
            Some(3.0)
        );
        let (_, q_after_undo) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/query",
            Some(r#"{"expr":"Balance(Alice, V)","trace":false}"#),
            &[],
        );
        assert_eq!(
            q_after_undo.get("rows").unwrap().as_array().unwrap()[0]
                .get("values")
                .unwrap()
                .get("V")
                .and_then(|v| v.as_f64()),
            Some(100.0)
        );

        let (st, redone) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/redo",
            Some("{}"),
            &[("If-Match", "\"3\"")],
        );
        assert_eq!(st, 200);
        assert_eq!(
            redone
                .get("workspace")
                .and_then(|w| w.get("revision"))
                .and_then(|v| v.as_f64()),
            Some(4.0)
        );

        srv.stop();
    }

    // -------------------------------------------------------------------------
    // Phase 2: Restart brand-new server from same data_dir and verify state!
    // -------------------------------------------------------------------------
    {
        let srv = spawn_server(ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            load_demos: true,
            roget_path: None,
            data_dir: Some(data_dir.clone()),
            ..Default::default()
        })
        .expect("spawn server phase 2");

        // Custom KB "supply-chain" survived restart with its 3-ary Supply fact!
        let (st, supply_q) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/supply-chain/query",
            Some(r#"{"expr":"Supply(Acme, P, J)","trace":false}"#),
            &[],
        );
        assert_eq!(st, 200);
        let rows = supply_q.get("rows").unwrap().as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0]
                .get("bindings")
                .unwrap()
                .get("P")
                .and_then(|v| v.as_str()),
            Some("Bolt")
        );

        // Banking survived restart with Alice=70, revision=4, and persisted journal!
        let (st, bal_q) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/query",
            Some(r#"{"expr":"Balance(Alice, V)","trace":false}"#),
            &[],
        );
        assert_eq!(st, 200);
        assert_eq!(
            bal_q.get("rows").unwrap().as_array().unwrap()[0]
                .get("values")
                .unwrap()
                .get("V")
                .and_then(|v| v.as_f64()),
            Some(70.0)
        );

        let (st, hist) = json_req(srv.addr, "GET", "/api/v1/kb/banking/history", None, &[]);
        assert_eq!(st, 200);
        assert_eq!(hist.get("revision").and_then(|v| v.as_f64()), Some(4.0));
        let entries = hist.get("entries").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].get("op").and_then(|v| v.as_str()), Some("redo"));

        // Reset banking back to canonical preset (Alice=100), then Undo reset back to 70!
        let (st, _) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/reset",
            Some("{}"),
            &[("If-Match", "\"4\"")],
        );
        assert_eq!(st, 200);
        let (_, q_reset) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/query",
            Some(r#"{"expr":"Balance(Alice, V)","trace":false}"#),
            &[],
        );
        assert_eq!(
            q_reset.get("rows").unwrap().as_array().unwrap()[0]
                .get("values")
                .unwrap()
                .get("V")
                .and_then(|v| v.as_f64()),
            Some(100.0)
        );

        let (st, _) = json_req(srv.addr, "POST", "/api/v1/kb/banking/undo", Some("{}"), &[]);
        assert_eq!(st, 200);
        let (_, q_undo_reset) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/banking/query",
            Some(r#"{"expr":"Balance(Alice, V)","trace":false}"#),
            &[],
        );
        assert_eq!(
            q_undo_reset.get("rows").unwrap().as_array().unwrap()[0]
                .get("values")
                .unwrap()
                .get("V")
                .and_then(|v| v.as_f64()),
            Some(70.0)
        );

        srv.stop();
    }

    let _ = fs::remove_dir_all(&data_dir);
}
