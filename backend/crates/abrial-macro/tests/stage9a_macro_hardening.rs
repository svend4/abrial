use abrial_core::{load_ddl, Network};
use abrial_macro::{eval_template, upsert_db_macro, MacroError, MacroOptions};
use std::time::Instant;

#[test]
fn dela_deletes_aspect_links_and_eval_template_rolls_back_atomically() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Tag:CLASS()
        HasTag:LINK(Who:{&Person}, What:{&Tag})
        Alice:Person
        T1:Tag
        T2:Tag
        HasTag(Alice, T1)
        HasTag(Alice, T2)
        "#,
        false,
    )
    .unwrap();

    // 1. `_DELA` previously swapped `(lid, oid)` and always failed; now deletes all aspect facts!
    let rep = eval_template(
        &mut net,
        r#"<#_DELA AN="HasTag\Who" O=(OBJ Alice Person); ASPSIZE AN="HasTag\Who" O=(OBJ Alice Person)>"#,
        MacroOptions {
            allow_mutations: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(rep.mutated);
    assert_eq!(rep.output, "0");
    assert_eq!(net.facts_of_link(net.link_id("HasTag").unwrap()).len(), 0);

    // 2. Direct `eval_template` with `allow_mutations: true` atomically rolls back on error!
    let err = eval_template(
        &mut net,
        r#"<#_NITM N="Ghost" C="Person"><#WHILE "1">spin<#/>"#,
        MacroOptions {
            allow_mutations: true,
            max_steps: 50,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, MacroError::StepLimitExceeded(50)));
    assert!(
        net.find_item(net.class_id("Person").unwrap(), "Ghost")
            .is_none(),
        "failed mutating eval_template must roll back partial _NITM creation"
    );
}

#[test]
fn parser_inline_if_in_foreach_negative_and_float_literals_and_cat_commas() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Parent:LINK(Child:{&Person}, Dad:{&Person})
        Dad:Person
        Anna:Person
        Ivan:Person
        Parent(Anna, Dad)
        Parent(Ivan, Dad)
        "#,
        false,
    )
    .unwrap();

    // 1. Functional `<#IF (cond) "a" "b">` inside `<#FOREACH>` must NOT steal `<#/>`!
    let if_in_loop =
        r#"<#FOREACH "Parent\Dad" N="Dad" C="Person"><#IF (IS (NAME) "Anna") "A" "I"><#/>"#;
    let rep = eval_template(&mut net, if_in_loop, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "AI");

    // 2. Negative numeric literals (`x=-5`, `(ADD x -1)`) and post-binop floats (`(y + 3.14)`)!
    let math_src = r#"<#(x=-5; ADD x -2; y=1; (x) "|" (y + 3.14) "|" (SUM 10 -3.5))>"#;
    let rep = eval_template(&mut net, math_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "-7|4.14|6.5");

    // 3. `CAT` comma-as-newline (`abrisref.htm` 2.13) while flattening embedded newlines in args!
    let cat_src = r#"<#SET multi=("hi" \ "there")><#CAT (multi) , "line2" , "line3">"#;
    let rep = eval_template(&mut net, cat_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "hi there\nline2\nline3");
}

#[test]
fn dos_hardening_cyclic_use_glob_redos_and_app_output_limit() {
    let mut net = Network::new();

    // 1. Cyclic `<#USE A>` returns `DepthLimitExceeded` cleanly (zero stack overflow!).
    upsert_db_macro(&mut net, "CycleA", "<#USE CycleB>").unwrap();
    upsert_db_macro(&mut net, "CycleB", "<#USE CycleA>").unwrap();
    let err = eval_template(
        &mut net,
        "<#USE CycleA>",
        MacroOptions {
            max_depth: 12,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        matches!(err, MacroError::DepthLimitExceeded(12)),
        "expected DepthLimitExceeded, got {err:?}"
    );

    // 2. Pathological glob pattern in `CONV MATCH` executes in O(N*M) (< 50ms, zero ReDoS!).
    let t0 = Instant::now();
    let redos_src = r#"<#CONV MATCH="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaac" MASK="*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*b">"#;
    let rep = eval_template(&mut net, redos_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "");
    assert!(
        t0.elapsed().as_millis() < 200,
        "glob_match_ci took {:?} — should be O(N*M)",
        t0.elapsed()
    );

    // 3. `APP` respects `max_output_bytes`.
    let err = eval_template(
        &mut net,
        r#"<#SET s="01234567890123456789012345678901"><#FOR (i=0) (LT (i) 20) (ADD i 1)><#APP s (s)><#/>"#,
        MacroOptions {
            max_output_bytes: 2048,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, MacroError::OutputLimitExceeded(_)));
}

#[test]
fn break_in_for_while_portion_filters_at_near_in_foreach_and_scalar_virt() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Parent:LINK(Child:{&Person}, Dad:{&Person})
        Age:LINK(Who:&Person, Years:[INT])
        DoubleAge:LINK(Who:{&Person}, Dbl:[INT])
        Dad:Person
        Anna:Person
        Boris:Person
        Clara:Person
        Ivan:Person
        Parent(Anna, Dad)
        Parent(Boris, Dad)
        Parent(Clara, Dad)
        Parent(Ivan, Dad)
        Age(Anna, 21)
        DoubleAge(P, D) :- Age(P, Y), INT(D, Y), MUL(D, 2).
        "#,
        false,
    )
    .unwrap();

    // 1. `<#BREAK>` exits `<#FOR>` and `<#WHILE>` cleanly!
    let for_break = r#"<#FOR (i=1) (LE (i) 5) (ADD i 1)><#i><#IF (EQ (i) 3)><#BREAK><#/>,<#/>"#;
    let rep = eval_template(&mut net, for_break, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "1,2,3");

    let while_break =
        r#"<#SET j=0><#WHILE (LT (j) 10)><#ADD j 1><#j><#IF (EQ (j) 2)><#BREAK><#/>;<#/>"#;
    let rep = eval_template(&mut net, while_break, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "1;2");

    // 2. `<#PORTION>` respects `IF` and `UNTIL` filters in both `SCAN` and `FOREACH`!
    let scan_portion = r#"<#SCAN TEXT="a b c d e" AS=WORDS IF=(NI (VALUE) "b") UNTIL=(IS (VALUE) "d")>[<#PORTION 2><#OR (VALUE) "-">|<#/>]<#/>"#;
    let rep = eval_template(&mut net, scan_portion, MacroOptions::default()).unwrap();
    // Filtered stream: a, c, d (3 items) -> 2 chunks of 2 -> [a|c|][d|-|]
    assert_eq!(rep.output, "[a|c|][d|-|]");

    let fe_portion = r#"<#FOREACH "Parent\Dad" N="Dad" C="Person" IF=(NI (NAME) "Boris")>[<#PORTION 2><#GT (OBJ) 0 (NAME) "-">,<#/>]<#/>"#;
    let rep = eval_template(&mut net, fe_portion, MacroOptions::default()).unwrap();
    // Filtered: Anna, Clara, Ivan -> [Anna,Clara,][Ivan,-,]
    assert_eq!(rep.output, "[Anna,Clara,][Ivan,-,]");

    // 3. `AT AN="Parent\Dad" NEAR=NEXT` inside `FOREACH` uses active cursor (not target object)!
    let at_near = r#"<#FOREACH "Parent\Dad" N="Dad" C="Person"><#NAME>-><#OR (NAME (AT AN="Parent\Dad" NEAR=NEXT)) "END"><#BREAK>;<#/>"#;
    let rep = eval_template(&mut net, at_near, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "Anna->Boris;Boris->Clara;Clara->Ivan;Ivan->END");

    // 4. Scalar `VIRT` results (`object_id: None`, non-empty `display`) render in `AT`, `ASP`, `ASPECT`!
    let scalar_virt = r#"<#AT AN="DoubleAge\Who" O=(OBJ Anna Person)>|<#ASP AN="DoubleAge\Who" O=(OBJ Anna Person)>|<#ASPECT AN="DoubleAge\Who" O=(OBJ Anna Person)>"#;
    let rep = eval_template(&mut net, scalar_virt, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "42|42|42");
}
