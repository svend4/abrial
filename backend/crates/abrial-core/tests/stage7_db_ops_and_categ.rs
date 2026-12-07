use abrial_core::{
    export_ddl_scoped, load_ddl, AbrialError, Categ, ExportScope, LinkType, Network, QueryOptions,
    Value,
};

#[test]
fn rename_object_global_local_genlk_collision_and_undo_rollback() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Country:CLASS()
        City:CLASS()
        PartOf:LINK(C:{&Country}, N:STR, City:(&City))
        GENLK(City, PartOf)
        Tag:CLASS()
        HasTag:LINK(C:{&Country}, T:{&Tag})

        Russia:Country
        Zeta:Tag
        Beta:Tag
        HasTag(Russia, Zeta)
        HasTag(Russia, Beta)
        "#,
        false,
    )
    .expect("load base schema");

    // Create local GENLK object `Russia\Leningrad` (materializes 3-ary PartOf naming fact).
    let city_cls = net.class_id("City").unwrap();
    let leningrad = net
        .resolve_or_create_path(&["Russia".into(), "Leningrad".into()], city_cls)
        .expect("create local city");
    assert_eq!(net.display_object(leningrad), "Russia\\Leningrad");

    // 1. Global rename re-sorts SET-aspect buckets (`Zeta` -> `Alpha` moves before `Beta`).
    let russia = net
        .find_item(net.class_id("Country").unwrap(), "Russia")
        .unwrap();
    let zeta = net.find_item(net.class_id("Tag").unwrap(), "Zeta").unwrap();
    let before_targets = net
        .nav_aspect_targets(russia, "HasTag", "C", Some("T"))
        .unwrap();
    let before_names: Vec<String> = before_targets
        .iter()
        .map(|&id| net.display_object(id))
        .collect();
    assert_eq!(before_names, vec!["Beta", "Zeta"]);

    net.rename_object(zeta, "Alpha")
        .expect("rename Zeta -> Alpha");
    assert_eq!(net.display_object(zeta), "Alpha");
    assert_eq!(net.find_item(net.class_id("Tag").unwrap(), "Zeta"), None);
    assert_eq!(
        net.find_item(net.class_id("Tag").unwrap(), "Alpha"),
        Some(zeta)
    );

    let after_targets = net
        .nav_aspect_targets(russia, "HasTag", "C", Some("T"))
        .unwrap();
    let after_names: Vec<String> = after_targets
        .iter()
        .map(|&id| net.display_object(id))
        .collect();
    assert_eq!(after_names, vec!["Alpha", "Beta"]);

    // Collision & guard checks.
    assert!(matches!(
        net.rename_object(zeta, "Beta"),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.rename_object(zeta, "   "),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.rename_object(net.nucleo().tobj, "X"),
        Err(AbrialError::ImmutableNucleo(_))
    ));
    let country_cls = net.class_id("Country").unwrap();
    assert!(matches!(
        net.rename_object(country_cls, "Nation"),
        Err(AbrialError::Schema(_))
    ));

    // 2. Local GENLK rename updates local_dict, display_object, AND 3-ary PartOf STR value!
    net.rename_object(leningrad, "Spb")
        .expect("rename local city");
    assert_eq!(net.display_object(leningrad), "Russia\\Spb");
    let qr = net
        .query_str("PartOf(Russia, Name, C)", QueryOptions::default())
        .expect("query GENLK naming fact");
    assert_eq!(qr.rows.len(), 1);
    assert_eq!(
        qr.rows[0].bindings.get("Name").map(String::as_str),
        Some("\"Spb\"")
    );

    // 3. Transaction rollback cleanly restores old name in both object & GENLK naming fact!
    let sp = net.begin_transaction();
    net.rename_object(leningrad, "TempName").unwrap();
    assert_eq!(net.display_object(leningrad), "Russia\\TempName");
    net.abort_transaction(sp);
    assert_eq!(net.display_object(leningrad), "Russia\\Spb");
    let qr_after = net
        .query_str("PartOf(Russia, Name, C)", QueryOptions::default())
        .expect("query after rollback");
    assert_eq!(qr_after.rows.len(), 1);
    assert_eq!(
        qr_after.rows[0].bindings.get("Name").map(String::as_str),
        Some("\"Spb\"")
    );

    // 4. Deleting parent `Russia` cascades to local `GENLK` child `Russia\Spb`.
    net.delete_object(russia).expect("delete parent Russia");
    assert!(net.object(russia).is_none());
    assert!(net.object(leningrad).is_none());
}

#[test]
fn toggle_unary_fact_swap_and_guards() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Node:CLASS()
        Flagged:LINK(N:{&Node})
        Edge:LINK(A:{&Node}, B:{&Node})
        VirtFlag:LINK(N:{&Node})
        VirtFlag(X) :- Flagged(X).
        N1:Node
        "#,
        false,
    )
    .expect("load unary schema");

    let n1 = net.find_item(net.class_id("Node").unwrap(), "N1").unwrap();
    let flagged = net.link_id("Flagged").unwrap();
    let edge = net.link_id("Edge").unwrap();
    let virt_flag = net.link_id("VirtFlag").unwrap();

    assert!(net.toggle_unary_fact(flagged, n1).expect("toggle on"));
    assert_eq!(net.facts_of_link(flagged).len(), 1);

    assert!(!net.toggle_unary_fact(flagged, n1).expect("toggle off"));
    assert_eq!(net.facts_of_link(flagged).len(), 0);

    assert!(net.toggle_unary_fact(flagged, n1).expect("toggle on again"));
    assert_eq!(net.facts_of_link(flagged).len(), 1);

    // Rejects non-unary, VIRT, and Nucleo links.
    assert!(matches!(
        net.toggle_unary_fact(edge, n1),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.toggle_unary_fact(virt_flag, n1),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.toggle_unary_fact(net.nucleo().rel_isa, n1),
        Err(AbrialError::ImmutableNucleo(_))
    ));
}

#[test]
fn objects_of_class_and_polymorphic_find_item() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Agent:CLASS()
        Person:CLASS()
        Student:CLASS()
        ISA(Person, Agent)
        ISA(Student, Person)

        Bot1:Agent
        Bob:Person
        Alice:Student
        "#,
        false,
    )
    .expect("load hierarchy");

    let agent_cls = net.class_id("Agent").unwrap();
    let student_cls = net.class_id("Student").unwrap();

    let direct = net.objects_of_class(agent_cls, false).unwrap();
    assert_eq!(direct.len(), 1);
    assert_eq!(net.display_object(direct[0]), "Bot1");

    let poly = net.objects_of_class(agent_cls, true).unwrap();
    let mut names: Vec<String> = poly.iter().map(|&id| net.display_object(id)).collect();
    names.sort();
    assert_eq!(names, vec!["Alice", "Bob", "Bot1"]);

    // Polymorphic `find_item` on concrete `ITEM` superclass finds subclass instance `Alice:Student`!
    let alice_direct = net.find_item(student_cls, "Alice").unwrap();
    assert_eq!(net.find_item(agent_cls, "Alice"), Some(alice_direct));
}

#[test]
fn categ_invariants_enforced_for_item_data_super_value() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        AbstractThing:CLASS()
        CATEG(AbstractThing, SUPER)
        ConcreteThing:CLASS()
        ISA(ConcreteThing, AbstractThing)
        Payload:CLASS()
        CATEG(Payload, DATA)
        Score:LINK(T:&ConcreteThing, V:INT)

        Item1:ConcreteThing
        Score(Item1, 10)
        "#,
        false,
    )
    .expect("load categ schema");

    let super_cls = net.class_id("AbstractThing").unwrap();
    let item_cls = net.class_id("ConcreteThing").unwrap();
    let data_cls = net.class_id("Payload").unwrap();
    let int_cls = net.nucleo().int;

    assert_eq!(net.class_def(super_cls).unwrap().categ, Categ::Super);
    assert_eq!(net.class_def(item_cls).unwrap().categ, Categ::Item);
    assert_eq!(net.class_def(data_cls).unwrap().categ, Categ::Data);

    // 1. SUPER class cannot instantiate new ITEM or DATA, but still resolves existing subclass item!
    assert!(matches!(
        net.get_or_create_item(super_cls, "NewAbstract"),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.create_data_object(super_cls),
        Err(AbrialError::Schema(_))
    ));
    let item1 = net.find_item(item_cls, "Item1").unwrap();
    assert_eq!(net.get_or_create_item(super_cls, "Item1").unwrap(), item1);

    // 2. DATA class rejects named ITEM, allows anonymous create_data_object.
    assert!(matches!(
        net.get_or_create_item(data_cls, "NamedData"),
        Err(AbrialError::Schema(_))
    ));
    let data_oid = net
        .create_data_object(data_cls)
        .expect("create anonymous DATA");
    assert!(net.object(data_oid).unwrap().name.is_none());
    assert!(matches!(
        net.rename_object(data_oid, "X"),
        Err(AbrialError::Schema(_))
    ));

    // 3. ITEM and VALUE classes reject create_data_object; VALUE rejects get_or_create_item.
    assert!(matches!(
        net.create_data_object(item_cls),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.create_data_object(int_cls),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.get_or_create_item(int_cls, "Five"),
        Err(AbrialError::Schema(_))
    ));

    // 4. `set_object_value` rejects non-VALUE entities and domain-mismatched types.
    assert!(matches!(
        net.set_object_value(item1, Value::Int(5)),
        Err(AbrialError::Schema(_))
    ));
    let score_fid = net.facts_of_link(net.link_id("Score").unwrap())[0];
    let val_oid = net.fact(score_fid).unwrap().args[1];
    assert!(matches!(
        net.set_object_value(val_oid, Value::Str("bad".into())),
        Err(AbrialError::DomainMismatch { .. })
    ));
    net.set_object_value(val_oid, Value::Int(42))
        .expect("valid INT update");
    assert_eq!(net.display_object(val_oid), "42");
}

#[test]
fn schema_deletion_and_nucleo_guards() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Base:CLASS()
        Sub:CLASS()
        ISA(Sub, Base)
        Rel:LINK(A:{&Sub}, B:{&Sub})
        VirtRel:LINK(A:{&Sub}, B:{&Sub})
        VirtRel(X, Y) :- Rel(X, Y).
        RuleNoSelf:RULE(Rel(X, X) => NE(X, X))

        S1:Sub
        S2:Sub
        Rel(S1, S2)
        "#,
        true,
    )
    .expect("load schema for deletion");

    // Nucleo guards on all delete operations.
    assert!(matches!(
        net.delete_class("TOBJ"),
        Err(AbrialError::ImmutableNucleo(_))
    ));
    assert!(matches!(
        net.delete_link("ISA"),
        Err(AbrialError::ImmutableNucleo(_))
    ));
    assert!(matches!(
        net.remove_isa(net.nucleo().int, net.nucleo().aval),
        Err(AbrialError::ImmutableNucleo(_))
    ));

    // Live schema descriptors cannot be deleted via `delete_object`.
    let sub_cls = net.class_id("Sub").unwrap();
    let base_cls = net.class_id("Base").unwrap();
    assert!(matches!(
        net.delete_object(sub_cls),
        Err(AbrialError::Schema(_))
    ));

    // 1. Delete rule -> `Rel(S1, S1)` is now permitted!
    let rel_lid = net.link_id("Rel").unwrap();
    let s1 = net.find_item(sub_cls, "S1").unwrap();
    assert!(net.assert_fact_tx(rel_lid, vec![s1, s1]).is_err());
    net.delete_rule("RuleNoSelf").expect("delete rule");
    assert!(net.rules().count() == 0);
    assert!(net.assert_fact_tx(rel_lid, vec![s1, s1]).is_ok());

    // 2. Delete association -> restores VirtRel from VIRT to REAL so ground facts are accepted.
    let vrel_lid = net.link_id("VirtRel").unwrap();
    assert_eq!(net.link_def(vrel_lid).unwrap().ltype, LinkType::Virt);
    net.delete_association("VirtRel").expect("delete VR");
    assert_eq!(net.link_def(vrel_lid).unwrap().ltype, LinkType::Real);
    assert!(net.assert_fact(vrel_lid, vec![s1, s1]).is_ok());

    // 3. Cannot delete Base while Sub inherits from it, or Sub while links reference it.
    assert!(matches!(
        net.delete_class("Base"),
        Err(AbrialError::Schema(_))
    ));
    assert!(matches!(
        net.delete_class("Sub"),
        Err(AbrialError::Schema(_))
    ));

    // 4. Remove ISA, delete links, then delete classes cleanly.
    net.remove_isa(sub_cls, base_cls).expect("remove ISA");
    assert!(!net.is_subclass_of(sub_cls, base_cls));
    net.delete_class("Base").expect("delete unreferenced Base");
    assert!(net.class_id("Base").is_none());

    net.delete_link("Rel").expect("delete Rel");
    net.delete_link("VirtRel").expect("delete VirtRel");
    assert!(net.link_id("Rel").is_none());
    assert!(net.link_id("VirtRel").is_none());

    net.delete_class("Sub")
        .expect("delete Sub and cascade members");
    assert!(net.class_id("Sub").is_none());
    assert!(net.object(s1).is_none());
}

#[test]
fn export_ddl_scoped_all_five_modes() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Knows:LINK(A:{&Person}, B:{&Person})
        Friend:LINK(A:{&Person}, B:{&Person})
        Friend(X, Y) :- Knows(X, Y).
        RuleSelf:RULE(Knows(X, X) => NE(X, X))
        Alice:Person
        Bob:Person
        Knows(Alice, Bob)
        "#,
        true,
    )
    .expect("load export fixture");

    let ddl_classes = export_ddl_scoped(&net, ExportScope::Classes);
    assert!(ddl_classes.contains("Person:CLASS()"));
    assert!(!ddl_classes.contains("Knows:LINK"));
    assert!(!ddl_classes.contains("Knows(Alice,Bob)"));

    let ddl_links = export_ddl_scoped(&net, ExportScope::Links);
    assert!(ddl_links.contains("Knows:LINK"));
    assert!(!ddl_links.contains("Person:CLASS()"));
    assert!(!ddl_links.contains("Knows(Alice,Bob)"));

    let ddl_struct = export_ddl_scoped(&net, ExportScope::Struct);
    assert!(ddl_struct.contains("Person:CLASS()"));
    assert!(ddl_struct.contains("Knows:LINK"));
    assert!(ddl_struct.contains("Friend(X,Y) :-"));
    assert!(ddl_struct.contains("RuleSelf:RULE("));
    assert!(!ddl_struct.contains("Knows(Alice,Bob)"));
    assert!(!ddl_struct.contains("Alice:Person"));

    let ddl_data = export_ddl_scoped(&net, ExportScope::Data);
    assert!(ddl_data.contains("Alice:Person"));
    assert!(ddl_data.contains("Knows(Alice,Bob)"));
    assert!(!ddl_data.contains("Person:CLASS()"));
    assert!(!ddl_data.contains("Knows:LINK"));
    assert!(!ddl_data.contains("RuleSelf:RULE("));

    let ddl_all = export_ddl_scoped(&net, ExportScope::All);
    assert!(ddl_all.contains("Person:CLASS()"));
    assert!(ddl_all.contains("Knows(Alice,Bob)"));

    // Split roundtrip: load Struct then Data into a fresh Network!
    let mut fresh = Network::new();
    load_ddl(&mut fresh, &ddl_struct, false).expect("load struct");
    load_ddl(&mut fresh, &ddl_data, true).expect("load data");
    let qr = fresh
        .query_str("Friend(Alice, Who)", QueryOptions::default())
        .expect("query after split roundtrip");
    assert_eq!(qr.rows.len(), 1);
    assert_eq!(
        qr.rows[0].bindings.get("Who").map(String::as_str),
        Some("Bob")
    );
}
