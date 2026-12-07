use abrial_core::{export_ddl, load_ddl, Network};
use abrial_macro::{
    delete_db_macro, eval_method, eval_template, list_db_macros, upsert_db_macro, MacroError,
    MacroOptions,
};

#[test]
fn canonical_macro_func_param_and_pipeline_operators_from_abrisman() {
    let mut net = Network::new();

    // 1. Canonical MacroName example (`abrisman.htm:642-657`)
    let src = r#"<#MACRO MacroName>
First string of macro
Value of 1-st paramether=<#1>
Sum of 1-st paramether and number 3='<#SUM (1) 3>'
Value of paramether AN='<#AN>'
Last string of macro
<#/><#MacroName 5 AN="Rel\Asp1">"#;
    let rep = eval_template(&mut net, src, MacroOptions::default()).unwrap();
    assert_eq!(
        rep.output.trim(),
        "First string of macro\nValue of 1-st paramether=5\nSum of 1-st paramether and number 3='8'\nValue of paramether AN='Rel\\Asp1'\nLast string of macro"
    );

    // 2. Canonical FUNC + PARAM positional/default (`abrisman.htm:1465-1472, 1515-1528`)
    let func_src = r#"<#FUNC
        Max=(GT (1) (2) (1) (2))
        Min=(IF (GT (1) (2)) (2) (1))
        MaxS=(AFT (1) (2) (1) (2))
        MinS=(AFT (1) (2) (2) (1))
        Function1=("P1=" (1) ", P2=" (2) "!")
        Function2=("Abc=" (Abc) ", Cde=" (Cde) "!")
        Function3=((PARAM first second) "F=" (first) ", S=" (second) "!")
        Function4=((PARAM x=111 y=222) "x=" (x) ", y=" (y) "!")
    ><#Max 20 100>|<#Min 20 100>|<#MaxS 20 100>|<#MinS 20 100>|<#Function1 qwerty asdfg>|<#Function2 Abc=123 Cde=456>|<#Function3 qwerty asdfg>|<#Function4 x=123>|<#Function4 y=789>|<#Function4>"#;
    let rep = eval_template(&mut net, func_src, MacroOptions::default()).unwrap();
    assert_eq!(
        rep.output,
        "100|20|20|100|P1=qwerty, P2=asdfg!|Abc=123, Cde=456!|F=qwerty, S=asdfg!|x=123, y=222!|x=111, y=789!|x=111, y=222!"
    );

    // 3. Binary pipeline operators (`; , & | + - * /`) + bare integer after op `(X+2)` (`abrisman.htm:942-1011`)
    let pipe_src = r#"<#(x=10; x+2*3-6/3)>"#;
    // Left-associative: (((10 + 2) * 3) - 6) / 3 = (36 - 6) / 3 = 10
    let rep = eval_template(&mut net, pipe_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "10");

    let logic_pipe = r#"<#(a=""; b="OK"; c="NO"; a | b | c & "YES")>"#;
    let rep = eval_template(&mut net, logic_pipe, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "YES");

    // 4. Aggregates: 2D `chequerboard` LIST + REC sorted dedup + LOCALS/GLOBALS (`abrisman.htm:1143-1356`)
    let agg_src = r##"<#
      (board=(LIST (LIST a1 a2 a3) (LIST b1 b2 b3) (LIST c1 c2 c3)))
      (rec=(REC "ФАМИЛИЯ" "ИВАНОВ" "ИМЯ" "ПЕТР" "ОТЧЕСТВО" "ИВАНОВИЧ" "ИМЯ" "ИВАН"))
      (GLOB G="global_val")
      (board 2 3) "|" (board "#") "|" (rec "ИМЯ") "|" (rec HAS="ОТЧЕСТВО") "|" (G)
    >"##;
    let rep = eval_template(&mut net, agg_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "b3|3|ИВАН| |global_val");
    assert_eq!(rep.globals.get("G").map(String::as_str), Some("global_val"));
}

#[test]
fn canonical_oop_isa_dispatch_from_abrisman_and_db_macro_library_use() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Animal:CLASS()
        Dog:CLASS()
        Cat:CLASS()
        Bird:CLASS()
        Parrot:CLASS()
        Croc:CLASS()
        River:CLASS()
        ISA(Dog, Animal)
        ISA(Cat, Animal)
        ISA(Bird, Animal)
        ISA(Parrot, Bird)
        ISA(Croc, Animal)

        Murka:Cat
        Kuzia:Cat
        Barsik:Cat
        Popka:Parrot
        Gena:Croc
        Sharik:Dog
        Mumu:Dog
        Volga:River
        "#,
        false,
    )
    .unwrap();

    // Verbatim Animal OOP example from `abrisman.htm:1570-1591`!
    let oop_src = r#"<#FUNC
        Speak="Silence..."
        Animal_Speak="I don't know how I must Speak"
        Dog_Speak=Hau_Hau
        Cat_Speak=Miaou
        Bird_Speak=Chirik
        Parrot_Speak=(OR (1) (Bird_Speak))
        Cat_Barsik_Speak="Waooooo!"
        Dog_Mumu_Speak=Bulk
    ><#
        (Speak) "|"
        (ON (OBJ Murka Cat) (Speak)) "|"
        (ON (OBJ Kuzia Cat) (Speak)) "|"
        (ON (OBJ Barsik Cat) (Speak)) "|"
        (ON (OBJ Popka Parrot) (Speak)) "|"
        (ON (OBJ Popka Parrot) (Speak Please)) "|"
        (ON (OBJ Gena Croc) (Speak)) "|"
        (ON (OBJ Sharik Dog) (Speak)) "|"
        (ON (OBJ Mumu Dog) (Speak)) "|"
        (ON (OBJ Volga River) (Speak))
    >"#;
    let rep = eval_template(&mut net, oop_src, MacroOptions::default()).unwrap();
    assert_eq!(
        rep.output,
        "Silence...|Miaou|Miaou|Waooooo!|Chirik|Please|I don't know how I must Speak|Hau_Hau|Bulk|Silence..."
    );

    // Outer-frame `Cla_Foo` MUST beat inner-frame universal `Foo` (`abrisman.htm:1621-1624`)!
    let scope_src = r#"<#FUNC Cat_Greet="OuterCat"><#MACRO RunInner><#FUNC Greet="InnerDefault"><#Greet><#/><#ON (OBJ Murka Cat) (RunInner)>"#;
    let rep = eval_template(&mut net, scope_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "OuterCat");

    // Store OOP macros directly in DB `MACRO\MACRO` library & verify lossless DDL export + `eval_method` + `USE`!
    upsert_db_macro(&mut net, "Card", "Generic:<#NAME>").unwrap();
    upsert_db_macro(&mut net, "Animal_Card", "Animal:<#NAME>").unwrap();
    upsert_db_macro(&mut net, "Cat_Barsik_Card", "VIP Cat:<#NAME>").unwrap();
    upsert_db_macro(&mut net, "Helpers", r#"<#FUNC Shout=(CONV UPP=(1))>"#).unwrap();

    assert_eq!(list_db_macros(&net).len(), 4);

    let barsik_id = net
        .find_item(net.class_id("Cat").unwrap(), "Barsik")
        .unwrap();
    let gena_id = net
        .find_item(net.class_id("Croc").unwrap(), "Gena")
        .unwrap();
    let volga_id = net
        .find_item(net.class_id("River").unwrap(), "Volga")
        .unwrap();

    let r_barsik = eval_method(
        &mut net,
        "Card",
        MacroOptions {
            initial_object: Some(barsik_id),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r_barsik.resolved_method.as_deref(), Some("Cat_Barsik_Card"));
    assert_eq!(r_barsik.output, "VIP Cat:Barsik");

    let r_gena = eval_method(
        &mut net,
        "Card",
        MacroOptions {
            initial_object: Some(gena_id),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r_gena.resolved_method.as_deref(), Some("Animal_Card"));
    assert_eq!(r_gena.output, "Animal:Gena");

    let r_volga = eval_method(
        &mut net,
        "Card",
        MacroOptions {
            initial_object: Some(volga_id),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r_volga.resolved_method.as_deref(), Some("Card"));
    assert_eq!(r_volga.output, "Generic:Volga");

    // `USE Helpers` injects `Shout` into the CURRENT frame so subsequent calls resolve it!
    let use_rep = eval_template(
        &mut net,
        r#"<#USE Helpers; Shout "abrial">"#,
        MacroOptions::default(),
    )
    .unwrap();
    assert_eq!(use_rep.output, "ABRIAL");

    // Dynamic predicate `<expr>` and dynamic macro `<#expr>` (`abrisman.htm:904-919`)
    let dyn_rep = eval_template(
        &mut net,
        r#"<#SET fn="SUM" tpl="Hi <#1>!"><#(<fn> 10 25)>|<#(<#tpl> "Abrial")>"#,
        MacroOptions::default(),
    )
    .unwrap();
    assert_eq!(dyn_rep.output, "35|Hi Abrial!");

    // Round-trip DB containing `MACRO\MACRO` via `.AB` DDL cleanly (without touching Nucleo)!
    let ddl = export_ddl(&net);
    let mut net2 = Network::new();
    load_ddl(&mut net2, &ddl, false).unwrap();
    assert_eq!(list_db_macros(&net2).len(), 4);
    assert!(delete_db_macro(&mut net2, "Card").unwrap());
    assert_eq!(list_db_macros(&net2).len(), 3);
}

#[test]
fn scan_all_modes_modifiers_key_value_and_conv_glob() {
    let mut net = Network::new();

    // 1. AS=WORDS with custom WORDSABC and DIV
    let w_src = r#"<#SCAN TEXT="alpha, beta; gamma" AS=WORDS DIV=sep>[<#sep>|<#VALUE>]<#/>"#;
    let rep = eval_template(&mut net, w_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "[|alpha][, |beta][; |gamma]");

    // 2. AS=CHARS with POS, NUM, BY
    let c_src = r#"<#SCAN TEXT="ABCDEFGH" AS=CHARS POS=2 BY=2 NUM=3><#VALUE><#/>"#;
    let rep = eval_template(&mut net, c_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "BDF");

    // 3. AS=REC (sorted unique keys, unpacked VALUE) + KEY/VALUE + IF/UNTIL/BREAK
    let r_src =
        r#"<#SCAN TEXT=("b=2" \ "a=1" \ "c=3" \ "a=10") AS=REC><#KEY>=<#VALUE><#BREAK>,<#/SCAN>"#;
    let rep = eval_template(&mut net, r_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "a=10,b=2,c=3");

    // 4. AS=LIST with unpacked nested VALUE indexing + INIT + WHILE
    let l_src = r#"<#SET rows=(LIST (LIST "Lex1" "Form1") (LIST "Lex2" "Form2"))><#SCAN TEXT=(rows) AS=LIST INIT="[" ><#VALUE NUM=1>:<#VALUE NUM=2><#BREAK>;<#/>]"#;
    let rep = eval_template(&mut net, l_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "[Lex1:Form1;Lex2:Form2]");

    // 5. CONV MATCH/MASK glob + SORT + ENCODE/DECODE
    let conv_src = r#"<#SET items=("apple" \ "Apricot" \ "banana" \ "Avocado")><#CONV MATCH=(items) MASK="a*">|<#CONV DECODE=(CONV ENCODE="a b+c")>"#;
    let rep = eval_template(&mut net, conv_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "apple\nApricot\nAvocado|a b+c");
}

#[test]
fn db_navigation_virt_loops_nary_at_near_portion_and_break() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Sex:CLASS()
        M:Sex
        F:Sex
        Ivan:Person
        Petr:Person
        Anna:Person
        Dad:Person

        Parent:LINK(Child:{&Person}, Parent:{&Person})
        Gender:LINK(Who:&Person, Val:{&Sex})
        Brother:LINK(Who(X):{&Person}, Bro(Y):{&Person})

        Parent(Ivan, Dad)
        Parent(Petr, Dad)
        Parent(Anna, Dad)
        Gender(Ivan, M)
        Gender(Petr, M)
        Gender(Anna, F)
        Brother(X, Y) :- Parent(X, Z), Parent(Y, Z), Gender(Y, M:Sex), NE(X, Y).

        Month:CLASS()
        M1:Month
        M2:Month
        M3:Month
        M4:Month
        M5:Month
        M6:Month
        M7:Month
        Order:LINK(Owner:(&Month), Tag:STR)
        "#,
        false,
    )
    .unwrap();

    // 1. FOREACH transparently traverses VIRT `Brother\Who` + BREAK suppresses trailing comma!
    let virt_src = r#"<#FOREACH "Brother\Who" N="Anna" C="Person"><#NAME><#BREAK>, <#/>"#;
    let rep = eval_template(&mut net, virt_src, MacroOptions::default()).unwrap();
    let mut parts: Vec<&str> = rep.output.split(", ").collect();
    parts.sort();
    assert_eq!(parts, vec!["Ivan", "Petr"]);

    // 2. FOREACH over 3-ary reflexive `NAME\ITEMS` (`abrisman.htm:1865, 2295`) + nested `<#PORTION>` table with empty pad cells!
    let portion_src = r#"<#FOREACH "NAME\ITEMS" N="Month" C="CLASS">[<#PORTION 2>{<#PORTION 2><#GT (OBJ) 0 (NAME) "-">,<#/>}<#/>]<#/>"#;
    let rep = eval_template(&mut net, portion_src, MacroOptions::default()).unwrap();
    // 7 months in 2x2=4-item chunks -> 2 outer blocks, 8 cells total, 1 padded `-`!
    assert_eq!(rep.output, "[{M1,M2,}{M3,M4,}][{M5,M6,}{M7,-,}]");

    // 3. FORASP with AT NEAR=POS/TOTAL/ISFIRST/ISLAST/FIRST/LAST/NEXT
    let near_src = r#"<#FORASP "Parent\Parent" N="Dad" C="Person"><#AT NEAR=POS>/<#AT NEAR=TOTAL>:<#NAME (AT)>(<#IF (AT NEAR=ISFIRST)>F<#/><#IF (AT NEAR=ISLAST)>L<#/>)<#BREAK>| <#/>"#;
    let rep = eval_template(&mut net, near_src, MacroOptions::default()).unwrap();
    assert_eq!(rep.output, "1/3:Anna(F)| 2/3:Ivan()| 3/3:Petr(L)");

    // 4. FORCLASSES + FORALLASP + FORNEMPASP + CODE TYPE=STRUCT
    let schema_src = r#"<#FORCLASSES><#NAME><#BREAK>,<#/>||<#FORNEMPASP N="Ivan" C="Person"><#NAME><#BREAK>,<#/>"#;
    let rep = eval_template(&mut net, schema_src, MacroOptions::default()).unwrap();
    assert!(rep.output.contains("Month") && rep.output.contains("Person"));
    assert!(rep.output.contains("Parent\\Child") && rep.output.contains("Gender\\Who"));

    let code_rep =
        eval_template(&mut net, r#"<#CODE TYPE=STRUCT>"#, MacroOptions::default()).unwrap();
    assert!(code_rep.output.contains("Brother:LINK"));
}

#[test]
fn db_mutations_respect_allow_mutations_guard_and_step_budget() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
        Person:CLASS()
        Age:LINK(Who:&Person, Years:[INT])
        Flag:LINK(Active:{&Person})
        Alice:Person
        Age(Alice, 30)
        "#,
        false,
    )
    .unwrap();

    // 1. Mutation rejected by default (`allow_mutations: false`)
    let err = eval_template(
        &mut net,
        r#"<#_NITM N="Bob" C="Person">"#,
        MacroOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, MacroError::MutationNotAllowed(ref op) if op == "_NITM"));

    // 2. Mutations work cleanly when `allow_mutations: true` (chained with `;` to discard `" "` truthy returns)
    let mut_src = r#"<#
      bob=(_NITM N="Bob" C="Person");
      _EDIT AN="Age\Who" O=(bob) _VAL="25";
      _SWAP AN="Flag\Active" O=(bob);
      RENAME N="Alice" C="Person" TO="Alicia";
      (NAME (OBJ Alicia Person)) ":" (NAME (AT "Age\Who" (bob))) ":" (NEMPTY "Flag\Active" (bob))
    >"#;
    let rep = eval_template(
        &mut net,
        mut_src,
        MacroOptions {
            allow_mutations: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(rep.mutated);
    assert_eq!(rep.output, "Alicia:25: ");

    // 3. Infinite loop safely stopped by `max_steps`
    let err = eval_template(
        &mut net,
        r#"<#WHILE "1">x<#/>"#,
        MacroOptions {
            max_steps: 200,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(err, MacroError::StepLimitExceeded(200)));
}
