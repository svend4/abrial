use abrial_core::ddl::ast::{CondAtomAst, Quantifier, RuleAst, TermAst};
use abrial_core::{
    export_ddl, load_ddl, AbrialError, AspectInput, AspectType, GraphMode, GraphQuery, LinkType,
    Network, NucleoConfig, ObjectId, QueryArg, QueryOptions, Value,
};

#[test]
fn k1_tx_active_never_leaks_and_k6_no_orphan_value_growth() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Work:CLASS()
        Beg:LINK(W:&Work, B:[INT])
        End:LINK(W:&Work, E:[INT])
        Len:LINK(W:&Work, L:[INT])
        RuleEnd:RULE(Beg(W, B), Len(W, L) => INT(E, -1), ADD(E, B), ADD(E, L), End(W, E))
        W1:Work
        Beg(W1, 1)
        Len(W1, 5)
        "#,
        true,
    )
    .unwrap();

    // 1. Unknown link_id in assert_fact_tx must fail cleanly without leaking `tx_active`.
    let bad_lid = ObjectId::new(999_999).unwrap();
    let err = net.assert_fact_tx(bad_lid, vec![]);
    assert!(err.is_err());

    // Subsequent mutations & commits work cleanly (not stuck in tx_active).
    let w1 = net.find_item(net.class_id("Work").unwrap(), "W1").unwrap();
    let beg = net.link_id("Beg").unwrap();
    let before_objs = net.stats().user_objects;

    for b in 2..=12 {
        let v = net.create_value_object(Value::Int(b));
        net.assert_fact_tx(beg, vec![w1, v]).unwrap();
    }

    // No orphan temp Value objects leaked across 11 rule-firing in-place updates!
    assert_eq!(
        net.stats().user_objects,
        before_objs,
        "repeated in-place updates & rule firings must not leak orphan Value objects"
    );

    let qr = net
        .query_str("End(W1, E)", QueryOptions::default())
        .unwrap();
    assert_eq!(qr.rows.len(), 1);
    assert_eq!(qr.rows[0].values.get("E"), Some(&Value::Int(16)));
}

#[test]
fn k2_k3_genlk_clear_reassign_and_atomic_define_link() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Folder:CLASS()
        File:CLASS()
        InFolder:LINK(Dir:{&Folder}, Name:STR, Item:&File)
        GENLK(File, InFolder)
        "#,
        false,
    )
    .unwrap();

    let file_cls = net.class_id("File").unwrap();

    // Invalid set_class_genlk must NOT mutate existing GENLK metadata.
    assert!(net.set_class_genlk(file_cls, "NoSuchLink").is_err());
    assert_eq!(
        net.class_def(file_cls).unwrap().genlk_name.as_deref(),
        Some("InFolder")
    );

    // Clear GENLK so both link and class can be cleanly deleted (unblocking GENLK deadlock!).
    net.clear_class_genlk(file_cls).unwrap();
    assert!(net.class_def(file_cls).unwrap().genlk_id.is_none());
    net.delete_link("InFolder").unwrap();
    net.delete_class("File").unwrap();
    assert!(net.class_id("File").is_none());
    assert!(net.link_id("InFolder").is_none());

    // Atomic `define_link`: invalid domain class leaves zero stray LINK/SLOT objects.
    let objs_before = net.stats().total_objects;
    let res = net.define_link(
        "BrokenLink",
        LinkType::Real,
        vec![
            AspectInput {
                name: "A".to_string(),
                param_names: vec![],
                aspect_type: AspectType::Set,
                hold: false,
                is_ref: true,
                is_source: false,
                domain_class: net.class_id("Folder").unwrap(),
            },
            AspectInput {
                name: "B".to_string(),
                param_names: vec![],
                aspect_type: AspectType::Set,
                hold: false,
                is_ref: true,
                is_source: false,
                domain_class: ObjectId::new(777_777).unwrap(),
            },
        ],
        vec![],
    );
    assert!(res.is_err());
    assert!(net.link_id("BrokenLink").is_none());
    assert_eq!(net.stats().total_objects, objs_before);
}

#[test]
fn k4_k5_replace_fact_triggers_neg_rule_rhs_neg_wildcard_and_tx_guards() {
    // Part A: `replace_fact` (UNIQ entity replacement) triggers `~Rel` rule!
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Team:CLASS()
        InTeam:LINK(Member:&Person, Squad:{&Team})
        Former:LINK(Member:{&Person}, Squad:{&Team})
        MoveEvent:LINK(Member:{&Person}, NewSquad:{&Team})
        Alice:Person
        Red:Team
        Blue:Team
        InTeam(Alice, Red)

        RuleMove:RULE(MoveEvent(P, T) => InTeam(P, T))
        RuleTrackFormer:RULE(~InTeam(P, Red:Team) => Former(P, Red:Team))
        "#,
        false,
    )
    .unwrap();

    let ev_lid = net.link_id("MoveEvent").unwrap();
    let alice = net
        .find_item(net.class_id("Person").unwrap(), "Alice")
        .unwrap();
    let blue = net
        .find_item(net.class_id("Team").unwrap(), "Blue")
        .unwrap();
    net.assert_event_tx(ev_lid, vec![alice, blue]).unwrap();

    // `InTeam(Alice, Red)` was replaced by `InTeam(Alice, Blue)`, firing `~InTeam(P, Red)`!
    let former_qr = net
        .query_str("Former(Alice, T)", QueryOptions::default())
        .unwrap();
    assert_eq!(former_qr.rows.len(), 1);
    assert_eq!(
        former_qr.rows[0].bindings.get("T").map(String::as_str),
        Some("Red")
    );

    // Part B: RHS `~Tag(X, _)` matches & retracts existing facts without creating an object named `"_"`!
    let mut net2 = Network::new();
    load_ddl(
        &mut net2,
        r#"
        Item:CLASS()
        Tag:CLASS()
        HasTag:LINK(It:{&Item}, Tg:{&Tag})
        ClearTags:LINK(It:{&Item})
        Box1:Item
        Urgent:Tag
        Sale:Tag
        HasTag(Box1, Urgent)
        HasTag(Box1, Sale)
        RuleClear:RULE(ClearTags(X) => ~HasTag(X, _))
        "#,
        false,
    )
    .unwrap();
    let clear_lid = net2.link_id("ClearTags").unwrap();
    let box1 = net2
        .find_item(net2.class_id("Item").unwrap(), "Box1")
        .unwrap();
    net2.assert_event_tx(clear_lid, vec![box1]).unwrap();

    assert_eq!(
        net2.facts_of_link(net2.link_id("HasTag").unwrap()).len(),
        0,
        "~HasTag(X, _) should retract all matching facts"
    );
    assert!(
        net2.find_item(net2.class_id("Tag").unwrap(), "_").is_none(),
        "~HasTag(X, _) must NEVER create a Tag object named '_'"
    );

    // Part C: `retract_fact_tx` prevents a rule from immediately re-asserting the user-retracted tuple.
    let mut net3 = Network::new();
    load_ddl(
        &mut net3,
        r#"
        Node:CLASS()
        Alive:LINK(N:{&Node})
        N1:Node
        Alive(N1)
        RuleMustStayAlive:RULE(~Alive(N1:Node) => Alive(N1:Node))
        "#,
        false,
    )
    .unwrap();
    let alive_fid = net3.facts_of_link(net3.link_id("Alive").unwrap())[0];
    let err = net3.retract_fact_tx(alive_fid).unwrap_err();
    assert!(
        matches!(err, AbrialError::TransactionRollback { .. }),
        "re-asserting root-retracted fact must fail and roll back, got: {err:?}"
    );
    // Transaction rolled back cleanly, so `Alive(N1)` still exists.
    assert_eq!(net3.facts_of_link(net3.link_id("Alive").unwrap()).len(), 1);
}

#[test]
fn k5_rhs_key_violation_backtracks_to_next_alternative() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        User:CLASS(Email\Email)
        Email:LINK(Email:&User, Addr:[STR], KEY(Addr))
        Fallback:LINK(Who:&User, Note:[STR])
        AssignEmail:LINK(Who:{&User})
        U1:User
        U2:User
        Email(U1, "taken@example.com")
        Email(U2, "free@example.com")
        RuleTryAssign:RULE(AssignEmail(U), Email(U, A) =>
            LET(A, "taken@example.com") |
            Fallback(U, "conflict-handled"))
        "#,
        false,
    )
    .unwrap();

    let ev = net.link_id("AssignEmail").unwrap();
    let u2 = net.find_item(net.class_id("User").unwrap(), "U2").unwrap();
    // Branch 1 attempts `LET(A, "taken@example.com")` -> KeyViolation -> MUST backtrack to Branch 2!
    let rep = net.assert_event_tx(ev, vec![u2]).unwrap();
    assert!(rep.committed);

    let fb = net
        .query_str("Fallback(U2, N)", QueryOptions::default())
        .unwrap();
    assert_eq!(fb.rows.len(), 1);
    assert_eq!(
        fb.rows[0].values.get("N"),
        Some(&Value::Str("conflict-handled".to_string()))
    );
}

#[test]
fn k7_strict_v16_user_mod_relation_and_vr_hardening() {
    // 1. In `strict_v16` mode, user-defined 2-ary `MOD` is NOT shadowed by v3.0 primitive `MOD`.
    let mut net = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    load_ddl(
        &mut net,
        r#"
        Module:CLASS()
        MOD:LINK(From:{&Module}, To:{&Module})
        Reach:LINK(A:{&Module}, B:{&Module})
        M1:Module
        M2:Module
        MOD(M1, M2)
        Reach(X, Y) :- MOD(X, Y).
        "#,
        false,
    )
    .unwrap();
    let qr = net
        .query_str("Reach(M1, X)", QueryOptions::default())
        .unwrap();
    assert_eq!(qr.rows.len(), 1);
    assert_eq!(qr.rows[0].bindings.get("X").map(String::as_str), Some("M2"));

    // 2. VR `Int(5)` <-> `Num(5.0)` index lookup + mixed Obj/Temp unification + qualified local path
    let mut net2 = Network::new();
    load_ddl(
        &mut net2,
        r#"
        Box:CLASS()
        Slot:CLASS()
        InBox:LINK(B:{&Box}, Name:STR, S:&Slot)
        GENLK(Slot, InBox)
        Weight:LINK(Who:&Box, W:[INT])
        SameVal:LINK(Who:{&Box}, V:[INT])
        Tag:LINK(S:{&Slot}, Label:[STR])

        B1:Box
        Weight(B1, 5)
        Tag(B1\S1, "top")
        SameVal(X, X) :- Weight(X, 5).
        "#,
        false,
    )
    .unwrap();

    // Querying `Weight(B, 5.0)` must find `Weight(B1, 5)` via numeric index equivalence!
    let w_qr = net2
        .query(
            "Weight",
            &[
                QueryArg::Var("B".to_string()),
                QueryArg::BoundVal(Value::num(5.0)),
            ],
            QueryOptions::default(),
        )
        .unwrap();
    assert_eq!(w_qr.rows.len(), 1);
    assert_eq!(
        w_qr.rows[0].bindings.get("B").map(String::as_str),
        Some("B1")
    );

    // Mixed Obj/Temp unification: `SameVal(B1, 5)` binds head var `X` to entity `B1` AND `5` -> MUST FAIL!
    let bad_unify = net2
        .query(
            "SameVal",
            &[
                QueryArg::BoundObj(net2.find_item(net2.class_id("Box").unwrap(), "B1").unwrap()),
                QueryArg::BoundVal(Value::Int(5)),
            ],
            QueryOptions::default(),
        )
        .unwrap();
    assert!(
        bad_unify.rows.is_empty(),
        "unifying entity Binding::Obj(B1) with Binding::Temp(5) must fail, not overwrite"
    );

    // Qualified local path `B1\S1:Slot` in `query_str`!
    let loc_qr = net2
        .query_str(r#"Tag(B1\S1:Slot, L)"#, QueryOptions::default())
        .unwrap();
    assert_eq!(loc_qr.rows.len(), 1);
    assert_eq!(
        loc_qr.rows[0].values.get("L"),
        Some(&Value::Str("top".to_string()))
    );

    // 3. `nav_aspect_targets` self-aspect on `VIRT` returns `obj_id` when rows match.
    load_ddl(
        &mut net2,
        r#"
        Heavy:LINK(Who:{&Box})
        Heavy(X) :- Weight(X, W), GT(W, 3).
        "#,
        false,
    )
    .unwrap();
    let b1 = net2.find_item(net2.class_id("Box").unwrap(), "B1").unwrap();
    let targets = net2
        .nav_aspect_targets(b1, "Heavy", "Who", Some("Who"))
        .unwrap();
    assert_eq!(targets, vec![b1]);
}

#[test]
fn k8_k10_k11_ddl_escaping_struct_id_remap_nonfinite_and_meta_protection() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Doc:CLASS()
        Body:LINK(D:&Doc, Text:[STR])
        D1:Doc
        Body(D1, "line1\nline2\t\"quoted\"\\end")
        "#,
        false,
    )
    .unwrap();

    // Round-trip escaped multiline/quoted string through export_ddl -> load_ddl!
    let exported = export_ddl(&net);
    let mut net2 = Network::new();
    load_ddl(&mut net2, &exported, false).unwrap();
    let qr = net2
        .query_str("Body(D1, T)", QueryOptions::default())
        .unwrap();
    assert_eq!(
        qr.rows[0].values.get("T"),
        Some(&Value::Str("line1\nline2\t\"quoted\"\\end".to_string()))
    );

    // Non-finite arithmetic overflow (`MUL` -> `inf`) fails cleanly instead of producing `inf.0`.
    load_ddl(
        &mut net2,
        r#"
        Calc:LINK(A:{*NUM}, B:[NUM])
        Calc(X, Y) :- NUM(Y, X), MUL(Y, X).
        "#,
        false,
    )
    .unwrap();
    let ov = net2
        .query(
            "Calc",
            &[
                QueryArg::BoundVal(Value::num(1.0e200)),
                QueryArg::Var("Y".to_string()),
            ],
            QueryOptions::default(),
        )
        .unwrap();
    assert!(
        ov.rows.is_empty(),
        "overflowing MUL to inf must fail instead of returning non-finite float"
    );

    // Direct deletion or value-mutation of auto-materialized AST objects (`ALT`, etc.) is rejected!
    let alt_cls = net2.class_id("ALT").unwrap();
    let alts = net2.objects_of_class(alt_cls, false).unwrap();
    assert!(!alts.is_empty(), "VR AST must materialize ALT objects");
    assert!(net2.delete_object(alts[0]).is_err());

    // Graph ego-BFS must NOT include dangling 1-arm hyperedge hub at perimeter (`d == max_hops`):
    // P1 --Bin--> P2 --Edge(3-ary)--> (P3, P4) at hops=1 must include P1, P2 without dangling Edge hub!
    let mut gnet = Network::new();
    load_ddl(
        &mut gnet,
        r#"
        P:CLASS()
        Bin:LINK(A:{&P}, B:{&P})
        Edge:LINK(A:{&P}, B:{&P}, C:{&P})
        P1:P
        P2:P
        P3:P
        P4:P
        Bin(P1, P2)
        Edge(P2, P3, P4)
        "#,
        false,
    )
    .unwrap();
    let p1 = gnet.find_item(gnet.class_id("P").unwrap(), "P1").unwrap();
    let ego = gnet.to_graph_filtered(&GraphQuery {
        mode: GraphMode::Data,
        include_nucleo: false,
        limit: 100,
        search: None,
        relation: None,
        class_filter: None,
        focus_object_id: Some(p1.get()),
        hops: 1,
    });
    assert!(ego.nodes.iter().any(|n| n.label == "P2"));
    assert!(
        !ego.nodes.iter().any(|n| n.kind == "hyperedge"),
        "1-hop ego around P1 must not attach a dangling hyperedge hub on perimeter node P2"
    );

    // Verify `StructId` remapping inside `RuleAst` when loading exported `.AB` containing `#id`!
    let mut snet = Network::new();
    load_ddl(
        &mut snet,
        r#"
        Rec:CLASS()
        CATEG(Rec, DATA)
        Flag:LINK(R:{&Rec})
        Ping:LINK(R:{&Rec})
        "#,
        false,
    )
    .unwrap();
    let rec_cls = snet.class_id("Rec").unwrap();
    let r_id = snet.create_data_object(rec_cls).unwrap();
    snet.add_rule(RuleAst {
        name: "RuleStructRef".to_string(),
        priority: 0,
        enabled: true,
        require: Vec::new(),
        ensure: Vec::new(),
        lhs: vec![CondAtomAst {
            quantifier: Quantifier::None,
            rel_name: "Ping".to_string(),
            args: vec![TermAst::StructId {
                id: r_id.get(),
                class_qualifier: Some("Rec".to_string()),
            }],
            arg_roles: Vec::new(),
            span: Default::default(),
        }],
        alternatives: vec![vec![CondAtomAst {
            quantifier: Quantifier::None,
            rel_name: "Flag".to_string(),
            args: vec![TermAst::StructId {
                id: r_id.get(),
                class_qualifier: Some("Rec".to_string()),
            }],
            arg_roles: Vec::new(),
            span: Default::default(),
        }]],
        span: Default::default(),
    })
    .unwrap();
    let s_ddl = export_ddl(&snet);
    let mut snet2 = Network::new();
    // Create an extra class first so allocated ObjectId for `Rec` shifts in `snet2`!
    snet2.define_class("OffsetClass", vec![], None).unwrap();
    load_ddl(&mut snet2, &s_ddl, false).unwrap();
    let new_rec_id = snet2
        .objects_of_class(snet2.class_id("Rec").unwrap(), false)
        .unwrap()[0];
    assert_ne!(new_rec_id, r_id, "test requires shifted StructId");
    let ping_lid = snet2.link_id("Ping").unwrap();
    snet2.assert_fact_tx(ping_lid, vec![new_rec_id]).unwrap();
    assert_eq!(
        snet2.facts_of_link(snet2.link_id("Flag").unwrap()).len(),
        1,
        "remapped #id inside RuleAst must match shifted DATA object"
    );
}
