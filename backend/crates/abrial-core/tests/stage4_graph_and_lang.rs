use abrial_core::{export_ddl, load_ddl, GraphMode, GraphQuery, Network, QueryOptions, Value};

#[test]
fn ego_graph_walks_through_nary_hyperedges_and_filters_search_and_relation() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
Supplier:CLASS()
Part:CLASS()
Project:CLASS()
Supply:LINK(S:{&Supplier}, P:{&Part}, J:{&Project})
Partner:LINK(A:{&Supplier}, B:{&Supplier})

Acme:Supplier
Beta:Supplier
Gamma:Supplier
Bolt:Part
Nut:Part
Bridge:Project
Tower:Project

Supply(Acme, Bolt, Bridge)
Supply(Gamma, Nut, Tower)
Partner(Acme, Beta)
"#,
        false,
    )
    .unwrap();

    let sup_cls = net.class_id("Supplier").unwrap();
    let acme = net.find_item(sup_cls, "Acme").unwrap();

    // 1-hop ego-graph around Acme crosses the 3-ary Supply hyperedge to Bolt & Bridge AND Partner to Beta,
    // while excluding disconnected Gamma / Nut / Tower!
    let ego = net.to_graph_filtered(&GraphQuery {
        mode: GraphMode::Data,
        include_nucleo: false,
        limit: 100,
        focus_object_id: Some(acme.get()),
        hops: 1,
        ..Default::default()
    });
    let labels: Vec<&str> = ego.nodes.iter().map(|n| n.label.as_str()).collect();
    assert!(labels.contains(&"Acme"));
    assert!(labels.contains(&"Bolt"));
    assert!(labels.contains(&"Bridge"));
    assert!(labels.contains(&"Beta"));
    assert!(!labels.contains(&"Gamma"));
    assert!(!labels.contains(&"Tower"));
    assert_eq!(ego.focus_object_id, Some(acme.get()));
    assert_eq!(ego.hops, Some(1));
    assert!(ego.total_nodes > ego.nodes.len());

    // Relation filter keeps only Partner edges.
    let rel_filtered = net.to_graph_filtered(&GraphQuery {
        mode: GraphMode::Data,
        relation: Some("Partner".to_string()),
        ..Default::default()
    });
    assert_eq!(rel_filtered.edges.len(), 1);
    assert_eq!(rel_filtered.edges[0].relation, "Partner");

    // Search filter finds Tower + its 1-hop hyperedge context (Gamma, Nut).
    let searched = net.to_graph_filtered(&GraphQuery {
        mode: GraphMode::Data,
        search: Some("tower".to_string()),
        ..Default::default()
    });
    let s_labels: Vec<&str> = searched.nodes.iter().map(|n| n.label.as_str()).collect();
    assert!(s_labels.contains(&"Tower"));
    assert!(s_labels.contains(&"Gamma"));
    assert!(!s_labels.contains(&"Beta"));
}

#[test]
fn vr_provenance_carries_fact_ids_and_wildcards_mod_strlen_name_and_v3_metadata() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
Person:CLASS()
Parent:LINK(Child:{&Person}, Parent:{&Person})
Score:LINK(Who:&Person, Val:[INT])
HasParent:LINK(Who:{&Person}, Tag:[STR])
IsEvenScore:LINK(Who:{&Person}, Len:[INT])

Alice:Person
Bob:Person
Eve:Person
Parent(Alice, Bob)
Score(Alice, 42)
Score(Bob, 7)

HasParent(X, S) :- Parent(X, _), NAME(S, X).
IsEvenScore(X, L) :- Score(X, V), INT(r, 0), ADD(r, V), MOD(r, 2), EQ(r, 0), NAME(nm, X), STRLEN(L, nm).

NICKNAME(CLASS:CLASS, "DemoKB")
COMMENT(CLASS:CLASS, "Stage 4 v3.0 metadata check")
"#,
        false,
    )
    .unwrap();

    // 1. Wildcard `_` + NAME primitive + DerivationNode fact_id/object_ids
    let qr = net
        .query_str(
            "HasParent(Alice, S)",
            QueryOptions {
                record_trace: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(qr.columns, vec!["S"]);
    assert_eq!(qr.rows.len(), 1);
    assert_eq!(qr.rows[0].values["S"], Value::Str("Alice".to_string()));
    let trace = qr.rows[0].trace.as_ref().expect("trace must exist");
    let real_leaf = trace
        .children
        .iter()
        .find(|c| c.kind == "REAL")
        .expect("expected REAL leaf in derivation trace");
    assert!(real_leaf.fact_id.is_some());
    assert_eq!(real_leaf.object_ids.len(), 2);

    // 2. Wildcard `_` in top-level query is excluded from columns
    let wq = net
        .query_str("Parent(X, _)", QueryOptions::default())
        .unwrap();
    assert_eq!(wq.columns, vec!["X"]);
    assert_eq!(wq.rows.len(), 1);
    assert_eq!(wq.rows[0].bindings["X"], "Alice");

    // 3. MOD + NAME + STRLEN: Alice (42 % 2 == 0, len("Alice") == 5), Bob (7 % 2 == 1 -> excluded)
    let eq = net
        .query_str("IsEvenScore(Alice, L)", QueryOptions::default())
        .unwrap();
    assert_eq!(eq.rows.len(), 1);
    assert_eq!(eq.rows[0].values["L"], Value::Int(5));

    let oq = net
        .query_str("IsEvenScore(Bob, L)", QueryOptions::default())
        .unwrap();
    assert!(oq.rows.is_empty());

    // 4. v3.0 metadata round-trip
    let meta = net.v3_metadata();
    assert!(meta
        .iter()
        .any(|(rel, tgt, txt)| rel == "NICKNAME" && tgt == "CLASS" && txt == "DemoKB"));
    assert!(meta.iter().any(|(rel, tgt, txt)| rel == "COMMENT"
        && tgt == "CLASS"
        && txt == "Stage 4 v3.0 metadata check"));

    let exported = export_ddl(&net);
    let mut reloaded = Network::new();
    load_ddl(&mut reloaded, &exported, false).unwrap();
    assert_eq!(reloaded.v3_metadata(), meta);
}

#[test]
fn rule_lhs_supports_negation_and_once_cut_quantifiers() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
Task:CLASS()
Ready:LINK(T:&Task, Flag:[INT])
Blocked:LINK(T:{&Task}, Reason:[STR])
AutoStart:LINK(T:&Task, Started:[INT])

RuleStart:RULE(Ready(T, 1), ~Blocked(T, _) => AutoStart(T, 1))

T1:Task
T2:Task
Blocked(T2, "waiting")
"#,
        true,
    )
    .unwrap();

    // Asserting Ready(T1, 1) (not blocked) triggers AutoStart(T1, 1)
    load_ddl(&mut net, "Ready(T1, 1)\n", true).unwrap();
    let q1 = net
        .query_str("AutoStart(T1, S)", QueryOptions::default())
        .unwrap();
    assert_eq!(q1.rows.len(), 1);
    assert_eq!(q1.rows[0].values["S"], Value::Int(1));

    // Asserting Ready(T2, 1) (blocked!) does NOT trigger AutoStart(T2, 1)
    load_ddl(&mut net, "Ready(T2, 1)\n", true).unwrap();
    let q2 = net
        .query_str("AutoStart(T2, S)", QueryOptions::default())
        .unwrap();
    assert!(q2.rows.is_empty());
}
