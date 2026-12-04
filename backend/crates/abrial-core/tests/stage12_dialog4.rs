use abrial_core::json::{dialog4_state_to_json, parse_dialog4_state_json};
use abrial_core::{
    load_ddl, parse_json, AbrialError, ActorKind, Dialog4AcceptContext, DraftCellStatus,
    Ed25519Keypair, Network, SigningProof, TrustRole,
};

#[test]
fn dialog4_full_four_beat_loop_with_stage11_trust_gate_and_safety() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Account:CLASS()
        Balance:LINK(Acc:&Account, Amount:[INT])
        RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
        Alice:Account
        Bob:Account
        Charlie:Account
        Balance(Alice, 100)
        "#,
        true,
    )
    .unwrap();

    // Register Stage 11 Ed25519 actors: Machine author + Independent Human Guardian
    let bot_kp = Ed25519Keypair::from_passphrase("ai_bot", "bot-k");
    let guard_kp = Ed25519Keypair::from_passphrase("guardian_bob", "bob-k");
    net.trust_register_actor(
        "ai_bot",
        "AI Extractor",
        ActorKind::Machine,
        TrustRole::Author,
        &bot_kp.public_key_hex(),
        100,
        Some(&SigningProof::SeedHex(bot_kp.seed_hex())),
    )
    .unwrap();
    net.trust_register_actor(
        "guardian_bob",
        "Bob Guardian",
        ActorKind::Human,
        TrustRole::Guardian,
        &guard_kp.public_key_hex(),
        101,
        Some(&SigningProof::SeedHex(guard_kp.seed_hex())),
    )
    .unwrap();

    // 1. Security: historic AI2DTab LFI/RCE vectors rejected!
    let unsafe_err = net
        .dialog4_exec_command(
            "PLANT --file /etc/passwd | Sec | Balance(Bob, 1)",
            "ai_bot",
            ActorKind::Machine,
            102,
            None,
        )
        .unwrap_err();
    assert!(
        matches!(unsafe_err, AbrialError::TrustViolation { ref code, .. } if code == "UNSAFE_DIALOG_COMMAND"),
        "expected UNSAFE_DIALOG_COMMAND, got {unsafe_err:?}"
    );

    // 2. Beat 1 (L1 Stream): SAY human + machine messages & distill L1 -> L2
    let say1 = net
        .dialog4_exec_command(
            "SAY human analyst: Confirmed opening deposit Balance(Bob, 80) from statement",
            "analyst",
            ActorKind::Human,
            110,
            None,
        )
        .unwrap();
    assert_eq!(say1.created_message_id.as_deref(), Some("m-0001"));

    let distill = net.dialog4_distill_stream("ai_bot", None, 111).unwrap();
    assert_eq!(distill.planted_cells.len(), 1);
    let distilled = &distill.planted_cells[0];
    assert_eq!(distilled.cell_id, "c-0001");
    assert_eq!(distilled.author_kind, ActorKind::Machine);
    assert!(distilled.dry_run_ok);
    assert!(distilled.score_10 >= 9.0, "score: {}", distilled.score_10);

    // 3. Beat 2 (L2 Plane): PLANT an invalid rule-violating candidate -> dry_run_ok == false, low score, L3 untouched!
    let bad_plant = net
        .dialog4_exec_command(
            "PLANT @m-0001 Charlie | NegativeCheck | Balance(Charlie, -25) | Should fail RuleNonNeg",
            "ai_bot",
            ActorKind::Machine,
            112,
            None,
        )
        .unwrap();
    assert_eq!(bad_plant.affected_cell_id.as_deref(), Some("c-0002"));
    let c2 = &net.dialog4().cells["c-0002"];
    assert!(!c2.dry_run_ok);
    assert!(c2.score_10 < 7.0);

    // LOOK, GRID, COUNTIF
    let cnt_valid = net
        .dialog4_exec_command(
            "COUNTIF valid=true",
            "ai_bot",
            ActorKind::Machine,
            113,
            None,
        )
        .unwrap();
    assert_eq!(cnt_valid.count_value, Some(1));
    let cnt_hi = net
        .dialog4_exec_command(
            "COUNTIF score>=8.0",
            "ai_bot",
            ActorKind::Machine,
            114,
            None,
        )
        .unwrap();
    assert_eq!(cnt_hi.count_value, Some(1));
    let grid = net
        .dialog4_exec_command("GRID", "ai_bot", ActorKind::Machine, 115, None)
        .unwrap();
    assert_eq!(grid.count_value, Some(2));
    let look = net
        .dialog4_exec_command("LOOK c-0001", "ai_bot", ActorKind::Machine, 116, None)
        .unwrap();
    assert_eq!(look.count_value, Some(1));

    // 4. Beat 3 (L2 -> L3 via Stage 11 Trust Gate):
    // 4a. AI submits Draft (L3 STILL untouched!)
    let submit_res = net
        .dialog4_exec_command(
            "ACCEPT c-0001",
            "ai_bot",
            ActorKind::Machine,
            120,
            Some(&Dialog4AcceptContext {
                author_proof: Some(SigningProof::SeedHex(bot_kp.seed_hex())),
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(submit_res.linked_proposal_id.as_deref(), Some("prop-0001"));
    assert_eq!(
        net.dialog4().cells["c-0001"].status,
        DraftCellStatus::SubmittedReview
    );
    assert!(net
        .query_str("Balance(Bob, X)", Default::default())
        .unwrap()
        .rows
        .is_empty());

    // 4b. Machine CANNOT promote L2 -> L3 Canon!
    let ai_approve_err = net
        .dialog4_accept_cell(
            "c-0001",
            121,
            &Dialog4AcceptContext {
                reviewer_id: Some("ai_bot".to_string()),
                reviewer_proof: Some(SigningProof::SeedHex(bot_kp.seed_hex())),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(
        matches!(ai_approve_err, AbrialError::TrustViolation { ref code, .. } if code == "MACHINE_CANNOT_APPROVE_CANON")
    );

    // 4c. Independent Human Guardian Ed25519 signs -> atomically enters L3 Canon!
    let canon_cell = net
        .dialog4_accept_cell(
            "c-0001",
            122,
            &Dialog4AcceptContext {
                reviewer_id: Some("guardian_bob".to_string()),
                reviewer_proof: Some(SigningProof::SeedHex(guard_kp.seed_hex())),
                review_note: Some("Verified against bank PDF".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(canon_cell.status, DraftCellStatus::AcceptedCanon);
    assert_eq!(canon_cell.applied_fact_ids.len(), 1);

    // 5. Beat 4 (L4 Action RUN & FETCH back to L1!)
    let run_res = net
        .dialog4_exec_command(
            "RUN query Balance(Bob, X)",
            "guardian_bob",
            ActorKind::Human,
            130,
            None,
        )
        .unwrap();
    assert!(run_res.ok);
    assert!(run_res.output_lines.iter().any(|l| l.contains("80")));

    let fetch_res = net
        .dialog4_exec_command(
            "FETCH Balance(Bob, X)",
            "guardian_bob",
            ActorKind::Human,
            131,
            None,
        )
        .unwrap();
    assert!(fetch_res.ok);
    let fetched_mid = fetch_res.created_message_id.unwrap();
    let fetched_msg = net
        .dialog4()
        .stream
        .iter()
        .find(|m| m.id == fetched_mid)
        .unwrap();
    assert_eq!(fetched_msg.source_query.as_deref(), Some("Balance(Bob, X)"));
    assert!(fetched_msg.text.contains("80"));

    // 6. JSON roundtrip preserves full 4-layer state!
    let json_raw = dialog4_state_to_json(net.dialog4());
    let parsed = parse_json(&json_raw).unwrap();
    let restored = parse_dialog4_state_json(&parsed).unwrap();
    assert_eq!(restored.stream.len(), net.dialog4().stream.len());
    assert_eq!(restored.cells.len(), 2);
    assert_eq!(restored.actions.len(), 2);
    assert_eq!(
        restored.cells["c-0001"].status,
        DraftCellStatus::AcceptedCanon
    );
}
