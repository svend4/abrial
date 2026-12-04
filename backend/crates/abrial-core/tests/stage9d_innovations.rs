use abrial_core::{
    export_ddl, export_ukif, import_ukif, load_ddl, ConfidenceFactors, CrdtOpKind, CrdtReplica,
    FactConfidence, LtlFormula, Network, NlRuleExample, NucleoConfig, QueryOptions, TemporalMeta,
};

#[test]
fn temporal_valid_ttl_sweep_and_ltl_verifier() {
    let mut net = Network::new();
    let ddl = r#"
Patient:CLASS()
Status:CLASS()
Alice:Patient
Admitted:Status
Discharged:Status
Alert:LINK(P:{&Patient}, Msg:[STR])
State:LINK(P:{&Patient}, S:{&Status})
RuleOnExpire:RULE(ExpiredEvent(P) => Alert(P, "TTL_EXPIRED"))

State(Alice, Admitted) @VALID(100..200) @CONF(0.95)
State(Alice, Discharged) @VALID(201..400)
Alert(Alice, "TempToken") @TTL(50, 100, "ExpiredEvent(Alice)")
"#;
    load_ddl(&mut net, ddl, false).expect("load temporal DDL");

    // 1. Point-in-time queries
    let q150 = net
        .query_at_time("State(Alice, S)", 150, QueryOptions::default())
        .expect("query at 150");
    assert_eq!(q150.rows.len(), 1);
    assert_eq!(q150.rows[0].bindings["S"], "Admitted");

    let q250 = net
        .query_at_time("State(Alice, S)", 250, QueryOptions::default())
        .expect("query at 250");
    assert_eq!(q250.rows.len(), 1);
    assert_eq!(q250.rows[0].bindings["S"], "Discharged");

    let q50 = net
        .query_at_time("State(Alice, S)", 50, QueryOptions::default())
        .expect("query at 50");
    assert!(q50.rows.is_empty());

    // 2. Historical diff: past_not_present
    let diff = net
        .past_not_present("State", 150, 250)
        .expect("past_not_present");
    assert_eq!(diff.disappeared_facts.len(), 1);
    assert!(diff.disappeared_facts[0].contains("Admitted"));

    // 3. Discrete-time LTL verification over sampled timeline
    let timeline = vec![100, 150, 200, 201, 300];
    let r_eventually = net
        .verify_ltl(
            &LtlFormula::Eventually("State(Alice, Discharged)".to_string()),
            &timeline,
            QueryOptions::default(),
        )
        .expect("EVENTUALLY");
    assert!(r_eventually.satisfied);
    assert_eq!(r_eventually.witness_or_counterexample_ts, Some(201));

    let r_implies = net
        .verify_ltl(
            &LtlFormula::ImpliesEventually {
                p: "State(Alice, Admitted)".to_string(),
                q: "State(Alice, Discharged)".to_string(),
            },
            &timeline,
            QueryOptions::default(),
        )
        .expect("IMPLIES_EVENTUALLY");
    assert!(r_implies.satisfied);

    let r_until = net
        .verify_ltl(
            &LtlFormula::Until {
                p: "State(Alice, Admitted)".to_string(),
                q: "State(Alice, Discharged)".to_string(),
            },
            &timeline,
            QueryOptions::default(),
        )
        .expect("UNTIL");
    assert!(r_until.satisfied);

    let r_always_admitted = net
        .verify_ltl(
            &LtlFormula::Always("State(Alice, Admitted)".to_string()),
            &timeline,
            QueryOptions::default(),
        )
        .expect("ALWAYS");
    assert!(!r_always_admitted.satisfied);
    assert_eq!(r_always_admitted.witness_or_counterexample_ts, Some(201));

    // 4. DDL serializer round-trip preserves @VALID, @TTL, @CONF
    let exported = export_ddl(&net);
    assert!(
        exported.contains("@VALID(100..200)"),
        "exported:\n{exported}"
    );
    assert!(exported.contains("@CONF(0.95)"), "exported:\n{exported}");
    assert!(exported.contains("@TTL(50,100"), "exported:\n{exported}");

    // 5. UKIF v1.0 round-trip preserves temporal & confidence metadata
    let ukif = export_ukif(&net, 1_700_000_000);
    let mut restored = Network::new();
    let irep = import_ukif(&mut restored, &ukif, false).expect("import UKIF");
    assert_eq!(irep.facts_imported, 3);
    let q_restored = restored
        .query_at_time("State(Alice, S)", 150, QueryOptions::default())
        .expect("restored temporal query");
    assert_eq!(q_restored.rows.len(), 1);
    assert_eq!(q_restored.rows[0].bindings["S"], "Admitted");

    // 6. Sweep expired at t=160 expires TempToken (created_at=100, ttl=50 -> end=150) & fires ExpiredEvent
    let sweep = net.sweep_expired(160, true).expect("sweep_expired");
    assert_eq!(sweep.expired_fact_ids.len(), 1);
    assert_eq!(sweep.triggered_events, vec!["ExpiredEvent(Alice)"]);
    let alerts = net
        .query_str("Alert(Alice, M)", QueryOptions::default())
        .expect("alerts after expire");
    assert!(
        alerts.rows.iter().any(|r| r
            .bindings
            .get("M")
            .map(|s| s.contains("TTL_EXPIRED"))
            .unwrap_or(false)),
        "expected TTL_EXPIRED alert from expiration rule, got {:?}",
        alerts.rows
    );
}

#[test]
fn confidence_calibration_do_calculus_and_rca() {
    let mut net = Network::new();
    let ddl = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RiskFlag:LINK(Acc:{&Account}, Level:[STR])
RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
RuleLowBal:RULE(Balance(A, V), LT(V, 30) => RiskFlag(A, "HIGH_RISK"))
RuleTransfer:RULE(Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
  INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
  INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt))

Alice:Account
Bob:Account
Balance(Alice, 100) @CONF(0.92)
Balance(Bob, 50) @CONF(0.35)
"#;
    load_ddl(&mut net, ddl, false).expect("load banking DDL");

    // 1. 5-factor confidence evaluation + escalation decisions + freshness decay
    let bal_lid = net.link_id("Balance").unwrap();
    let fids = net.facts_of_link(bal_lid);
    assert_eq!(fids.len(), 2);

    let alice_fid = fids[0];
    let bob_fid = fids[1];
    let c_alice = net
        .evaluate_fact_confidence(alice_fid, None)
        .expect("eval alice");
    assert_eq!(c_alice.decision, "APPROVE");
    assert!(c_alice.score >= 0.80);

    let c_bob = net
        .evaluate_fact_confidence(bob_fid, None)
        .expect("eval bob");
    assert_eq!(c_bob.decision, "DECLINE");
    assert!(c_bob.score < 0.45);

    // Attach TTL and verify freshness decay lowers decision to MANUAL_REVIEW or DECLINE
    net.set_fact_temporal(
        alice_fid,
        TemporalMeta {
            valid_from: None,
            valid_to: None,
            created_at: 1000,
            ttl_seconds: Some(100),
            on_expire_event: None,
        },
    )
    .expect("set temporal");
    net.set_fact_confidence(
        alice_fid,
        FactConfidence {
            factors: ConfidenceFactors {
                data_quality: 0.78,
                rule_validity: 0.82,
                model_agreement: 0.75,
                data_freshness: 1.0,
                semantic_coverage: 0.78,
            },
            source: Some("bank_ledger".to_string()),
            approve_threshold: 0.80,
            decline_threshold: 0.45,
        },
    )
    .expect("set conf");
    let decayed = net
        .evaluate_fact_confidence(alice_fid, Some(1090))
        .expect("eval decayed");
    assert!(
        decayed.factors.data_freshness <= 0.30,
        "expected decayed freshness <= 0.30, got {}",
        decayed.factors.data_freshness
    );
    assert_eq!(decayed.decision, "MANUAL_REVIEW");

    // 2. Causal do-calculus intervention: Transfer(Alice, Bob, 80) drops Alice to 20 -> triggers HIGH_RISK!
    let do_ok = net
        .intervene_predict("Transfer(Alice, Bob, 80)", "RiskFlag(Alice, L)", true)
        .expect("do intervention");
    assert!(do_ok.committed);
    assert!(do_ok.causal_effect_detected);
    assert!(do_ok.baseline_rows.is_empty());
    assert_eq!(do_ok.added_rows.len(), 1);
    assert!(do_ok.added_rows[0].contains("HIGH_RISK"));

    // Original network must be completely untouched by do-calculus simulation!
    assert!(net
        .query_str("RiskFlag(Alice, L)", QueryOptions::default())
        .unwrap()
        .rows
        .is_empty());

    // Overdraft intervention Transfer(Alice, Bob, 500) must rollback under RuleNonNeg!
    let do_fail = net
        .intervene_predict("Transfer(Alice, Bob, 500)", "Balance(Alice, V)", true)
        .expect("do overdraft");
    assert!(!do_fail.committed);
    assert!(do_fail.rollback_reason.is_some());

    // 3. Real execution + Automated Root-Cause Analysis (RCA)
    let tr_lid = net.link_id("Transfer").unwrap();
    let alice_oid = net
        .find_item(net.class_id("Account").unwrap(), "Alice")
        .unwrap();
    let bob_oid = net
        .find_item(net.class_id("Account").unwrap(), "Bob")
        .unwrap();
    let amt_oid = net.create_value_object(abrial_core::Value::Int(80));
    let tx = net
        .assert_event_tx(tr_lid, vec![alice_oid, bob_oid, amt_oid])
        .expect("execute transfer");
    assert!(tx.committed);

    let rf_lid = net.link_id("RiskFlag").unwrap();
    let rf_fid = net.facts_of_link(rf_lid)[0];
    let rca = net.root_cause_analysis(Some(rf_fid), None).expect("RCA");
    assert_eq!(rca.derived_by_rule.as_deref(), Some("RuleLowBal"));
    assert!(
        rca.upstream_relations.contains(&"Balance".to_string()),
        "expected Balance upstream, got {:?}",
        rca.upstream_relations
    );
    assert!(!rca.candidates.is_empty());
}

#[test]
fn neuro_symbolic_cosine_and_verified_nl_rule_compiler() {
    let mut net = Network::new();
    let ddl = r#"
Doc:CLASS()
Title:LINK(D:&Doc, T:[STR])
Topic:LINK(D:{&Doc}, Name:[STR])
SimilarDoc:LINK(A(X):{&Doc}, B(Y):{&Doc}, Sim(S):[NUM])

D1:Doc
D2:Doc
D3:Doc
Title(D1, "graph semantic database reasoning engine")
Title(D2, "semantic graph knowledge reasoning system")
Title(D3, "chocolate cake vanilla frosting recipe")

SimilarDoc(X, Y, S) :- Title(X, Tx), Title(Y, Ty), NE(X, Y), COSINE(X, Y, S), GT(S, 0.25).
"#;
    load_ddl(&mut net, ddl, false).expect("load neuro DDL");

    // 1. COSINE primitive inside VR finds D1 <-> D2 semantically similar, excludes D3!
    let sim = net
        .query_str("SimilarDoc(D1, Y, S)", QueryOptions::default())
        .expect("SimilarDoc query");
    assert_eq!(sim.rows.len(), 1);
    assert_eq!(sim.rows[0].bindings["Y"], "D2");

    // 2. Hybrid semantic search
    let hits = net
        .semantic_nearest("semantic graph database", Some("Doc"), 2, 0.0)
        .expect("semantic_nearest");
    assert_eq!(hits.len(), 2);
    assert_ne!(hits[0].name, "D3");

    // 3. External embedding upload overrides local hash embedder
    let d3_oid = net.find_item(net.class_id("Doc").unwrap(), "D3").unwrap();
    let d1_oid = net.find_item(net.class_id("Doc").unwrap(), "D1").unwrap();
    net.set_embedding(d1_oid, "ext-v1".to_string(), vec![1.0, 0.0, 0.0])
        .unwrap();
    net.set_embedding(d3_oid, "ext-v1".to_string(), vec![0.99, 0.1, 0.0])
        .unwrap();
    let q_cos = net
        .query_str("COSINE(D1, D3, S)", QueryOptions::default())
        .expect("direct COSINE");
    assert_eq!(q_cos.rows.len(), 1);
    let sim_val = q_cos.rows[0].bindings["S"].parse::<f64>().unwrap();
    assert!(
        sim_val > 0.95,
        "expected external cosine > 0.95, got {sim_val}"
    );

    // 4. Schema-aware NL -> DDL Rule Compiler with 4-step verification gate (EN & RU)
    let mut bank = Network::new();
    load_ddl(
        &mut bank,
        r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
Alert:LINK(Acc:{&Account}, Flag:[STR])
Alice:Account
Bob:Account
"#,
        false,
    )
    .unwrap();

    let report = bank
        .compile_nl_to_rule(
            "Если Balance < 100 то добавить Alert",
            Some("RuleLowBalNL"),
            None,
            &[
                NlRuleExample {
                    label: "low balance triggers alert".to_string(),
                    setup_facts: vec![],
                    trigger_expr: "Balance(Alice, 50)".to_string(),
                    is_event: false,
                    expect_query: Some("Alert(Alice, X)".to_string()),
                    expect_empty: None,
                    expect_rollback: false,
                },
                NlRuleExample {
                    label: "high balance does not trigger".to_string(),
                    setup_facts: vec![],
                    trigger_expr: "Balance(Bob, 250)".to_string(),
                    is_event: false,
                    expect_query: None,
                    expect_empty: Some("Alert(Bob, X)".to_string()),
                    expect_rollback: false,
                },
            ],
        )
        .expect("compile_nl_to_rule");

    assert!(report.syntax_ok, "report: {report:?}");
    assert!(report.schema_ok, "report: {report:?}");
    assert!(report.stratified, "report: {report:?}");
    assert!(report.all_verified, "report: {report:?}");
    assert!(report.generated_ddl.contains("RuleLowBalNL:RULE("));
    assert!(report.generated_ddl.contains("LT("));
}

#[test]
fn ai2dtab_2d_matrix_and_combine_cards() {
    let mut net = Network::new();
    let ddl = r#"
Product:CLASS()
Quarter:CLASS()
Sales:LINK(P:{&Product}, Q:{&Quarter}, Rev:[INT])
Margin:LINK(P:&Product, Pct:[INT])
RuleBonus:RULE(Sales(P, Q, R), GT(R, 100) => Margin(P, 25))

Alpha:Product
Beta:Product
Q1:Quarter
Q2:Quarter
Sales(Alpha, Q1, 150) @CONF(0.95)
Sales(Beta, Q1, 80) @CONF(0.60)
Margin(Alpha, 30) @CONF(0.90)
Margin(Beta, 10) @CONF(0.50)
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    let mat = net
        .project_2d_matrix("Product", "Quarter", Some("Sales"))
        .expect("project_2d_matrix");
    assert_eq!(mat.rows.len(), 2);
    assert_eq!(mat.cols.len(), 2);
    assert_eq!(mat.total_cards, 2);
    assert!(mat.avg_score_10 > 0.0 && mat.avg_score_10 <= 10.0);

    // Every Sales card must preview RuleBonus as impacted rule!
    let all_cards: Vec<_> = mat.cells.values().flatten().collect();
    assert!(all_cards
        .iter()
        .all(|c| c.impacted_rules.contains(&"RuleBonus".to_string())));

    // Combine Alpha + Beta into Gamma with confidence-weighted merge of Margin
    let alpha_oid = net
        .find_item(net.class_id("Product").unwrap(), "Alpha")
        .unwrap();
    let beta_oid = net
        .find_item(net.class_id("Product").unwrap(), "Beta")
        .unwrap();
    let comb = net
        .combine_cards(alpha_oid, beta_oid, "Gamma", false)
        .expect("combine_cards");
    assert_eq!(comb.target_name, "Gamma");
    assert_eq!(comb.facts_written, 1);
    // Weighted average of 30 @ 0.90 and 10 @ 0.50 = (27 + 5)/1.4 = 22.86 -> 23
    assert_eq!(
        comb.merged_attributes.get("Margin").map(String::as_str),
        Some("23")
    );
    assert!(!comb.resolved_conflicts.is_empty());
}

#[test]
fn crdt_bidirectional_convergence_and_rule_conflict_isolation() {
    let base_ddl = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
Alice:Account
Bob:Account
"#;
    let mut net_a = Network::new();
    let mut net_b = Network::new();
    load_ddl(&mut net_a, base_ddl, false).unwrap();
    load_ddl(&mut net_b, base_ddl, false).unwrap();

    let mut rep_a = CrdtReplica::new("peer-a");
    let mut rep_b = CrdtReplica::new("peer-b");

    // Peer A asserts Alice=100 locally
    let op_a1 = rep_a.record_local(CrdtOpKind::AssertFact {
        expr: "Balance(Alice, 100)".to_string(),
    });
    // Peer B asserts Bob=50 AND an invalid Alice=-20 (violates RuleNonNeg!)
    let op_b1 = rep_b.record_local(CrdtOpKind::AssertFact {
        expr: "Balance(Bob, 50)".to_string(),
    });
    let op_b2_bad = rep_b.record_local(CrdtOpKind::AssertFact {
        expr: "Balance(Alice, -20)".to_string(),
    });

    // Apply each peer's own valid ops directly:
    load_ddl(&mut net_a, "Balance(Alice, 100)", true).unwrap();
    load_ddl(&mut net_b, "Balance(Bob, 50)", true).unwrap();

    // Sync B's ops into A: Bob=50 succeeds, Alice=-20 recorded as rule conflict!
    let sync_into_a = rep_a
        .sync_remote(&mut net_a, &[op_b1.clone(), op_b2_bad.clone()], 0, true)
        .expect("sync into A");
    assert_eq!(sync_into_a.applied_count, 1);
    assert_eq!(sync_into_a.conflicts.len(), 1);
    assert_eq!(sync_into_a.conflicts[0].op_id, op_b2_bad.op_id);
    assert_eq!(sync_into_a.delta_for_peer.len(), 1);
    assert_eq!(sync_into_a.delta_for_peer[0].op_id, op_a1.op_id);

    // Sync A's delta into B: Alice=100 succeeds; re-syncing is 100% idempotent!
    let sync_into_b = rep_b
        .sync_remote(&mut net_b, &sync_into_a.delta_for_peer, 0, true)
        .expect("sync into B");
    assert_eq!(sync_into_b.applied_count, 1);
    assert!(sync_into_b.conflicts.is_empty());

    let dup_sync = rep_b
        .sync_remote(&mut net_b, &sync_into_a.delta_for_peer, 0, true)
        .expect("dup sync");
    assert_eq!(dup_sync.applied_count, 0);
    assert_eq!(dup_sync.skipped_duplicates, 1);

    // Both replicas now converge to the exact same canonical set of DDL statements!
    let mut lines_a: Vec<String> = export_ddl(&net_a).lines().map(String::from).collect();
    let mut lines_b: Vec<String> = export_ddl(&net_b).lines().map(String::from).collect();
    lines_a.sort();
    lines_b.sort();
    assert_eq!(lines_a, lines_b);
}

#[test]
fn strict_v16_isolates_stage9d_extensions() {
    let mut net = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    let err = load_ddl(
        &mut net,
        r#"
P:CLASS()
A:P
Tag:LINK(X:{&P}, V:[STR])
Tag(A, "hi") @VALID(1..10)
"#,
        false,
    )
    .expect_err("strict_v16 must reject @VALID/@TTL/@CONF");
    assert!(err.to_string().contains("strict_v16"));

    let cos_err = net
        .query_str("COSINE(A, A, S)", QueryOptions::default())
        .expect_err("strict_v16 must reject COSINE primitive");
    assert!(cos_err.to_string().contains("unknown"));
}
