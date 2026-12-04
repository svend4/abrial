use abrial_core::{load_ddl, AbrialError, Network, QueryOptions, Value};

#[test]
fn bidirectional_brother_association_from_vr_htm() {
    let ddl = r#"
Личность:CLASS()
ПолКласс:CLASS()
Муж:ПолКласс
Жен:ПолКласс
Иван:Личность
Пётр:Личность
Анна:Личность
Ольга:Личность
Папа:Личность

Родитель:LINK(Ребёнок:{&Личность}, Родитель:{&Личность})
Пол:LINK(Кто:&Личность, Значение:{&ПолКласс})
Брат:LINK(Брат(X):{&Личность}, Брат_для(Y):{&Личность})

Родитель(Иван, Папа)
Родитель(Пётр, Папа)
Родитель(Анна, Папа)
Пол(Иван, Муж)
Пол(Пётр, Муж)
Пол(Анна, Жен)
Пол(Ольга, Жен)

Брат(X, Y) :- Родитель(X, Z), Родитель(Y, Z), Пол(Y, Муж:ПолКласс), NE(X, Y).
"#;

    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. Forward direction: who are Anna's brothers? -> Ivan and Petr (not Anna).
    let res = net
        .query_str(
            "Брат(Анна, B)",
            QueryOptions {
                record_trace: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut brothers: Vec<String> = res
        .rows
        .iter()
        .map(|r| r.bindings["B"].clone())
        .collect();
    brothers.sort();
    assert_eq!(brothers, vec!["Иван", "Пётр"]);
    // Provenance derivation tree recorded
    assert!(res.rows[0].trace.is_some());
    assert_eq!(res.rows[0].trace.as_ref().unwrap().kind, "VIRT");

    // 2. Reverse direction: for whom is Petr a brother? -> Anna and Ivan!
    let rev = net
        .query_str("Брат(X, Пётр)", QueryOptions::default())
        .unwrap();
    let mut siblings: Vec<String> = rev
        .rows
        .iter()
        .map(|r| r.bindings["X"].clone())
        .collect();
    siblings.sort();
    assert_eq!(siblings, vec!["Анна", "Иван"]);

    // 3. Ground truth check: 0-column result table (`vr.htm:474-481`)
    let ground_true = net
        .query_str("Брат(Иван, Пётр)", QueryOptions::default())
        .unwrap();
    assert!(ground_true.columns.is_empty());
    assert!(ground_true.is_true());

    let ground_false = net
        .query_str("Брат(Иван, Анна)", QueryOptions::default())
        .unwrap();
    assert!(ground_false.columns.is_empty());
    assert!(!ground_false.is_true());

    // 4. Unbound open query `Брат(X, Y)` must be rejected by default (`vr.htm:430-463`)
    assert!(matches!(
        net.query_str("Брат(X, Y)", QueryOptions::default()),
        Err(AbrialError::UnboundAssociation(_))
    ));
    // And succeeds when `allow_open_scan = true`
    let open = net
        .query_str(
            "Брат(X, Y)",
            QueryOptions {
                allow_open_scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(open.rows.len(), 4); // (Иван,Пётр), (Пётр,Иван), (Анна,Иван), (Анна,Пётр)
}

#[test]
fn quantifiers_negation_once_rep_and_all_primitives() {
    let ddl = r#"
Order:CLASS()
Item:CLASS()
HasItem:LINK(Order:{&Order}, Item:{&Item})
Price:LINK(Item:&Item, Cost:[INT])
Discounted:LINK(Order:&Order)
OrderTotal:LINK(Order:*Order, Total:[INT])
NonDiscounted:LINK(Order:*Order)
FirstItem:LINK(Order:*Order, Item:[&Item])

O1:Order
O2:Order
I1:Item
I2:Item
I3:Item
HasItem(O1, I1)
HasItem(O1, I2)
HasItem(O1, I3)
Price(I1, 100)
Price(I2, 250)
Price(I3, 50)
Discounted(O2)

// `@` accumulator loop (`vr.htm:667-671`)
OrderTotal(O, S) :- INT(S, 0), @HasItem(O, It), Price(It, P), ADD(S, P).
// Wait: test `@` on direct price association so `Price` is resolved inside the loop!
OrderItemPrice:LINK(Order:{&Order}, Cost:[INT])
OrderItemPrice(O, P) :- HasItem(O, It), Price(It, P).
SumOrder:LINK(Order:*Order, Total:[INT])
SumOrder(O, S) :- INT(S, 0), @OrderItemPrice(O, P), ADD(S, P).

// `~` negation as failure
NonDiscounted(O) :- ~Discounted(O).

// `^` existential once cut
FirstItem(O, It) :- ^HasItem(O, It).
"#;

    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();

    // `@` accumulation: 100 + 250 + 50 = 400
    let sum = net
        .query_str("SumOrder(O1, Total)", QueryOptions::default())
        .unwrap();
    assert_eq!(sum.rows.len(), 1);
    assert_eq!(sum.rows[0].values["Total"], Value::Int(400));

    // `*` source aspect check: unbound `SumOrder(O, Total)` fails!
    assert!(matches!(
        net.query_str("SumOrder(O, Total)", QueryOptions::default()),
        Err(AbrialError::UnboundAssociation(_))
    ));

    // `~` negation
    assert!(net
        .query_str("NonDiscounted(O1)", QueryOptions::default())
        .unwrap()
        .is_true());
    assert!(!net
        .query_str("NonDiscounted(O2)", QueryOptions::default())
        .unwrap()
        .is_true());

    // `^` once cut returns exactly 1 item even though O1 has 3 items
    let first = net
        .query_str("FirstItem(O1, It)", QueryOptions::default())
        .unwrap();
    assert_eq!(first.rows.len(), 1);

    // Primitives check via VR (arithmetic, conversions, string concatenation, comparisons)
    let math_ddl = r#"
Box:CLASS()
B1:Box
Calc:LINK(Box:*Box, Out:[STR])
Calc(B, Out) :-
    INT(A, 10),
    ADD(A, 5),
    SUB(A, 3),
    MUL(A, 2),
    DIV(A, 4),
    EQ(A, 6),
    GT(A, 5),
    GE(A, 6),
    LT(A, 7),
    LE(A, 6),
    NUM(F, 2.5),
    MUL(F, 2),
    TOINT(Fi, F),
    EQ(Fi, 5),
    TONUM(Fn, A),
    EQ(Fn, 6.0),
    TOSTR(As, A),
    STR(Out, "val="),
    CAT(Out, As).
"#;
    load_ddl(&mut net, math_ddl, false).unwrap();
    let calc = net
        .query_str("Calc(B1, R)", QueryOptions::default())
        .unwrap();
    assert_eq!(calc.rows.len(), 1);
    assert_eq!(calc.rows[0].values["R"], Value::Str("val=6".into()));
}
