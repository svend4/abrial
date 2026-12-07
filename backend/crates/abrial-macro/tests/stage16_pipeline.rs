use abrial_core::{parse_json, Network};
use abrial_macro::{
    builtin_pipeline_presets, list_db_macros, pipeline_run_report_to_json, run_pipeline,
    PipelineSpec,
};

#[test]
fn stage16_all_three_builtin_4stage_pipelines_execute_roundtrip_and_render_abris_macros() {
    let presets = builtin_pipeline_presets();
    assert_eq!(presets.len(), 7);

    for preset in &presets {
        // 1. JSON roundtrip of portable `abrial-pipeline-v1` document
        let raw_json = preset.to_json();
        let val = parse_json(&raw_json).expect("valid pipeline json");
        let parsed = PipelineSpec::parse_json(&val).expect("parse pipeline spec");
        assert_eq!(parsed.pipeline_id, preset.pipeline_id);
        assert_eq!(parsed.steps.len(), preset.steps.len());

        // 2. Dry-Run must execute cleanly without mutating the target Network
        let mut net = Network::new();
        let dry = run_pipeline(&mut net, &parsed, true, 1000);
        assert!(
            dry.all_ok,
            "dry-run failed for {}: {:?}",
            parsed.pipeline_id, dry.steps
        );
        assert!(!dry.mutated_kb, "dry-run must report mutated_kb=false");
        assert_eq!(
            net.classes().filter(|c| !c.is_nucleo).count(),
            0,
            "dry-run must not mutate live network"
        );
        assert!(dry.macro_output.is_some());
        assert!(dry.compiled_html.contains("<!doctype html>"));
        assert!(parse_json(&pipeline_run_report_to_json(&dry)).is_ok());

        // 3. Apply run persists facts, anchors, L2 drafts, and DB macro into live Network
        let applied = run_pipeline(&mut net, &parsed, false, 1010);
        assert!(
            applied.all_ok,
            "apply run failed for {}: {:?}",
            parsed.pipeline_id, applied.steps
        );
        assert!(applied.mutated_kb);
        assert!(
            !list_db_macros(&net).is_empty(),
            "pipeline {} must persist its Abris macro into DB",
            parsed.pipeline_id
        );

        // 4. Specific stage assertions for flagship `ecom-4stage-rest-kafka`
        if parsed.pipeline_id == "ecom-4stage-rest-kafka" {
            let s1 = applied.steps.iter().find(|s| s.id == "s1").unwrap();
            assert!(
                s1.metrics
                    .get("comment_fp_hits")
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
                    >= 2
            );
            let s2 = applied.steps.iter().find(|s| s.id == "s2").unwrap();
            assert_eq!(
                s2.metrics.get("stage2_confirmed").map(String::as_str),
                Some("4")
            );
            let s4a = applied.steps.iter().find(|s| s.id == "s4a").unwrap();
            assert_eq!(s4a.metrics.get("rows").map(String::as_str), Some("1"));
            let s4b = applied.steps.iter().find(|s| s.id == "s4b").unwrap();
            assert!(
                s4b.metrics
                    .get("drifted_anchors")
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
                    >= 1
            );
            let mac = applied.macro_output.as_deref().unwrap();
            assert!(mac.contains("OrdersController"), "macro out: {mac}");
            assert!(mac.contains("Topic_orders_created"), "macro out: {mac}");
        }

        // 5. Stage 17 formal paper pipeline checks
        if parsed.pipeline_id == "formal-paper-lean4-audit" {
            let s2 = applied.steps.iter().find(|s| s.id == "s2").unwrap();
            assert_eq!(
                s2.metrics.get("kernel_status").map(String::as_str),
                Some("KERNEL_VALID_WITH_AXIOMS")
            );
            assert_eq!(
                s2.metrics.get("faithfulness_status").map(String::as_str),
                Some("PARTIAL_OR_DISCREPANCY")
            );
            assert_eq!(
                s2.metrics.get("lean4_no_sorry").map(String::as_str),
                Some("true")
            );
            let mac = applied.macro_output.as_deref().unwrap();
            assert!(mac.contains("Theorem_MainConvergence"), "macro out: {mac}");
        }
    }
}
