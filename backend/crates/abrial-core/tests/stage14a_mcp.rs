use abrial_core::{
    build_llm_distill_prompt, handle_mcp_jsonrpc, load_ddl, parse_json, ActorKind, Ed25519Keypair,
    Network, SigningProof, TrustRole,
};

const DEMO_DDL: &str = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
RuleTransfer:RULE(Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
  INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
  INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt))
Alice:Account
Bob:Account
Balance(Alice, 100)
Balance(Bob, 50)
"#;

#[test]
fn mcp_protocol_tools_resources_and_machine_canon_boundary() {
    let mut net = Network::new();
    load_ddl(&mut net, DEMO_DDL, false).expect("load demo ddl");

    // 1. initialize + ping + tools/list + resources/list
    let init_req = parse_json(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
    )
    .unwrap();
    let init_res = handle_mcp_jsonrpc(&mut net, &init_req, 1000);
    assert!(!init_res.mutated);
    let init_str = init_res.response_json.unwrap();
    assert!(init_str.contains("abrial-mcp"));

    let tools_req = parse_json(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
    let tools_str = handle_mcp_jsonrpc(&mut net, &tools_req, 1000)
        .response_json
        .unwrap();
    let tools_json = parse_json(&tools_str).unwrap();
    let tools = tools_json
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .unwrap();
    assert_eq!(tools.len(), 10);

    // 2. abrial_query + abrial_explain_levels + abrial_living_docs
    let q_req = parse_json(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"abrial_query","arguments":{"expr":"Balance(Alice, V)"}}}"#,
    )
    .unwrap();
    let q_out = handle_mcp_jsonrpc(&mut net, &q_req, 1001)
        .response_json
        .unwrap();
    assert!(q_out.contains("\"isError\":false"));
    assert!(q_out.contains("100"));

    let exp_req = parse_json(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"abrial_explain_levels","arguments":{"why_not_expr":"Transfer(Alice, Bob, 500)","is_event":true,"locale":"ru"}}}"#,
    )
    .unwrap();
    let exp_out = handle_mcp_jsonrpc(&mut net, &exp_req, 1002)
        .response_json
        .unwrap();
    assert!(exp_out.contains("REJECTED_ROLLBACK"));

    let doc_req = parse_json(
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"abrial_living_docs","arguments":{"locale":"en","format":"json"}}}"#,
    )
    .unwrap();
    let doc_out = handle_mcp_jsonrpc(&mut net, &doc_req, 1003)
        .response_json
        .unwrap();
    assert!(doc_out.contains("doc_sha256"));

    // 3. Machine-only L1 say + L2 plant (with dry-run score)
    let say_req = parse_json(
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"abrial_dialog4_say","arguments":{"actor_id":"claude_mcp","text":"Alice should also track Charlie with balance 25."}}}"#,
    )
    .unwrap();
    let say_res = handle_mcp_jsonrpc(&mut net, &say_req, 1004);
    assert!(say_res.mutated);
    assert!(say_res.response_json.unwrap().contains("m-0001"));

    let plant_req = parse_json(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"abrial_dialog4_plant","arguments":{"row_label":"Charlie","col_label":"Balance","candidate_ddl":"Charlie:Account\nBalance(Charlie, 25)","source_l1_ids":["m-0001"],"actor_id":"claude_mcp"}}}"#,
    )
    .unwrap();
    let plant_res = handle_mcp_jsonrpc(&mut net, &plant_req, 1005);
    assert!(plant_res.mutated);
    let plant_str = plant_res.response_json.unwrap();
    assert!(plant_str.contains("\"dry_run_ok\":true"));
    assert!(plant_str.contains("\"author_kind\":\"machine\""));

    // 4. Register Machine actor & submit Ed25519 signed Trust Draft via MCP
    let bot_kp = Ed25519Keypair::from_passphrase("claude_mcp", "mcp-secret");
    net.trust_register_actor(
        "claude_mcp",
        "Claude MCP Agent",
        ActorKind::Machine,
        TrustRole::Author,
        &bot_kp.public_key_hex(),
        1005,
        Some(&SigningProof::SeedHex(bot_kp.seed_hex())),
    )
    .expect("register machine actor");

    let draft_req = parse_json(
        r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"abrial_submit_trust_draft","arguments":{"actor_id":"claude_mcp","title":"Add Charlie","ddl":"Charlie:Account\nBalance(Charlie, 25)","passphrase":"mcp-secret"}}}"#,
    )
    .unwrap();
    let draft_res = handle_mcp_jsonrpc(&mut net, &draft_req, 1006);
    assert!(draft_res.mutated);
    assert!(draft_res
        .response_json
        .unwrap()
        .contains("\"status\":\"draft\""));

    // 5. Hard constitutional boundary: MCP caller can NEVER approve Canon!
    let forbidden_req = parse_json(
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"accept_canon","arguments":{"proposal_id":"prop-0001"}}}"#,
    )
    .unwrap();
    let forbidden_res = handle_mcp_jsonrpc(&mut net, &forbidden_req, 1007);
    assert!(!forbidden_res.mutated);
    let f_str = forbidden_res.response_json.unwrap();
    assert!(f_str.contains("MACHINE_CANNOT_APPROVE_CANON"));
    assert!(f_str.contains("\"isError\":true"));

    // 6. Resources read + schema-aware LLM prompt builder
    let res_read = parse_json(
        r#"{"jsonrpc":"2.0","id":10,"method":"resources/read","params":{"uri":"abrial://schema"}}"#,
    )
    .unwrap();
    let res_out = handle_mcp_jsonrpc(&mut net, &res_read, 1008)
        .response_json
        .unwrap();
    assert!(res_out.contains("RuleTransfer"));

    let (sys_prompt, usr_prompt, msg_ids) = build_llm_distill_prompt(&net, None);
    assert!(sys_prompt.contains("Balance:LINK"));
    assert!(usr_prompt.contains("m-0001"));
    assert_eq!(msg_ids, vec!["m-0001".to_string()]);
}
