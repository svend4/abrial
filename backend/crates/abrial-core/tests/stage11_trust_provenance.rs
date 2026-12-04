use abrial_core::json::{
    parse_trust_store_json, provenance_levels_report_to_json, trust_store_to_json,
};
use abrial_core::{
    canonical_trust_message, hex_to_bytes_32, hex_to_bytes_64, load_ddl, parse_json, sha256_hex,
    verify_auditor_bundle_json, verify_signature, verify_signature_hex, verify_trust_store,
    AbrialError, ActorKind, AuditLedgerFilter, Ed25519Keypair, Network, ProposalStatus,
    ProvenanceLevelsRequest, SigningProof, SourceAnchor, TrustRole,
};

#[test]
fn ed25519_tamper_and_malleability_rejected() {
    let kp = Ed25519Keypair::from_passphrase("alice", "top-secret-phrase");
    let msg = b"abrial-trust-v1|review_approve|prop-0001|guardian_bob|1700000000|abc|GENESIS";
    let sig = kp.sign(msg);
    assert!(verify_signature(kp.public_key_bytes(), msg, &sig).is_ok());

    // 1. Flip 1 bit in message -> must fail.
    let mut bad_msg = msg.to_vec();
    bad_msg[10] ^= 0x01;
    assert!(verify_signature(kp.public_key_bytes(), &bad_msg, &sig).is_err());

    // 2. Flip 1 bit in R -> must fail.
    let mut bad_r = sig;
    bad_r[5] ^= 0x80;
    assert!(verify_signature(kp.public_key_bytes(), msg, &bad_r).is_err());

    // 3. Flip 1 bit in S -> must fail.
    let mut bad_s = sig;
    bad_s[40] ^= 0x04;
    assert!(verify_signature(kp.public_key_bytes(), msg, &bad_s).is_err());

    // 4. Non-canonical S >= L -> must fail (malleability protection).
    let mut non_canon_s = sig;
    non_canon_s[32..64].fill(0xff);
    assert!(verify_signature(kp.public_key_bytes(), msg, &non_canon_s).is_err());

    // 5. Wrong public key -> must fail.
    let other = Ed25519Keypair::from_passphrase("mallory", "other-secret");
    assert!(verify_signature(other.public_key_bytes(), msg, &sig).is_err());

    // 6. Random keypair generation produces valid signing keys.
    let rnd = Ed25519Keypair::generate();
    let rnd_sig = rnd.sign_hex(b"hello abrial");
    assert!(verify_signature_hex(&rnd.public_key_hex(), b"hello abrial", &rnd_sig).is_ok());
    assert!(hex_to_bytes_32(&rnd.public_key_hex()).is_ok());
    assert!(hex_to_bytes_64(&rnd_sig).is_ok());
}

#[test]
fn human_vs_machine_governance_lifecycle_and_invariants() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Account:CLASS()
        Balance:LINK(Acc:&Account, Amount:[INT])
        RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
        Alice:Account
        Bob:Account
        Balance(Alice, 100)
        "#,
        true,
    )
    .unwrap();

    let alice_kp = Ed25519Keypair::from_passphrase("analyst_alice", "alice_secret");
    let bot_kp = Ed25519Keypair::from_passphrase("ai_bot", "bot_secret");
    let bob_kp = Ed25519Keypair::from_passphrase("guardian_bob", "bob_secret");
    let carol_kp = Ed25519Keypair::from_passphrase("steward_carol", "carol_secret");

    // Invariant: Machine cannot hold Guardian or Steward role.
    let err = net
        .trust_register_actor(
            "rogue_ai",
            "Rogue AI",
            ActorKind::Machine,
            TrustRole::Guardian,
            &bot_kp.public_key_hex(),
            1000,
            None,
        )
        .unwrap_err();
    assert!(
        matches!(err, AbrialError::TrustViolation { ref code, .. } if code == "MACHINE_CANNOT_HOLD_GUARDIAN_ROLE"),
        "expected MACHINE_CANNOT_HOLD_GUARDIAN_ROLE, got {err:?}"
    );

    // Register valid actors with self-signed Ed25519 registration events.
    net.trust_register_actor(
        "analyst_alice",
        "Alice (Human Analyst)",
        ActorKind::Human,
        TrustRole::Author,
        &alice_kp.public_key_hex(),
        1001,
        Some(&SigningProof::SeedHex(alice_kp.seed_hex())),
    )
    .unwrap();
    net.trust_register_actor(
        "ai_bot",
        "AI Extractor Bot",
        ActorKind::Machine,
        TrustRole::Author,
        &bot_kp.public_key_hex(),
        1002,
        Some(&SigningProof::SeedHex(bot_kp.seed_hex())),
    )
    .unwrap();
    net.trust_register_actor(
        "guardian_bob",
        "Bob (Human Guardian)",
        ActorKind::Human,
        TrustRole::Guardian,
        &bob_kp.public_key_hex(),
        1003,
        Some(&SigningProof::SeedHex(bob_kp.seed_hex())),
    )
    .unwrap();
    net.trust_register_actor(
        "steward_carol",
        "Carol (Human Steward)",
        ActorKind::Human,
        TrustRole::Steward,
        &carol_kp.public_key_hex(),
        1004,
        Some(&SigningProof::SeedHex(carol_kp.seed_hex())),
    )
    .unwrap();

    // Machine submits Draft using ExternalSignatureHex (non-custodial Ed25519 signing!).
    let prev = net.trust().head_hash();
    let ddl_ok = "Balance(Bob, 75)";
    let payload_hash = sha256_hex(
        format!("draft|prop-0001|Add Bob initial balance|{ddl_ok}|Extracted from ledger PDF")
            .as_bytes(),
    );
    let canonical = canonical_trust_message(
        "submit_draft",
        "prop-0001",
        "ai_bot",
        1010,
        &payload_hash,
        &prev,
    );
    let ext_sig = bot_kp.sign_hex(canonical.as_bytes());
    let prop1 = net
        .trust_submit_draft(
            "ai_bot",
            "Add Bob initial balance",
            ddl_ok,
            "Extracted from ledger PDF",
            vec![SourceAnchor {
                file: "ledger_2026.pdf".to_string(),
                anchor: "Account Bob opening balance = 75".to_string(),
                version: "2026-01".to_string(),
                content_hash: Some("sha_bob_75".to_string()),
                note: None,
            }],
            1010,
            &SigningProof::ExternalSignatureHex(ext_sig),
        )
        .unwrap();
    assert_eq!(prop1.id, "prop-0001");
    assert_eq!(prop1.status, ProposalStatus::Draft);
    assert_eq!(prop1.author_kind, ActorKind::Machine);

    // Draft MUST NOT have modified live canon yet!
    let q_before = net
        .query_str("Balance(Bob, X)", Default::default())
        .unwrap();
    assert!(q_before.rows.is_empty());

    // Machine CANNOT approve Draft -> Canon!
    let err = net
        .trust_review_proposal(
            "prop-0001",
            "ai_bot",
            true,
            "Self-approve by AI",
            1011,
            &SigningProof::SeedHex(bot_kp.seed_hex()),
        )
        .unwrap_err();
    assert!(
        matches!(err, AbrialError::TrustViolation { ref code, .. } if code == "MACHINE_CANNOT_APPROVE_CANON")
    );

    // Independent Human Guardian approves Draft -> Canon atomically!
    let prop1_canon = net
        .trust_review_proposal(
            "prop-0001",
            "guardian_bob",
            true,
            "Verified against bank statement",
            1020,
            &SigningProof::SeedHex(bob_kp.seed_hex()),
        )
        .unwrap();
    assert_eq!(prop1_canon.status, ProposalStatus::Canon);
    assert_eq!(prop1_canon.applied_fact_ids.len(), 1);
    let q_after = net
        .query_str("Balance(Bob, X)", Default::default())
        .unwrap();
    assert_eq!(q_after.rows.len(), 1);

    // Human Guardian CANNOT self-review their own proposal!
    let prop_bob = net
        .trust_submit_draft(
            "guardian_bob",
            "Bob's own draft",
            "Charlie:Account",
            "Own draft",
            vec![],
            1025,
            &SigningProof::SeedHex(bob_kp.seed_hex()),
        )
        .unwrap();
    let self_err = net
        .trust_review_proposal(
            &prop_bob.id,
            "guardian_bob",
            true,
            "Approving myself",
            1026,
            &SigningProof::SeedHex(bob_kp.seed_hex()),
        )
        .unwrap_err();
    assert!(
        matches!(self_err, AbrialError::TrustViolation { ref code, .. } if code == "SELF_REVIEW_FORBIDDEN")
    );

    // Active `:RULE` rollback protects Canon during approval!
    let bad_prop = net
        .trust_submit_draft(
            "ai_bot",
            "Negative balance proposal",
            "Balance(Alice, -50)",
            "Hallucinated negative balance",
            vec![],
            1030,
            &SigningProof::SeedHex(bot_kp.seed_hex()),
        )
        .unwrap();
    let rule_err = net
        .trust_review_proposal(
            &bad_prop.id,
            "guardian_bob",
            true,
            "Trying to apply invalid balance",
            1031,
            &SigningProof::SeedHex(bob_kp.seed_hex()),
        )
        .unwrap_err();
    assert!(matches!(rule_err, AbrialError::TransactionRollback { .. }));
    assert_eq!(
        net.trust().proposals[&bad_prop.id].status,
        ProposalStatus::Draft
    );

    // Appeal lifecycle: Alice files appeal on prop-0001; Bob (original reviewer) cannot resolve; Carol (Steward) upholds!
    let appealed = net
        .trust_file_appeal(
            "prop-0001",
            "analyst_alice",
            "Revised bank statement shows balance was 70, not 75",
            1040,
            &SigningProof::SeedHex(alice_kp.seed_hex()),
        )
        .unwrap();
    assert_eq!(appealed.status, ProposalStatus::Appealed);

    let conflict_err = net
        .trust_resolve_appeal(
            "prop-0001",
            "guardian_bob",
            false,
            "I stand by my own decision",
            1041,
            &SigningProof::SeedHex(bob_kp.seed_hex()),
        )
        .unwrap_err();
    assert!(
        matches!(conflict_err, AbrialError::TrustViolation { ref code, .. } if code == "CONFLICT_OF_INTEREST_REVIEWER")
    );

    let resolved = net
        .trust_resolve_appeal(
            "prop-0001",
            "steward_carol",
            true,
            "Statement discrepancy confirmed; Canon suspended pending revised draft",
            1042,
            &SigningProof::SeedHex(carol_kp.seed_hex()),
        )
        .unwrap();
    assert_eq!(resolved.status, ProposalStatus::Rejected);
    assert!(net
        .trust()
        .contested_facts
        .contains(&prop1_canon.applied_fact_ids[0]));

    // Revoke ai_bot -> cannot submit further drafts.
    net.trust_revoke_actor(
        "ai_bot",
        "steward_carol",
        "Model version deprecated",
        1050,
        &SigningProof::SeedHex(carol_kp.seed_hex()),
    )
    .unwrap();
    let rev_err = net
        .trust_submit_draft(
            "ai_bot",
            "Post-revocation draft",
            "Dave:Account",
            "Should fail",
            vec![],
            1051,
            &SigningProof::SeedHex(bot_kp.seed_hex()),
        )
        .unwrap_err();
    assert!(
        matches!(rev_err, AbrialError::TrustViolation { ref code, .. } if code == "ACTOR_REVOKED")
    );

    // Audit filtering & full SHA-256 + Ed25519 ledger verification!
    let verify = net.verify_trust_ledger();
    assert!(verify.valid, "invalid ledger: {:?}", verify.invalid_events);
    assert_eq!(verify.checked_events, verify.valid_signatures);
    assert!(verify.checked_events >= 10);

    let bot_events = net.trust_query_audit(&AuditLedgerFilter {
        performed_by: Some("ai_bot".to_string()),
        ..Default::default()
    });
    assert_eq!(bot_events.len(), 3); // register + 2 drafts

    // JSON persistence roundtrip preserves cryptographic integrity!
    let serialized = trust_store_to_json(net.trust());
    let parsed_json = parse_json(&serialized).unwrap();
    let restored = parse_trust_store_json(&parsed_json).unwrap();
    let verify_restored = verify_trust_store(&restored);
    assert!(verify_restored.valid);
    assert_eq!(verify_restored.head_hash, verify.head_hash);

    // Tampering 1 byte in ledger breaks verification!
    let mut tampered = restored;
    tampered.ledger[2].payload_hash.replace_range(0..1, "f");
    let tamper_rep = verify_trust_store(&tampered);
    assert!(!tamper_rep.valid);
    assert!(!tamper_rep.invalid_events.is_empty());
}

#[test]
fn five_level_audience_provenance_all_modes_and_bundle_tamper_detection() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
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
        "#,
        true,
    )
    .unwrap();

    // Register actors and promote one Canon fact with SourceAnchor.
    let ai_kp = Ed25519Keypair::from_passphrase("ai_bot", "k1");
    let guard_kp = Ed25519Keypair::from_passphrase("guardian_bob", "k2");
    net.trust_register_actor(
        "ai_bot",
        "AI",
        ActorKind::Machine,
        TrustRole::Author,
        &ai_kp.public_key_hex(),
        2000,
        Some(&SigningProof::SeedHex(ai_kp.seed_hex())),
    )
    .unwrap();
    net.trust_register_actor(
        "guardian_bob",
        "Bob",
        ActorKind::Human,
        TrustRole::Guardian,
        &guard_kp.public_key_hex(),
        2001,
        Some(&SigningProof::SeedHex(guard_kp.seed_hex())),
    )
    .unwrap();
    let prop = net
        .trust_submit_draft(
            "ai_bot",
            "Add Charlie",
            "Charlie:Account\nBalance(Charlie, 25)",
            "From onboarding form",
            vec![SourceAnchor {
                file: "onboarding.md".to_string(),
                anchor: "Charlie initial deposit = 25".to_string(),
                version: "v1".to_string(),
                content_hash: Some("sha_ch_25".to_string()),
                note: None,
            }],
            2002,
            &SigningProof::SeedHex(ai_kp.seed_hex()),
        )
        .unwrap();
    let canon = net
        .trust_review_proposal(
            &prop.id,
            "guardian_bob",
            true,
            "Checked ID & deposit receipt",
            2003,
            &SigningProof::SeedHex(guard_kp.seed_hex()),
        )
        .unwrap();
    let charlie_fid = canon.applied_fact_ids[0];

    // Mode 1: Fact ID with all 5 levels + Ed25519-signed Auditor bundle!
    let report = net
        .project_provenance_levels(&ProvenanceLevelsRequest {
            fact_id: Some(charlie_fid),
            locale: "ru".to_string(),
            bundle_signing_seed_hex: Some(guard_kp.seed_hex()),
            bundle_signer_id: Some("guardian_bob".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(report.verdict, "VERIFIED_CANON");
    let exec = report.executive.as_ref().unwrap();
    assert!(exec.signed_by_human_guardian);
    assert!(!exec.has_active_appeal);
    let mgr = report.manager.as_ref().unwrap();
    assert_eq!(
        mgr.governance.as_ref().unwrap().reviewer_id.as_deref(),
        Some("guardian_bob")
    );
    let evi = report.evidence.as_ref().unwrap();
    assert_eq!(evi.source_anchors.len(), 1);
    assert_eq!(evi.source_anchors[0].file, "onboarding.md");
    let aud = report.auditor.as_ref().unwrap();
    assert!(aud.ed25519_all_valid);
    assert!(aud.bundle_signature_hex.is_some());

    // Verify exported JSON bundle offline!
    let json_str = provenance_levels_report_to_json(&report);
    let parsed = parse_json(&json_str).unwrap();
    let check = verify_auditor_bundle_json(&parsed);
    assert!(check.valid, "bundle check errors: {:?}", check.errors);
    assert!(check.bundle_sha256_valid);
    assert_eq!(check.bundle_signature_valid, Some(true));
    assert!(check.valid_event_signatures >= 2);

    // Tamper 1 character in verdict inside JSON -> verify_auditor_bundle_json MUST reject!
    let tampered_json_str = json_str.replace("\"VERIFIED_CANON\"", "\"TAMPERED_CANON\"");
    let tampered_parsed = parse_json(&tampered_json_str).unwrap();
    let bad_check = verify_auditor_bundle_json(&tampered_parsed);
    assert!(!bad_check.valid);
    assert!(!bad_check.bundle_sha256_valid);

    // Mode 2: Counterfactual Why-Not (`Transfer(Alice, Bob, 500)` fails RuleNonNeg) in EN!
    let wn_report = net
        .project_provenance_levels(&ProvenanceLevelsRequest {
            why_not_expr: Some("Transfer(Alice, Bob, 500)".to_string()),
            is_event: true,
            locale: "en".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(wn_report.verdict, "REJECTED_ROLLBACK");
    assert_eq!(
        wn_report.executive.as_ref().unwrap().escalation_decision,
        "DECLINE"
    );
    assert!(
        !wn_report
            .manager
            .as_ref()
            .unwrap()
            .counterfactual_fixes
            .is_empty(),
        "expected verified counterfactual fix for Transfer(Alice, Bob, 500)"
    );

    // Mode 3: Query on Mentioned-only norm triggers epistemic warning!
    let mut doc_net = Network::new();
    load_ddl(
        &mut doc_net,
        r#"
        Material:CLASS()
        Norm:CLASS()
        Doc1:Material
        SGB9_Sec78:Norm
        MentionsNorm:LINK(M:{&Material}, N:{&Norm}, Obs:[STR], Status:[STR])
        MentionsNorm(Doc1, SGB9_Sec78, "Quote about night watch", "mentioned")
        "#,
        true,
    )
    .unwrap();
    let q_rep = doc_net
        .project_provenance_levels(&ProvenanceLevelsRequest {
            query: Some("MentionsNorm(Doc1, N, O, S)".to_string()),
            locale: "ru".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(q_rep.verdict, "DERIVED_VERIFIED");
    assert!(q_rep.evidence.as_ref().unwrap().epistemic_warning.is_some());
}
