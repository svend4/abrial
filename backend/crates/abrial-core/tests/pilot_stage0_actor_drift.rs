//! Pilot Stage 0: the `ACTOR(X)` primitive (authenticated caller inside RULE bodies) and the
//! hash-based drift check over any `*Anchor` link.

use abrial_core::actor_context::enter_actor_scope;
use abrial_core::primitives::PrimitiveOp;
use abrial_core::{load_ddl, AbrialError, AnchorMatch, MatrixGraphFilter, Network, QueryOptions};
use std::collections::BTreeMap;

const ACTOR_DDL: &str = r#"
Case:CLASS()
Case1:Case
Case2:Case
Case3:Case
Case4:Case
Case5:Case
Case6:Case
Decision:LINK(Case:{&Case}, Reviewer:[STR])
Decision2:LINK(Case:{&Case}, Reviewer:[STR])
Req:LINK(Case:{&Case}, Note:[STR])
Seen:LINK(Case:{&Case}, Who:[STR])
GateOpen:RULE(Decision(C, R), ACTOR(X), NE(X, R) => NE(C, C))
GateClosed:RULE(Decision2(C, R), ~ACTOR(R) => NE(C, C))
Stamp:RULE(Req(C, N), ACTOR(X) => Seen(C, X))
TestClosedGateIgnoresCaller:TEST(
  ASSERT(Decision2(Case1, "owner")),
  EXPECT_ROLLBACK
)
"#;

fn actor_net() -> Network {
    let mut net = Network::new();
    load_ddl(&mut net, ACTOR_DDL, true).expect("load actor DDL");
    net
}

fn is_rollback(res: Result<abrial_core::LoadReport, AbrialError>) -> bool {
    matches!(res, Err(AbrialError::TransactionRollback { .. }))
}

fn holds(net: &Network, expr: &str) -> bool {
    net.query_str(expr, QueryOptions::default())
        .map(|r| r.is_true())
        .unwrap_or(false)
}

#[test]
fn actor_is_disabled_in_strict_v16_and_resolves_otherwise() {
    assert_eq!(
        PrimitiveOp::resolve_for_call_with_config("ACTOR", 1, false),
        Some(PrimitiveOp::Actor)
    );
    assert_eq!(
        PrimitiveOp::resolve_for_call_with_config("ACTOR", 1, true),
        None
    );
}

#[test]
fn without_an_actor_the_open_gate_passes_and_the_closed_gate_blocks() {
    let mut net = actor_net();
    assert!(load_ddl(&mut net, r#"Decision(Case1, "bob")"#, true).is_ok());
    assert!(is_rollback(load_ddl(
        &mut net,
        r#"Decision2(Case1, "bob")"#,
        true
    )));
    assert!(load_ddl(&mut net, r#"Req(Case1, "n")"#, true).is_ok());
    assert!(
        !holds(&net, r#"Seen(Case1, "owner")"#),
        "no actor, no stamp"
    );
}

#[test]
fn with_an_actor_both_gates_compare_the_reviewer_with_the_caller() {
    let mut net = actor_net();
    let _scope = enter_actor_scope(Some("owner".to_string()));
    // Fail-open form `ACTOR(X), NE(X, R)`.
    assert!(load_ddl(&mut net, r#"Decision(Case2, "owner")"#, true).is_ok());
    assert!(is_rollback(load_ddl(
        &mut net,
        r#"Decision(Case3, "bob")"#,
        true
    )));
    // Fail-closed form `~ACTOR(R)`.
    assert!(load_ddl(&mut net, r#"Decision2(Case4, "owner")"#, true).is_ok());
    assert!(is_rollback(load_ddl(
        &mut net,
        r#"Decision2(Case5, "bob")"#,
        true
    )));
    // Unbound `X` is bound to the actor name.
    assert!(load_ddl(&mut net, r#"Req(Case6, "n")"#, true).is_ok());
    assert!(holds(&net, r#"Seen(Case6, "owner")"#));
}

#[test]
fn declarative_tests_never_see_the_caller() {
    let net = actor_net();
    let _scope = enter_actor_scope(Some("owner".to_string()));
    let report = net.run_tests();
    assert_eq!(report.failed, 0, "{report:?}");
    assert_eq!(report.passed, 1, "{report:?}");
}

#[test]
fn actor_is_rejected_in_queries() {
    let net = actor_net();
    let _scope = enter_actor_scope(Some("owner".to_string()));
    let err = net
        .query_str("ACTOR(X)", QueryOptions::default())
        .expect_err("ACTOR in a query must be an error");
    assert!(
        err.to_string()
            .contains("only available inside RULE bodies"),
        "{err}"
    );
}

const ANCHOR_DDL: &str = r#"
Src:CLASS()
Norm:CLASS()
Doc1:Src
N1:Norm
N2:Norm
Mentions:LINK(Mat:{&Src}, Norm:{&Norm}, Line:[STR], Status:[STR])
NormAnchor:LINK(Mat:{&Src}, Norm:{&Norm}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
Mentions(Doc1, N1, "line-1", "human_verified")
Mentions(Doc1, N2, "line-12", "human_verified")
NormAnchor(Doc1, N1, "docs/a.md", "line-1", "v1", "AAA111")
NormAnchor(Doc1, N2, "docs/a.md", "line-12", "v1", "BBB222")
"#;

fn anchor_net() -> Network {
    let mut net = Network::new();
    load_ddl(&mut net, ANCHOR_DDL, true).expect("load anchor DDL");
    net
}

fn src_norm_filter() -> MatrixGraphFilter {
    MatrixGraphFilter {
        row_class: "Src".to_string(),
        col_class: "Norm".to_string(),
        ..MatrixGraphFilter::default()
    }
}

fn status_of(net: &Network, norm: &str) -> String {
    net.project_matrix_graph(&src_norm_filter())
        .unwrap()
        .edges
        .iter()
        .find(|e| e.relation == "Mentions" && e.to_label == norm)
        .map(|e| e.status.as_str().to_string())
        .unwrap_or_default()
}

#[test]
fn any_named_anchor_link_is_recognised_and_not_projected() {
    let net = anchor_net();
    let proj = net.project_matrix_graph(&src_norm_filter()).unwrap();
    assert!(proj.edges.iter().all(|e| e.relation != "NormAnchor"));
    for e in proj.edges.iter().filter(|e| e.relation == "Mentions") {
        assert_eq!(
            e.sources.len(),
            1,
            "edge {} must carry its NormAnchor",
            e.id
        );
    }
}

#[test]
fn exact_matching_keeps_line_1_from_hitting_line_12() {
    let mut net = anchor_net();
    let substring = net
        .analyze_anchor_impact(&src_norm_filter(), "docs/a.md", Some("line-1"), None, false)
        .unwrap();
    assert_eq!(
        substring.affected_direct_ids.len(),
        2,
        "historic substring behaviour"
    );
    let exact = net
        .analyze_anchor_impact_with(
            &src_norm_filter(),
            "docs/a.md",
            Some("line-1"),
            None,
            false,
            AnchorMatch::Exact,
        )
        .unwrap();
    assert_eq!(exact.affected_direct_ids.len(), 1, "{exact:?}");
}

#[test]
fn drift_check_compares_hashes_and_marks_only_changed_anchors() {
    let mut net = anchor_net();

    // Read-only: same hashes (case and `sha256:` prefix ignored) plus one unknown anchor.
    let mut same = BTreeMap::new();
    same.insert("line-1".to_string(), "aaa111".to_string());
    same.insert("line-12".to_string(), "sha256:BBB222".to_string());
    same.insert("line-99".to_string(), "x".to_string());
    let rep = net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &same, false, false)
        .unwrap();
    assert!(rep.changed.is_empty(), "{rep:?}");
    assert_eq!(
        rep.unchanged,
        vec!["line-1".to_string(), "line-12".to_string()]
    );
    assert_eq!(rep.unknown_in_kb, vec!["line-99".to_string()]);
    assert!(rep.missing_in_request.is_empty());

    // Changed line-1, stale marking only: the N1 edge is marked, the stored hash stays.
    let mut changed = BTreeMap::new();
    changed.insert("line-1".to_string(), "CCC333".to_string());
    let rep = net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &changed, true, false)
        .unwrap();
    assert_eq!(rep.changed.len(), 1, "{rep:?}");
    assert_eq!(rep.changed[0].stored_hash, "AAA111");
    assert_eq!(rep.missing_in_request, vec!["line-12".to_string()]);
    assert_eq!(rep.affected_direct_ids.len(), 1, "{rep:?}");
    assert!(rep.marked_stale_count >= 1);
    assert!(rep.rebaselined.is_empty(), "{rep:?}");
    assert_eq!(status_of(&net, "N1"), "needs_reverification");
    assert_ne!(status_of(&net, "N2"), "needs_reverification");
    let still = net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &changed, false, false)
        .unwrap();
    assert_eq!(
        still.changed.len(),
        1,
        "marking alone must not hide the drift"
    );

    // Re-baseline (human decision): the stored hash is replaced, later checks say unchanged.
    let rep = net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &changed, true, true)
        .unwrap();
    assert_eq!(rep.rebaselined, vec!["line-1".to_string()]);
    let again = net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &changed, false, false)
        .unwrap();
    assert_eq!(
        again.unchanged,
        vec!["line-1".to_string()],
        "stored hash was updated"
    );
}

#[test]
fn drift_outside_the_projection_is_reported_and_left_untouched() {
    let mut net = anchor_net();
    let narrow = MatrixGraphFilter {
        relations: vec!["NoSuchRelation".to_string()],
        ..src_norm_filter()
    };
    let mut changed = BTreeMap::new();
    changed.insert("line-12".to_string(), "DDD444".to_string());
    let rep = net
        .check_anchor_drift(&narrow, "docs/a.md", &changed, true, true)
        .unwrap();
    assert_eq!(rep.unlinked, vec!["line-12".to_string()], "{rep:?}");
    assert!(rep.rebaselined.is_empty() && rep.marked_stale_count == 0);
    let check = net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &changed, false, false)
        .unwrap();
    assert_eq!(
        check.changed.len(),
        1,
        "a narrow projection must not swallow the drift"
    );

    let mut empty = BTreeMap::new();
    empty.insert("  ".to_string(), "x".to_string());
    assert!(net
        .check_anchor_drift(&src_norm_filter(), "docs/a.md", &empty, true, true)
        .is_err());
}

#[test]
fn a_plain_name_inside_actor_is_refused() {
    let mut net = actor_net();
    let err = load_ddl(
        &mut net,
        "BadGate:RULE(Decision(C, R), ACTOR(owner) => NE(C, C))",
        true,
    )
    .expect_err("ACTOR(owner) would match any caller");
    assert!(err.to_string().contains("only once"), "{err}");
    assert!(load_ddl(
        &mut net,
        r#"FixedGate:RULE(Decision(C, R), ~ACTOR("pilot_owner") => NE(C, C))"#,
        true
    )
    .is_ok());
}

const SWEEP_DDL: &str = r#"
Case:CLASS()
Case1:Case
Ping:LINK(Case:{&Case}, Note:[STR])
Seen:LINK(Case:{&Case}, Who:[STR])
OnExpired:RULE(Expired(C), ACTOR(X) => Seen(C, X))
Ping(Case1, "planted") @TTL(1, "Expired(Case1)")
"#;

#[test]
fn expiry_events_never_borrow_the_sweeper_identity() {
    let mut net = Network::new();
    load_ddl(&mut net, SWEEP_DDL, true).expect("load sweep DDL");
    let _scope = enter_actor_scope(Some("pilot_owner".to_string()));
    let report = net.sweep_expired(100, true).unwrap();
    assert!(
        report
            .triggered_events
            .iter()
            .any(|e| e.contains("Expired")),
        "{report:?}"
    );
    assert!(
        !holds(&net, r#"Seen(Case1, "pilot_owner")"#),
        "an expiry planted by someone else must not run as the sweeping user"
    );
}
