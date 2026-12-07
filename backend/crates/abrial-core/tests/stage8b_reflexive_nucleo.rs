use abrial_core::{export_ddl, load_ddl, GraphMode, Network, QueryOptions};

#[test]
fn ui_metadata_links_exist_query_and_roundtrip_in_ddl() {
    let mut net = Network::new();
    for ui_link in [
        "BODYATR", "ROOTATR", "TITLE", "TITLR", "MASK", "NO_TXT", "WIDE", "WIDER",
    ] {
        assert!(
            net.link_id(ui_link).is_some(),
            "Nucleo must register documented UI link '{ui_link}'"
        );
    }

    let ddl = r#"
        Supplier:CLASS()
        Part:CLASS()
        Supply:LINK(S:{&Supplier}, P:{&Part})
        TITLE(Supply\S, "Supplier Name")
        WIDE(Supply\S, 24)
        MASK(Supply\P, "AAA-999")
        BODYATR(Supplier, Supply\S)
        Acme:Supplier
        Bolt:Part
        Supply(Acme, Bolt)
    "#;
    load_ddl(&mut net, ddl, false).expect("load DDL with Nucleo UI metadata facts");

    let q_title = net
        .query_str("TITLE(Supply\\S, T)", QueryOptions::default())
        .expect("query TITLE");
    assert_eq!(q_title.rows.len(), 1);
    assert_eq!(q_title.rows[0].bindings["T"], "\"Supplier Name\"");

    let q_wide = net
        .query_str("WIDE(Supply\\S, W)", QueryOptions::default())
        .expect("query WIDE");
    assert_eq!(q_wide.rows.len(), 1);
    assert_eq!(q_wide.rows[0].bindings["W"], "24");

    // User UI metadata facts round-trip losslessly through `export_ddl`!
    let exported = export_ddl(&net);
    assert!(
        exported.contains("TITLE(Supply\\S,\"Supplier Name\")"),
        "exported=\n{exported}"
    );
    assert!(
        exported.contains("WIDE(Supply\\S,24)"),
        "exported=\n{exported}"
    );

    let mut reloaded = Network::new();
    load_ddl(&mut reloaded, &exported, false).expect("reload exported UI metadata");
    let q_reloaded = reloaded
        .query_str("TITLE(Supply\\S, T)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_reloaded.rows.len(), 1);
    assert_eq!(q_reloaded.rows[0].bindings["T"], "\"Supplier Name\"");
}

#[test]
fn reflexive_name_aname_sl_lk_and_composite_keys_queries() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Student:CLASS()
        Course:CLASS()
        Enrollment:LINK(St:{&Student}, Cr:{&Course}, Grade:[INT], KEY(St, Cr))
        Alice:Student
        Bob:Student
        Math:Course
        Enrollment(Alice, Math, 95)
        "#,
        false,
    )
    .expect("load enrollment schema");

    // 1. `NAME(Student, ObjName, Obj)` materializes all named user ITEMs and syncs on rename + rollback.
    let q_names = net
        .query_str("NAME(Student, N, O)", QueryOptions::default())
        .expect("query NAME");
    let mut got_names: Vec<String> = q_names
        .rows
        .iter()
        .map(|r| r.bindings["N"].clone())
        .collect();
    got_names.sort();
    assert_eq!(got_names, vec!["\"Alice\"", "\"Bob\""]);

    let alice = net
        .find_item(net.class_id("Student").unwrap(), "Alice")
        .unwrap();
    let sp = net.begin_transaction();
    net.rename_object(alice, "Alicia").expect("rename Alice");
    let q_renamed = net
        .query_str("NAME(Student, N, Alicia)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_renamed.rows.len(), 1);
    assert_eq!(q_renamed.rows[0].bindings["N"], "\"Alicia\"");

    net.abort_transaction(sp);
    let q_rolled = net
        .query_str("NAME(Student, N, Alice)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_rolled.rows.len(), 1);
    assert_eq!(q_rolled.rows[0].bindings["N"], "\"Alice\"");

    // 2. `SL_LK(Link, Slot)` and 3-ary `ANAME(Link, AspName, Slot)` return all slots in order.
    let q_sl = net
        .query_str("SL_LK(Enrollment, S)", QueryOptions::default())
        .expect("query SL_LK");
    let sl_names: Vec<String> = q_sl.rows.iter().map(|r| r.bindings["S"].clone()).collect();
    assert_eq!(
        sl_names,
        vec!["Enrollment\\St", "Enrollment\\Cr", "Enrollment\\Grade"]
    );

    let q_aname = net
        .query_str("ANAME(Enrollment, AspName, S)", QueryOptions::default())
        .expect("query ANAME");
    let mut anames: Vec<String> = q_aname
        .rows
        .iter()
        .map(|r| r.bindings["AspName"].clone())
        .collect();
    anames.sort();
    assert_eq!(anames, vec!["\"Cr\"", "\"Grade\"", "\"St\""]);

    // 3. `KEYS(Link, Key_)` + `ASPKEY(Slot, Key_)` expose the composite KEY(St, Cr).
    let q_keys = net
        .query_str("KEYS(Enrollment, K)", QueryOptions::default())
        .expect("query KEYS");
    assert_eq!(q_keys.rows.len(), 1);
    let key_oid = q_keys.rows[0].object_ids["K"];

    let q_aspkey = net
        .query_str(
            &format!("ASPKEY(S, #{})", key_oid.get()),
            QueryOptions::default(),
        )
        .expect("query ASPKEY");
    let key_slots: Vec<String> = q_aspkey
        .rows
        .iter()
        .map(|r| r.bindings["S"].clone())
        .collect();
    assert_eq!(key_slots, vec!["Enrollment\\St", "Enrollment\\Cr"]);

    // 4. `delete_link` cleanly deletes KEY_ descriptors and all reflexive link facts.
    net.delete_link("Enrollment").expect("delete Enrollment");
    assert!(net.object(key_oid).is_none());
}

#[test]
fn reflexive_vr_ast_materialization_and_cleanup() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Gender:CLASS()
        Parent:LINK(Child:{&Person}, Par:{&Person})
        Sex:LINK(Who:&Person, Val:{&Gender})
        Score:LINK(Who:&Person, Val:[INT])
        Brother:LINK(Bro(X):{&Person}, For(Y):{&Person})
        HighScorer:LINK(Who:{&Person})

        Male:Gender
        Anna:Person
        Ivan:Person
        Dad:Person
        Parent(Anna, Dad)
        Parent(Ivan, Dad)
        Sex(Ivan, Male)
        Score(Ivan, 100)

        Brother(X, Y) :- Parent(X, Z), Parent(Y, Z), Sex(Y, Male:Gender), NE(X, Y).
        HighScorer(P) :- ^Score(P, V), GE(V, 50), ~Parent(P, _).
        "#,
        false,
    )
    .expect("load VR AST fixture");

    // 1. Query `ALTS` -> `CONDI` -> `PRED` for `Brother`: must find `Parent`, `Sex`, `NE`!
    let q_alts = net
        .query_str("ALTS(Brother, A)", QueryOptions::default())
        .expect("query ALTS");
    assert_eq!(q_alts.rows.len(), 1);
    let alt_oid = q_alts.rows[0].object_ids["A"];

    let q_conds = net
        .query_str(
            &format!("CONDI(#{}, C)", alt_oid.get()),
            QueryOptions::default(),
        )
        .expect("query CONDI");
    assert_eq!(q_conds.rows.len(), 4);

    let mut preds = Vec::new();
    for row in &q_conds.rows {
        let cid = row.object_ids["C"];
        let qp = net
            .query_str(&format!("PRED(#{}, P)", cid.get()), QueryOptions::default())
            .unwrap();
        assert_eq!(qp.rows.len(), 1);
        preds.push(qp.rows[0].bindings["P"].clone());
    }
    assert_eq!(preds, vec!["Parent", "Parent", "Sex", "NE"]);

    // 2. Query 3-ary `VNAME(Brother, VarName, V)` and `VARIS(Brother\Bro, V)`.
    let q_vnames = net
        .query_str("VNAME(Brother, N, V)", QueryOptions::default())
        .expect("query VNAME");
    let mut vnames: Vec<String> = q_vnames
        .rows
        .iter()
        .map(|r| r.bindings["N"].clone())
        .collect();
    vnames.sort();
    assert_eq!(vnames, vec!["\"X\"", "\"Y\"", "\"Z\""]);

    let q_varis = net
        .query_str("VARIS(Brother\\Bro, V)", QueryOptions::default())
        .expect("query VARIS");
    assert_eq!(q_varis.rows.len(), 1);
    assert_eq!(q_varis.rows[0].bindings["V"], "Brother\\X");

    // 3. Query `ROBJ` for constant `Male:Gender` inside `Brother`.
    let male = net
        .find_item(net.class_id("Gender").unwrap(), "Male")
        .unwrap();
    let q_robj = net
        .query_str("ROBJ(R, Male)", QueryOptions::default())
        .expect("query ROBJ");
    assert_eq!(q_robj.rows.len(), 1);
    assert_eq!(
        net.facts_for_slot_arg(net.nucleo().rel_robj, 1, male).len(),
        1
    );

    // 4. Query `ONCE`, `NEG`, and `LVAL` materialized on `HighScorer`.
    let q_once = net
        .query_str(
            "ONCE(C)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(q_once.rows.len(), 1);

    let q_neg = net
        .query_str(
            "NEG(C)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(q_neg.rows.len(), 1);

    let q_lval = net
        .query_str("LVAL(L, 50)", QueryOptions::default())
        .unwrap();
    assert_eq!(q_lval.rows.len(), 1);

    // 5. `delete_association("Brother")` cleanly removes all AST objects & facts for `Brother`!
    net.delete_association("Brother")
        .expect("delete Brother VR");
    assert_eq!(
        net.query_str("ALTS(Brother, A)", QueryOptions::default())
            .unwrap()
            .rows
            .len(),
        0
    );
    assert_eq!(
        net.query_str("VNAME(Brother, N, V)", QueryOptions::default())
            .unwrap()
            .rows
            .len(),
        0
    );
    assert!(net.object(alt_oid).is_none());
}

#[test]
fn reflexive_rule_ast_materialization_and_cleanup() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Task:CLASS()
        Active:LINK(T:{&Task})
        Blocked:LINK(T:{&Task})
        Score:LINK(T:&Task, V:INT)
        Status:LINK(T:&Task, S:STR)

        RuleCheck: RULE(
            Active(X), ~Blocked(X), Score(X, V) =>
            GE(V, 10), Status(X, "ok") |
            Status(X, "low")
        )
        "#,
        false,
    )
    .expect("load RULE AST fixture");

    // 1. `RCONDS` + `RPRED` return all 3 LHS predicates (`Active`, `Blocked`, `Score`).
    let q_lhs = net
        .query_str("RCONDS(RuleCheck, C)", QueryOptions::default())
        .expect("query RCONDS");
    assert_eq!(q_lhs.rows.len(), 3);
    let mut lhs_preds = Vec::new();
    for row in &q_lhs.rows {
        let cid = row.object_ids["C"];
        let qp = net
            .query_str(
                &format!("RPRED(#{}, P)", cid.get()),
                QueryOptions::default(),
            )
            .unwrap();
        assert_eq!(qp.rows.len(), 1);
        lhs_preds.push(qp.rows[0].bindings["P"].clone());
    }
    assert_eq!(lhs_preds, vec!["Active", "Blocked", "Score"]);

    // 2. `NEG` marks the `~Blocked(X)` condition.
    let blocked_cond_id = q_lhs.rows[1].object_ids["C"];
    assert_eq!(
        net.query_str(
            &format!("NEG(#{})", blocked_cond_id.get()),
            QueryOptions::default()
        )
        .unwrap()
        .rows
        .len(),
        1
    );

    // 3. `RALTS` returns 2 RHS branches; branch 1 has 2 actions (`GE`, `Status`), branch 2 has 1 (`Status`).
    let q_ralts = net
        .query_str("RALTS(RuleCheck, A)", QueryOptions::default())
        .expect("query RALTS");
    assert_eq!(q_ralts.rows.len(), 2);

    let alt1 = q_ralts.rows[0].object_ids["A"];
    let alt2 = q_ralts.rows[1].object_ids["A"];
    assert_eq!(
        net.query_str(
            &format!("RACTS(#{}, Act)", alt1.get()),
            QueryOptions::default()
        )
        .unwrap()
        .rows
        .len(),
        2
    );
    assert_eq!(
        net.query_str(
            &format!("RACTS(#{}, Act)", alt2.get()),
            QueryOptions::default()
        )
        .unwrap()
        .rows
        .len(),
        1
    );

    // 4. 3-ary `RVARS(RuleCheck, Name, V)` returns `X`, `V`.
    let q_rvars = net
        .query_str("RVARS(RuleCheck, N, V)", QueryOptions::default())
        .expect("query RVARS");
    let mut rvars: Vec<String> = q_rvars
        .rows
        .iter()
        .map(|r| r.bindings["N"].clone())
        .collect();
    rvars.sort();
    assert_eq!(rvars, vec!["\"V\"", "\"X\""]);

    // 5. `LVAL` captures literals `10`, `"ok"`, `"low"`.
    assert_eq!(
        net.query_str("LVAL(L, 10)", QueryOptions::default())
            .unwrap()
            .rows
            .len(),
        1
    );
    assert_eq!(
        net.query_str("LVAL(L, \"ok\")", QueryOptions::default())
            .unwrap()
            .rows
            .len(),
        1
    );

    // 6. `delete_rule("RuleCheck")` cleans up all materialized AST nodes & facts cleanly!
    net.delete_rule("RuleCheck").expect("delete RuleCheck");
    assert!(net.object(alt1).is_none());
    assert!(net.object(alt2).is_none());
    assert!(net.object(blocked_cond_id).is_none());
    assert_eq!(
        net.query_str(
            "RCONDS(R, C)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            }
        )
        .unwrap()
        .rows
        .len(),
        0
    );
}

#[test]
fn reflexive_ast_never_pollutes_export_ddl_or_default_data_graph() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Item:CLASS()
        Rel:LINK(A:{&Item}, B:{&Item}, KEY(A, B))
        Virt:LINK(A:{&Item}, B:{&Item})
        Virt(X, Y) :- Rel(X, Y).
        RuleNoSelf: RULE(Rel(X, X) => NE(X, X))
        I1:Item
        I2:Item
        Rel(I1, I2)
        "#,
        true,
    )
    .expect("load full fixture");

    // `stats()` reports clean user object/fact counts (2 user items, 1 user fact).
    let stats = net.stats();
    assert_eq!(stats.user_objects, 2);
    assert_eq!(stats.user_facts, 1);

    // `export_ddl` stays 100% spotless with zero leaked AST/meta declarations.
    let exported = export_ddl(&net);
    for forbidden in [
        ":ALT", ":COND", ":RALT", ":RCOND", ":KEY_", "ALTS(", "RCONDS(", "VNAME(", "RVARS(",
        "NAME(", "ANAME(", "KEYS(", "ASPKEY(",
    ] {
        assert!(
            !exported.contains(forbidden),
            "export_ddl must not leak '{forbidden}':\n{exported}"
        );
    }

    // Default `Data` graph contains ONLY user entities (`I1`, `I2`) and user edge (`Rel`).
    let g = net.to_graph(GraphMode::Data, false, 300);
    assert_eq!(g.nodes.len(), 2, "nodes={:?}", g.nodes);
    assert_eq!(g.edges.len(), 1, "edges={:?}", g.edges);
}
