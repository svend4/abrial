use abrial_core::parse_json;
use abrial_server::http::{HttpRequest, HttpResponse};
use abrial_server::router::handle_request;
use abrial_server::state::WorkspaceManager;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_data_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "abrial_stage9b_{tag}_{}_{}",
        std::process::id(),
        nanos
    ))
}

fn req(
    method: &str,
    path: &str,
    query: &[(&str, &str)],
    headers: &[(&str, &str)],
    body: &str,
) -> HttpRequest {
    let mut q = BTreeMap::new();
    for (k, v) in query {
        q.insert((*k).to_string(), (*v).to_string());
    }
    let mut h = BTreeMap::new();
    for (k, v) in headers {
        h.insert((*k).to_ascii_lowercase(), (*v).to_string());
    }
    HttpRequest {
        method: method.to_string(),
        path: path.to_string(),
        query: q,
        headers: h,
        body: body.as_bytes().to_vec(),
    }
}

fn body_text(resp: &HttpResponse) -> String {
    String::from_utf8_lossy(&resp.body).into_owned()
}

#[test]
fn stage9b_rest_endpoints_branches_merge_and_hash_chain_persistence() {
    let data_dir = temp_data_dir("api");
    let mgr = WorkspaceManager::with_persistence(true, None, Some(data_dir.clone())).unwrap();
    let state = Arc::new(RwLock::new(mgr));

    // 1. Load embedded TEST + contract rule into `banking`
    let add_test_ddl = r#"
TestOkTransfer:TEST(
  EVENT(Transfer(Alice, Bob, 20)),
  EXPECT(Balance(Alice, 80)),
  EXPECT(Balance(Bob, 70))
)
TestOverdraft:TEST(
  EVENT(Transfer(Alice, Bob, 500)),
  EXPECT_ROLLBACK
)
"#;
    let resp = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/ddl",
            &[],
            &[],
            &format!(
                "{{\"ddl\":{},\"run_rules\":false}}",
                abrial_core::json::json_str(add_test_ddl)
            ),
        ),
        &state,
        None,
    );
    assert_eq!(resp.status, 200, "body: {}", body_text(&resp));

    // 2. POST /tests/run
    let resp = handle_request(
        &req("POST", "/api/v1/kb/banking/tests/run", &[], &[], "{}"),
        &state,
        None,
    );
    let txt = body_text(&resp);
    assert_eq!(resp.status, 200, "body: {txt}");
    let tv = parse_json(&txt).unwrap();
    assert_eq!(tv.get("total").and_then(|v| v.as_u64()), Some(2));
    assert_eq!(tv.get("passed").and_then(|v| v.as_u64()), Some(2));

    // 3. PATCH /rules/RuleTransfer (priority + enabled)
    let resp = handle_request(
        &req(
            "PATCH",
            "/api/v1/kb/banking/rules/RuleTransfer",
            &[],
            &[],
            r#"{"priority":42,"enabled":true}"#,
        ),
        &state,
        None,
    );
    let txt = body_text(&resp);
    assert_eq!(resp.status, 200, "body: {txt}");
    let rv = parse_json(&txt).unwrap();
    assert_eq!(
        rv.get("rule")
            .and_then(|r| r.get("priority"))
            .and_then(|v| v.as_i64()),
        Some(42)
    );

    // 4. GET /analysis?impact=Balance
    let resp = handle_request(
        &req(
            "GET",
            "/api/v1/kb/banking/analysis",
            &[("impact", "Balance")],
            &[],
            "",
        ),
        &state,
        None,
    );
    let txt = body_text(&resp);
    assert_eq!(resp.status, 200, "body: {txt}");
    let av = parse_json(&txt).unwrap();
    assert_eq!(av.get("stratified").and_then(|v| v.as_bool()), Some(true));
    assert!(av
        .get("impact")
        .and_then(|i| i.get("direct_rules"))
        .and_then(|r| r.as_array())
        .is_some_and(|arr| !arr.is_empty()));

    // 5. POST /explain with analyze=true on `family`
    let resp = handle_request(
        &req(
            "POST",
            "/api/v1/kb/family/explain",
            &[],
            &[],
            r#"{"expr":"Брат(Анна, B)","analyze":true}"#,
        ),
        &state,
        None,
    );
    let txt = body_text(&resp);
    assert_eq!(resp.status, 200, "body: {txt}");
    let ev = parse_json(&txt).unwrap();
    assert_eq!(
        ev.get("relation_type").and_then(|v| v.as_str()),
        Some("VIRT")
    );
    assert_eq!(ev.get("actual_rows").and_then(|v| v.as_u64()), Some(2));

    // 6. POST /why-not on `banking` overdraft
    let resp = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/why-not",
            &[],
            &[],
            r#"{"expr":"Transfer(Alice, Bob, 500)","is_event":true}"#,
        ),
        &state,
        None,
    );
    let txt = body_text(&resp);
    assert_eq!(resp.status, 200, "body: {txt}");
    let wn = parse_json(&txt).unwrap();
    assert_eq!(wn.get("succeeded").and_then(|v| v.as_bool()), Some(false));
    let sugs = wn.get("suggestions").and_then(|v| v.as_array()).unwrap();
    assert!(sugs.iter().any(|s| {
        s.get("verified").and_then(|v| v.as_bool()) == Some(true)
            && s.get("candidate_expr").and_then(|v| v.as_str()) == Some("Transfer(Alice, Bob, 100)")
    }));

    // 7. Execute a valid Transfer event & inspect GET /facts/{fid}/why
    let resp = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/events",
            &[],
            &[],
            r#"{"expr":"Transfer(Alice, Bob, 30)"}"#,
        ),
        &state,
        None,
    );
    assert_eq!(resp.status, 200, "body: {}", body_text(&resp));
    let facts_resp = handle_request(
        &req(
            "GET",
            "/api/v1/kb/banking/facts",
            &[("relation", "Balance")],
            &[],
            "",
        ),
        &state,
        None,
    );
    let fv = parse_json(&body_text(&facts_resp)).unwrap();
    let alice_fid = fv
        .get("facts")
        .and_then(|f| f.as_array())
        .unwrap()
        .iter()
        .find(|f| {
            f.get("args")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.get("display"))
                .and_then(|s| s.as_str())
                == Some("Alice")
        })
        .unwrap()
        .get("id")
        .and_then(|v| v.as_u64())
        .unwrap();

    let why_resp = handle_request(
        &req(
            "GET",
            &format!("/api/v1/kb/banking/facts/{alice_fid}/why"),
            &[],
            &[],
            "",
        ),
        &state,
        None,
    );
    let why_txt = body_text(&why_resp);
    assert_eq!(why_resp.status, 200, "body: {why_txt}");
    let wv = parse_json(&why_txt).unwrap();
    assert_eq!(wv.get("origin").and_then(|v| v.as_str()), Some("rule_tx"));
    assert_eq!(
        wv.get("provenance")
            .and_then(|p| p.get("derived_by_rule"))
            .and_then(|v| v.as_str()),
        Some("RuleTransfer")
    );

    // 8. GET /provenance/verify -> valid SHA-256 hash chain!
    let prov_resp = handle_request(
        &req("GET", "/api/v1/kb/banking/provenance/verify", &[], &[], ""),
        &state,
        None,
    );
    let prov_txt = body_text(&prov_resp);
    assert_eq!(prov_resp.status, 200, "body: {prov_txt}");
    let pv = parse_json(&prov_txt).unwrap();
    assert_eq!(pv.get("valid").and_then(|v| v.as_bool()), Some(true));
    assert!(
        pv.get("checked_entries")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            >= 3
    );

    // 9. Branching, checkout, divergence, strict 409 UniqSlotConflict, and `theirs` merge!
    let br_create = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/branches",
            &[],
            &[],
            r#"{"name":"whatif"}"#,
        ),
        &state,
        None,
    );
    assert_eq!(br_create.status, 201, "body: {}", body_text(&br_create));

    // Checkout `whatif`, modify Charlie balance to 99
    let co = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/branches/whatif/checkout",
            &[],
            &[],
            "{}",
        ),
        &state,
        None,
    );
    assert_eq!(co.status, 200, "body: {}", body_text(&co));
    let m1 = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/facts",
            &[],
            &[],
            r#"{"expr":"Balance(Charlie, 99)"}"#,
        ),
        &state,
        None,
    );
    assert_eq!(m1.status, 201, "body: {}", body_text(&m1));

    // Switch back to `main`, modify Charlie balance to 11 (creates UNIQ slot conflict!)
    let co_main = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/branches/main/checkout",
            &[],
            &[],
            "{}",
        ),
        &state,
        None,
    );
    assert_eq!(co_main.status, 200, "body: {}", body_text(&co_main));
    let m2 = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/facts",
            &[],
            &[],
            r#"{"expr":"Balance(Charlie, 11)"}"#,
        ),
        &state,
        None,
    );
    assert_eq!(m2.status, 201, "body: {}", body_text(&m2));

    // Strict merge must return 409 Conflict with UniqSlotConflict!
    let strict_merge = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/branches/merge",
            &[],
            &[],
            r#"{"source":"whatif","strategy":"strict","dry_run":false}"#,
        ),
        &state,
        None,
    );
    let sm_txt = body_text(&strict_merge);
    assert_eq!(strict_merge.status, 409, "body: {sm_txt}");
    assert!(sm_txt.contains("UniqSlotConflict"));

    // Resolve with `theirs` -> succeeds (200) and Charlie becomes 99!
    let theirs_merge = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/branches/merge",
            &[],
            &[],
            r#"{"source":"whatif","strategy":"theirs","dry_run":false}"#,
        ),
        &state,
        None,
    );
    assert_eq!(
        theirs_merge.status,
        200,
        "body: {}",
        body_text(&theirs_merge)
    );
    let q_ch = handle_request(
        &req(
            "POST",
            "/api/v1/kb/banking/query",
            &[],
            &[],
            r#"{"expr":"Balance(Charlie, V)","trace":false}"#,
        ),
        &state,
        None,
    );
    let q_txt = body_text(&q_ch);
    assert!(q_txt.contains("\"99\""), "query: {q_txt}");

    // 10. Persistence across restart: branches + hash chain survive reload, and tampering breaks verify!
    drop(state);
    let reloaded = WorkspaceManager::with_persistence(false, None, Some(data_dir.clone())).unwrap();
    let rstate = Arc::new(RwLock::new(reloaded));
    let br_list = handle_request(
        &req("GET", "/api/v1/kb/banking/branches", &[], &[], ""),
        &rstate,
        None,
    );
    let br_txt = body_text(&br_list);
    assert_eq!(br_list.status, 200);
    assert!(br_txt.contains("\"whatif\""));
    assert!(br_txt.contains("\"main\""));

    let pv2 = handle_request(
        &req("GET", "/api/v1/kb/banking/provenance/verify", &[], &[], ""),
        &rstate,
        None,
    );
    let pv2_txt = body_text(&pv2);
    assert!(pv2_txt.contains("\"valid\":true"), "body: {pv2_txt}");

    // Tamper with `journal.jsonl` and reload -> `provenance/verify` MUST detect broken chain!
    drop(rstate);
    let jpath = data_dir.join("banking").join("journal.jsonl");
    let raw_j = fs::read_to_string(&jpath).unwrap();
    let tampered = raw_j.replacen("Created workspace", "TAMPERED workspace", 1);
    fs::write(&jpath, tampered).unwrap();

    let tampered_mgr =
        WorkspaceManager::with_persistence(false, None, Some(data_dir.clone())).unwrap();
    let tstate = Arc::new(RwLock::new(tampered_mgr));
    let pv_bad = handle_request(
        &req("GET", "/api/v1/kb/banking/provenance/verify", &[], &[], ""),
        &tstate,
        None,
    );
    let pv_bad_txt = body_text(&pv_bad);
    assert!(
        pv_bad_txt.contains("\"valid\":false"),
        "expected tampered chain detection, got: {pv_bad_txt}"
    );

    let _ = fs::remove_dir_all(&data_dir);
}
