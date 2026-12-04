use abrial_core::{load_ddl, AbrialError, Categ, Network, QueryOptions, Value};

#[test]
fn numeric_set_sorting_and_dynamic_resort_on_value_mutation_and_rollback() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Series:CLASS()
        Reading:LINK(S:{&Series}, Val:{NUM})
        S1:Series
        Reading(S1, 10)
        Reading(S1, 2)
        Reading(S1, -3)
        Reading(S1, 2.5)
        "#,
        false,
    )
    .expect("load numeric SET fixture");

    let s1 = net
        .find_item(net.class_id("Series").unwrap(), "S1")
        .unwrap();
    let targets = net
        .nav_aspect_targets(s1, "Reading", "S", Some("Val"))
        .unwrap();
    let vals: Vec<f64> = targets
        .iter()
        .map(|&oid| {
            net.object(oid)
                .unwrap()
                .value
                .as_ref()
                .unwrap()
                .as_f64()
                .unwrap()
        })
        .collect();
    assert_eq!(
        vals,
        vec![-3.0, 2.0, 2.5, 10.0],
        "SET must sort numerically, not lexicographically"
    );

    // Mutate `10` -> `1.0`: SET bucket must dynamically re-sort to `[-3.0, 1.0, 2.0, 2.5]`!
    let ten_oid = targets[3];
    let sp = net.begin_transaction();
    net.set_object_value(ten_oid, Value::num(1.0)).unwrap();
    let targets_after = net
        .nav_aspect_targets(s1, "Reading", "S", Some("Val"))
        .unwrap();
    let vals_after: Vec<f64> = targets_after
        .iter()
        .map(|&oid| {
            net.object(oid)
                .unwrap()
                .value
                .as_ref()
                .unwrap()
                .as_f64()
                .unwrap()
        })
        .collect();
    assert_eq!(vals_after, vec![-3.0, 1.0, 2.0, 2.5]);

    // Rolling back the transaction must restore the original SET order `[-3.0, 2.0, 2.5, 10.0]`!
    net.abort_transaction(sp);
    let targets_rb = net
        .nav_aspect_targets(s1, "Reading", "S", Some("Val"))
        .unwrap();
    let vals_rb: Vec<f64> = targets_rb
        .iter()
        .map(|&oid| {
            net.object(oid)
                .unwrap()
                .value
                .as_ref()
                .unwrap()
                .as_f64()
                .unwrap()
        })
        .collect();
    assert_eq!(vals_rb, vec![-3.0, 2.0, 2.5, 10.0]);
}

#[test]
fn key_recheck_on_set_object_value_and_update_value_tx() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Room:CLASS()
        Booking:LINK(R:{&Room}, Slot:{INT}, Guest:STR, KEY(R, Slot))
        R1:Room
        Booking(R1, 1, "Alice")
        Booking(R1, 2, "Bob")
        "#,
        false,
    )
    .expect("load KEY fixture");

    let lid = net.link_id("Booking").unwrap();
    let fids = net.facts_of_link(lid);
    assert_eq!(fids.len(), 2);
    // Find Bob's slot value object (`2`).
    let bob_slot_oid = fids
        .iter()
        .filter_map(|&fid| net.fact(fid))
        .find(|f| net.display_object(f.args[2]) == "\"Bob\"")
        .map(|f| f.args[1])
        .unwrap();

    // Mutating Bob's slot `2 -> 1` violates `KEY(R, Slot)` and leaves value untouched!
    assert!(matches!(
        net.set_object_value(bob_slot_oid, Value::Int(1)),
        Err(AbrialError::KeyViolation { .. })
    ));
    assert_eq!(net.display_object(bob_slot_oid), "2");

    // Same via `update_value_tx`: rejects cleanly without corrupting state.
    assert!(matches!(
        net.update_value_tx(bob_slot_oid, Value::Int(1)),
        Err(AbrialError::KeyViolation { .. })
    ));
    assert_eq!(net.display_object(bob_slot_oid), "2");

    // Updating Bob's slot `2 -> 3` succeeds!
    net.update_value_tx(bob_slot_oid, Value::Int(3))
        .expect("non-conflicting KEY update must succeed");
    assert_eq!(net.display_object(bob_slot_oid), "3");
}

#[test]
fn set_class_categ_removes_stale_poly_facts_when_leaving_super() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Node:CLASS()
        CATEG(Node, SUPER)
        Ref:LINK(N:{&Node})
        "#,
        false,
    )
    .expect("load SUPER class fixture");

    let node_cls = net.class_id("Node").unwrap();
    let ref_lid = net.link_id("Ref").unwrap();
    let slot_id = net.link_def(ref_lid).unwrap().aspects[0].id;
    let rel_poly = net.nucleo().rel_poly;

    assert!(net.link_def(ref_lid).unwrap().aspects[0].form.is_poly);
    assert!(net.find_matching_fact(rel_poly, &[slot_id]).is_some());

    // Switch Node from SUPER -> ITEM: `is_poly` becomes false AND reflexive `POLY(slot_id)` is removed!
    net.set_class_categ(node_cls, Categ::Item).unwrap();
    assert!(!net.link_def(ref_lid).unwrap().aspects[0].form.is_poly);
    assert!(net.find_matching_fact(rel_poly, &[slot_id]).is_none());
}

#[test]
fn retract_fact_tx_fires_negated_lhs_rules_and_rolls_back_on_violation() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Server:CLASS()
        Active:LINK(S:{&Server})
        HasBackup:LINK(S:{&Server}, Tag:{STR})
        Alert:LINK(S:{&Server}, Msg:STR)
        Locked:LINK(S:{&Server})

        RuleNoBackup: RULE(Active(S), ~HasBackup(S, B) => Alert(S, "missing_backup"))
        RuleProtectLock: RULE(~Locked(S) => NE(S, S))

        Srv1:Server
        Active(Srv1)
        HasBackup(Srv1, "daily")
        HasBackup(Srv1, "weekly")
        Locked(Srv1)
        "#,
        false,
    )
    .expect("load retract_fact_tx fixture");

    let hb_lid = net.link_id("HasBackup").unwrap();
    let hb_fids = net.facts_of_link(hb_lid);
    assert_eq!(hb_fids.len(), 2);

    // 1. Retracting the FIRST backup (`daily`) must NOT fire `RuleNoBackup` because `weekly` still exists!
    let rep1 = net
        .retract_fact_tx(hb_fids[0])
        .expect("retract first backup");
    assert!(rep1.committed);
    let alerts1 = net
        .query_str("Alert(Srv1, M)", QueryOptions::default())
        .unwrap();
    assert_eq!(alerts1.rows.len(), 0);

    // 2. Retracting the LAST backup (`weekly`) satisfies `Active(Srv1), ~HasBackup(Srv1, B)` -> fires Alert!
    let rep2 = net
        .retract_fact_tx(hb_fids[1])
        .expect("retract last backup");
    assert!(rep2.committed);
    assert!(rep2.steps > 0);
    let alerts2 = net
        .query_str("Alert(Srv1, M)", QueryOptions::default())
        .unwrap();
    assert_eq!(alerts2.rows.len(), 1);
    assert_eq!(alerts2.rows[0].bindings["M"], "\"missing_backup\"");

    // 3. Retracting `Locked(Srv1)` fires `RuleProtectLock` (`~Locked(S) => NE(S, S)`) -> ROLLS BACK!
    let lock_fid = net.facts_of_link(net.link_id("Locked").unwrap())[0];
    let err = net.retract_fact_tx(lock_fid).unwrap_err();
    assert!(
        matches!(err, AbrialError::TransactionRollback { .. }),
        "expected rollback, got {err:?}"
    );
    assert!(
        net.fact(lock_fid).is_some(),
        "rolled-back retraction must restore Locked(Srv1)"
    );
}

#[test]
fn rhs_rep_and_once_quantifiers_in_production_rules() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Group:CLASS()
        Member:CLASS()
        InGroup:LINK(G:{&Group}, M:{&Member})
        Score:LINK(M:&Member, V:INT)
        Bonus:LINK(M:{&Member}, Amt:INT)
        Slot:CLASS()
        Available:LINK(G:{&Group}, S:{&Slot})
        Assigned:LINK(G:&Group, S:&Slot)
        Forbidden:LINK(S:{&Slot})

        // `@` in RHS: propagate bonus to EVERY member of Group inside one atomic transaction!
        RuleDistribute: RULE(
            Distribute(G, Delta) =>
            @InGroup(G, M), Score(M, Cur), INT(New, Cur), ADD(New, Delta), GE(New, 0), LET(Cur, New)
        )

        // Constraint rule: forbids assigning any slot marked `Forbidden`.
        RuleNoForbidden: RULE(
            Assigned(G, S), Forbidden(S) => NE(S, S)
        )

        // `^` in RHS: commit to the FIRST available slot only (cut); if `RuleNoForbidden` rejects
        // Slot1, do NOT backtrack into Slot2 — fall back to rule's second `|` alternative!
        RulePickSlotCut: RULE(
            PickSlotCut(G) =>
            ^Available(G, S), Assigned(G, S) |
            Assigned(G, FallbackSlot:Slot)
        )

        // Unquantified lookup in RHS: backtracks from forbidden Slot1 to valid Slot2!
        RulePickSlotBacktrack: RULE(
            PickSlotAny(G) =>
            Available(G, S), Assigned(G, S)
        )

        TeamA:Group
        TeamB:Group
        M1:Member
        M2:Member
        InGroup(TeamA, M1)
        InGroup(TeamA, M2)
        Score(M1, 10)
        Score(M2, 5)

        Slot1:Slot
        Slot2:Slot
        FallbackSlot:Slot
        Available(TeamA, Slot1)
        Available(TeamA, Slot2)
        Available(TeamB, Slot1)
        Available(TeamB, Slot2)
        Forbidden(Slot1)
        "#,
        false,
    )
    .expect("load RHS @ and ^ fixture");

    let team_a = net
        .find_item(net.class_id("Group").unwrap(), "TeamA")
        .unwrap();
    let team_b = net
        .find_item(net.class_id("Group").unwrap(), "TeamB")
        .unwrap();
    let dist_lid = net.link_id("Distribute").unwrap();

    // 1. `@` distributes +3 to BOTH M1 (10 -> 13) and M2 (5 -> 8).
    let d3 = net.create_value_object(Value::Int(3));
    let rep = net
        .assert_event_tx(dist_lid, vec![team_a, d3])
        .expect("distribute +3");
    assert!(rep.committed);
    let q_m1 = net
        .query_str("Score(M1, V)", QueryOptions::default())
        .unwrap();
    let q_m2 = net
        .query_str("Score(M2, V)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_m1.rows[0].bindings["V"], "13");
    assert_eq!(q_m2.rows[0].bindings["V"], "8");

    // 2. `@` with -10 succeeds on M1 (13 -> 3) then FAILS on M2 (8 - 10 = -2 < 0) -> rolls back BOTH!
    let d_neg10 = net.create_value_object(Value::Int(-10));
    let err = net
        .assert_event_tx(dist_lid, vec![team_a, d_neg10])
        .unwrap_err();
    assert!(matches!(err, AbrialError::TransactionRollback { .. }));
    let q_m1_after = net
        .query_str("Score(M1, V)", QueryOptions::default())
        .unwrap();
    let q_m2_after = net
        .query_str("Score(M2, V)", QueryOptions::default())
        .unwrap();
    assert_eq!(
        q_m1_after.rows[0].bindings["V"], "13",
        "M1 must roll back atomically"
    );
    assert_eq!(q_m2_after.rows[0].bindings["V"], "8");

    // 3. `^Available(G, S)` cuts on `Slot1`, `RuleNoForbidden` rejects it, so it falls through to `FallbackSlot`!
    let pick_cut_lid = net.link_id("PickSlotCut").unwrap();
    let rep_pick = net
        .assert_event_tx(pick_cut_lid, vec![team_a])
        .expect("pick slot with cut");
    assert!(rep_pick.committed);
    let q_asgn = net
        .query_str("Assigned(TeamA, S)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_asgn.rows.len(), 1);
    assert_eq!(q_asgn.rows[0].bindings["S"], "FallbackSlot");

    // 4. Unquantified `Available(G, S)` backtracks from forbidden `Slot1` and commits `Slot2`!
    let pick_any_lid = net.link_id("PickSlotAny").unwrap();
    let rep_any = net
        .assert_event_tx(pick_any_lid, vec![team_b])
        .expect("pick slot with backtracking");
    assert!(rep_any.committed);
    let q_asgn_b = net
        .query_str("Assigned(TeamB, S)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_asgn_b.rows.len(), 1);
    assert_eq!(q_asgn_b.rows[0].bindings["S"], "Slot2");
}

#[test]
fn parser_supports_qualified_struct_ids_and_multiline_aspect_names() {
    let mut net = Network::new();
    let ddl = r#"
        AbstractPayload:CLASS()
        CATEG(AbstractPayload, SUPER)
        SubPayload:CLASS()
        CATEG(SubPayload, DATA)
        ISA(SubPayload, AbstractPayload)
        Holder:CLASS()
        Carries:LINK(H:{&Holder}, P:{AbstractPayload})

        // Multi-line aspect names straight from `ddl.htm:577-578`!
        Дата:CLASS()
        Раньше:LINK(Более
           поздняя:{&Дата}, Более
           ранняя:{&Дата})

        Box1:Holder
        Carries(Box1, #42:SubPayload)
        Дата2:Дата
        Дата1:Дата
        Раньше(Дата2, Дата1)
    "#;
    load_ddl(&mut net, ddl, false).expect("parse #id:Class and multiline aspect names");

    // Verify `#42:SubPayload` created a `SubPayload` DATA instance inside the `AbstractPayload` aspect.
    let box1 = net
        .find_item(net.class_id("Holder").unwrap(), "Box1")
        .unwrap();
    let payload_oids = net
        .nav_aspect_targets(box1, "Carries", "H", Some("P"))
        .unwrap();
    assert_eq!(payload_oids.len(), 1);
    let payload_obj = net.object(payload_oids[0]).unwrap();
    assert_eq!(
        net.class_def(payload_obj.class_id).unwrap().name,
        "SubPayload"
    );

    // Verify multi-line aspect names parsed with normalized spaces.
    let rel_def = net.link_def(net.link_id("Раньше").unwrap()).unwrap();
    assert_eq!(rel_def.aspects[0].name, "Более поздняя");
    assert_eq!(rel_def.aspects[1].name, "Более ранняя");
}
