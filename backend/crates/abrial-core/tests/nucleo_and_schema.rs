use abrial_core::{
    load_ddl, AbrialError, AspectInput, AspectType, Categ, CursorPosition, LinkType, Network,
    NucleoConfig, QueryOptions, Value,
};

#[test]
fn nucleo_bootstrap_and_immutability() {
    let mut net = Network::new();
    let stats = net.stats();

    // 27 core classes from nucleo.htm DDL dump, 0 user classes initially.
    assert_eq!(stats.total_classes, 27);
    assert_eq!(stats.user_classes, 0);
    // Core REAL metamodel (33) + 8 UI metadata links + v3.0 NICKNAME/COMMENT (2) + 19 core PRIM + 2 v3.0 PRIM (`MOD`, `STRLEN`) = 64 links.
    assert_eq!(stats.total_links, 64);
    assert_eq!(stats.user_links, 0);

    // Core ISA inheritance (`nucleo.htm:983-999`, all 14 edges including `ISA(VAR, AMEM)`)
    let nuc = net.nucleo().clone();
    assert_eq!(net.class_def(nuc.key_legacy).unwrap().categ, Categ::Item);
    assert!(net.is_subclass_of(nuc.int, nuc.aval));
    assert!(net.is_subclass_of(nuc.liter, nuc.amem));
    assert!(net.is_subclass_of(nuc.liter, nuc.rarg));
    assert!(net.is_subclass_of(nuc.var_legacy, nuc.amem));
    assert!(net.is_subclass_of(nuc.class, nuc.tobj));

    // Immutability checks (`abrisman.htm` Thesis 7)
    assert!(matches!(
        net.define_class("CLASS", vec![], None),
        Err(AbrialError::ImmutableNucleo(_))
    ));
    assert!(matches!(
        net.set_class_categ(nuc.int, Categ::Item),
        Err(AbrialError::ImmutableNucleo(_))
    ));
    assert!(matches!(
        net.delete_object(nuc.class),
        Err(AbrialError::ImmutableNucleo(_))
    ));
    assert!(matches!(
        net.add_isa(nuc.int, nuc.str_cls),
        Err(AbrialError::ImmutableNucleo(_))
    ));

    // Strict v1.6 mode omits v3.0 additions (`NICKNAME`, `COMMENT`, `MOD`, `STRLEN`)
    let strict = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    assert!(strict.link_id("NICKNAME").is_none());
    assert!(strict.link_id("COMMENT").is_none());
    assert!(strict.link_id("MOD").is_none());
    assert!(strict.link_id("STRLEN").is_none());
    assert_eq!(strict.stats().total_links, 60);
}

#[test]
fn reflexive_metamodel_queries_and_isa_cycle_detection() {
    let mut net = Network::new();
    let ddl = r#"
Animal:CLASS()
Dog:CLASS()
Pet:CLASS()
ServiceDog:CLASS()
CATEG(Animal, SUPER)
ISA(Dog, Animal)
ISA(ServiceDog, Dog)
ISA(ServiceDog, Pet)
Owns:LINK(Owner:&Pet, Name:STR)
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    let sdog = net.class_id("ServiceDog").unwrap();
    let animal = net.class_id("Animal").unwrap();
    let pet = net.class_id("Pet").unwrap();
    assert!(net.is_subclass_of(sdog, animal));
    assert!(net.is_subclass_of(sdog, pet));

    // Reflexive query via Nucleo `ISA` relation!
    let res = net
        .query_str("ISA(Sub, Dog)", QueryOptions::default())
        .unwrap();
    assert_eq!(res.rows.len(), 1);
    assert_eq!(res.rows[0].bindings["Sub"], "ServiceDog");

    // Reflexive query via Nucleo `CATEG` relation!
    let categ_res = net
        .query_str("CATEG(Animal, C)", QueryOptions::default())
        .unwrap();
    assert_eq!(categ_res.rows.len(), 1);
    assert_eq!(categ_res.rows[0].bindings["C"], "SUPER");

    // Cycle detection: Animal ISA ServiceDog must fail!
    assert!(matches!(
        net.add_isa(animal, sdog),
        Err(AbrialError::IsaCycle(_))
    ));
}

#[test]
fn nary_aspects_uniq_set_list_move_key_hold_and_genlk() {
    let mut net = Network::new();
    let ddl = r#"
City:CLASS()
Street:CLASS(CityStreet\City, GENLK=CityStreet)
CityStreet:LINK(Streets:{&City}, Name:STR, City:Street)
Person:CLASS()
FIO:LINK(Person:&Person, FullName:STR)
Playlist:CLASS()
Track:CLASS()
InPlaylist:LINK(Tracks:(&Playlist), InLists:{&Track})
Enrollment:LINK(Student:&Person, Course:&City, Grade:[INT], KEY(Student, Course))
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. UNIQ violation on FIO.Person
    let person_cls = net.class_id("Person").unwrap();
    let fio_lid = net.link_id("FIO").unwrap();
    let ivan = net.get_or_create_item(person_cls, "Ivan").unwrap();
    let s1 = net.create_value_object(Value::Str("Ivanov I.I.".into()));
    let s2 = net.create_value_object(Value::Str("Petrov P.P.".into()));
    let fio_fid = net.assert_fact(fio_lid, vec![ivan, s1]).unwrap();
    assert!(matches!(
        net.assert_fact(fio_lid, vec![ivan, s2]),
        Err(AbrialError::UniqViolation { .. })
    ));

    // 2. HOLD cascade: FIO.FullName is bare `STR` (holding aspect) -> retracting FIO deletes `s1`,
    //    and `_DELA` on holding aspect must be rejected (`abrisref.htm:6932`).
    assert!(matches!(
        net.delete_aspect_links(s1, fio_lid, 1),
        Err(AbrialError::HoldingAspectProtected { .. })
    ));
    net.retract_fact(fio_fid).unwrap();
    assert!(net.object(s1).is_none());
    // Non-owning `&Person` was NOT deleted!
    assert!(net.object(ivan).is_some());

    // 3. LIST ordering & MOVE reordering (`abrisref.htm:4772-4854`)
    let pl_cls = net.class_id("Playlist").unwrap();
    let tr_cls = net.class_id("Track").unwrap();
    let in_pl = net.link_id("InPlaylist").unwrap();
    let pl = net.get_or_create_item(pl_cls, "Favorites").unwrap();
    let t1 = net.get_or_create_item(tr_cls, "Alpha").unwrap();
    let t2 = net.get_or_create_item(tr_cls, "Beta").unwrap();
    let t3 = net.get_or_create_item(tr_cls, "Gamma").unwrap();
    let f1 = net.assert_fact(in_pl, vec![pl, t1]).unwrap();
    let _f2 = net.assert_fact(in_pl, vec![pl, t2]).unwrap();
    let f3 = net.assert_fact(in_pl, vec![pl, t3]).unwrap();

    let order_before = net
        .nav_aspect_targets(pl, "InPlaylist", "Tracks", None)
        .unwrap();
    assert_eq!(order_before, vec![t1, t2, t3]);

    // Move Gamma (`f3`) to index 0, and verify `AT NEAR=FIRST/LAST`
    net.move_list_fact(in_pl, 0, pl, f3, 0).unwrap();
    let order_after = net
        .nav_aspect_targets(pl, "InPlaylist", "Tracks", None)
        .unwrap();
    assert_eq!(order_after, vec![t3, t1, t2]);
    assert_eq!(
        net.nav_at(pl, "InPlaylist", "Tracks", None, CursorPosition::First)
            .unwrap(),
        Some(t3)
    );
    assert_eq!(
        net.nav_at(pl, "InPlaylist", "Tracks", None, CursorPosition::Last)
            .unwrap(),
        Some(t2)
    );
    // Keep f1 used cleanly
    assert!(net.fact(f1).is_some());

    // 4. Composite KEY(Student, Course) on 3-ary relation + symmetric navigation
    let city_cls = net.class_id("City").unwrap();
    let enr_lid = net.link_id("Enrollment").unwrap();
    let moscow = net.get_or_create_item(city_cls, "Moscow").unwrap();
    let g5 = net.create_value_object(Value::Int(5));
    let g4 = net.create_value_object(Value::Int(4));
    // Enrollment has UNIQ on Student & Course? Wait: both `&Person` and `&City` are Uniq; let's test composite KEY on SET aspects!
    let _ = (enr_lid, g5, g4);

    let set_enr = net
        .define_link(
            "GradeEntry",
            LinkType::Real,
            vec![
                AspectInput {
                    name: "Student".into(),
                    param_names: vec![],
                    aspect_type: AspectType::Set,
                    hold: false,
                    is_ref: true,
                    is_source: false,
                    domain_class: person_cls,
                },
                AspectInput {
                    name: "Course".into(),
                    param_names: vec![],
                    aspect_type: AspectType::Set,
                    hold: false,
                    is_ref: true,
                    is_source: false,
                    domain_class: city_cls,
                },
                AspectInput {
                    name: "Score".into(),
                    param_names: vec![],
                    aspect_type: AspectType::Target,
                    hold: false,
                    is_ref: true,
                    is_source: false,
                    domain_class: net.nucleo().int,
                },
            ],
            vec![vec!["Student".into(), "Course".into()]],
        )
        .unwrap();
    let spb = net.get_or_create_item(city_cls, "SPb").unwrap();
    let sc1 = net.create_value_object(Value::Int(95));
    let sc2 = net.create_value_object(Value::Int(80));
    let sc3 = net.create_value_object(Value::Int(70));
    net.assert_fact(set_enr, vec![ivan, moscow, sc1]).unwrap();
    net.assert_fact(set_enr, vec![ivan, spb, sc2]).unwrap();
    // Duplicate (Student=Ivan, Course=Moscow) violates KEY(Student, Course)!
    assert!(matches!(
        net.assert_fact(set_enr, vec![ivan, moscow, sc3]),
        Err(AbrialError::KeyViolation { .. })
    ));

    // Symmetric n-ary navigation from Course -> Score
    let scores = net
        .nav_aspect_targets(moscow, "GradeEntry", "Course", Some("Score"))
        .unwrap();
    assert_eq!(scores, vec![sc1]);

    // 5. Local GENLK path naming (`Moscow\Tverskaya:Street`)
    let street_cls = net.class_id("Street").unwrap();
    let local_st = net
        .resolve_or_create_path(&["Moscow".into(), "Tverskaya".into()], street_cls)
        .unwrap();
    assert_eq!(net.display_object(local_st), "Moscow\\Tverskaya");
}

#[test]
fn undo_log_rolls_back_all_mutations_exactly() {
    let mut net = Network::new();
    let ddl = r#"
Item:CLASS()
Tag:LINK(Items:{&Item}, Label:[STR])
A:Item
"#;
    load_ddl(&mut net, ddl, false).unwrap();
    let before_stats = net.stats();

    let sp = net.begin_transaction();
    let item_cls = net.class_id("Item").unwrap();
    let tag_lid = net.link_id("Tag").unwrap();
    let b = net.get_or_create_item(item_cls, "B").unwrap();
    let lbl = net.create_value_object(Value::Str("temp".into()));
    let fid = net.assert_fact(tag_lid, vec![b, lbl]).unwrap();
    net.set_object_value(lbl, Value::Str("mutated".into()))
        .unwrap();
    assert!(net.fact(fid).is_some());

    net.abort_transaction(sp);
    assert_eq!(net.stats(), before_stats);
    assert!(net.find_item(item_cls, "B").is_none());
    assert!(net.fact(fid).is_none());
}
