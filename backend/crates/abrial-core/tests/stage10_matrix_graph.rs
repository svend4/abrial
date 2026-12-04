use abrial_core::{
    cells_to_edges, compare_matrix_graphs, edges_to_cells, load_ddl, EdgeKind, MatrixGraphFilter,
    Network, PairwiseVerdict,
};
use std::collections::BTreeMap;

#[test]
fn lossless_reversibility_multiedges_reverse_and_derived_paths() {
    let mut net = Network::new();
    let ddl = r#"
Component:CLASS()
A_Proxy:Component
B_Http:Component
C_SaveOp:Component
D_DbRecord:Component
E_Isolated:Component

StepFlow:LINK(From:{&Component}, To:{&Component}, Action:[STR], Role:[STR], Version:[STR], Status:[STR])
TestCheck:LINK(From:{&Component}, To:{&Component}, Action:[STR], Version:[STR], Status:[STR])
SourceAnchor:LINK(From:{&Component}, To:{&Component}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
EdgeReview:LINK(From:{&Component}, To:{&Component}, Author:[STR], Reviewer:[STR])
ReachesVia:LINK(From(X):{&Component}, To(Y):{&Component})

StepFlow(A_Proxy, B_Http, "forward_post", "R1", "v2", "measured_pass")
StepFlow(B_Http, C_SaveOp, "dispatch_save", "R1", "v2", "measured_pass")
StepFlow(C_SaveOp, D_DbRecord, "insert_deadline", "R1", "v2", "human_verified")
StepFlow(B_Http, A_Proxy, "http_response_200", "R1", "v2", "measured_pass")
TestCheck(A_Proxy, B_Http, "assert_transport_header", "v2", "measured_pass")

SourceAnchor(A_Proxy, B_Http, "api.php", "forward_to_local()", "v2", "h1")
SourceAnchor(B_Http, C_SaveOp, "web/app.py", "handle_action('deadline_save')", "v2", "h2")
SourceAnchor(C_SaveOp, D_DbRecord, "cases_db.py", "add_deadline(case_id)", "v2", "h3")
EdgeReview(C_SaveOp, D_DbRecord, "alice", "bob")

ReachesVia(X, Y) :- StepFlow(X, Y, A, R, V, S).
ReachesVia(X, Z) :- StepFlow(X, Y, A, R, V, S), ReachesVia(Y, Z).
"#;
    load_ddl(&mut net, ddl, false).expect("load spec-matrix DDL");

    let filter = MatrixGraphFilter {
        title: Some("Deadline Transport".to_string()),
        row_class: "Component".to_string(),
        col_class: "Component".to_string(),
        include_derived: true,
        hide_empty_axes: false,
        ..MatrixGraphFilter::default()
    };
    let proj = net.project_matrix_graph(&filter).expect("project matrix");

    // 1. Isolated node E_Isolated stays preserved in rows & cols when hide_empty_axes=false
    assert!(proj.rows.iter().any(|r| r.label == "E_Isolated"));
    assert!(proj.cols.iter().any(|c| c.label == "E_Isolated"));

    // 2. Parallel multi-edges between A_Proxy -> B_Http (StepFlow + TestCheck + derived ReachesVia)
    let a_id = proj
        .rows
        .iter()
        .find(|r| r.label == "A_Proxy")
        .unwrap()
        .object_id;
    let b_id = proj
        .cols
        .iter()
        .find(|c| c.label == "B_Http")
        .unwrap()
        .object_id;
    let d_id = proj
        .cols
        .iter()
        .find(|c| c.label == "D_DbRecord")
        .unwrap()
        .object_id;

    let ab_cell = proj
        .cells
        .get(&format!("{a_id}:{b_id}"))
        .expect("A->B cell");
    assert!(
        ab_cell
            .iter()
            .any(|e| e.relation == "StepFlow" && e.kind == EdgeKind::Direct)
            && ab_cell
                .iter()
                .any(|e| e.relation == "TestCheck" && e.kind == EdgeKind::Direct),
        "expected parallel multi-edges in A->B cell: {ab_cell:?}"
    );
    // Reverse direction B -> A also exists independently
    assert!(proj.cells.contains_key(&format!("{b_id}:{a_id}")));

    // 3. Composite derived path A_Proxy -> D_DbRecord has exact intermediate nodes & via_edges!
    let ad_cell = proj
        .cells
        .get(&format!("{a_id}:{d_id}"))
        .expect("A->D derived cell");
    let derived_ad = ad_cell
        .iter()
        .find(|e| e.kind == EdgeKind::Derived && e.relation == "ReachesVia")
        .expect("ReachesVia(A_Proxy, D_DbRecord)");
    assert!(
        derived_ad.via.contains(&"B_Http".to_string()),
        "via: {:?}",
        derived_ad.via
    );
    assert!(
        derived_ad.via.contains(&"C_SaveOp".to_string()),
        "via: {:?}",
        derived_ad.via
    );
    assert_eq!(
        derived_ad.via_edges.len(),
        3,
        "via_edges: {:?}",
        derived_ad.via_edges
    );
    assert!(
        derived_ad.path_warnings.is_empty(),
        "warnings: {:?}",
        derived_ad.path_warnings
    );

    // 4. Lossless round-trip: edges_to_cells <-> cells_to_edges even after permuting cell order
    let cells = edges_to_cells(&proj.edges);
    let mut reordered = BTreeMap::new();
    for (k, v) in cells.into_iter().rev() {
        reordered.insert(k, v);
    }
    let restored = cells_to_edges(&reordered).expect("cells_to_edges");
    assert_eq!(restored, proj.edges);

    // 5. Duplicate scoped ID must be rejected by cells_to_edges
    let mut bad_cells = proj.cells.clone();
    if let Some(first_list) = bad_cells.values_mut().next() {
        let dup = first_list[0].clone();
        first_list.push(dup);
    }
    assert!(cells_to_edges(&bad_cells).is_err());

    // 6. Full verification gate passes
    let vrep = net.verify_matrix_graph(&proj);
    assert!(vrep.all_ok, "verify failed: {vrep:?}");
    assert!(vrep.reversible_ok);
    assert!(vrep.independent_review_ok);
    assert!(vrep.paths_compatible_ok);

    // 7. Reverse anchor impact when cases_db.py changes: marks C->D direct AND A->D derived stale!
    let impact = net
        .analyze_anchor_impact(
            &filter,
            "cases_db.py",
            Some("add_deadline"),
            Some("h3_new"),
            true,
        )
        .expect("anchor impact");
    assert_eq!(impact.affected_direct_ids.len(), 1);
    assert!(
        !impact.affected_derived_ids.is_empty(),
        "expected derived A->D paths affected by cases_db.py change: {impact:?}"
    );
    assert_eq!(impact.marked_stale_count, 1);

    // Re-projecting after mark_stale shows C->D and derived A->D now carry NeedsReverification!
    let proj_after = net.project_matrix_graph(&filter).unwrap();
    assert!(
        proj_after.denominator.stale >= 2,
        "denom: {:?}",
        proj_after.denominator
    );
}

#[test]
fn doc_cartridge_enforces_mentioned_ne_applicable_and_honest_zero_denominator() {
    let mut net = Network::new();
    let ddl = r#"
Material:CLASS()
Norm:CLASS()
Doc_NightSupport:Material
SGB9_Sec78:Norm

MentionsNorm:LINK(Mat:{&Material}, Norm:{&Norm}, Quote:[STR], Version:[STR], Status:[STR])
NormApplicable:LINK(Mat:{&Material}, Norm:{&Norm}, Condition:[STR], Author:[STR], Reviewer:[STR], Status:[STR])
SourceAnchor:LINK(Mat:{&Material}, Norm:{&Norm}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])

RuleIndepReviewer:RULE(NormApplicable(M, N, C, A, R, S) => NE(A, R))
RuleRequiresCitation:RULE(NormApplicable(M, N, C, A, R, S) => MentionsNorm(M, N, Q, V, Ms))

MentionsNorm(Doc_NightSupport, SGB9_Sec78, "bereitschaft vs nachtwache", "2026-01", "mentioned")
SourceAnchor(Doc_NightSupport, SGB9_Sec78, "docs/night.md", "bereitschaft vs nachtwache", "2026-01", "sha_a1")
"#;
    load_ddl(&mut net, ddl, true).expect("load doc-cartridge DDL");

    // 1. With only Mentioned facts, measured == 0 -> honest denominator MUST say "нет измерений"!
    let filter = MatrixGraphFilter {
        row_class: "Material".to_string(),
        col_class: "Norm".to_string(),
        include_derived: false,
        ..MatrixGraphFilter::default()
    };
    let proj = net.project_matrix_graph(&filter).unwrap();
    assert_eq!(proj.denominator.measured, 0);
    assert_eq!(proj.denominator.mentioned, 1);
    assert_eq!(proj.denominator.coverage_summary, "нет измерений");

    // 2. Active rule rejects self-review (author == reviewer) when asserting NormApplicable!
    let bad = load_ddl(
        &mut net,
        r#"NormApplicable(Doc_NightSupport, SGB9_Sec78, "24h care", "anna", "anna", "human_verified")"#,
        true,
    );
    assert!(
        bad.is_err(),
        "self-review must be rejected by RuleIndepReviewer"
    );

    // 3. Independent reviewer (anna != boris) succeeds and updates denominator cleanly!
    load_ddl(
        &mut net,
        r#"NormApplicable(Doc_NightSupport, SGB9_Sec78, "24h care", "anna", "boris", "human_verified")"#,
        true,
    )
    .expect("independent reviewer allowed");

    let proj2 = net.project_matrix_graph(&filter).unwrap();
    assert_eq!(proj2.denominator.human_verified, 1);
    assert_eq!(proj2.denominator.measured, 1);
    assert!(proj2.denominator.coverage_summary.contains("1/1"));
}

#[test]
fn pairwise_compare_classifies_match_improved_regression_and_unmeasured() {
    let base_schema = r#"
Comp:CLASS()
A:Comp
B:Comp
C:Comp
D:Comp
Flow:LINK(From:{&Comp}, To:{&Comp}, Action:[STR], Status:[STR])
"#;
    let mut old_net = Network::new();
    let mut new_net = Network::new();
    load_ddl(
        &mut old_net,
        &format!(
            "{base_schema}\n\
             Flow(A, B, \"keep_ok\", \"measured_pass\")\n\
             Flow(B, C, \"old_stale_bug\", \"measured_fail\")\n\
             Flow(C, D, \"was_ok\", \"measured_pass\")\n\
             Flow(A, D, \"todo\", \"unmeasured\")\n"
        ),
        false,
    )
    .unwrap();
    load_ddl(
        &mut new_net,
        &format!(
            "{base_schema}\n\
             Flow(A, B, \"keep_ok\", \"measured_pass\")\n\
             Flow(B, C, \"fixed_recalc\", \"measured_pass\")\n\
             Flow(C, D, \"broke_now\", \"measured_fail\")\n\
             Flow(A, D, \"todo\", \"unmeasured\")\n"
        ),
        false,
    )
    .unwrap();

    let filter = MatrixGraphFilter {
        row_class: "Comp".to_string(),
        col_class: "Comp".to_string(),
        include_derived: false,
        ..MatrixGraphFilter::default()
    };
    let left = old_net.project_matrix_graph(&filter).unwrap();
    let right = new_net.project_matrix_graph(&filter).unwrap();
    let cmp = compare_matrix_graphs("legacy", &left, "calm-preview", &right);

    assert_eq!(cmp.match_count, 1);
    assert_eq!(cmp.improved_count, 1);
    assert_eq!(cmp.regression_count, 1);
    assert_eq!(cmp.unmeasured_count, 1);
    assert!(cmp.diffs.iter().any(|d| d.from_label == "B"
        && d.to_label == "C"
        && d.verdict == PairwiseVerdict::Improved));
    assert!(cmp.diffs.iter().any(|d| d.from_label == "C"
        && d.to_label == "D"
        && d.verdict == PairwiseVerdict::Regression));
}

#[test]
fn derived_path_detects_cross_role_and_version_mismatch() {
    let mut net = Network::new();
    load_ddl(
        &mut net,
        r#"
Comp:CLASS()
A:Comp
B:Comp
C:Comp
Step:LINK(From:{&Comp}, To:{&Comp}, Role:[STR], Version:[STR], Status:[STR])
Route:LINK(From(X):{&Comp}, To(Y):{&Comp})
Step(A, B, "R1", "v1", "measured_pass")
Step(B, C, "R6", "v2", "measured_pass")
Route(X, Z) :- Step(X, Y, R1, V1, S1), Step(Y, Z, R2, V2, S2).
"#,
        false,
    )
    .unwrap();

    let proj = net
        .project_matrix_graph(&MatrixGraphFilter {
            row_class: "Comp".to_string(),
            col_class: "Comp".to_string(),
            include_derived: true,
            ..MatrixGraphFilter::default()
        })
        .unwrap();
    let route_edge = proj
        .edges
        .iter()
        .find(|e| e.kind == EdgeKind::Derived)
        .expect("derived route");
    assert!(route_edge
        .path_warnings
        .iter()
        .any(|w| w.contains("Cross-role")));
    assert!(route_edge
        .path_warnings
        .iter()
        .any(|w| w.contains("Mixed scope versions")));

    let vrep = net.verify_matrix_graph(&proj);
    assert!(!vrep.paths_compatible_ok);
    assert!(!vrep.all_ok);
}
