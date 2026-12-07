use abrial_core::{export_ddl, load_ddl, AbrialError, Categ, Network, QueryOptions, Value};

#[test]
fn export_and_reload_preserves_anonymous_struct_objects_and_list_move_order() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
Playlist:CLASS()
Track:CLASS()
Payload:CLASS()
CATEG(Payload, DATA)
Contains:LINK(Pl:(&Playlist), Item:(&Track))
Tagged:LINK(Who:&Playlist, Meta:&Payload)
MetaNote:LINK(Owner:&Payload, Text:[STR])

Mix1:Playlist
T1:Track
T2:Track
T3:Track
Contains(Mix1, T1)
Contains(Mix1, T2)
Contains(Mix1, T3)
"#,
        false,
    )
    .unwrap();

    // Create an anonymous DATA object and attach facts to it.
    let payload_cls = net.class_id("Payload").unwrap();
    let pl_cls = net.class_id("Playlist").unwrap();
    let mix1 = net.find_item(pl_cls, "Mix1").unwrap();
    let anon = net.create_data_object(payload_cls).unwrap();
    assert_eq!(net.class_def(payload_cls).unwrap().categ, Categ::Data);

    let tagged_lid = net.link_id("Tagged").unwrap();
    let note_lid = net.link_id("MetaNote").unwrap();
    net.assert_fact(tagged_lid, vec![mix1, anon]).unwrap();
    let txt = net.create_value_object(Value::Str("lossless-meta".to_string()));
    net.assert_fact(note_lid, vec![anon, txt]).unwrap();

    // Reorder the LIST aspect via MOVE: move T3 to index 0 => [T3, T1, T2].
    let contains_lid = net.link_id("Contains").unwrap();
    let initial_fids = net.facts_for_slot_arg(contains_lid, 0, mix1);
    assert_eq!(initial_fids.len(), 3);
    let fid_t3 = initial_fids[2];
    net.move_list_fact(contains_lid, 0, mix1, fid_t3, 0)
        .unwrap();

    let exported = export_ddl(&net);
    assert!(
        exported.contains(&format!("#{}:Payload", anon.get())),
        "expected anonymous struct declaration in export:\n{exported}"
    );

    // Reload exported DDL into a brand-new Network and verify exact preservation!
    let mut restored = Network::new();
    load_ddl(&mut restored, &exported, false).unwrap();

    let r_pl_cls = restored.class_id("Playlist").unwrap();
    let r_mix1 = restored.find_item(r_pl_cls, "Mix1").unwrap();
    let r_contains = restored.link_id("Contains").unwrap();
    let r_order: Vec<String> = restored
        .facts_for_slot_arg(r_contains, 0, r_mix1)
        .into_iter()
        .map(|fid| restored.display_object(restored.fact(fid).unwrap().args[1]))
        .collect();
    assert_eq!(r_order, vec!["T3", "T1", "T2"]);

    // Verify anonymous DATA object linked to Mix1 retained its MetaNote!
    let r_tagged = restored.link_id("Tagged").unwrap();
    let tagged_facts = restored.facts_for_slot_arg(r_tagged, 0, r_mix1);
    assert_eq!(tagged_facts.len(), 1);
    let r_anon = restored.fact(tagged_facts[0]).unwrap().args[1];
    assert!(restored.object(r_anon).unwrap().name.is_none());

    let r_note = restored.link_id("MetaNote").unwrap();
    let note_facts = restored.facts_for_slot_arg(r_note, 0, r_anon);
    assert_eq!(note_facts.len(), 1);
    let val_oid = restored.fact(note_facts[0]).unwrap().args[1];
    assert_eq!(
        restored.object(val_oid).unwrap().value,
        Some(Value::Str("lossless-meta".to_string()))
    );
}

#[test]
fn structured_tx_trace_events_record_try_backtrack_commit_and_rollback() {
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

    let acc_cls = net.class_id("Account").unwrap();
    let alice = net.find_item(acc_cls, "Alice").unwrap();
    let bob = net.find_item(acc_cls, "Bob").unwrap();
    let transfer_lid = net.link_id("Transfer").unwrap();

    // 1. Committed event carries structured root_event, try_rule (with bindings), and commit events.
    let amt30 = net.create_value_object(Value::Int(30));
    let report = net
        .assert_event_tx(transfer_lid, vec![alice, bob, amt30])
        .unwrap();
    assert!(report.committed);
    assert!(report.events.iter().any(|e| e.kind == "root_event"));
    assert!(report.events.iter().any(|e| {
        e.kind == "try_rule"
            && e.rule_name.as_deref() == Some("RuleTransfer")
            && e.bindings.get("From").map(String::as_str) == Some("Alice")
    }));
    assert_eq!(
        report.events.last().map(|e| e.kind.as_str()),
        Some("commit")
    );

    // 2. Rollback error carries structured backtrack + rollback events.
    let amt999 = net.create_value_object(Value::Int(999));
    let err = net
        .assert_event_tx(transfer_lid, vec![alice, bob, amt999])
        .unwrap_err();
    match err {
        AbrialError::TransactionRollback {
            reason,
            trace,
            events,
        } => {
            assert!(!reason.is_empty());
            assert!(!trace.is_empty());
            assert!(events.iter().any(|e| e.kind == "backtrack"));
            assert_eq!(events.last().map(|e| e.kind.as_str()), Some("rollback"));
        }
        other => panic!("expected TransactionRollback, got {other:?}"),
    }

    // Balance remained untouched at 70.
    let qr = net
        .query_str("Balance(Alice, V)", QueryOptions::default())
        .unwrap();
    assert_eq!(qr.rows[0].values["V"], Value::Int(70));
}
