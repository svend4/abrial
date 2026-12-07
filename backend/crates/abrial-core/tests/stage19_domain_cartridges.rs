use abrial_core::{
    builtin_cartridge_catalog, load_ddl, validate_a2ui_stream, A2uiCallerKind, LeafFoundationKind,
    Network, QueryOptions,
};

#[test]
fn stage19_legal_social_and_medical_cartridges_coexist_enforce_rules_and_export_lean4_a2ui() {
    let catalog = builtin_cartridge_catalog();
    assert_eq!(catalog.len(), 8);

    // 1. Individually verify each of the 3 new applied domain cartridges
    for (cid, virt_expr, expected_min_tests) in [
        ("legal-advocacy-audit", "LawLegalChain(A, B)", 2usize),
        ("social-work-audit", "SocDecisionChain(A, B)", 2usize),
        ("clinical-medicine-audit", "MedEvidenceLink(I, F)", 3usize),
    ] {
        let pack = catalog
            .iter()
            .find(|c| c.cartridge_id == cid)
            .unwrap_or_else(|| panic!("missing cartridge {cid}"));

        let mut net = Network::new();
        let inst = net
            .install_cartridge_pack(pack, true)
            .unwrap_or_else(|e| panic!("install {cid} failed: {e}"));
        assert!(inst.ed25519_verified);
        assert!(
            inst.tests.total >= expected_min_tests && inst.tests.failed == 0,
            "{cid} embedded tests failed: {:?}",
            inst.tests
        );

        // Dual-Axis Formal Audit (Axis 1 Axiom Footprint x Axis 2 Source Faithfulness)
        let whole = net
            .audit_axiom_footprint(None, true)
            .unwrap_or_else(|e| panic!("audit {cid} failed: {e}"));
        assert!(whole.kernel_valid, "{cid} kernel invalid: {whole:?}");
        assert_eq!(whole.kernel_status, "KERNEL_VALID_WITH_AXIOMS");
        assert_eq!(whole.source_faithfulness_status, "PARTIAL_OR_DISCREPANCY");
        assert!(whole.megatheorem_axioms_count >= 1);
        assert!(whole.aligned_claims_count >= 1);
        assert!(whole.discrepancy_count >= 1);
        if cid == "legal-advocacy-audit" {
            assert!(
                whole
                    .axioms
                    .iter()
                    .any(|a| a.foundation_kind == LeafFoundationKind::StaleLeaf),
                "legal cartridge must expose stale overruled precedent"
            );
        }

        // Scoped VIRT footprint audit
        let scoped = net
            .audit_axiom_footprint(Some(virt_expr), true)
            .unwrap_or_else(|e| panic!("scoped audit {cid} ({virt_expr}) failed: {e}"));
        assert_eq!(scoped.kernel_status, "KERNEL_VALID_WITH_AXIOMS");
        assert!(!scoped.derived_claims.is_empty());

        // Zero-sorry Lean 4 + formalization.yaml export
        let lean = net
            .export_lean4_bundle(cid, 1, None, None)
            .unwrap_or_else(|e| panic!("lean4 export {cid} failed: {e}"));
        assert!(lean.no_sorry && !lean.lean_code.contains("sorry"));
        assert!(lean.lean_code.contains("axiom megatheorem_"));
        assert!(lean
            .formalization_yaml
            .contains("schema: abrial-formalization-v1"));

        // Google A2UI 1.0 `formal_audit` surface compiles and validates cleanly
        let surf = net
            .generate_a2ui_surface("formal_audit", cid, None, None, None)
            .unwrap_or_else(|e| panic!("a2ui surface {cid} failed: {e}"));
        let msgs = abrial_core::parse_json(&surf.messages_json).unwrap();
        let vrep = validate_a2ui_stream(&msgs, A2uiCallerKind::Renderer);
        assert!(
            vrep.valid,
            "{cid} A2UI validation failed: {:?}",
            vrep.issues
        );
    }

    // 2. Coexistence test: install formal-paper + legal + social + clinical ALL into ONE workspace!
    let mut combined = Network::new();
    for cid in [
        "formal-paper-audit",
        "legal-advocacy-audit",
        "social-work-audit",
        "clinical-medicine-audit",
    ] {
        let pack = catalog.iter().find(|c| c.cartridge_id == cid).unwrap();
        let inst = combined
            .install_cartridge_pack(pack, true)
            .unwrap_or_else(|e| panic!("coexistence install {cid} failed: {e}"));
        assert_eq!(inst.tests.failed, 0);
    }

    // Verify clinical contraindication guard rolls back unsafe NSAID prescription in live combined KB!
    let unsafe_rx = load_ddl(
        &mut combined,
        r#"MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, "ai_bot", "draft")"#,
        true,
    );
    assert!(
        unsafe_rx.is_err(),
        "RuleMedNoContraindicatedRx must roll back unsafe NSAID prescription"
    );

    // Verify legal conflict detector VIRT query works in combined KB!
    let qr = combined
        .query_str(
            "LawConflictPair(A, B)",
            QueryOptions {
                allow_open_scan: true,
                ..QueryOptions::default()
            },
        )
        .expect("query LawConflictPair");
    assert_eq!(qr.rows.len(), 1);

    // Combined audit picks up all 4 domains' faithfulness alignments & discrepancy notes!
    let combined_audit = combined.audit_axiom_footprint(None, true).unwrap();
    assert_eq!(combined_audit.aligned_claims_count, 4);
    assert_eq!(combined_audit.discrepancy_count, 4);
}
