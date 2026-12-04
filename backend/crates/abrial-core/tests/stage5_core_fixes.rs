use abrial_core::{
    export_ddl, load_ddl, AbrialError, Categ, LinkType, Network, QueryOptions, Value,
};

#[test]
fn stage5_nucleo_fixes_and_primitive_disambiguation() {
    let mut net = Network::new();
    let nuc = net.nucleo().clone();

    // 1. `KEY` has `CATEG(KEY, ITEM)` and `ISA(VAR, AMEM)` (`nucleo.htm:961, 996`).
    assert_eq!(net.class_def(nuc.key_legacy).unwrap().categ, Categ::Item);
    assert!(net.is_subclass_of(nuc.var_legacy, nuc.amem));

    // 2. `MOD` & `STRLEN` are registered as `LinkType::Prim` in v3.0 Nucleo.
    let mod_id = net.link_id("MOD").expect("MOD registered in v3.0 Nucleo");
    let strlen_id = net
        .link_id("STRLEN")
        .expect("STRLEN registered in v3.0 Nucleo");
    assert_eq!(net.link_def(mod_id).unwrap().ltype, LinkType::Prim);
    assert_eq!(net.link_def(strlen_id).unwrap().ltype, LinkType::Prim);

    // 3. 3-ary Nucleo `NAME(ITEMS, NAME, OBJ)` is NOT shadowed by 2-ary primitive `NAME`.
    let q3 = net
        .query_str(
            "NAME(C, N, O)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .expect("3-ary NAME must resolve to Nucleo REAL relation, not fail ArityMismatch");
    assert_eq!(q3.columns, vec!["C", "N", "O"]);

    // 2-ary primitive `NAME(Out, In)` still works inside VRs.
    let ddl = r#"
Item:CLASS()
Tag:LINK(It:&Item, Val:STR)
ItemLabel:LINK(It:*Item, Lbl:[STR])
ItemLabel(I, L) :- Tag(I, _), NAME(L, I).
Tag(Alpha, "ok")
"#;
    load_ddl(&mut net, ddl, false).unwrap();
    let q2 = net
        .query_str("ItemLabel(Alpha, L)", QueryOptions::default())
        .unwrap();
    assert_eq!(q2.rows.len(), 1);
    assert_eq!(q2.rows[0].bindings["L"], "\"Alpha\"");

    // 4. Direct ground fact assertion into `VIRT` or `PRIM` relation is rejected.
    let item_cls = net.class_id("Item").unwrap();
    let alpha = net.find_item(item_cls, "Alpha").unwrap();
    let lbl_val = net.create_value_object(Value::Str("direct".to_string()));
    let virt_id = net.link_id("ItemLabel").unwrap();
    assert!(matches!(
        net.assert_fact(virt_id, vec![alpha, lbl_val]),
        Err(AbrialError::Schema(_))
    ));
    let i1 = net.create_value_object(Value::Int(1));
    let i2 = net.create_value_object(Value::Int(2));
    assert!(matches!(
        net.assert_fact(nuc.prim_add, vec![i1, i2]),
        Err(AbrialError::Schema(_))
    ));
}

#[test]
fn stage5_rules_with_mod_strlen_neg_event_and_rhs_neg_prim() {
    let mut net = Network::new();
    let ddl = r#"
Item:CLASS()
NumVal:LINK(It:&Item, V:INT)
Code:LINK(It:&Item, C:STR)
Flag:LINK(It:{&Item}, F:STR)

RuleEvenMod: RULE(
    NumVal(X, V), INT(R, V), MOD(R, 2), EQ(R, 0), ~Blocked(X) =>
    Flag(X, "even")
)

RuleLongCode: RULE(
    Code(X, C), STRLEN(Len, C), GE(Len, 4) =>
    ~GT(Len, 10), Flag(X, "valid_len")
)
"#;
    load_ddl(&mut net, ddl, true).unwrap();

    // Assert `NumVal(A, 6)`: `MOD` and `~Blocked(X)` must NOT suppress the `REAL` trigger `NumVal`!
    let item_cls = net.class_id("Item").unwrap();
    let a = net.get_or_create_item(item_cls, "A").unwrap();
    let six = net.create_value_object(Value::Int(6));
    let num_lid = net.link_id("NumVal").unwrap();
    let rep = net.assert_fact_tx(num_lid, vec![a, six]).unwrap();
    assert!(rep.committed);

    let flags = net
        .query_str("Flag(A, F)", QueryOptions::default())
        .unwrap();
    assert_eq!(flags.rows.len(), 1);
    assert_eq!(flags.rows[0].bindings["F"], "\"even\"");

    // Assert `Code(A, "hello")` (len 5: >= 4 and ~GT(5, 10) holds -> commits Flag "valid_len").
    let code_lid = net.link_id("Code").unwrap();
    let hello = net.create_value_object(Value::Str("hello".to_string()));
    let rep2 = net.assert_fact_tx(code_lid, vec![a, hello]).unwrap();
    assert!(rep2.committed);

    let flags2 = net
        .query_str("Flag(A, F)", QueryOptions::default())
        .unwrap();
    assert_eq!(flags2.rows.len(), 2);

    // Assert `Code(B, "01234567890")` (len 11: ~GT(11, 10) fails -> rolls back!).
    let b = net.get_or_create_item(item_cls, "B").unwrap();
    let too_long = net.create_value_object(Value::Str("01234567890".to_string()));
    let err = net.assert_fact_tx(code_lid, vec![b, too_long]).unwrap_err();
    assert!(matches!(err, AbrialError::TransactionRollback { .. }));
}

#[test]
fn stage5_primitive_edge_cases_and_lhs_zero_leak() {
    let mut net = Network::new();
    // Canonical `ddl.htm:574-582` ITEM ordering (`GT(T1, T)` on `Date:CLASS()`),
    // `NE` unbound guard, and `_` wildcard independence in primitives.
    let ddl = r#"
Date:CLASS()
Now:LINK(D:&Date)
Event:CLASS()
When:LINK(E:&Event, D:&Date)
FutureEvent:LINK(E:*Event)
FutureEvent(E) :- When(E, T1), Now(T), GT(T1, T), INT(_, 1), INT(_, 2).

Now(20260101)
When(EvPast, 20251201)
When(EvFuture, 20260501)
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    let fut = net
        .query_str("FutureEvent(EvFuture)", QueryOptions::default())
        .unwrap();
    assert!(
        fut.is_true(),
        "GT(20260501, 20260101) must hold on ITEM dates"
    );

    let past = net
        .query_str("FutureEvent(EvPast)", QueryOptions::default())
        .unwrap();
    assert!(!past.is_true());

    // `NE` with an unbound variable must evaluate to false, not `!false == true`.
    let ne_unbound = net
        .query_str("NE(UnboundVar, 5)", QueryOptions::default())
        .unwrap();
    assert!(!ne_unbound.is_true());

    // LHS primitive probe must NOT leak `INT` objects when the rule does not match,
    // and must NOT mutate a live DB value object during LHS matching.
    let rule_ddl = r#"
Box:CLASS()
Val:LINK(B:&Box, V:INT)
RuleNoLeak: RULE(Val(B, V), INT(tmp, 1), ADD(tmp, V), ADD(V, 100), GT(tmp, 999) => Val(B, 0))
"#;
    load_ddl(&mut net, rule_ddl, false).unwrap();

    let box_cls = net.class_id("Box").unwrap();
    let bx = net.get_or_create_item(box_cls, "B1").unwrap();
    let ten = net.create_value_object(Value::Int(10));
    let val_lid = net.link_id("Val").unwrap();

    let objects_before = net.stats().total_objects;
    let rep = net.assert_fact_tx(val_lid, vec![bx, ten]).unwrap();
    assert!(rep.committed);
    // Live DB value `ten` must remain 10 (not mutated to 110 by LHS `ADD(V, 100)`),
    // and failed LHS probe must have rolled back all temporary `INT` objects!
    assert_eq!(net.object(ten).unwrap().value, Some(Value::Int(10)));
    assert_eq!(net.stats().total_objects, objects_before);
}

#[test]
fn stage5_target_roundtrip_multiword_top_level_and_genlk_materialization() {
    let mut net = Network::new();
    let ddl = r#"
Роман:CLASS()
Город:CLASS()
Улица:CLASS(ГородУлица\Город, GENLK=ГородУлица)
Дом:CLASS(УлицаДом\Улица, GENLK=УлицаДом)
ГородУлица:LINK(Улицы:{&Город}, Имя:STR, Город:Улица)
УлицаДом:LINK(Дома:{&Улица}, Номер:STR, Улица:Дом)
Вычислить:LINK(Вход:*INT, Выход:[INT], Ссылка:[&INT])
Folder:CLASS(SubFolder\Parent, GENLK=SubFolder)
SubFolder:LINK(Children:{&Folder}, Name:STR, Parent:Folder)

Евгений Онегин:Роман
Санкт Петербург\Строителей\22:Дом
Root\Child\Leaf:Folder
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. Multi-word top-level entity names parsed cleanly (`ddl.htm:343, 373-375`).
    let roman_cls = net.class_id("Роман").unwrap();
    assert!(net.find_item(roman_cls, "Евгений Онегин").is_some());

    // 2. 3-ary `GENLK` naming facts materialized automatically for compound paths.
    let streets = net
        .query_str(
            "ГородУлица(C, N, S)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(streets.rows.len(), 1);
    assert_eq!(streets.rows[0].bindings["C"], "Санкт Петербург");
    assert_eq!(streets.rows[0].bindings["N"], "\"Строителей\"");
    assert_eq!(streets.rows[0].bindings["S"], "Санкт Петербург\\Строителей");

    let houses = net
        .query_str(
            "УлицаДом(S, N, H)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(houses.rows.len(), 1);
    assert_eq!(houses.rows[0].bindings["N"], "\"22\"");

    // 3. Self-referential `GENLK` (`Folder\Folder`) resolves parent class to `Folder`, not `TOBJ`.
    let sub_folders = net
        .query_str(
            "SubFolder(P, N, C)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(sub_folders.rows.len(), 2);

    // 4. Lossless `[T]` vs `[&T]` export (must NOT corrupt `[INT]` into `[&INT]`).
    let exported = export_ddl(&net);
    assert!(
        exported.contains("Выход:[INT]"),
        "expected lossless [INT], got:\n{exported}"
    );
    assert!(
        exported.contains("Ссылка:[&INT]"),
        "expected lossless [&INT], got:\n{exported}"
    );

    // Round-trip reload succeeds cleanly without duplicate-fact or parse errors.
    let mut reloaded = Network::new();
    load_ddl(&mut reloaded, &exported, false).unwrap();
    assert!(reloaded
        .find_item(reloaded.class_id("Роман").unwrap(), "Евгений Онегин")
        .is_some());
}

#[test]
fn stage5_transitive_hold_cascade_and_undo_class_id_restore() {
    let mut net = Network::new();
    let ddl = r#"
Country:CLASS()
City:CLASS()
District:CLASS()
HasCity:LINK(C:&Country, City:City)
HasDistrict:LINK(C:&City, Dist:District)

HasCity(France, Paris)
HasDistrict(Paris, Marais)
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    let country_cls = net.class_id("Country").unwrap();
    let city_cls = net.class_id("City").unwrap();
    let dist_cls = net.class_id("District").unwrap();
    let france = net.find_item(country_cls, "France").unwrap();
    let paris = net.find_item(city_cls, "Paris").unwrap();
    let marais = net.find_item(dist_cls, "Marais").unwrap();

    // 1. Inside a transaction, deleting `France` transitively cascades to `Paris` AND `Marais`,
    //    and `rollback_to` restores all three objects and both facts!
    net.begin_transaction();
    let sp = net.savepoint();
    net.delete_object(france).unwrap();
    assert!(net.object(france).is_none());
    assert!(
        net.object(paris).is_none(),
        "HOLD child Paris must cascade-delete"
    );
    assert!(
        net.object(marais).is_none(),
        "Transitive HOLD grandchild Marais must cascade-delete"
    );

    net.rollback_to(sp);
    assert!(net.object(france).is_some());
    assert!(net.object(paris).is_some());
    assert!(net.object(marais).is_some());
    assert_eq!(
        net.query_str("HasDistrict(Paris, D)", QueryOptions::default())
            .unwrap()
            .rows
            .len(),
        1
    );

    // 2. `RestoreObjectValue` restores exact `old_class_id` when rolling back value type mutation (`STR` -> `INT`).
    let val_oid = net.create_value_object(Value::Str("42".to_string()));
    let str_cls = net.nucleo().str_cls;
    let sp2 = net.savepoint();
    net.set_object_value(val_oid, Value::Int(42)).unwrap();
    assert_eq!(net.object(val_oid).unwrap().class_id, net.nucleo().int);
    net.rollback_to(sp2);
    assert_eq!(net.object(val_oid).unwrap().class_id, str_cls);
    assert_eq!(
        net.object(val_oid).unwrap().value,
        Some(Value::Str("42".to_string()))
    );
    net.commit_transaction().unwrap();
}
