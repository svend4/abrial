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
    let body_bytes = body.unwrap_or("").as_bytes();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body_bytes.len(),
        body.unwrap_or("")
    );
    let mut stream = TcpStream::connect(addr).expect("connect test server");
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
    (status, head.to_string(), resp_body.to_string())
}

#[test]
fn stage9d_all_rest_endpoints_and_sse_stream() {
    let srv = spawn_server(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        ..ServerConfig::default()
    })
    .expect("spawn server");

    // 1. OpenAPI 3.1 includes Stage 9D paths
    let (st, _, spec_raw) = send_http(srv.addr, "GET", "/api/v1/openapi.json", None);
    assert_eq!(st, 200);
    let spec = parse_json(&spec_raw).expect("valid openapi");
    for p in [
        "/kb/{id}/temporal/query",
        "/kb/{id}/temporal/sweep",
        "/kb/{id}/temporal/ltl",
        "/kb/{id}/causal/intervene",
        "/kb/{id}/causal/rca",
        "/kb/{id}/neuro/search",
        "/kb/{id}/neuro/compile-rule",
        "/kb/{id}/matrix2d",
        "/kb/{id}/matrix2d/combine",
        "/kb/{id}/crdt/sync",
        "/kb/{id}/events/stream",
    ] {
        assert!(
            spec.get("paths").and_then(|m| m.get(p)).is_some(),
            "OpenAPI missing Stage 9D path {p}"
        );
    }

    // 2. Create fresh workspace
    let (st, _, kb_raw) = send_http(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Stage 9D Lab","preset":"empty"}"#),
    );
    assert_eq!(st, 201, "create kb: {kb_raw}");
    let kb_id = parse_json(&kb_raw)
        .unwrap()
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    // 3. Load rich domain DDL (Temporal + Confidence + Causal + Neuro + AI2DTab)
    let ddl = r#"
Product:CLASS()
Quarter:CLASS()
Status:CLASS()
Alpha:Product
Beta:Product
Q1:Quarter
Q2:Quarter
Active:Status
Archived:Status

Title:LINK(P:&Product, T:[STR])
Sales:LINK(P:{&Product}, Q:{&Quarter}, Rev:[INT])
Margin:LINK(P:&Product, Pct:[INT])
State:LINK(P:{&Product}, S:{&Status})
Alert:LINK(P:{&Product}, Msg:[STR])

RuleHighRev:RULE(Sales(P, Q, R), GT(R, 120) => Alert(P, "STAR_PERFORMER"))
RuleNonNegMargin:RULE(Margin(P, M) => GE(M, 0))
RuleExpireAlert:RULE(ExpiredEv(P) => Alert(P, "EXPIRED_TTL"))

Title(Alpha, "semantic graph knowledge engine")
Title(Beta, "legacy tabular spreadsheet tool")
Sales(Alpha, Q1, 150) @CONF(0.95)
Sales(Beta, Q1, 80) @CONF(0.55)
Margin(Alpha, 30) @CONF(0.90)
Margin(Beta, 10) @CONF(0.50)
State(Alpha, Active) @VALID(100..200)
State(Alpha, Archived) @VALID(201..400)
Alert(Beta, "TempNotice") @TTL(40, 100, "ExpiredEv(Beta)")
"#;
    let load_body = format!(
        r#"{{"ddl":{},"mode":"replace","run_rules":true}}"#,
        abrial_core::json::json_str(ddl)
    );
    let (st, _, load_resp) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/ddl"),
        Some(&load_body),
    );
    assert_eq!(st, 200, "load ddl: {load_resp}");

    // 4. Temporal query at t=150 & past_not_present(150 -> 250) & LTL verification
    let (st, _, tq) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/temporal/query"),
        Some(r#"{"expr":"State(Alpha, S)","at_ts":150}"#),
    );
    assert_eq!(st, 200, "temporal query: {tq}");
    assert!(tq.contains("Active"), "tq: {tq}");

    let (st, _, pnp) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/temporal/query"),
        Some(r#"{"mode":"past_not_present","relation":"State","past_ts":150,"now_ts":250}"#),
    );
    assert_eq!(st, 200, "past_not_present: {pnp}");
    assert!(pnp.contains("Active"), "pnp: {pnp}");

    let (st, _, ltl) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/temporal/ltl"),
        Some(
            r#"{"kind":"IMPLIES_EVENTUALLY","p":"State(Alpha, Active)","q":"State(Alpha, Archived)","timestamps":[100,150,201,300]}"#,
        ),
    );
    assert_eq!(st, 200, "ltl: {ltl}");
    assert!(ltl.contains("\"satisfied\":true"), "ltl: {ltl}");

    // 5. Sweep expired at t=160 fires ExpiredEv(Beta) -> Alert(Beta, "EXPIRED_TTL")
    let (st, _, sw) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/temporal/sweep"),
        Some(r#"{"now_ts":160,"fire_events":true}"#),
    );
    assert_eq!(st, 200, "sweep: {sw}");
    assert!(sw.contains("ExpiredEv(Beta)"), "sweep: {sw}");

    // 6. Fact metadata PUT + Confidence GET
    let (st, _, facts_raw) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/facts?relation=Sales"),
        None,
    );
    assert_eq!(st, 200);
    let facts_json = parse_json(&facts_raw).unwrap();
    let first_fid = facts_json.get("facts").and_then(|v| v.as_array()).unwrap()[0]
        .get("id")
        .and_then(|v| v.as_u64())
        .unwrap();

    let (st, _, meta_res) = send_http(
        srv.addr,
        "PUT",
        &format!("/api/v1/kb/{kb_id}/facts/{first_fid}/meta"),
        Some(
            r#"{"confidence":{"data_quality":0.95,"rule_validity":0.90,"model_agreement":0.92,"data_freshness":0.96,"semantic_coverage":0.91,"source":"erp"}}"#,
        ),
    );
    assert_eq!(st, 200, "set meta: {meta_res}");

    let (st, _, conf_res) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/facts/{first_fid}/confidence"),
        None,
    );
    assert_eq!(st, 200, "get conf: {conf_res}");
    assert!(conf_res.contains("\"APPROVE\""), "conf: {conf_res}");

    // 7. Causal do-calculus intervention + Automated RCA
    let (st, _, do_res) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/causal/intervene"),
        Some(
            r#"{"intervention":"Sales(Beta, Q2, 200)","target_query":"Alert(Beta, M)","is_event":false}"#,
        ),
    );
    assert_eq!(st, 200, "intervene: {do_res}");
    assert!(
        do_res.contains("\"causal_effect_detected\":true"),
        "do: {do_res}"
    );
    assert!(do_res.contains("STAR_PERFORMER"), "do: {do_res}");

    let (st, _, rca_res) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/causal/rca"),
        Some(r#"{"expr":"Alert(Alpha, \"STAR_PERFORMER\")"}"#),
    );
    assert_eq!(st, 200, "rca: {rca_res}");
    assert!(rca_res.contains("Sales"), "rca: {rca_res}");

    // 8. Neuro-Symbolic Search, External Embedding PUT & NL->DDL Rule Compiler
    let (st, _, neuro_res) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/neuro/search"),
        Some(r#"{"query":"semantic knowledge graph","class":"Product","top_k":2}"#),
    );
    assert_eq!(st, 200, "neuro search: {neuro_res}");
    assert!(neuro_res.contains("Alpha"), "neuro: {neuro_res}");

    let (st, _, nl_res) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/neuro/compile-rule"),
        Some(
            r#"{
              "prompt": "Если Margin < 15 то добавить Alert",
              "rule_name": "RuleLowMarginNL",
              "examples": [
                {"label":"low margin","trigger_expr":"Margin(Beta, 5)","expect_query":"Alert(Beta, M)"}
              ],
              "apply": true
            }"#,
        ),
    );
    assert_eq!(st, 200, "nl compile: {nl_res}");
    assert!(nl_res.contains("\"applied\":true"), "nl: {nl_res}");
    assert!(nl_res.contains("\"all_verified\":true"), "nl: {nl_res}");

    // 9. AI2DTab 2D Card-Matrix + Combine Cards
    let (st, _, mat_res) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/matrix2d?row_class=Product&col_class=Quarter&cell_link=Sales"),
        None,
    );
    assert_eq!(st, 200, "matrix2d: {mat_res}");
    let mat_json = parse_json(&mat_res).unwrap();
    let rows = mat_json.get("rows").and_then(|v| v.as_array()).unwrap();
    let oid_a = rows[0].get("object_id").and_then(|v| v.as_u64()).unwrap();
    let oid_b = rows[1].get("object_id").and_then(|v| v.as_u64()).unwrap();

    let (st, _, comb_res) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/matrix2d/combine"),
        Some(&format!(
            r#"{{"object_a":{oid_a},"object_b":{oid_b},"target_name":"Gamma","run_rules":false}}"#
        )),
    );
    assert_eq!(st, 200, "combine: {comb_res}");
    assert!(comb_res.contains("Gamma"), "combine: {comb_res}");

    // 10. Lamport CRDT Sync + State + SSE stream (?once=1)
    let (st, _, sync_res) = send_http(
        srv.addr,
        "POST",
        &format!("/api/v1/kb/{kb_id}/crdt/sync"),
        Some(
            r#"{
              "since_clock": 0,
              "run_rules": true,
              "ops": [
                {"op_id":"browser#1","peer_id":"browser","lamport_clock":1,"kind":"upsert_object","name":"Delta","class_name":"Product"},
                {"op_id":"browser#2","peer_id":"browser","lamport_clock":2,"kind":"assert_fact","expr":"Margin(Delta, -5)"}
              ]
            }"#,
        ),
    );
    assert_eq!(st, 200, "crdt sync: {sync_res}");
    // Upsert Delta succeeds (applied_count=1), negative margin violates RuleNonNegMargin (1 conflict)!
    assert!(sync_res.contains("\"applied_count\":1"), "sync: {sync_res}");
    assert!(sync_res.contains("browser#2"), "sync conflict: {sync_res}");

    let (st, _, crdt_st) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/crdt/state"),
        None,
    );
    assert_eq!(st, 200);
    assert!(crdt_st.contains("browser#1"), "crdt state: {crdt_st}");

    let (st, head, sse_body) = send_http(
        srv.addr,
        "GET",
        &format!("/api/v1/kb/{kb_id}/events/stream?once=1"),
        None,
    );
    assert_eq!(st, 200, "sse: {sse_body}");
    assert!(
        head.to_ascii_lowercase().contains("text/event-stream"),
        "expected text/event-stream header, got:\n{head}"
    );
    assert!(sse_body.contains("event: state"), "sse body: {sse_body}");
    assert!(
        sse_body.contains("\"crdt_clock\":3"),
        "expected Lamport receive clock max(0,2)+1 = 3, got:\n{sse_body}"
    );

    srv.stop();
}
