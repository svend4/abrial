use abrial_core::ddl::ast::Quantifier;
use abrial_core::json::{
    dataflow_graph_to_json, dataflow_preview_to_json, living_doc_report_to_json,
    parse_dataflow_graph_json,
};
use abrial_core::{
    compile_dataflow_to_ddl, load_ddl, parse_ddl_to_dataflow, parse_json, refresh_dataflow_graph,
    verify_signature_hex, DataflowEdgeKind, DataflowKind, DataflowLane, Ed25519Keypair,
    LivingDocOptions, Network, QueryOptions,
};

const BANKING_AND_VR_DDL: &str = r#"
Account:CLASS()
Node:CLASS()
Balance:LINK(Acc:&Account, Amt:[INT])
Edge:LINK(From:{Node}, To:{Node})
Reaches:LINK(Src:*Node, Dst:[Node])
Reaches(X, Y) :- Edge(X, Y).
Reaches(X, Z) :- Edge(X, Y), Reaches(Y, Z).

RuleTransfer:RULE(
  PRIORITY=10, REQUIRE(GT(Amt, 0)), ENSURE(GE(Bf, 0));
  Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt)
  =>
  INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), GE(nf, 0), LET(Bf, nf),
  INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt)
  |
  EQ(Amt, 0)
)

Rule3:RULE(
  Balance(X, 0)
  =>
  ~Balance(X, 0), Balance(X, 1)
  |
  ^Balance(X, 0)
)

AccA:Account
AccB:Account
Balance(AccA, 100)
Balance(AccB, 25)
Edge(N1, N2)
Edge(N2, N3)
"#;

#[test]
fn dataflow_roundtrip_rules_and_recursive_vr_with_var_wires() {
    let graphs = parse_ddl_to_dataflow(BANKING_AND_VR_DDL).expect("parse ddl to dataflow");
    // 2 VR clauses (Reaches#1, Reaches#2) + 2 Rules (RuleTransfer, Rule3) = 4 graphs
    assert_eq!(graphs.len(), 4);

    let rule_transfer = graphs
        .iter()
        .find(|g| g.name == "RuleTransfer")
        .expect("RuleTransfer present");
    assert_eq!(rule_transfer.kind, DataflowKind::Rule);
    assert_eq!(rule_transfer.priority, 10);
    assert!(rule_transfer.enabled);
    assert!(rule_transfer
        .nodes
        .iter()
        .any(|n| n.lane == DataflowLane::Require && n.relation == "GT"));
    assert!(rule_transfer
        .nodes
        .iter()
        .any(|n| n.lane == DataflowLane::Ensure && n.relation == "GE"));
    assert!(rule_transfer
        .nodes
        .iter()
        .any(|n| n.lane == DataflowLane::Alternative(0)));
    assert!(rule_transfer
        .nodes
        .iter()
        .any(|n| n.lane == DataflowLane::Alternative(1)));
    assert!(
        rule_transfer
            .edges
            .iter()
            .any(|e| e.kind == DataflowEdgeKind::VarBinding && e.label == "From"),
        "expected logical VarBinding wire for From"
    );
    assert!(rule_transfer.narrative_ru.contains("RuleTransfer"));
    assert!(rule_transfer.narrative_en.contains("RuleTransfer"));
    assert!(rule_transfer.mermaid_flowchart.starts_with("flowchart LR"));

    // JSON roundtrip + compile back to DDL + re-parse
    for g in &graphs {
        let json_str = dataflow_graph_to_json(g);
        let parsed_val = parse_json(&json_str).expect("valid dataflow json");
        let rt_graph = parse_dataflow_graph_json(&parsed_val).expect("parse dataflow json");
        let refreshed = refresh_dataflow_graph(rt_graph).expect("refresh graph");
        let compiled = compile_dataflow_to_ddl(&refreshed).expect("compile graph back to DDL");
        let reparsed = parse_ddl_to_dataflow(&compiled).expect("reparse compiled DDL");
        assert_eq!(reparsed.len(), 1);
        assert_eq!(reparsed[0].nodes.len(), g.nodes.len());
    }

    // Check quantifiers (~ and ^) preserved in Rule3
    let rule3 = graphs.iter().find(|g| g.name == "Rule3").expect("Rule3");
    assert!(rule3
        .nodes
        .iter()
        .any(|n| n.quantifier == Quantifier::Neg && n.relation == "Balance"));
    assert!(rule3
        .nodes
        .iter()
        .any(|n| n.quantifier == Quantifier::Once && n.relation == "Balance"));
}

#[test]
fn dataflow_dry_run_preview_commit_and_rollback_without_mutating_network() {
    let mut net = Network::new();
    load_ddl(&mut net, BANKING_AND_VR_DDL, false).expect("load banking ddl");

    let graphs = net.list_dataflow_graphs();
    assert_eq!(graphs.len(), 4);
    let rule_transfer = graphs
        .iter()
        .find(|g| g.name == "RuleTransfer")
        .expect("RuleTransfer");

    // 1. Valid transfer (30 <= 100): commits in dry-run, original network stays 100 / 25
    let ok_rep = net
        .preview_dataflow_graph(rule_transfer, Some("Transfer(AccA, AccB, 30)"), true)
        .expect("preview valid transfer");
    assert!(ok_rep.valid);
    assert_eq!(ok_rep.committed, Some(true));
    assert!(ok_rep.steps > 0);
    assert!(ok_rep.trigger_error.is_none());

    // 2. Overdraft transfer (500 > 100, and alt #2 EQ(A, 0) also fails): rolls back cleanly
    let fail_rep = net
        .preview_dataflow_graph(rule_transfer, Some("Transfer(AccA, AccB, 500)"), true)
        .expect("preview overdraft transfer");
    assert!(fail_rep.valid);
    assert_eq!(fail_rep.committed, Some(false));
    assert!(fail_rep.trigger_error.is_some());

    // Verify preview JSON is valid RFC 8259 JSON
    let rep_json = dataflow_preview_to_json(&fail_rep);
    assert!(parse_json(&rep_json).is_ok());

    // Verify original network was NOT mutated by either dry-run
    let bal_a = net
        .query_str("Balance(AccA, X)", QueryOptions::default())
        .expect("query AccA");
    assert_eq!(bal_a.rows.len(), 1);
    assert_eq!(
        bal_a.rows[0].bindings.get("X").map(String::as_str),
        Some("100")
    );

    // 3. Apply edited rule (change priority 10 -> 42) atomically replaces existing rule
    let mut edited = rule_transfer.clone();
    edited.priority = 42;
    let applied_ddl = net
        .apply_dataflow_graph(&edited, true)
        .expect("apply edited rule");
    assert!(applied_ddl.contains("PRIORITY=42"));
    let updated_graphs = net.list_dataflow_graphs();
    let updated_rt = updated_graphs
        .iter()
        .find(|g| g.name == "RuleTransfer")
        .expect("RuleTransfer updated");
    assert_eq!(updated_rt.priority, 42);
}

#[test]
fn living_documentation_portal_signed_ed25519_and_xss_escaped() {
    let mut net = Network::new();
    let ddl = format!(
        r#"{BANKING_AND_VR_DDL}
AlertNote:LINK(Acc:Account, Note:STR)
AlertNote(AccA, "<script>alert('xss')</script> & safe")
"#
    );
    load_ddl(&mut net, &ddl, false).expect("load ddl");

    let kp = Ed25519Keypair::from_passphrase("lead_architect", "stage13-living-docs-signer");
    let opts = LivingDocOptions {
        title: Some("Spec <Banking & VR>".to_string()),
        locale: "ru".to_string(),
        include_matrix_graph: true,
        include_trust_appendix: true,
        include_mermaid: true,
        matrix_row_class: Some("Node".to_string()),
        matrix_col_class: Some("Node".to_string()),
        generated_at: 1_770_000_000,
        signing_seed_hex: Some(kp.seed_hex()),
        signer_id: Some("lead_architect".to_string()),
    };

    let rep = net
        .generate_living_documentation(&opts)
        .expect("generate living docs");

    assert_eq!(rep.locale, "ru");
    assert!(rep.classes_count >= 2);
    assert!(rep.rules_count == 2);
    assert!(rep.associations_count >= 1);
    assert!(rep.trust_valid);
    assert_eq!(rep.doc_sha256.len(), 64);

    // Cryptographic Ed25519 signature over doc_sha256 must verify cleanly
    let pubkey = rep.signer_pubkey_hex.as_deref().expect("pubkey");
    let sig = rep.signature_hex.as_deref().expect("sig");
    verify_signature_hex(pubkey, rep.doc_sha256.as_bytes(), sig)
        .expect("Ed25519 signature over living doc digest must verify");

    // Markdown checks: RU sections, DDL, Mermaid, Matrix-Graph, SHA-256
    assert!(rep.markdown.contains("Каталог онтологии и схемы"));
    assert!(rep.markdown.contains("```mermaid"));
    assert!(rep.markdown.contains("RuleTransfer"));
    assert!(rep.markdown.contains("Matrix ↔ Graph"));
    assert!(rep.markdown.contains(&rep.doc_sha256));

    // HTML checks: self-contained, zero CDN, strictly XSS-escaped!
    assert!(rep.html.starts_with("<!doctype html>"));
    assert!(!rep.html.contains("https://cdn"));
    assert!(!rep.html.contains("<script>alert"));
    assert!(rep.html.contains("&lt;Banking &amp; VR&gt;"));

    // JSON serialization check
    let j = living_doc_report_to_json(&rep);
    let parsed = parse_json(&j).expect("valid living doc json");
    assert_eq!(
        parsed.get("doc_sha256").and_then(|v| v.as_str()),
        Some(rep.doc_sha256.as_str())
    );
}
