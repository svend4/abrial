use abrial_core::{
    builtin_cartridge_catalog, formal_audit_report_to_json, handle_mcp_jsonrpc,
    lean4_export_bundle_to_json, parse_json, sha256_hex, verify_signature_hex, Ed25519Keypair,
    FaithfulnessReviewInput, FaithfulnessVerdict, LeafFoundationKind, Network,
};

#[test]
fn stage17_dual_axis_axiom_footprint_discrepancy_and_lean4_export() {
    // 1. Locate & install the 5th built-in Ed25519-signed cartridge (`formal-paper-audit`)
    let catalog = builtin_cartridge_catalog();
    let pack = catalog
        .iter()
        .find(|c| c.cartridge_id == "formal-paper-audit")
        .expect("formal-paper-audit cartridge must exist");

    let mut net = Network::new();
    let inst = net
        .install_cartridge_pack(pack, true)
        .expect("install formal-paper-audit");
    assert!(inst.ed25519_verified);
    assert_eq!(inst.tests.total, 2);
    assert_eq!(inst.tests.failed, 0);

    // 2. Whole-KB Dual-Axis Audit: detects @[megatheorem] axioms, unverified leaves, and translation discrepancy
    let whole = net
        .audit_axiom_footprint(None, true)
        .expect("whole-kb formal audit");
    assert!(whole.kernel_valid);
    assert_eq!(whole.kernel_status, "KERNEL_VALID_WITH_AXIOMS");
    assert_eq!(whole.source_faithfulness_status, "PARTIAL_OR_DISCREPANCY");
    assert_eq!(
        whole.overall_verdict,
        "KERNEL_VALID_WITH_AXIOMS | PARTIAL_OR_DISCREPANCY"
    );
    assert!(whole.megatheorem_axioms_count >= 2);
    assert!(whole.unverified_leaves_count >= 2);
    assert_eq!(whole.aligned_claims_count, 1);
    assert_eq!(whole.discrepancy_count, 1);
    assert!(whole
        .axioms
        .iter()
        .any(|a| a.foundation_kind == LeafFoundationKind::MegatheoremAxiom));
    assert!(whole
        .axioms
        .iter()
        .any(|a| a.foundation_kind == LeafFoundationKind::UnverifiedLeaf));
    assert!(whole.discrepancies[0]
        .warning
        .contains("Translation discrepancy"));
    assert!(parse_json(&formal_audit_report_to_json(&whole)).is_ok());

    // 3. Scoped VIRT audit: proven path vs @[megatheorem]-dependent path
    let proven_path = net
        .audit_axiom_footprint(
            Some("PaperDependsOn(Theorem_MainConvergence, Lemma_Monotonicity)"),
            true,
        )
        .expect("audit proven path");
    assert_eq!(proven_path.kernel_status, "KERNEL_PROVEN_INDEPENDENT");
    assert_eq!(proven_path.derived_claims.len(), 1);
    assert!(proven_path.derived_claims[0].independent_of_axioms);

    let axiom_path = net
        .audit_axiom_footprint(
            Some("PaperDependsOn(Theorem_MainConvergence, Lemma_SpectralBound)"),
            true,
        )
        .expect("audit axiom-dependent path");
    assert_eq!(axiom_path.kernel_status, "KERNEL_VALID_WITH_AXIOMS");
    assert_eq!(axiom_path.derived_claims.len(), 1);
    assert!(!axiom_path.derived_claims[0].independent_of_axioms);
    assert_eq!(axiom_path.derived_claims[0].axiom_leaves, 1);

    // 4. Independent Auditor enforcement (`RuleFormalIndepAuditor`: author_id != auditor_id)
    let self_audit = net.record_faithfulness_review(&FaithfulnessReviewInput {
        claim_id: "Claim_SelfCheck".to_string(),
        source_file: "deepmind_paper.pdf".to_string(),
        source_anchor: "sec-5".to_string(),
        author_id: "bot_alice".to_string(),
        auditor_id: "bot_alice".to_string(),
        verdict: FaithfulnessVerdict::AlignedHumanVerified,
        note: "Self-approval must fail".to_string(),
    });
    assert!(
        self_audit.is_err(),
        "RuleFormalIndepAuditor must roll back when author_id == auditor_id"
    );

    let indep_ok = net
        .record_faithfulness_review(&FaithfulnessReviewInput {
            claim_id: "Claim_CorollaryNote".to_string(),
            source_file: "deepmind_paper.pdf".to_string(),
            source_anchor: "sec-5.0".to_string(),
            author_id: "ai_formalizer".to_string(),
            auditor_id: "human_prof_ivan".to_string(),
            verdict: FaithfulnessVerdict::Oversimplified,
            note: "Omitted boundary regularity condition in draft formalization.".to_string(),
        })
        .expect("independent human review must succeed");
    assert_eq!(indep_ok.verdict, FaithfulnessVerdict::Oversimplified);

    let after_review = net.audit_axiom_footprint(None, true).unwrap();
    assert_eq!(after_review.discrepancy_count, 2);

    // 5. Zero-dep Lean 4 (.lean) + formalization.yaml export with Ed25519 signature (NO `sorry`!)
    let kp = Ed25519Keypair::from_passphrase("formal_auditor", "lean4-stage17-secret");
    let bundle = net
        .export_lean4_bundle(
            "paper_demo",
            7,
            Some("formal_auditor".to_string()),
            Some(&kp.seed_hex()),
        )
        .expect("export lean4 bundle");
    assert!(bundle.no_sorry);
    assert!(
        !bundle.lean_code.contains("sorry"),
        "exported Lean 4 code must never contain `sorry`"
    );
    assert!(bundle.lean_code.contains("namespace Abrial_paper_demo"));
    assert!(bundle
        .lean_code
        .contains("inductive PaperClaim : Type where"));
    assert!(bundle.lean_code.contains("axiom megatheorem_"));
    assert!(bundle
        .lean_code
        .contains("theorem abrial_export_well_formed : True := trivial"));
    assert!(bundle
        .lean_code
        .contains("#print axioms abrial_export_well_formed"));
    assert!(bundle
        .formalization_yaml
        .contains("schema: abrial-formalization-v1"));
    assert!(bundle
        .formalization_yaml
        .contains("paperlib_compatible: true"));
    assert!(bundle.formalization_yaml.contains("discrepancy_notes:"));
    assert!(bundle.formalization_yaml.contains("dropped_condition"));

    // Verify RFC 8032 Ed25519 signature over SHA-256(lean_sha256 | yaml_sha256)
    let combined = sha256_hex(format!("{}|{}", bundle.lean_sha256, bundle.yaml_sha256).as_bytes());
    verify_signature_hex(
        bundle.signer_pubkey_hex.as_deref().unwrap(),
        combined.as_bytes(),
        bundle.signature_hex.as_deref().unwrap(),
    )
    .expect("Ed25519 Lean 4 export signature must verify");
    assert!(parse_json(&lean4_export_bundle_to_json(&bundle)).is_ok());

    // 6. MCP `abrial_formal_audit` tool call (with `include_lean4: true`)
    let req = parse_json(
        r#"{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"abrial_formal_audit","arguments":{"workspace_id":"paper_demo","expr":"PaperDependsOn(A, B)","include_lean4":true}}}"#,
    )
    .unwrap();
    let res = handle_mcp_jsonrpc(&mut net, &req, 2000);
    assert!(!res.mutated);
    let body = res.response_json.unwrap();
    let body_j = parse_json(&body).unwrap();
    let audit_sc = body_j
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .and_then(|s| s.get("audit"))
        .unwrap();
    assert_eq!(
        audit_sc.get("kernel_status").and_then(|v| v.as_str()),
        Some("KERNEL_VALID_WITH_AXIOMS"),
        "open-scan VIRT audit must detect @[megatheorem] axioms: {body}"
    );
    assert!(body.contains("\"isError\":false"), "mcp body: {body}");
    assert!(body.contains("abrial-formalization-v1"));
}
