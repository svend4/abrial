use abrial_core::{
    export_ddl, export_ukif, import_ukif, load_ddl, parse_json, CustomPrimitiveDef,
    HypertableQuery, Network, NucleoConfig, PrimParamSpec, QueryOptions,
};

#[test]
fn stage9c_cqrs_hypertable_and_forms_honor_all_8_ui_links() {
    let ddl = r#"
Person:CLASS(Age\Who, Salary\Who)
Employee:CLASS()
Dept:CLASS()
ISA(Employee, Person)
Age:LINK(Who:Person, Years:[INT])
Salary:LINK(Who:Person, Amount:[INT])
WorksIn:LINK(Who:{&Person}, Dept:&Dept)
Active:LINK(Who:Person)
Bonus:LINK(Who:*Person, Amount:[INT])
Bonus(P, B) :- Salary(P, S), INT(B, 0), ADD(B, S), DIV(B, 10).

TITLE(Age\Years, "Возраст (лет)")
TITLR(Age\Years, "Лет")
WIDE(Age\Years, 12)
WIDER(Age\Years, 24)
MASK(Salary\Amount, "0.00 RUB")
NO_TXT(WorksIn\Dept, "Не назначен")
ROOTATR(Person, Age\Years)
BODYATR(Person, Salary\Amount)

Eng:Dept
Ops:Dept
Alice:Person
Bob:Employee
Charlie:Employee
Age(Alice, 30)
Age(Bob, 25)
Age(Charlie, 42)
Salary(Alice, 1000)
Salary(Bob, 2000)
WorksIn(Alice, Eng)
Active(Alice)
"#;

    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).expect("load DDL with 8 UI links");

    // 1. Hypertable including ISA subclasses (Alice, Bob, Charlie), sorted by Age ascending.
    let age_col_key = "Age\\Who->Years".to_string();
    let page = net
        .class_hypertable(
            "Person",
            HypertableQuery {
                search: None,
                sort_by: Some(age_col_key.clone()),
                sort_desc: false,
                offset: 0,
                limit: 10,
                include_subclasses: true,
            },
        )
        .expect("hypertable");

    assert!(page.has_ui_metadata);
    assert_eq!(page.total_rows, 3);
    assert_eq!(page.subclasses, vec!["Employee".to_string()]);
    // Sorted numerically by Age: Bob (25), Alice (30), Charlie (42)
    assert_eq!(page.rows[0].name, "Bob");
    assert_eq!(page.rows[1].name, "Alice");
    assert_eq!(page.rows[2].name, "Charlie");

    // Verify UI metadata landed on columns and ROOTATR comes before BODYATR.
    assert_eq!(page.columns[0].key, age_col_key);
    assert!(page.columns[0].is_root_attr);
    assert_eq!(page.columns[0].title, "Возраст (лет)");
    assert_eq!(page.columns[0].reverse_title.as_deref(), Some("Лет"));
    assert_eq!(page.columns[0].width, Some(12));
    assert_eq!(page.columns[0].wide_detail, Some(24));

    let sal_col = page
        .columns
        .iter()
        .find(|c| c.link_name == "Salary")
        .expect("Salary column");
    assert!(sal_col.is_body_attr);
    assert_eq!(sal_col.mask.as_deref(), Some("0.00 RUB"));

    let dept_col = page
        .columns
        .iter()
        .find(|c| c.link_name == "WorksIn")
        .expect("WorksIn column");
    assert_eq!(dept_col.empty_text.as_deref(), Some("Не назначен"));

    // Verify computed VIRT column `Bonus` is projected live (Bob: 2000/10 = 200)!
    let bonus_col = page
        .columns
        .iter()
        .find(|c| c.link_name == "Bonus")
        .expect("Bonus VIRT column");
    assert!(!bonus_col.editable);
    assert_eq!(page.rows[0].cells[&bonus_col.key][0].display, "200");

    // Verify search + pagination + exclude subclasses
    let page_only_person = net
        .class_hypertable(
            "Person",
            HypertableQuery {
                search: Some("eng".to_string()),
                sort_by: None,
                sort_desc: false,
                offset: 0,
                limit: 10,
                include_subclasses: false,
            },
        )
        .expect("filtered hypertable");
    assert_eq!(page_only_person.total_rows, 1);
    assert_eq!(page_only_person.rows[0].name, "Alice");

    // 2. Auto-generated Object Form grouped by ROOTATR / BODYATR / other + reference candidates
    let alice_id = page_only_person.rows[0].object_id;
    let form = net
        .object_form(abrial_core::ObjectId::new(alice_id).unwrap())
        .expect("object form");
    assert_eq!(form.name, "Alice");
    assert_eq!(form.root_fields.len(), 1);
    assert_eq!(form.root_fields[0].column.title, "Возраст (лет)");
    assert_eq!(form.body_fields.len(), 1);
    assert_eq!(form.body_fields[0].column.mask.as_deref(), Some("0.00 RUB"));
    let works_field = form
        .other_fields
        .iter()
        .find(|f| f.column.link_name == "WorksIn")
        .expect("WorksIn form field");
    assert_eq!(works_field.candidates.len(), 2);
}

#[test]
fn stage9c_custom_primitives_in_query_vr_rules_and_strict_v16() {
    let ddl = r#"
Order:CLASS()
OrderAmount:LINK(Ord:Order, Amt:[INT])
OrderTax:LINK(Ord:Order, Tax:[INT])
OrderTags:LINK(Ord:Order, Csv:[STR])
TagItem:LINK(Ord:*Order, Tag:[STR])

Tax20:PRIMITIVE(IN=(Amount:INT), OUT=Tax:INT, EXPR="round(Amount * 0.2)", DOC="20% VAT")
SplitCsv:PRIMITIVE(IN=(Text:STR, Sep:STR), OUT=Part:STR, MULTI=true, EXPR="split(Text, Sep)")
SafeDiv:PRIMITIVE(IN=(A:NUM, B:NUM), OUT=Res:NUM, EXPR="if(B != 0, A / B, 0)")

TagItem(O, T) :- OrderTags(O, Csv), SplitCsv(Csv, ",", T).

CalcTax:RULE(OrderAmount(O, Amt), ~OrderTax(O, _) => Tax20(Amt, T), OrderTax(O, T))

O1:Order
OrderAmount(O1, 255)
OrderTags(O1, "urgent, vip, export")
"#;

    let mut net = Network::new();
    let rep = load_ddl(&mut net, ddl, true).expect("load DDL with custom primitives");
    assert_eq!(rep.primitives_loaded, 3);

    // 1. Rule RHS invoked `Tax20(255, T)` -> round(51.0) = 51 and asserted OrderTax(O1, 51)!
    let tax_res = net
        .query_str("OrderTax(O1, T)", QueryOptions::default())
        .expect("query OrderTax");
    assert_eq!(tax_res.rows.len(), 1);
    assert_eq!(tax_res.rows[0].bindings["T"], "51");

    // 2. MULTI=true custom primitive inside VR yielded 3 rows!
    let tags_res = net
        .query_str("TagItem(O1, T)", QueryOptions::default())
        .expect("query TagItem");
    let mut tags: Vec<String> = tags_res
        .rows
        .iter()
        .map(|r| r.bindings["T"].trim_matches('"').to_string())
        .collect();
    tags.sort();
    assert_eq!(tags, vec!["export", "urgent", "vip"]);

    // 3. Lazy `if()` prevents division by zero, and named roles work on custom primitives!
    let div_zero = net
        .query_str("SafeDiv(A=10.0, B=0.0, Res=R)", QueryOptions::default())
        .expect("SafeDiv zero");
    assert_eq!(div_zero.rows.len(), 1);
    assert_eq!(div_zero.rows[0].bindings["R"], "0.0");

    // 4. EXPLAIN recognizes CUSTOM_PRIM
    let plan = net
        .explain_query("Tax20(100, R)", QueryOptions::default(), true)
        .expect("explain custom prim");
    assert_eq!(plan.relation_type, "CUSTOM_PRIM");
    assert_eq!(plan.actual_rows, Some(1));

    // 5. Round-trip via export_ddl
    let exported = export_ddl(&net);
    assert!(exported.contains("Tax20:PRIMITIVE("));
    let mut net2 = Network::new();
    load_ddl(&mut net2, &exported, false).expect("reload exported custom primitives");
    assert_eq!(net2.custom_primitives().count(), 3);

    // 6. strict_v16 rejects custom primitives
    let mut strict_net = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    let err = strict_net.define_custom_primitive(CustomPrimitiveDef {
        name: "BadStrict".to_string(),
        inputs: vec![PrimParamSpec {
            name: "X".to_string(),
            domain_name: "INT".to_string(),
        }],
        output: PrimParamSpec {
            name: "Y".to_string(),
            domain_name: "INT".to_string(),
        },
        multi: false,
        expr: "X + 1".to_string(),
        doc: None,
        version: 1,
        author: None,
    });
    assert!(err.is_err());
}

#[test]
fn stage9c_ukif_v1_lossless_round_trip() {
    let ddl = r#"
Account:CLASS(Balance\Acc)
Balance:LINK(Acc:Account, Val:[INT])
Transfer:LINK(From:&Account, To:&Account, Amt:[INT])
FeeCalc:PRIMITIVE(IN=(Amt:INT), OUT=Fee:INT, EXPR="max(1, floor(Amt * 0.05))", DOC="5% fee min 1")
TITLE(Balance\Val, "Баланс")
WIDE(Balance\Val, 16)
LowBal:LINK(Acc:*Account)
LowBal(A) :- Balance(A, V), LT(V, 50).
DebitRule:RULE(PRIORITY=50; Transfer(F, T, Amt), Balance(F, BF), GE(BF, Amt) => SUB(BF, Amt))
CheckFee:TEST(EXPECT(FeeCalc(100, 5)))
Alice:Account
Bob:Account
Balance(Alice, 100)
Balance(Bob, 20)
"#;

    let mut net = Network::new();
    load_ddl(&mut net, ddl, true).expect("load source KB");
    let ukif_json = export_ukif(&net, 1_733_330_000);

    // Must be valid RFC 8259 JSON with expected top-level UKIF 1.0 structure.
    let parsed = parse_json(&ukif_json).expect("valid UKIF JSON");
    assert_eq!(
        parsed.get("ukif_version").and_then(|v| v.as_str()),
        Some("1.0")
    );
    assert!(parsed.get("ontology").is_some());
    assert!(parsed.get("custom_primitives").is_some());

    // Re-import into a completely fresh Network and verify semantic equivalence!
    let mut restored = Network::new();
    let report = import_ukif(&mut restored, &ukif_json, false).expect("import UKIF");
    assert_eq!(report.ukif_version, "1.0");
    assert_eq!(report.classes_imported, 1);
    assert_eq!(report.custom_primitives_imported, 1);
    assert_eq!(report.rules_imported, 1);
    assert_eq!(report.tests_imported, 1);
    assert_eq!(report.checksum_verified, Some(true));

    // Verify VR, custom primitive, UI metadata, and embedded TEST all work on restored DB!
    let low = restored
        .query_str("LowBal(Bob)", QueryOptions::default())
        .expect("query LowBal");
    assert!(low.is_true());
    let suite = restored.run_tests();
    assert_eq!(suite.total, 1);
    assert_eq!(suite.passed, 1);
    let table = restored
        .class_hypertable("Account", HypertableQuery::default())
        .expect("hypertable on restored");
    assert_eq!(table.columns[0].title, "Баланс");
    assert_eq!(table.columns[0].width, Some(16));
}
