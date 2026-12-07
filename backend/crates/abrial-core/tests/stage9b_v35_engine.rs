use abrial_core::{
    export_ddl, load_ddl, sha256_hex, three_way_merge, AbrialError, MergeConflictKind,
    MergeStrategy, Network, NucleoConfig, QueryOptions, Value,
};

#[test]
fn named_roles_facts_queries_vr_rules_and_strict_v16() {
    let ddl = r#"
Личность:CLASS()
ПолКласс:CLASS()
Муж:ПолКласс
Жен:ПолКласс
Иван:Личность
Пётр:Личность
Анна:Личность
Папа:Личность

Родитель:LINK(Ребёнок:{&Личность}, Родитель:{&Личность})
Пол:LINK(Кто:&Личность, Значение:{&ПолКласс})
Брат:LINK(Брат(X):{&Личность}, Брат_для(Y):{&Личность})

Родитель(Родитель=Папа, Ребёнок=Иван)
Родитель(Родитель=Папа, Ребёнок=Пётр)
Родитель(Ребёнок=Анна, Родитель=Папа)
Пол(Значение=Муж, Кто=Иван)
Пол(Кто=Пётр, Значение=Муж)
Пол(Кто=Анна, Значение=Жен)

Брат(Брат_для=Y, Брат=X) :-
    Родитель(Родитель=Z, Ребёнок=X),
    Родитель(Ребёнок=Y, Родитель=Z),
    Пол(Значение=Муж:ПолКласс, Кто=Y),
    NE(X, Y).
"#;

    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).expect("named-role DDL should load cleanly");

    // Named-role query with reversed argument order
    let qr = net
        .query_str("Брат(Брат_для=B, Брат=Анна)", QueryOptions::default())
        .unwrap();
    let mut brothers: Vec<String> = qr.rows.iter().map(|r| r.bindings["B"].clone()).collect();
    brothers.sort();
    assert_eq!(brothers, vec!["Иван", "Пётр"]);

    // Named-role query using aspect param_name (`X`/`Y`) and omitting a role in REAL query
    let qr_param = net
        .query_str("Брат(X=Анна, Y=Who)", QueryOptions::default())
        .unwrap();
    assert_eq!(qr_param.rows.len(), 2);

    // Omitting a role in a query automatically fills `_` wildcard
    let qr_omit = net
        .query_str("Родитель(Родитель=Папа)", QueryOptions::default())
        .unwrap();
    assert_eq!(qr_omit.rows.len(), 3);

    // Named roles combined with class qualification (`Obj:Class`)
    let qr_qual = net
        .query_str(
            "Пол(Значение=Муж:ПолКласс, Кто=Who)",
            QueryOptions::default(),
        )
        .unwrap();
    assert_eq!(qr_qual.rows.len(), 2);

    // Reject mixing positional and named arguments
    assert!(net
        .query_str("Родитель(Иван, Родитель=Папа)", QueryOptions::default())
        .is_err());

    // Reject unknown role and duplicate role
    assert!(net
        .query_str("Родитель(НетТакой=Папа)", QueryOptions::default())
        .is_err());
    assert!(net
        .query_str(
            "Родитель(Родитель=Папа, Родитель=Иван)",
            QueryOptions::default()
        )
        .is_err());

    // Named roles inside RULE LHS and RHS
    let rule_ddl = r#"
Tag:LINK(Target:{&Личность}, Label:[STR])
RuleTag:RULE(Пол(Значение=Муж:ПолКласс, Кто=P) => Tag(Label="M", Target=P))
Олег:Личность
Пол(Значение=Муж, Кто=Олег)
"#;
    load_ddl(&mut net, rule_ddl, true).unwrap();
    let tagged = net
        .query_str("Tag(Target=Олег, Label=L)", QueryOptions::default())
        .unwrap();
    assert_eq!(tagged.rows.len(), 1);
    assert_eq!(tagged.rows[0].bindings["L"], "\"M\"");

    // strict_v16 MUST reject named role syntax cleanly
    let mut strict_net = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    let err = load_ddl(&mut strict_net, ddl, false).unwrap_err();
    assert!(
        err.to_string().contains("strict_v16"),
        "expected strict_v16 rejection, got: {err}"
    );
}

#[test]
fn rule_priority_enabled_and_classic_export_parity() {
    let ddl = r#"
Item:CLASS()
Trigger:LINK(It:{&Item})
Winner:LINK(It:&Item, Label:[STR])
Log:LINK(It:{&Item}, Seq:[STR])

RuleLow:RULE(PRIORITY=10; Trigger(X) => Winner(X, "low"))
RuleHigh:RULE(PRIORITY=100; Trigger(X) => Winner(X, "high"))
RuleDisabled:RULE(PRIORITY=500, ENABLED=false; Trigger(X) => Winner(X, "disabled"))

A:Item
"#;

    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();

    // High-priority rule runs first; disabled priority-500 rule is skipped!
    // Wait: both RuleHigh (100) and RuleLow (10) fire, so RuleHigh writes "high" first, then RuleLow updates to "low".
    // Verify execution order in TxReport trace!
    let trig_lid = net.link_id("Trigger").unwrap();
    let a_oid = net.find_item(net.class_id("Item").unwrap(), "A").unwrap();
    let rep = net.assert_fact_tx(trig_lid, vec![a_oid]).unwrap();
    let first_try = rep
        .events
        .iter()
        .find(|e| e.kind == "try_rule")
        .and_then(|e| e.rule_name.as_deref());
    assert_eq!(first_try, Some("RuleHigh"));
    assert!(
        !rep.events
            .iter()
            .any(|e| e.rule_name.as_deref() == Some("RuleDisabled")),
        "disabled rule must not fire"
    );

    // Runtime `set_rule_priority` + `set_rule_enabled`
    net.set_rule_priority("RuleLow", 200).unwrap();
    net.set_rule_enabled("RuleHigh", false).unwrap();
    let exported = export_ddl(&net);
    assert!(exported.contains("PRIORITY=200"));
    assert!(exported.contains("ENABLED=false"));

    // Round-trip exported DDL preserves priority & enabled
    let mut net2 = Network::new();
    load_ddl(&mut net2, &exported, false).unwrap();
    let rlow = net2.rules().find(|r| r.name == "RuleLow").unwrap();
    let rhigh = net2.rules().find(|r| r.name == "RuleHigh").unwrap();
    assert_eq!(rlow.ast.priority, 200);
    assert!(!rhigh.ast.enabled);

    // Classic rule with default priority=0, enabled=true, no contracts exports with ZERO header preamble!
    let mut classic = Network::new();
    load_ddl(
        &mut classic,
        "Work:CLASS()\nBeg:LINK(W:&Work, B:[INT])\nR0:RULE(Beg(W,B)=>GT(B,0))\n",
        false,
    )
    .unwrap();
    let classic_out = export_ddl(&classic);
    assert!(
        classic_out.contains("R0:RULE(Beg(W,B) => GT(B,0))"),
        "classic rule export must stay unchanged: {classic_out}"
    );
    assert!(!classic_out.contains("PRIORITY"));
    assert!(!classic_out.contains("ENABLED"));
}

#[test]
fn static_analysis_stratification_conflicts_cycles_and_impact() {
    // 1. Unstratifiable negative cycle in VRs + conflicting UNIQ writers + mutual rule cycle
    let ddl = r#"
Node:CLASS()
Base:LINK(X:{&Node})
Slot:LINK(X:&Node, V:[INT])
P:LINK(X:{&Node})
Q:LINK(X:{&Node})
Ping:LINK(X:{&Node})
Pong:LINK(X:{&Node})

P(X) :- Base(X), ~Q(X).
Q(X) :- P(X).

RuleA:RULE(Base(X) => Slot(X, 1))
RuleB:RULE(Base(X) => Slot(X, 2))
RulePing:RULE(Ping(X) => Pong(X))
RulePong:RULE(Pong(X) => Ping(X))
"#;
    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();
    let report = net.analyze_rules();
    assert!(
        !report.stratified,
        "P -> ~Q -> P must be detected as unstratifiable"
    );
    assert!(!report.negative_cycles.is_empty());
    assert!(
        report
            .conflicts
            .iter()
            .any(|c| c.target_relation == "Slot" && c.rule_a == "RuleA" && c.rule_b == "RuleB"),
        "expected UNIQ conflict between RuleA and RuleB, got {:?}",
        report.conflicts
    );
    assert!(
        report
            .rule_cycles
            .iter()
            .any(|cyc| cyc.contains(&"RulePing".to_string())
                && cyc.contains(&"RulePong".to_string())),
        "expected RulePing <-> RulePong cycle, got {:?}",
        report.rule_cycles
    );

    // Impact analysis from `Base` reaches VR `P`, `Q` and rules `RuleA`, `RuleB` and target `Slot`
    let imp = net.impact_analysis("Base").unwrap();
    assert!(imp.direct_vrs.contains(&"P".to_string()));
    assert!(imp.transitive_vrs.contains(&"Q".to_string()));
    assert!(imp.direct_rules.contains(&"RuleA".to_string()));
    assert!(imp.direct_rules.contains(&"RuleB".to_string()));
    assert!(imp.affected_relations.contains(&"Slot".to_string()));

    // 2. Stratified negation computes exact strata (Base=0, Safe=1)
    let strat_ddl = r#"
N:CLASS()
Base:LINK(X:{&N})
Banned:LINK(X:{&N})
Allowed:LINK(X:{&N})
Allowed(X) :- Base(X), ~Banned(X).
"#;
    let mut snet = Network::new();
    load_ddl(&mut snet, strat_ddl, false).unwrap();
    let srep = snet.analyze_rules();
    assert!(srep.stratified);
    assert_eq!(srep.strata.get("Base").copied(), Some(0));
    assert_eq!(srep.strata.get("Allowed").copied(), Some(1));
}

#[test]
fn design_by_contract_require_ensure_and_embedded_tests() {
    let ddl = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
Audit:LINK(Acc:{&Account}, Status:[STR])

RuleTransfer:RULE(
  PRIORITY=50,
  REQUIRE(GT(Amt, 0)),
  ENSURE(GE(Bf, 0));
  Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
    INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
    INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt)
)

RuleFallback:RULE(
  ENSURE(GE(Val, 10));
  Adjust(Acc, Val), Balance(Acc, Cur) =>
    LET(Cur, Val) |
    LET(Cur, 10), Audit(Acc, "clamped")
)

Alice:Account
Bob:Account
Balance(Alice, 100)
Balance(Bob, 50)

TestZeroRejected:TEST(
  EVENT(Transfer(Alice, Bob, 0)),
  EXPECT_ROLLBACK
)
TestOverdraftRejected:TEST(
  EVENT(Transfer(Alice, Bob, 500)),
  EXPECT_ROLLBACK
)
TestValidTransfer:TEST(
  EVENT(Transfer(Alice, Bob, 25)),
  EXPECT(Balance(Alice, 75)),
  EXPECT(Balance(Bob, 75)),
  EXPECT_EMPTY(Balance(Alice, 100))
)
"#;

    let mut net = Network::new();
    let rep = load_ddl(&mut net, ddl, false).unwrap();
    assert_eq!(rep.tests_loaded, 3);

    // 1. Run embedded tests — must ALL pass on isolated clones without mutating live balances!
    let suite = net.run_tests();
    assert_eq!(suite.total, 3);
    assert_eq!(suite.passed, 3, "suite: {suite:?}");
    assert_eq!(suite.failed, 0);

    // Live DB must still have Alice=100, Bob=50!
    let alice_bal = net
        .query_str("Balance(Alice, V)", QueryOptions::default())
        .unwrap();
    assert_eq!(alice_bal.rows[0].bindings["V"], "100");

    // 2. Verify REQUIRE emits `contract_require_fail` event on rollback
    let tr_lid = net.link_id("Transfer").unwrap();
    let alice = net
        .find_item(net.class_id("Account").unwrap(), "Alice")
        .unwrap();
    let bob = net
        .find_item(net.class_id("Account").unwrap(), "Bob")
        .unwrap();
    let zero = net.create_value_object(Value::Int(0));
    let err = net
        .assert_event_tx(tr_lid, vec![alice, bob, zero])
        .unwrap_err();
    match err {
        AbrialError::TransactionRollback { events, reason, .. } => {
            assert!(reason.contains("REQUIRE"), "reason: {reason}");
            assert!(events.iter().any(|e| e.kind == "contract_require_fail"));
        }
        other => panic!("expected TransactionRollback, got {other:?}"),
    }

    // 3. Verify ENSURE failure on alt #1 backtracks cleanly to alt #2!
    // Wait: RuleFallback ENSURE checks GE(Val, 10) vs Val=3 -> let's test ENSURE on mutated Cur instead:
    let ens_ddl = r#"
ClampRule:RULE(
  ENSURE(GE(Cur, 10));
  TrySet(Acc, Target), Balance(Acc, Cur) =>
    LET(Cur, Target) |
    LET(Cur, 10), Audit(Acc, "fallback_used")
)
"#;
    load_ddl(&mut net, ens_ddl, false).unwrap();
    let ts_lid = net.link_id("TrySet").unwrap();
    let three = net.create_value_object(Value::Int(3));
    let tx = net.assert_event_tx(ts_lid, vec![alice, three]).unwrap();
    assert!(tx.events.iter().any(|e| e.kind == "contract_ensure_fail"));
    let clamped = net
        .query_str("Balance(Alice, V)", QueryOptions::default())
        .unwrap();
    assert_eq!(clamped.rows[0].bindings["V"], "10");
    let aud = net
        .query_str("Audit(Alice, S)", QueryOptions::default())
        .unwrap();
    assert_eq!(aud.rows[0].bindings["S"], "\"fallback_used\"");

    // 4. Export DDL round-trip preserves REQUIRE, ENSURE, and TEST!
    let exported = export_ddl(&net);
    assert!(exported.contains("REQUIRE("));
    assert!(exported.contains("ENSURE("));
    assert!(exported.contains("TestValidTransfer:TEST("));
    let mut net2 = Network::new();
    load_ddl(&mut net2, &exported, false).unwrap();
    assert_eq!(net2.tests().count(), 3);

    // 5. strict_v16 rejects RULE directives and TEST
    let mut snet = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    assert!(load_ddl(&mut snet, ddl, false).is_err());
}

#[test]
fn explain_query_real_virt_recursive_and_indexed_key_recheck() {
    let ddl = r#"
Node:CLASS()
Edge:LINK(From:{&Node}, To:{&Node})
Reach:LINK(Src:{&Node}, Dst:{&Node})
Rec:LINK(Owner:{&Node}, Code:[INT], KEY(Owner, Code))

A:Node
B:Node
C:Node
Edge(A, B)
Edge(B, C)
Edge(C, A)
Rec(A, 10)
Rec(A, 20)

Reach(X, Y) :- Edge(X, Y).
Reach(X, Z) :- Edge(X, Y), Reach(Y, Z).
"#;
    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. REAL indexed lookup plan + analyze
    let plan_real = net
        .explain_query("Edge(A, Y)", QueryOptions::default(), true)
        .unwrap();
    assert_eq!(plan_real.relation_type, "REAL");
    assert!(plan_real.strategy.starts_with("AspectObjIndex"));
    assert_eq!(plan_real.selected_slot.as_deref(), Some("From"));
    assert_eq!(plan_real.estimated_rows, 1);
    assert_eq!(plan_real.actual_rows, Some(1));
    assert!(plan_real.actual_steps.unwrap_or(0) >= 1);

    // 2. REAL full scan plan
    let plan_scan = net
        .explain_query("Edge(X, Y)", QueryOptions::default(), false)
        .unwrap();
    assert_eq!(plan_scan.strategy, "FullLinkScan");
    assert_eq!(plan_scan.estimated_rows, 3);

    // 3. Recursive VIRT plan with tabling + analyze
    let plan_virt = net
        .explain_query("Reach(A, Z)", QueryOptions::default(), true)
        .unwrap();
    assert_eq!(plan_virt.relation_type, "VIRT");
    assert!(plan_virt.uses_tabling);
    assert_eq!(plan_virt.clauses.len(), 2);
    assert!(plan_virt.clauses[1].recursive);
    assert_eq!(plan_virt.actual_rows, Some(3));

    // 4. Indexed KEY recheck on `set_object_value` (mutating Code=20 -> 10 must reject with KeyViolation!)
    let rec_lid = net.link_id("Rec").unwrap();
    let rec_facts = net.facts_of_link(rec_lid);
    let val_20_oid = rec_facts
        .iter()
        .filter_map(|&fid| net.fact(fid))
        .find_map(|f| {
            let oid = f.args[1];
            if net.object(oid).and_then(|o| o.value.as_ref()) == Some(&Value::Int(20)) {
                Some(oid)
            } else {
                None
            }
        })
        .unwrap();
    let err = net
        .set_object_value(val_20_oid, Value::Int(10))
        .unwrap_err();
    assert!(matches!(err, AbrialError::KeyViolation { .. }));
    // Mutating to non-colliding value 30 succeeds
    net.set_object_value(val_20_oid, Value::Int(30)).unwrap();
}

#[test]
fn sha256_nist_vectors_fact_provenance_and_counterfactual_why_not() {
    // FIPS 180-4 official NIST SHA-256 test vectors
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    // Banking schema for provenance & counterfactual Why-Not
    let ddl = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
RuleTransfer:RULE(
  REQUIRE(GT(Amt, 0));
  Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
    INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
    INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt)
)
Alice:Account
Bob:Account
Balance(Alice, 100)
Balance(Bob, 50)
"#;
    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. Counterfactual Why-Not on overdraft Transfer(Alice, Bob, 500)
    let wn = net
        .explain_why_not("Transfer(Alice, Bob, 500)", true)
        .unwrap();
    assert!(!wn.succeeded);
    assert!(wn.rollback_reason.is_some());
    assert!(
        wn.suggestions.iter().any(|s| {
            s.verified && s.candidate_expr.as_deref() == Some("Transfer(Alice, Bob, 100)")
        }),
        "expected verified boundary suggestion Transfer(Alice, Bob, 100), got: {:?}",
        wn.suggestions
    );
    assert!(
        wn.suggestions
            .iter()
            .any(|s| { s.verified && s.candidate_expr.as_deref() == Some("Balance(Alice, 500)") }),
        "expected verified DB fact suggestion Balance(Alice, 500), got: {:?}",
        wn.suggestions
    );

    // 2. Fact provenance (`why_fact`) recorded on committed rule transaction
    let tr_lid = net.link_id("Transfer").unwrap();
    let alice = net
        .find_item(net.class_id("Account").unwrap(), "Alice")
        .unwrap();
    let bob = net
        .find_item(net.class_id("Account").unwrap(), "Bob")
        .unwrap();
    let amt = net.create_value_object(Value::Int(40));
    net.assert_event_tx(tr_lid, vec![alice, bob, amt]).unwrap();

    let bal_lid = net.link_id("Balance").unwrap();
    let alice_fid = net.facts_for_slot_arg(bal_lid, 0, alice)[0];
    let prov = net
        .why_fact(alice_fid)
        .expect("Balance(Alice) updated by RuleTransfer must have FactProvenance");
    assert!(prov.root_trigger.contains("Transfer"));
    assert_eq!(prov.derived_by_rule.as_deref(), Some("RuleTransfer"));
    assert_eq!(prov.tx_hash.len(), 64);
}

#[test]
fn semantic_three_way_merge_clean_conflicts_and_strategies() {
    let base_ddl = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
Tag:LINK(Acc:{&Account}, Name:[STR])
Alice:Account
Bob:Account
Balance(Alice, 100)
Balance(Bob, 50)
"#;

    let mut base = Network::new();
    load_ddl(&mut base, base_ddl, false).unwrap();

    // 1. Clean non-overlapping edits on `ours` (Alice=120 + Tag) and `theirs` (Bob=75 + Charlie)
    let mut ours = base.clone();
    load_ddl(&mut ours, "Tag(Alice, \"vip\")\n", false).unwrap();
    let bal_lid = ours.link_id("Balance").unwrap();
    let alice_o = ours
        .find_item(ours.class_id("Account").unwrap(), "Alice")
        .unwrap();
    let alice_val = ours
        .fact(ours.facts_for_slot_arg(bal_lid, 0, alice_o)[0])
        .unwrap()
        .args[1];
    ours.set_object_value(alice_val, Value::Int(120)).unwrap();

    let mut theirs = base.clone();
    load_ddl(
        &mut theirs,
        "Charlie:Account\nBalance(Charlie, 30)\n",
        false,
    )
    .unwrap();
    let bob_t = theirs
        .find_item(theirs.class_id("Account").unwrap(), "Bob")
        .unwrap();
    let bob_val = theirs
        .fact(theirs.facts_for_slot_arg(bal_lid, 0, bob_t)[0])
        .unwrap()
        .args[1];
    theirs.set_object_value(bob_val, Value::Int(75)).unwrap();

    let clean = three_way_merge(&base, &ours, &theirs, MergeStrategy::Strict, false).unwrap();
    assert!(clean.ok, "clean merge conflicts: {:?}", clean.conflicts);
    assert!(clean.conflicts.is_empty());
    let merged = clean.merged_network.unwrap();
    assert_eq!(
        merged
            .query_str("Balance(Alice, V)", QueryOptions::default())
            .unwrap()
            .rows[0]
            .bindings["V"],
        "120"
    );
    assert_eq!(
        merged
            .query_str("Balance(Bob, V)", QueryOptions::default())
            .unwrap()
            .rows[0]
            .bindings["V"],
        "75"
    );
    assert_eq!(
        merged
            .query_str("Balance(Charlie, V)", QueryOptions::default())
            .unwrap()
            .rows[0]
            .bindings["V"],
        "30"
    );

    // 2. Concurrent conflicting writes to the SAME UNIQ slot `Balance(Alice)` (ours=120, theirs=200)
    let mut theirs_conflict = base.clone();
    let alice_t = theirs_conflict
        .find_item(theirs_conflict.class_id("Account").unwrap(), "Alice")
        .unwrap();
    let alice_val_t = theirs_conflict
        .fact(theirs_conflict.facts_for_slot_arg(bal_lid, 0, alice_t)[0])
        .unwrap()
        .args[1];
    theirs_conflict
        .set_object_value(alice_val_t, Value::Int(200))
        .unwrap();

    let strict_rep =
        three_way_merge(&base, &ours, &theirs_conflict, MergeStrategy::Strict, false).unwrap();
    assert!(!strict_rep.ok);
    assert!(strict_rep
        .conflicts
        .iter()
        .any(|c| c.kind == MergeConflictKind::UniqSlotConflict));

    // Resolve with `Ours` -> Alice=120
    let ours_rep =
        three_way_merge(&base, &ours, &theirs_conflict, MergeStrategy::Ours, false).unwrap();
    assert!(ours_rep.ok);
    assert_eq!(
        ours_rep
            .merged_network
            .unwrap()
            .query_str("Balance(Alice, V)", QueryOptions::default())
            .unwrap()
            .rows[0]
            .bindings["V"],
        "120"
    );

    // Resolve with `Theirs` -> Alice=200
    let theirs_rep =
        three_way_merge(&base, &ours, &theirs_conflict, MergeStrategy::Theirs, false).unwrap();
    assert!(theirs_rep.ok);
    assert_eq!(
        theirs_rep
            .merged_network
            .unwrap()
            .query_str("Balance(Alice, V)", QueryOptions::default())
            .unwrap()
            .rows[0]
            .bindings["V"],
        "200"
    );
}
