//! Pilot Stage 0: anchor impact (drift) must see the `SocAnchor` of the shipped
//! `social-work-audit` cartridge. Uses only APIs that already existed before Stage 0, so the same
//! file can be run against the pre-Stage-0 master to show the difference.

use abrial_core::{builtin_cartridge_catalog, MatrixGraphFilter, Network};

fn social_net() -> Network {
    let pack = builtin_cartridge_catalog()
        .into_iter()
        .find(|p| p.cartridge_id == "social-work-audit")
        .expect("built-in social-work-audit cartridge");
    let mut net = Network::new();
    net.install_cartridge_pack(&pack, true)
        .expect("install social-work-audit");
    net
}

fn filter() -> MatrixGraphFilter {
    MatrixGraphFilter {
        row_class: "SocCase".to_string(),
        col_class: "SocCriterion".to_string(),
        include_derived: true,
        ..MatrixGraphFilter::default()
    }
}

#[test]
fn soc_anchor_is_evidence_of_the_assessment_not_an_edge_of_its_own() {
    let net = social_net();
    let proj = net.project_matrix_graph(&filter()).unwrap();
    assert!(
        proj.edges.iter().all(|e| e.relation != "SocAnchor"),
        "SocAnchor facts must not be projected as matrix edges: {:?}",
        proj.edges.iter().map(|e| &e.relation).collect::<Vec<_>>()
    );
    let night = proj
        .edges
        .iter()
        .find(|e| e.relation == "SocAssesses" && e.to_label == "Crit_NightRisk")
        .expect("SocAssesses edge to Crit_NightRisk");
    assert!(
        night
            .sources
            .iter()
            .any(|s| s.file == "social_policy_manual.pdf" && s.anchor == "sec-3.1-night"),
        "SocAnchor must be attached as the source of the assessment edge: {:?}",
        night.sources
    );
}

#[test]
fn changed_soc_anchor_marks_only_its_assessment_for_reverification() {
    let mut net = social_net();
    let rep = net
        .analyze_anchor_impact(
            &filter(),
            "social_policy_manual.pdf",
            Some("sec-3.1-night"),
            Some("new-hash-123"),
            true,
        )
        .unwrap();
    assert_eq!(rep.affected_direct_ids.len(), 1, "{rep:?}");
    assert!(rep.marked_stale_count >= 1, "{rep:?}");

    let proj = net.project_matrix_graph(&filter()).unwrap();
    let edge_to = |crit: &str| {
        proj.edges
            .iter()
            .find(|e| e.relation == "SocAssesses" && e.to_label == crit)
            .unwrap_or_else(|| panic!("SocAssesses edge to {crit}"))
            .clone()
    };
    assert_eq!(
        edge_to("Crit_NightRisk").status.as_str(),
        "needs_reverification"
    );
    assert_ne!(
        edge_to("Crit_PersonalBudget").status.as_str(),
        "needs_reverification",
        "the other anchored assessment must stay untouched"
    );
}
