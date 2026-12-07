use abrial_core::{load_ddl, AbrialError, Network, QueryOptions, Value};

/// Canonical calendar scheduling rules directly from `ddl.htm:715-737` & `rules.htm:53-150`.
const CALENDAR_SCHEMA_AND_RULES: &str = r#"
Work:CLASS(Beg\Beg,Len\Len,End\End)
Beg:LINK(Beg:&Work,B_of:[INT])
End:LINK(End:&Work,End-of:[INT])
Len:LINK(Len:&Work,Len-of:[INT])
After:LINK(Before:{&Work},After:{&Work})

Rule0:RULE(Beg(W,B)=>GT(B,0))
Rule0l:RULE(Len(W,L)=>GT(L,0))
Rule1:RULE(Beg(W,B),Len(W,L)=>
  INT(E,-1),ADD(E,L),ADD(E,B),End(W,E).
Rule2:RULE(End(W,E),Len(W,L)=>
  INT(B,1),ADD(B,E),SUB(B,L),Beg(W,B).
Rule3:RULE(Beg(W,B),Len(W,L),End(W,E),INT(bx,1),ADD(bx,E),SUB(bx,L),NE(B,bx)=>
  Beg(W,bx)|
  INT(ex,-1),ADD(ex,L),ADD(ex,B),End(W,ex).
Rule4:RULE(End(W1,E),Beg(W2,B),After(W1,W2),GE(E,B)=>
  INT(x,-1),ADD(x,B),LET(E,x)|
  INT(y,1),ADD(y,E),LET(B,y).
"#;

fn get_int_prop(net: &Network, rel: &str, work: &str) -> i64 {
    let qr = net
        .query_str(&format!("{rel}({work}, V)"), QueryOptions::default())
        .unwrap();
    assert_eq!(
        qr.rows.len(),
        1,
        "expected exactly 1 {rel} value for {work}, got {:?}",
        qr.rows
    );
    match &qr.rows[0].values["V"] {
        Value::Int(i) => *i,
        other => panic!("expected Int, got {other:?}"),
    }
}

#[test]
fn calendar_rules_derive_end_beg_and_backtrack_across_alternatives() {
    let mut net = Network::new();
    load_ddl(&mut net, CALENDAR_SCHEMA_AND_RULES, true).unwrap();

    // 1. Asserting Beg(W1, 1) and Len(W1, 5) automatically derives End(W1, 5) via Rule1!
    load_ddl(&mut net, "W1:Work\nBeg(W1, 1)\nLen(W1, 5)\n", true).unwrap();
    assert_eq!(get_int_prop(&net, "Beg", "W1"), 1);
    assert_eq!(get_int_prop(&net, "Len", "W1"), 5);
    assert_eq!(get_int_prop(&net, "End", "W1"), 5);

    // 2. Asserting End(W2, 6) and Len(W2, 3) automatically derives Beg(W2, 4) via Rule2!
    load_ddl(&mut net, "W2:Work\nEnd(W2, 6)\nLen(W2, 3)\n", true).unwrap();
    assert_eq!(get_int_prop(&net, "Beg", "W2"), 4);
    assert_eq!(get_int_prop(&net, "End", "W2"), 6);

    // 3. Now assert `After(W1, W2)`: W1=[1..5] overlaps W2=[4..6]!
    //    - Rule4 Alt 1 tries `LET(E1, 3)` -> Rule2/Rule3 tries `Beg(W1, -1)` -> Rule0 `GT(-1, 0)` FAILS!
    //    - Engine backtracks W1 cleanly back to [1..5] and tries Rule4 Alt 2: `LET(B2, 6)`!
    //    - Rule1/Rule3 shifts `End(W2, 8)` -> COMMITS with W1=[1..5], W2=[6..8]!
    let after_lid = net.link_id("After").unwrap();
    let work_cls = net.class_id("Work").unwrap();
    let w1 = net.find_item(work_cls, "W1").unwrap();
    let w2 = net.find_item(work_cls, "W2").unwrap();
    let report = net.assert_fact_tx(after_lid, vec![w1, w2]).unwrap();
    assert!(report.committed);
    assert!(
        report.trace.iter().any(|l| l.contains("backtrack")),
        "expected backtracking trace, got: {:?}",
        report.trace
    );

    assert_eq!(get_int_prop(&net, "Beg", "W1"), 1);
    assert_eq!(get_int_prop(&net, "End", "W1"), 5);
    assert_eq!(get_int_prop(&net, "Beg", "W2"), 6);
    assert_eq!(get_int_prop(&net, "End", "W2"), 8);
}

#[test]
fn calendar_rules_cascade_across_chain_and_rollback_on_violation() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        &format!(
            "{CALENDAR_SCHEMA_AND_RULES}
W1:Work
W2:Work
W3:Work
Beg(W1, 1)
Len(W1, 4)
Beg(W2, 5)
Len(W2, 3)
Beg(W3, 8)
Len(W3, 2)
After(W1, W2)
After(W2, W3)
"
        ),
        true,
    )
    .unwrap();

    assert_eq!(get_int_prop(&net, "End", "W1"), 4);
    assert_eq!(get_int_prop(&net, "End", "W2"), 7);
    assert_eq!(get_int_prop(&net, "End", "W3"), 9);

    // Shift W1 start from 1 -> 10: must cascade W1=[10..13], W2=[14..16], W3=[17..18]!
    let beg_lid = net.link_id("Beg").unwrap();
    let work_cls = net.class_id("Work").unwrap();
    let w1 = net.find_item(work_cls, "W1").unwrap();
    let ten = net.create_value_object(Value::Int(10));
    net.assert_fact_tx(beg_lid, vec![w1, ten]).unwrap();

    assert_eq!(get_int_prop(&net, "Beg", "W1"), 10);
    assert_eq!(get_int_prop(&net, "End", "W1"), 13);
    assert_eq!(get_int_prop(&net, "Beg", "W2"), 14);
    assert_eq!(get_int_prop(&net, "End", "W2"), 16);
    assert_eq!(get_int_prop(&net, "Beg", "W3"), 17);
    assert_eq!(get_int_prop(&net, "End", "W3"), 18);

    // Violating Rule0 (`Beg(W1, 0)`) must roll back completely with zero dirty state!
    let zero = net.create_value_object(Value::Int(0));
    let err = net.assert_fact_tx(beg_lid, vec![w1, zero]);
    assert!(matches!(err, Err(AbrialError::TransactionRollback { .. })));

    assert_eq!(get_int_prop(&net, "Beg", "W1"), 10);
    assert_eq!(get_int_prop(&net, "End", "W1"), 13);
    assert_eq!(get_int_prop(&net, "Beg", "W2"), 14);
    assert_eq!(get_int_prop(&net, "Beg", "W3"), 17);
}

#[test]
fn transient_events_trigger_rules_and_vanish_on_commit() {
    let ddl = r#"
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

    let mut net = Network::new();
    load_ddl(&mut net, ddl, true).unwrap();

    let acc_cls = net.class_id("Account").unwrap();
    let alice = net.find_item(acc_cls, "Alice").unwrap();
    let bob = net.find_item(acc_cls, "Bob").unwrap();
    let transfer_lid = net.link_id("Transfer").unwrap();

    // 1. Valid transient event Transfer(Alice, Bob, 40) -> Alice=60, Bob=90, and event disappears!
    let amt40 = net.create_value_object(Value::Int(40));
    net.assert_event_tx(transfer_lid, vec![alice, bob, amt40])
        .unwrap();
    assert_eq!(get_int_prop(&net, "Balance", "Alice"), 60);
    assert_eq!(get_int_prop(&net, "Balance", "Bob"), 90);
    assert!(
        net.facts_of_link(transfer_lid).is_empty(),
        "transient event must be retracted on commit"
    );

    // 2. Overdraft event Transfer(Alice, Bob, 200) -> RuleNonNeg fails -> rolls back cleanly!
    let amt200 = net.create_value_object(Value::Int(200));
    let res = net.assert_event_tx(transfer_lid, vec![alice, bob, amt200]);
    assert!(matches!(res, Err(AbrialError::TransactionRollback { .. })));
    assert_eq!(get_int_prop(&net, "Balance", "Alice"), 60);
    assert_eq!(get_int_prop(&net, "Balance", "Bob"), 90);
    assert!(net.facts_of_link(transfer_lid).is_empty());
}
