//! Pilot Stage 0 (night-support pilot, social work): end-to-end over live HTTP.
//! - a request without a key gets 401; `whoami` reports the actor name from the key;
//! - a rules-enforced workspace refuses `run_rules=false`, leaves rule changes and rule-bypassing
//!   operations to an Admin, and keeps the flag across a restart;
//! - `ACTOR(X)` makes "reviewer = authenticated caller" enforceable in a RULE;
//! - every change is attributed in the hash-chained journal;
//! - the drift check over a custom `*Anchor` link marks the affected edge.

use abrial_core::json::json_str;
use abrial_core::{parse_json, JsonValue};
use abrial_server::security::parse_api_keyring;
use abrial_server::{spawn_server, ServerConfig};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const OWNER: &str = "k_owner_stage0";
const AGENT: &str = "k_agent_stage0";
const VIEWER: &str = "k_viewer_stage0";

fn send(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> (u16, JsonValue) {
    let (status, raw) = send_raw(addr, method, path, body, token);
    (status, parse_json(&raw).unwrap_or(JsonValue::Null))
}

fn send_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> (u16, String) {
    let payload = body.unwrap_or("");
    let auth = match token {
        Some(t) => format!("X-API-Key: {t}\r\n"),
        None => String::new(),
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8(raw).expect("UTF-8 response");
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

fn str_at<'a>(v: &'a JsonValue, key: &str) -> &'a str {
    v.get(key).and_then(JsonValue::as_str).unwrap_or("")
}

fn code_of(v: &JsonValue) -> &str {
    v.get("error")
        .and_then(|e| e.get("code"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
}

fn ddl_body(ddl: &str) -> String {
    format!("{{\"ddl\":{}}}", json_str(ddl))
}

fn fact_body(expr: &str) -> String {
    format!("{{\"expr\":{}}}", json_str(expr))
}

fn config(data_dir: Option<PathBuf>, keys: Option<&str>) -> ServerConfig {
    let (auth_tokens, auth_actors) = match keys {
        Some(spec) => {
            let ring = parse_api_keyring(spec).unwrap();
            (ring.roles, ring.actors)
        }
        None => Default::default(),
    };
    ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        load_demos: false,
        roget_path: None,
        data_dir,
        auth_tokens,
        auth_actors,
        ..ServerConfig::default()
    }
}

const PILOT_DDL: &str = r#"
PilotCase:CLASS()
EvidenceKind:CLASS()
Case_N1:PilotCase
Ev_Medical:EvidenceKind
CaseEvidence:LINK(Case:{&PilotCase}, Kind:{&EvidenceKind}, Status:[STR])
LevelDecision:LINK(Case:{&PilotCase}, Level:[STR], Status:[STR], Author:[STR], Reviewer:[STR])
RuleFinalNeedsMedical:RULE(LevelDecision(C, L, "final", A, R), ~CaseEvidence(C, Ev_Medical:EvidenceKind, "human_verified") => NE(C, C))
RuleIndependentReview:RULE(LevelDecision(C, L, S, A, R) => NE(A, R))
RuleReviewerIsCaller:RULE(LevelDecision(C, L, "final", A, R), ACTOR(X), NE(X, R) => NE(C, C))
RuleAuthorIsCaller:RULE(LevelDecision(C, L, "draft", A, R), ACTOR(X), NE(X, A) => NE(C, C))
"#;

const ANCHOR_DDL: &str = r#"
Src:CLASS()
Norm:CLASS()
Doc1:Src
N1:Norm
N2:Norm
Mentions:LINK(Mat:{&Src}, Norm:{&Norm}, Line:[STR], Status:[STR])
NormAnchor:LINK(Mat:{&Src}, Norm:{&Norm}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
Mentions(Doc1, N1, "line-1", "human_verified")
Mentions(Doc1, N2, "line-12", "human_verified")
NormAnchor(Doc1, N1, "docs/a.md", "line-1", "v1", "AAA111")
NormAnchor(Doc1, N2, "docs/a.md", "line-12", "v1", "BBB222")
"#;

#[test]
fn pilot_stage0_auth_actor_policy_journal_and_drift() {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let data_dir = std::env::temp_dir().join(format!("abrial_pilot_stage0_{ts}"));
    std::fs::create_dir_all(&data_dir).unwrap();
    let keys = format!("{OWNER}:admin:@pilot_owner,{AGENT}:editor:@claude_agent,{VIEWER}:viewer");
    let srv = spawn_server(config(Some(data_dir.clone()), Some(&keys))).expect("spawn server");
    let a = srv.addr;

    // 1. No key → 401; health stays public.
    assert_eq!(send(a, "GET", "/api/v1/kb", None, None).0, 401);
    assert_eq!(send(a, "GET", "/api/v1/health", None, None).0, 200);

    // 2. whoami reports the actor name from the key; unnamed keys get a non-secret name.
    let (st, who) = send(a, "GET", "/api/v1/auth/whoami", None, Some(AGENT));
    assert_eq!(st, 200);
    assert_eq!(str_at(&who, "actor"), "claude_agent");
    assert_eq!(str_at(&who, "role"), "editor");
    let (_, who_view) = send(a, "GET", "/api/v1/auth/whoami", None, Some(VIEWER));
    assert!(str_at(&who_view, "actor").starts_with("key-"));
    assert!(!str_at(&who_view, "actor").contains(VIEWER));

    // 3. Owner creates a rules-enforced workspace and loads schema + rules (Admin may add rules).
    let (st, kb) = send(
        a,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Pilot Stage0","rules_enforced":true}"#),
        Some(OWNER),
    );
    assert_eq!(st, 201, "{kb:?}");
    assert_eq!(
        kb.get("rules_enforced").and_then(JsonValue::as_bool),
        Some(true)
    );
    let id = str_at(&kb, "id").to_string();
    let kbp = format!("/api/v1/kb/{id}");
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/ddl"),
        Some(&ddl_body(PILOT_DDL)),
        Some(OWNER),
    );
    assert_eq!(st, 200, "{r:?}");

    // 4. Editor: no rule bypass, no rule changes, no rule-bypassing operations.
    let bypass = format!(
        "{{\"ddl\":{},\"run_rules\":false}}",
        json_str(r#"CaseEvidence(Case_N1, Ev_Medical, "human_verified")"#)
    );
    let (st, r) = send(a, "POST", &format!("{kbp}/ddl"), Some(&bypass), Some(AGENT));
    assert_eq!(st, 409, "{r:?}");
    assert_eq!(code_of(&r), "RULES_ENFORCED");
    let (st, r) = send(
        a,
        "PATCH",
        &format!("{kbp}/rules/RuleReviewerIsCaller"),
        Some(r#"{"enabled":false}"#),
        Some(AGENT),
    );
    assert_eq!(st, 403, "{r:?}");
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/ddl"),
        Some(&ddl_body(
            "RuleSneaky:RULE(LevelDecision(C, L, S, A, R) => NE(C, C))",
        )),
        Some(AGENT),
    );
    assert_eq!(st, 403, "{r:?}");
    assert_eq!(code_of(&r), "RULE_CHANGE_REQUIRES_ADMIN");
    // Admin may switch a rule off and on again.
    for enabled in ["false", "true"] {
        let (st, r) = send(
            a,
            "PATCH",
            &format!("{kbp}/rules/RuleReviewerIsCaller"),
            Some(&format!("{{\"enabled\":{enabled}}}")),
            Some(OWNER),
        );
        assert_eq!(st, 200, "{r:?}");
    }

    // 5. Rule-checked writes by the agent: evidence and its own draft.
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/facts"),
        Some(&fact_body(
            r#"CaseEvidence(Case_N1, Ev_Medical, "human_verified")"#,
        )),
        Some(AGENT),
    );
    assert_eq!(st, 201, "{r:?}");
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/facts"),
        Some(&fact_body(
            r#"LevelDecision(Case_N1, "L2", "draft", "claude_agent", "pilot_owner")"#,
        )),
        Some(AGENT),
    );
    assert_eq!(st, 201, "{r:?}");
    // A draft authored in someone else's name is rolled back.
    let (st, _) = send(
        a,
        "POST",
        &format!("{kbp}/facts"),
        Some(&fact_body(
            r#"LevelDecision(Case_N1, "L3", "draft", "pilot_owner", "x")"#,
        )),
        Some(AGENT),
    );
    assert_eq!(st, 409);
    // Editing a value in place runs through the rules too (`update_value_tx`), but it is not on the
    // Editor whitelist of an enforced workspace: a rule-valid edit (level L2 -> L4) still needs an Admin.
    let (_, facts) = send(
        a,
        "GET",
        &format!("{kbp}/facts?relation=LevelDecision"),
        None,
        Some(AGENT),
    );
    let level_oid = facts.get("facts").and_then(JsonValue::as_array).unwrap()[0]
        .get("args")
        .and_then(JsonValue::as_array)
        .unwrap()[1]
        .get("object_id")
        .and_then(JsonValue::as_f64)
        .unwrap() as u64;
    let (st, r) = send(
        a,
        "PATCH",
        &format!("{kbp}/objects/{level_oid}"),
        Some(r#"{"value":"L4"}"#),
        Some(AGENT),
    );
    assert_eq!(st, 403, "{r:?}");
    assert_eq!(code_of(&r), "OP_REQUIRES_ADMIN");
    // Fact annotations are written outside the rule transaction: admin only.
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/ddl"),
        Some(&ddl_body(
            r#"CaseEvidence(Case_N1, Ev_Medical, "human_verified") @TTL(1, "Expired(Case_N1)")"#,
        )),
        Some(AGENT),
    );
    assert_eq!(st, 403, "{r:?}");
    assert_eq!(code_of(&r), "FACT_METADATA_REQUIRES_ADMIN");
    // UKIF can replace the whole network and carries metadata: admin only.
    let (st, ukif_raw) = send_raw(a, "GET", &format!("{kbp}/ukif"), None, Some(AGENT));
    assert_eq!(st, 200);
    let ukif_body = format!(
        "{{\"ukif\":{},\"run_rules\":true,\"mode\":\"replace\"}}",
        json_str(&ukif_raw)
    );
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/ukif"),
        Some(&ukif_body),
        Some(AGENT),
    );
    assert_eq!(st, 403, "{r:?}");
    assert_eq!(code_of(&r), "OP_REQUIRES_ADMIN");

    // 6. Final decision: the reviewer must be the authenticated caller.
    let final_expr = r#"LevelDecision(Case_N1, "L2", "final", "claude_agent", "pilot_owner")"#;
    let (st, _) = send(
        a,
        "POST",
        &format!("{kbp}/facts"),
        Some(&fact_body(final_expr)),
        Some(AGENT),
    );
    assert_eq!(
        st, 409,
        "agent cannot sign a final decision in the owner's name"
    );
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/facts"),
        Some(&fact_body(final_expr)),
        Some(OWNER),
    );
    assert_eq!(st, 201, "{r:?}");

    // 7. Retracting the verified evidence behind the final decision is rolled back.
    let (_, ev) = send(
        a,
        "GET",
        &format!("{kbp}/facts?relation=CaseEvidence"),
        None,
        Some(OWNER),
    );
    let ev_id = ev.get("facts").and_then(JsonValue::as_array).unwrap()[0]
        .get("id")
        .and_then(JsonValue::as_f64)
        .unwrap() as u64;
    let (st, r) = send(
        a,
        "DELETE",
        &format!("{kbp}/facts/{ev_id}"),
        None,
        Some(OWNER),
    );
    assert_eq!(st, 409, "{r:?}");

    // 8. Journal: attributed entries, hash chain still valid.
    let (_, hist) = send(
        a,
        "GET",
        &format!("{kbp}/history?limit=50"),
        None,
        Some(VIEWER),
    );
    let entries = hist.get("entries").and_then(JsonValue::as_array).unwrap();
    assert_eq!(str_at(&entries[0], "auth_actor"), "pilot_owner");
    assert_eq!(str_at(&entries[0], "auth_role"), "admin");
    assert!(entries
        .iter()
        .any(|e| str_at(e, "auth_actor") == "claude_agent" && str_at(e, "op") == "assert_fact"));
    assert!(entries
        .iter()
        .any(|e| str_at(e, "op") == "policy_update" && str_at(e, "auth_actor") == "pilot_owner"));
    let (st, chain) = send(
        a,
        "GET",
        &format!("{kbp}/provenance/verify"),
        None,
        Some(VIEWER),
    );
    assert_eq!(st, 200);
    assert_eq!(
        chain.get("valid").and_then(JsonValue::as_bool),
        Some(true),
        "{chain:?}"
    );

    // 9. Drift over a custom `NormAnchor`: owner adds the evidence layer, agent reports a changed hash.
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/ddl"),
        Some(&ddl_body(ANCHOR_DDL)),
        Some(OWNER),
    );
    assert_eq!(st, 200, "{r:?}");
    let drift = r#"{"row_class":"Src","col_class":"Norm","file":"docs/a.md","anchors":{"line-1":"CHANGED999","line-12":"bbb222"},"mark_stale":true}"#;
    let rebaseline = r#"{"row_class":"Src","col_class":"Norm","file":"docs/a.md","anchors":{"line-1":"CHANGED999"},"mark_stale":true,"update_hashes":true}"#;
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/matrix-graph/drift"),
        Some(rebaseline),
        Some(AGENT),
    );
    assert_eq!(
        st, 403,
        "re-baselining hides drift, so it is not an Editor operation: {r:?}"
    );
    assert_eq!(code_of(&r), "OP_REQUIRES_ADMIN");
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/matrix-graph/impact"),
        Some(
            r#"{"row_class":"Src","col_class":"Norm","file":"docs/a.md","anchor":"line-1","new_hash":"X","mark_stale":true}"#,
        ),
        Some(AGENT),
    );
    assert_eq!(st, 403, "{r:?}");
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/matrix-graph/drift"),
        Some(drift),
        Some(AGENT),
    );
    assert_eq!(st, 200, "{r:?}");
    let rep = r.get("report").unwrap();
    assert_eq!(
        rep.get("changed")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        1,
        "{rep:?}"
    );
    assert_eq!(
        rep.get("affected_direct_ids")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        1,
        "{rep:?}"
    );
    assert!(
        rep.get("marked_stale_count")
            .and_then(JsonValue::as_f64)
            .unwrap()
            >= 1.0
    );
    assert_eq!(
        rep.get("rebaselined")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        0,
        "{rep:?}"
    );
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/matrix-graph/drift"),
        Some(rebaseline),
        Some(OWNER),
    );
    assert_eq!(st, 200, "{r:?}");
    assert_eq!(
        r.get("report")
            .and_then(|x| x.get("rebaselined"))
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        1,
        "{r:?}"
    );

    // 10. Policy: Editor cannot change it; Admin can switch it off and back on.
    let (st, _) = send(
        a,
        "POST",
        &format!("{kbp}/policy"),
        Some(r#"{"rules_enforced":false}"#),
        Some(AGENT),
    );
    assert_eq!(st, 403);
    let (st, r) = send(
        a,
        "POST",
        &format!("{kbp}/policy"),
        Some(r#"{"rules_enforced":false}"#),
        Some(OWNER),
    );
    assert_eq!(st, 200, "{r:?}");
    let (st, r) = send(a, "POST", &format!("{kbp}/ddl"), Some(&bypass), Some(AGENT));
    assert_eq!(
        st, 200,
        "without the policy the old behaviour returns: {r:?}"
    );
    let (st, _) = send(
        a,
        "POST",
        &format!("{kbp}/policy"),
        Some(r#"{"rules_enforced":true}"#),
        Some(OWNER),
    );
    assert_eq!(st, 200);

    // 11. The flag survives a restart (workspace manifest).
    srv.stop();
    let srv2 = spawn_server(config(Some(data_dir.clone()), Some(&keys))).expect("restart server");
    let (st, kb2) = send(
        srv2.addr,
        "GET",
        &format!("/api/v1/kb/{id}"),
        None,
        Some(VIEWER),
    );
    assert_eq!(st, 200);
    assert_eq!(
        kb2.get("rules_enforced").and_then(JsonValue::as_bool),
        Some(true)
    );
    srv2.stop();

    // 12. Restarted without keys (e.g. `.env.pilot` forgotten): the enforced workspace stays
    // readable, but nobody can write to it or delete it.
    let srv3 = spawn_server(config(Some(data_dir.clone()), None)).expect("restart without keys");
    let (st, _) = send(srv3.addr, "GET", &format!("/api/v1/kb/{id}"), None, None);
    assert_eq!(st, 200);
    let (st, r) = send(
        srv3.addr,
        "POST",
        &format!("/api/v1/kb/{id}/facts"),
        Some(&fact_body(
            r#"CaseEvidence(Case_N1, Ev_Medical, "requested")"#,
        )),
        None,
    );
    assert_eq!(st, 401, "{r:?}");
    assert_eq!(code_of(&r), "ACTOR_REQUIRED");
    let (st, r) = send(srv3.addr, "DELETE", &format!("/api/v1/kb/{id}"), None, None);
    assert_eq!(st, 401, "{r:?}");
    let (st, _) = send(srv3.addr, "GET", &format!("/api/v1/kb/{id}"), None, None);
    assert_eq!(st, 200, "the workspace is still there");
    srv3.stop();
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn pilot_stage0_without_keys_enforced_workspaces_are_not_available() {
    let srv = spawn_server(config(None, None)).expect("spawn server");
    let (st, who) = send(srv.addr, "GET", "/api/v1/auth/whoami", None, None);
    assert_eq!(st, 200);
    assert_eq!(
        who.get("authenticated").and_then(JsonValue::as_bool),
        Some(false)
    );
    let (st, r) = send(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"No Auth","rules_enforced":true}"#),
        None,
    );
    assert_eq!(st, 401, "{r:?}");
    assert_eq!(code_of(&r), "ACTOR_REQUIRED");
    // Ordinary workspaces keep working exactly as before.
    let (st, _) = send(
        srv.addr,
        "POST",
        "/api/v1/kb",
        Some(r#"{"name":"Plain"}"#),
        None,
    );
    assert_eq!(st, 201);
    srv.stop();
}
