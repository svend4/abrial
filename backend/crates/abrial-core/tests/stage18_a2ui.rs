use abrial_core::{
    a2ui_catalogs_to_json, a2ui_surface_bundle_to_json, a2ui_validation_report_to_json,
    builtin_a2ui_catalogs, builtin_cartridge_catalog, handle_mcp_jsonrpc, parse_json,
    redact_data_model_for_agent, validate_a2ui_stream, verify_signature_hex, A2uiCallerKind,
    Ed25519Keypair, Network, A2UI_MIME_TYPE, A2UI_PROTOCOL_VERSION,
};

#[test]
fn stage18_a2ui_v1_catalogs_surfaces_security_guard_and_bidirectional_rpc() {
    // 1. Multi-catalog registry declares protocolVersion "1.0" and application/a2ui+json
    let catalogs = builtin_a2ui_catalogs();
    assert_eq!(catalogs.len(), 2);
    assert_eq!(catalogs[0].catalog_id, "a2ui.basic");
    assert_eq!(catalogs[1].catalog_id, "abrial.semantic");
    let cat_json = a2ui_catalogs_to_json(&catalogs);
    assert!(cat_json.contains(A2UI_PROTOCOL_VERSION));
    assert!(cat_json.contains(A2UI_MIME_TYPE));
    assert!(parse_json(&cat_json).is_ok());

    // 2. Install formal-paper-audit cartridge & generate all 4 multi-catalog surfaces with Ed25519 seal
    let mut net = Network::new();
    let formal_pack = builtin_cartridge_catalog()
        .into_iter()
        .find(|c| c.cartridge_id == "formal-paper-audit")
        .unwrap();
    net.install_cartridge_pack(&formal_pack, true)
        .expect("install formal-paper-audit");

    let kp = Ed25519Keypair::from_passphrase("abrial_kernel", "a2ui-seal-secret");
    for preset in ["overview", "l2_review", "formal_audit", "entity_form"] {
        let bundle = net
            .generate_a2ui_surface(
                preset,
                "paper_ws",
                Some("PaperClaim"),
                Some("abrial_kernel".to_string()),
                Some(&kp.seed_hex()),
            )
            .expect("generate a2ui surface");
        assert_eq!(bundle.protocol_version, "1.0");
        assert_eq!(bundle.mime_type, "application/a2ui+json");
        assert_eq!(bundle.catalogs.len(), 2);
        assert!(parse_json(&a2ui_surface_bundle_to_json(&bundle)).is_ok());

        // Verify anti-impersonation Ed25519 signature over surface_sha256
        verify_signature_hex(
            bundle.signer_pubkey_hex.as_deref().unwrap(),
            bundle.surface_sha256.as_bytes(),
            bundle.signature_hex.as_deref().unwrap(),
        )
        .expect("Ed25519 A2UI surface seal must verify");

        // Every generated surface must pass strict A2UI 1.0 stream validation!
        let msgs_val = parse_json(&bundle.messages_json).expect("valid messages JSON");
        let vrep = validate_a2ui_stream(&msgs_val, A2uiCallerKind::Renderer);
        assert!(
            vrep.valid,
            "preset {preset} failed A2UI 1.0 validation: {:?}",
            vrep.issues
        );
        assert!(parse_json(&a2ui_validation_report_to_json(&vrep)).is_ok());

        // Host-side data binding redaction: secrets NEVER appear in redactedAgentDataModel
        assert!(
            !bundle
                .redacted_agent_data_model_json
                .contains("host-only-never-sent-to-llm"),
            "secret leaked into redacted agent view for {preset}"
        );
    }

    // 3. Explicit redaction unit check
    let raw_dm = parse_json(
        r#"{"public":"ok","secrets":{"signing_passphrase":"top-secret","nested":"hidden"},"api_key":"sk-123"}"#,
    )
    .unwrap();
    let red = redact_data_model_for_agent(&raw_dm);
    assert_eq!(
        red.get("secrets").and_then(|v| v.as_str()),
        Some("[REDACTED_HOST_ONLY]")
    );
    assert_eq!(
        red.get("api_key").and_then(|v| v.as_str()),
        Some("[REDACTED_HOST_ONLY]")
    );
    assert_eq!(red.get("public").and_then(|v| v.as_str()), Some("ok"));

    // 4. Security validation rejects:
    //    - legacy v0.9 messages
    //    - unregistered/XSS components
    //    - updateDataModel missing v1.0 required `value`
    //    - autonomous agent calling `rendererOnly` / `requiresUserActivation` functions (`openUrl`, `abrial.acceptL3Canon`)
    let bad_stream = parse_json(
        r#"[
          {"version":"0.9","createSurface":{"surfaceId":"s1","catalogIds":["a2ui.basic"]}},
          {"version":"1.0","updateComponents":{"surfaceId":"s1","components":[{"id":"x","component":"RawHtmlEval","@catalogId":"a2ui.basic","properties":{"html":"<script>alert(1)</script>"}}]}},
          {"version":"1.0","updateDataModel":{"surfaceId":"s1","path":"/x"}},
          {"version":"1.0","callRendererFunction":{"surfaceId":"s1","callId":"c1","name":"openUrl","arguments":{"url":"https://evil.example"}}},
          {"version":"1.0","callRendererFunction":{"surfaceId":"s1","callId":"c2","name":"abrial.acceptL3Canon","arguments":{"cell_id":"c-0001"}}}
        ]"#,
    )
    .unwrap();
    let bad_rep = validate_a2ui_stream(&bad_stream, A2uiCallerKind::Agent);
    assert!(!bad_rep.valid);
    assert_eq!(bad_rep.blocked_function_calls, 2);
    assert!(bad_rep
        .issues
        .iter()
        .any(|i| i.code == "LEGACY_PROTOCOL_VERSION"));
    assert!(bad_rep
        .issues
        .iter()
        .any(|i| i.code == "UNREGISTERED_COMPONENT"));
    assert!(bad_rep.issues.iter().any(|i| i.code == "UNSAFE_CODE_IN_UI"));
    assert!(bad_rep
        .issues
        .iter()
        .any(|i| i.code == "MISSING_DATA_MODEL_VALUE"));
    assert!(bad_rep
        .issues
        .iter()
        .any(|i| i.code == "INVALID_FUNCTION_CALL"));

    // 5. Bidirectional RPC:
    //    5a) Agent attempting `abrial.acceptL3Canon` or `abrial.recordHumanFaithfulness` -> INVALID_FUNCTION_CALL!
    let agent_attack = parse_json(
        r#"{"version":"1.0","callRendererFunction":{"surfaceId":"s1","callId":"atk-1","name":"abrial.acceptL3Canon","arguments":{"cell_id":"c-0001"}}}"#,
    )
    .unwrap();
    let atk_res = net.dispatch_a2ui_rpc("paper_ws", 1, A2uiCallerKind::Agent, &agent_attack, 1000);
    assert!(!atk_res.ok);
    assert_eq!(atk_res.error_code.as_deref(), Some("INVALID_FUNCTION_CALL"));

    //    5b) Renderer without `userActivated: true` calling `recordHumanFaithfulness` -> INVALID_FUNCTION_CALL!
    let no_gesture = parse_json(
        r#"{"version":"1.0","callAgentFunction":{"surfaceId":"s1","callId":"ng-1","name":"abrial.recordHumanFaithfulness","userActivated":false,"arguments":{"claim_id":"Claim_X","author_id":"bot","auditor_id":"human","verdict":"aligned_human_verified"}}}"#,
    )
    .unwrap();
    let ng_res = net.dispatch_a2ui_rpc("paper_ws", 1, A2uiCallerKind::Renderer, &no_gesture, 1001);
    assert!(!ng_res.ok);
    assert_eq!(ng_res.error_code.as_deref(), Some("INVALID_FUNCTION_CALL"));

    //    5c) Live bidirectional `callAgentFunction`: `abrial.validateFaithfulness` catches author == auditor on the spot!
    let val_same = parse_json(
        r#"{"version":"1.0","callAgentFunction":{"surfaceId":"s1","callId":"val-1","name":"abrial.validateFaithfulness","arguments":{"claim_id":"Claim_1","author_id":"same","auditor_id":"same","verdict":"aligned_human_verified"}}}"#,
    )
    .unwrap();
    let val_res = net.dispatch_a2ui_rpc("paper_ws", 1, A2uiCallerKind::Renderer, &val_same, 1002);
    assert!(val_res.ok);
    assert!(val_res
        .response_envelope_json
        .contains("RuleFormalIndepAuditor VIOLATION"));

    //    5d) Live bidirectional `abrial.queryKb` & `abrial.dryRunFact` & `abrial.plantL2Draft`
    let q_call = parse_json(
        r#"{"version":"1.0","callAgentFunction":{"surfaceId":"s1","callId":"q-1","name":"abrial.queryKb","arguments":{"expr":"PaperDependsOn(A, B)","open_scan":true}}}"#,
    )
    .unwrap();
    let q_res = net.dispatch_a2ui_rpc("paper_ws", 1, A2uiCallerKind::Renderer, &q_call, 1003);
    assert!(q_res.ok);
    assert!(q_res
        .response_envelope_json
        .contains("Theorem_MainConvergence"));

    let dry_bad = parse_json(
        r#"{"version":"1.0","callAgentFunction":{"surfaceId":"s1","callId":"d-1","name":"abrial.dryRunFact","arguments":{"ddl":"FormalFaithfulness(Claim_MainConvergence, \"p.pdf\", \"s1\", \"same\", \"same\", \"aligned_human_verified\", \"bad\")"}}}"#,
    )
    .unwrap();
    let dry_res = net.dispatch_a2ui_rpc("paper_ws", 1, A2uiCallerKind::Renderer, &dry_bad, 1004);
    assert!(dry_res.ok);
    assert!(dry_res.response_envelope_json.contains("ROLLED BACK"));

    //    5e) Human-activated `abrial.recordHumanFaithfulness` mutates KB cleanly!
    let human_commit = parse_json(
        r#"{"version":"1.0","callAgentFunction":{"surfaceId":"s1","callId":"h-1","name":"abrial.recordHumanFaithfulness","userActivated":true,"arguments":{"claim_id":"Claim_A2UI","source_file":"paper.pdf","source_anchor":"sec-6","author_id":"ai_bot","auditor_id":"human_elena","verdict":"oversimplified","note":"Verified via A2UI 1.0"}}}"#,
    )
    .unwrap();
    let h_res = net.dispatch_a2ui_rpc("paper_ws", 1, A2uiCallerKind::Renderer, &human_commit, 1005);
    assert!(h_res.ok && h_res.mutated);

    // 6. MCP 14th tool `abrial_render_a2ui` generates verified surface & validates agent payloads
    let mcp_req = parse_json(
        r#"{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"abrial_render_a2ui","arguments":{"workspace_id":"paper_ws","preset":"formal_audit"}}}"#,
    )
    .unwrap();
    let mcp_res = handle_mcp_jsonrpc(&mut net, &mcp_req, 1006);
    assert!(!mcp_res.mutated);
    let mcp_body = mcp_res.response_json.unwrap();
    assert!(mcp_body.contains("\"isError\":false"), "mcp: {mcp_body}");
    assert!(mcp_body.contains("application/a2ui+json"));
    assert!(mcp_body.contains("AxiomFootprintGauge"));
}
