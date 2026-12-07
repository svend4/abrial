use abrial_core::{load_ddl, CursorPosition, Network, QueryOptions, Value};

fn get_int_prop(net: &Network, rel: &str, entity: &str) -> i64 {
    let qr = net
        .query_str(&format!("{rel}({entity}, V)"), QueryOptions::default())
        .unwrap();
    assert_eq!(
        qr.rows.len(),
        1,
        "expected 1 {rel} value for {entity}, got {:?}",
        qr.rows
    );
    match &qr.rows[0].values["V"] {
        Value::Int(i) => *i,
        other => panic!("expected Int, got {other:?}"),
    }
}

#[test]
fn stage6_canonical_lr_and_sx_rep_accumulator_from_ddl_htm() {
    let mut net = Network::new();
    // Exact canonical VR examples from `ddl.htm:559-563`:
    //   LR(O,R) :- E(O,E), ADD(R,E), INT(R,1), SUB(R,B), B(O,B).
    //   Sm(O,S) :- ORD(O,Nx), LR(Nx,L), ADD(S,L).
    //   SX(O,S) :- @Sm(O,S), INT(S,0).
    let ddl = r#"
Project:CLASS()
Task:CLASS()
ORD:LINK(P:{&Project}, T:&Task)
B:LINK(T:&Task, Start:[INT])
E:LINK(T:&Task, Finish:[INT])

LR:LINK(O:*Task, R:[INT])
Sm:LINK(O:*Project, S:[*INT])
SX:LINK(O:*Project, S:[INT])

LR(O, R) :- E(O, E), ADD(R, E), INT(R, 1), SUB(R, B), B(O, B).
Sm(O, S) :- ORD(O, Nx), LR(Nx, L), ADD(S, L).
SX(O, S) :- @Sm(O, S), INT(S, 0).

P1:Project
PEmpty:Project
T1:Task
T2:Task
T3:Task
ORD(P1, T1)
ORD(P1, T2)
ORD(P1, T3)
B(T1, 1)
E(T1, 3)
B(T2, 10)
E(T2, 14)
B(T3, 20)
E(T3, 21)
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. Dynamic atom reordering computes `LR(T1, L) = 3`, `LR(T2, L) = 5`, `LR(T3, L) = 2`.
    assert_eq!(get_int_prop(&net, "LR", "T1"), 3);
    assert_eq!(get_int_prop(&net, "LR", "T2"), 5);
    assert_eq!(get_int_prop(&net, "LR", "T3"), 2);

    // 2. Ground query against pure `TARGET` aspect `[INT]` succeeds for true value and fails for wrong value.
    assert!(net
        .query_str("LR(T2, 5)", QueryOptions::default())
        .unwrap()
        .is_true());
    assert!(!net
        .query_str("LR(T2, 99)", QueryOptions::default())
        .unwrap()
        .is_true());

    // 3. `@Sm(O, S)` passes `S` by mutable reference across all tasks of `P1`: 3 + 5 + 2 = 10!
    assert_eq!(get_int_prop(&net, "SX", "P1"), 10);

    // 4. Empty project still succeeds with initial accumulator `0` (`ddl.htm:534-536`).
    assert_eq!(get_int_prop(&net, "SX", "PEmpty"), 0);
}

#[test]
fn stage6_cyclic_and_left_recursive_vr_tabling_and_toint_overwrite() {
    let mut net = Network::new();
    let ddl = r#"
Node:CLASS()
Edge:LINK(From:{&Node}, To:{&Node})
ReachRight:LINK(A:{&Node}, B:{&Node})
ReachLeft:LINK(A:{&Node}, B:{&Node})

ReachRight(X, Y) :- Edge(X, Y).
ReachRight(X, Y) :- Edge(X, Z), ReachRight(Z, Y).

ReachLeft(X, Y) :- Edge(X, Y).
ReachLeft(X, Y) :- ReachLeft(X, Z), Edge(Z, Y).

Edge(A, B)
Edge(B, C)
Edge(C, A)

Wrap:CLASS()
Raw:LINK(W:&Wrap, S:STR)
OverwriteConv:LINK(W:*Wrap, N:[INT])
OverwriteConv(W, N) :- INT(N, 0), Raw(W, S), TOINT(N, S).
Raw(W1, "42")
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    // 1. Right-recursive VR on cyclic graph `A -> B -> C -> A` terminates cleanly with {A, B, C}.
    let rr = net
        .query_str("ReachRight(A, Y)", QueryOptions::default())
        .expect("cyclic right-recursion must converge via tabling");
    let mut rr_names: Vec<String> = rr.rows.iter().map(|r| r.bindings["Y"].clone()).collect();
    rr_names.sort();
    assert_eq!(rr_names, vec!["A", "B", "C"]);

    // 2. Left-recursive VR on cyclic graph `A -> B -> C -> A` also converges via fixpoint tabling!
    let rl = net
        .query_str("ReachLeft(A, Y)", QueryOptions::default())
        .expect("left-recursion must converge via fixpoint tabling");
    let mut rl_names: Vec<String> = rl.rows.iter().map(|r| r.bindings["Y"].clone()).collect();
    rl_names.sort();
    assert_eq!(rl_names, vec!["A", "B", "C"]);

    // 3. `TOINT(N, S)` overwrites an already-bound `Temp` variable `N` (`vr.htm:345-352`).
    assert_eq!(get_int_prop(&net, "OverwriteConv", "W1"), 42);
}

#[test]
fn stage6_transparent_virt_navigation() {
    let mut net = Network::new();
    let ddl = r#"
Личность:CLASS()
ПолКласс:CLASS()
Родитель:LINK(Ребёнок:{&Личность}, Родитель:{&Личность})
Пол:LINK(Имя:&Личность, Пол:{&ПолКласс})
Брат:LINK(Брат_для:{&Личность}, Брат:{&Личность})
Брат(X, Y) :- Родитель(X, P), Родитель(Y, P), Пол(Y, Муж:ПолКласс), NE(X, Y).

Пол(Пётр, Муж)
Пол(Иван, Муж)
Пол(Анна, Жен)
Родитель(Анна, Мама)
Родитель(Пётр, Мама)
Родитель(Иван, Мама)
"#;
    load_ddl(&mut net, ddl, false).unwrap();

    let person_cls = net.class_id("Личность").unwrap();
    let anna = net.find_item(person_cls, "Анна").unwrap();

    // 1. `nav_non_empty_aspects` transparently includes virtual relation `Брат` with count = 2.
    let non_empty = net.nav_non_empty_aspects(anna, false).unwrap();
    let brother_asp = non_empty
        .iter()
        .find(|a| a.link_name == "Брат" && a.aspect_name == "Брат_для")
        .expect("virtual aspect Брат.Брат_для must appear in nav_non_empty_aspects");
    assert!(brother_asp.is_virtual);
    assert_eq!(brother_asp.count, 2);

    // 2. `nav_aspect_targets` and `nav_at` transparently evaluate `VIRT` aspects.
    let targets = net
        .nav_aspect_targets(anna, "Брат", "Брат_для", None)
        .unwrap();
    let mut target_names: Vec<String> = targets.iter().map(|&id| net.display_object(id)).collect();
    target_names.sort();
    assert_eq!(target_names, vec!["Иван", "Пётр"]);

    let first_target = net
        .nav_at(anna, "Брат", "Брат_для", None, CursorPosition::First)
        .unwrap();
    assert!(first_target.is_some());

    // 3. `nav_aspect_virtual_rows` produces structured tuples ready for REST/UI navigation.
    let rows = net
        .nav_aspect_virtual_rows(anna, "Брат", "Брат_для")
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].relation, "Брат");
    assert_eq!(rows[0].args.len(), 2);
}

#[test]
fn stage6_diamond_dag_rules_from_rules_htm() {
    let mut net = Network::new();
    // Canonical 4-work diamond DAG `W1 -> {W2, W3} -> W4` from `rules.htm:71-74`.
    let ddl = r#"
Work:CLASS(Beg\Beg,Len\Len,End\End)
Beg:LINK(Beg:&Work,B_of:[INT])
End:LINK(End:&Work,End-of:[INT])
Len:LINK(Len:&Work,Len-of:[INT])
After:LINK(Before:{&Work},After:{&Work})

Rule0:RULE(Beg(W,B)=>GT(B,0))
Rule0l:RULE(Len(W,L)=>GT(L,0))
Rule1:RULE(Beg(W,B),Len(W,L)=>INT(E,-1),ADD(E,L),ADD(E,B),End(W,E))
Rule2:RULE(End(W,E),Len(W,L)=>INT(B,1),ADD(B,E),SUB(B,L),Beg(W,B))
Rule3:RULE(Beg(W,B),Len(W,L),End(W,E),INT(bx,1),ADD(bx,E),SUB(bx,L),NE(B,bx)=>
  Beg(W,bx)|
  INT(ex,-1),ADD(ex,L),ADD(ex,B),End(W,ex))
Rule4:RULE(End(W1,E),Beg(W2,B),After(W1,W2),GE(E,B)=>
  INT(x,-1),ADD(x,B),LET(E,x)|
  INT(y,1),ADD(y,E),LET(B,y))

W1:Work
W2:Work
W3:Work
W4:Work
Beg(W1, 1)
Len(W1, 4)
Beg(W2, 5)
Len(W2, 3)
Beg(W3, 5)
Len(W3, 6)
Beg(W4, 11)
Len(W4, 2)
After(W1, W2)
After(W1, W3)
After(W2, W4)
After(W3, W4)
"#;
    load_ddl(&mut net, ddl, true).unwrap();

    // Shift `Beg(W1)` from 1 -> 10:
    //   Branch W1->W2->W4 pushes W4 to [17..18], then branch W1->W3->W4 pushes W4 FURTHER to [20..21]!
    //   Previously blocked by `TxGuards` false conflict; now succeeds cleanly!
    let beg_lid = net.link_id("Beg").unwrap();
    let work_cls = net.class_id("Work").unwrap();
    let w1 = net.find_item(work_cls, "W1").unwrap();
    let ten = net.create_value_object(Value::Int(10));
    let rep = net.assert_fact_tx(beg_lid, vec![w1, ten]).unwrap();
    assert!(rep.committed);

    assert_eq!(get_int_prop(&net, "Beg", "W1"), 10);
    assert_eq!(get_int_prop(&net, "End", "W1"), 13);
    assert_eq!(get_int_prop(&net, "Beg", "W2"), 14);
    assert_eq!(get_int_prop(&net, "End", "W2"), 16);
    assert_eq!(get_int_prop(&net, "Beg", "W3"), 14);
    assert_eq!(get_int_prop(&net, "End", "W3"), 19);
    assert_eq!(get_int_prop(&net, "Beg", "W4"), 20);
    assert_eq!(get_int_prop(&net, "End", "W4"), 21);
}

#[test]
fn stage6_true_deep_backtracking_across_nested_child_rule() {
    let mut net = Network::new();
    // Parent rule `RuleStart` triggers child event `Choose(X)`, then runs a SECOND action
    // `Verify(X)` that only accepts `Pick(X, 2)` (rejecting `Pick(X, 1)`).
    // Child rule `RuleChoose` has two alternatives: `Alt1: Pick(X, 1) | Alt2: Pick(X, 2)`.
    // Without continuation-based deep backtracking, `Choose(X)` would commit `Alt1` eagerly and
    // `Verify(X)` would fail the whole transaction; with `PendingWork` continuations, failure in
    // `Verify(X)` backtracks directly into `RuleChoose` `Alt2` (`Pick(X, 2)`) and commits!
    let ddl = r#"
Item:CLASS()
Pick:LINK(It:&Item, Val:[INT])
Done:LINK(It:&Item, Val:[INT])

RuleStart: RULE(
    Start(X) =>
    Choose(X), Verify(X)
)
RuleChoose: RULE(
    Choose(X) =>
    Pick(X, 1) |
    Pick(X, 2)
)
RuleVerify: RULE(
    Verify(X), Pick(X, V) =>
    GT(V, 1), Done(X, V)
)
A:Item
"#;
    load_ddl(&mut net, ddl, true).unwrap();

    let item_cls = net.class_id("Item").unwrap();
    let a = net.find_item(item_cls, "A").unwrap();
    let start_lid = net.link_id("Start").unwrap();

    let rep = net.assert_event_tx(start_lid, vec![a]).expect(
        "failure in parent's 2nd action Verify(A) must backtrack into child RuleChoose Alt #2",
    );
    assert!(rep.committed);
    assert!(
        rep.trace
            .iter()
            .any(|l| l.contains("backtrack RuleChoose alt #1")),
        "expected backtrack of RuleChoose alt #1, got: {:?}",
        rep.trace
    );
    assert_eq!(get_int_prop(&net, "Pick", "A"), 2);
    assert_eq!(get_int_prop(&net, "Done", "A"), 2);
}
