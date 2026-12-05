use abrial_core::{
    builtin_cartridge_catalog, document_ingest_report_to_json, parse_json, DocumentFormat,
    DocumentIngestRequest, DomainCartridgePack, Ed25519Keypair, IngestMode, Network,
};

#[test]
fn document_ingest_markdown_csv_json_and_anchor_impact_drift() {
    let mut net = Network::new();

    // 1. Ingest Markdown spec directly with status="mentioned" & SourceAnchors
    let md_v1 = r#"
# Architecture Overview
Component `Gateway_API` enforces § 78 SGB IX and references REQ-01.

| From | To | Context |
| --- | --- | --- |
| Gateway_API | Audit_DB | writes hash chain |
"#;
    let rep1 = net
        .ingest_document(&DocumentIngestRequest {
            filename: "arch_spec.md".to_string(),
            format: DocumentFormat::Auto,
            content: md_v1.to_string(),
            version: "v1".to_string(),
            mode: IngestMode::AssertDirect,
            actor_id: "ingestor".to_string(),
            check_anchor_impact: true,
            timestamp: 1000,
            max_candidates: 20,
        })
        .expect("ingest md v1");
    assert_eq!(rep1.detected_format, DocumentFormat::Markdown);
    assert!(rep1.sections.len() >= 1);
    assert!(rep1.asserted_facts_count >= 2);
    assert!(rep1.changed_anchors.is_empty());
    assert!(parse_json(&document_ingest_report_to_json(&rep1)).is_ok());

    // 2. Re-ingest modified Markdown v2 -> detects drifted anchor hash!
    let md_v2 = r#"
# Architecture Overview
Component `Gateway_API` updated to enforce § 78 SGB IX with stricter timeout and REQ-01.

| From | To | Context |
| --- | --- | --- |
| Gateway_API | Audit_DB | writes signed Ed25519 hash chain |
"#;
    let rep2 = net
        .ingest_document(&DocumentIngestRequest {
            filename: "arch_spec.md".to_string(),
            format: DocumentFormat::Markdown,
            content: md_v2.to_string(),
            version: "v2".to_string(),
            mode: IngestMode::DraftL2,
            actor_id: "ingestor".to_string(),
            check_anchor_impact: true,
            timestamp: 1010,
            max_candidates: 20,
        })
        .expect("ingest md v2");
    assert!(
        !rep2.changed_anchors.is_empty(),
        "expected anchor drift detection on modified markdown"
    );
    assert!(
        !rep2.planted_l2_cell_ids.is_empty(),
        "expected L2 Machine Draft cells planted in DraftL2 mode"
    );

    // 3. Ingest CSV into L2 Drafts
    let csv = "from,to,note\nServiceA,ServiceB,calls gRPC\nServiceB,DbPrimary,writes WAL\n";
    let rep_csv = net
        .ingest_document(&DocumentIngestRequest {
            filename: "edges.csv".to_string(),
            format: DocumentFormat::Auto,
            content: csv.to_string(),
            version: "v1".to_string(),
            mode: IngestMode::DraftL2,
            actor_id: "csv_bot".to_string(),
            check_anchor_impact: false,
            timestamp: 1020,
            max_candidates: 20,
        })
        .expect("ingest csv");
    assert_eq!(rep_csv.detected_format, DocumentFormat::Csv);
    assert_eq!(rep_csv.candidates.len(), 2);
    assert_eq!(rep_csv.planted_l2_cell_ids.len(), 2);

    // 4. Ingest JSON array into L2 Drafts
    let js = r#"[{"from":"Doc_A","to":"Norm_29","note":"Cited in annex"}]"#;
    let rep_json = net
        .ingest_document(&DocumentIngestRequest {
            filename: "refs.json".to_string(),
            format: DocumentFormat::Auto,
            content: js.to_string(),
            version: "v1".to_string(),
            mode: IngestMode::DraftL2,
            actor_id: "json_bot".to_string(),
            check_anchor_impact: false,
            timestamp: 1030,
            max_candidates: 20,
        })
        .expect("ingest json");
    assert_eq!(rep_json.detected_format, DocumentFormat::Json);
    assert_eq!(rep_json.planted_l2_cell_ids.len(), 1);
}

#[test]
fn builtin_cartridges_verify_install_pass_embedded_tests_and_reject_tamper() {
    let catalog = builtin_cartridge_catalog();
    assert_eq!(catalog.len(), 4);

    for pack in &catalog {
        // Roundtrip JSON + cryptographic SHA-256 & Ed25519 verification
        let raw = pack.to_json();
        let val = parse_json(&raw).expect("valid cartridge json");
        let verified = DomainCartridgePack::parse_and_verify(&val)
            .expect("builtin signed cartridge must verify");
        assert!(verified.signature_hex.is_some());

        // Tamper test: alter 1 char in DDL -> must fail verification!
        let tampered_raw = raw.replace("CLASS()", "CLASS( )");
        let tampered_val = parse_json(&tampered_raw).unwrap();
        assert!(
            DomainCartridgePack::parse_and_verify(&tampered_val).is_err(),
            "tampered cartridge {} must be rejected",
            pack.cartridge_id
        );

        // Install into fresh Network & verify all embedded :TEST(...) pass!
        let mut net = Network::new();
        let inst = net
            .install_cartridge_pack(&verified, true)
            .expect("install builtin cartridge");
        assert!(inst.ed25519_verified);
        assert!(
            inst.tests.total >= 1 && inst.tests.failed == 0,
            "cartridge {} embedded tests failed: {:?}",
            pack.cartridge_id,
            inst.tests
        );

        // Export back out signed with a custom Ed25519 key
        let kp = Ed25519Keypair::from_passphrase("custom_org", "pack-secret");
        let exported = DomainCartridgePack::export_from_network(
            &net,
            "exported-custom",
            "Exported Pack",
            "2.0.0",
            &pack.domain,
            "Exported from live network",
            "custom_org",
            2000,
            Some("custom_org".into()),
            Some(&kp.seed_hex()),
        )
        .expect("export cartridge");
        let exp_val = parse_json(&exported.to_json()).unwrap();
        assert!(DomainCartridgePack::parse_and_verify(&exp_val).is_ok());
    }
}
