use abrial_core::{load_ddl, parse_json, GraphMode, JsonValue, Network};

#[test]
fn json_parser_handles_unicode_escapes_arrays_and_nested_objects() {
    let raw = r#"{
        "name": "Абриаль \"v3\" \u0410\u0411",
        "count": 42,
        "ratio": -3.25e1,
        "ok": true,
        "empty": null,
        "tags": ["n-ary", "vr", 100],
        "nested": { "flag": false }
    }"#;
    let parsed = parse_json(raw).expect("valid JSON must parse");
    assert_eq!(
        parsed.get("name").and_then(|v| v.as_str()),
        Some("Абриаль \"v3\" АБ")
    );
    assert_eq!(parsed.get("count").and_then(|v| v.as_u64()), Some(42));
    assert_eq!(parsed.get("ratio").and_then(|v| v.as_f64()), Some(-32.5));
    assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(parsed.get("empty"), Some(&JsonValue::Null));
    assert_eq!(
        parsed
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|a| a.len()),
        Some(3)
    );
    assert_eq!(
        parsed
            .get("nested")
            .and_then(|n| n.get("flag"))
            .and_then(|v| v.as_bool()),
        Some(false)
    );

    assert!(parse_json("{invalid}").is_err());
    assert!(parse_json("{\"a\": 1} trailing").is_err());
}

#[test]
fn nary_graph_projection_creates_hyperedge_hubs_for_arity_3_and_schema_edges() {
    let ddl = r#"
Person:CLASS()
Course:CLASS()
Grade:LINK(Student:{&Person}, Course:{&Course}, Score:[INT])
Follows:LINK(From:{&Person}, To:{&Person})
CATEG(Person, ITEM)

Alice:Person
Bob:Person
Rust101:Course
Follows(Alice, Bob)
Grade(Alice, Rust101, 98)
"#;
    let mut net = Network::new();
    load_ddl(&mut net, ddl, false).unwrap();

    // Data mode: binary Follows -> direct edge; 3-ary Grade -> hyperedge hub + 3 aspect spokes!
    let data_graph = net.to_graph(GraphMode::Data, false, 200);
    assert_eq!(data_graph.mode, "data");
    assert!(!data_graph.truncated);

    let hyperedges: Vec<_> = data_graph
        .nodes
        .iter()
        .filter(|n| n.kind == "hyperedge")
        .collect();
    assert_eq!(hyperedges.len(), 1);
    assert!(hyperedges[0].label.contains("Grade"));
    assert!(hyperedges[0].label.contains("3-ary"));

    let grade_spokes: Vec<_> = data_graph
        .edges
        .iter()
        .filter(|e| e.relation == "Grade")
        .collect();
    assert_eq!(grade_spokes.len(), 3);
    let aspect_names: Vec<&str> = grade_spokes
        .iter()
        .map(|e| e.aspect_name.as_str())
        .collect();
    assert!(aspect_names.contains(&"Student"));
    assert!(aspect_names.contains(&"Course"));
    assert!(aspect_names.contains(&"Score"));

    // Binary edge should be direct without hyperedge hub
    let follows_edges: Vec<_> = data_graph
        .edges
        .iter()
        .filter(|e| e.relation == "Follows")
        .collect();
    assert_eq!(follows_edges.len(), 1);

    // Schema mode: CLASS + LINK nodes with aspect edges
    let schema_graph = net.to_graph(GraphMode::Schema, false, 200);
    assert!(schema_graph
        .nodes
        .iter()
        .any(|n| n.kind == "class" && n.label == "Person"));
    assert!(schema_graph
        .nodes
        .iter()
        .any(|n| n.kind == "link" && n.label.starts_with("Grade")));
}
