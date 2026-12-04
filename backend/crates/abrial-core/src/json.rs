use crate::ddl::LoadReport;
use crate::ids::Value;
use crate::storage::NetworkStats;
use crate::vr::{DerivationNode, QueryResult, QueryRow};

/// Escapes a string into a valid RFC 8259 JSON string literal.
pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn value_to_json(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        Value::Num(n) => {
            if n.is_finite() {
                format!("{n}")
            } else {
                "null".to_string()
            }
        }
        Value::Str(s) => json_str(s),
    }
}

pub fn load_report_to_json(r: &LoadReport) -> String {
    format!(
        "{{\"classes_loaded\":{},\"links_loaded\":{},\"objects_loaded\":{},\"facts_loaded\":{},\"associations_loaded\":{},\"rules_loaded\":{}}}",
        r.classes_loaded,
        r.links_loaded,
        r.objects_loaded,
        r.facts_loaded,
        r.associations_loaded,
        r.rules_loaded
    )
}

pub fn stats_to_json(s: &NetworkStats) -> String {
    format!(
        "{{\"total_classes\":{},\"user_classes\":{},\"total_links\":{},\"user_links\":{},\"total_objects\":{},\"user_objects\":{},\"total_facts\":{},\"user_facts\":{},\"associations\":{},\"rules\":{}}}",
        s.total_classes,
        s.user_classes,
        s.total_links,
        s.user_links,
        s.total_objects,
        s.user_objects,
        s.total_facts,
        s.user_facts,
        s.associations,
        s.rules
    )
}

pub fn derivation_to_json(node: &DerivationNode) -> String {
    let bindings: Vec<String> = node
        .bindings
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    let children: Vec<String> = node.children.iter().map(derivation_to_json).collect();
    format!(
        "{{\"atom\":{},\"kind\":{},\"bindings\":{{{}}},\"children\":[{}]}}",
        json_str(&node.atom),
        json_str(&node.kind),
        bindings.join(","),
        children.join(",")
    )
}

pub fn query_row_to_json(row: &QueryRow) -> String {
    let bindings: Vec<String> = row
        .bindings
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    let values: Vec<String> = row
        .values
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), value_to_json(v)))
        .collect();
    let trace = match &row.trace {
        Some(t) => derivation_to_json(t),
        None => "null".to_string(),
    };
    format!(
        "{{\"bindings\":{{{}}},\"values\":{{{}}},\"trace\":{}}}",
        bindings.join(","),
        values.join(","),
        trace
    )
}

pub fn query_result_to_json(qr: &QueryResult) -> String {
    let cols: Vec<String> = qr.columns.iter().map(|c| json_str(c)).collect();
    let rows: Vec<String> = qr.rows.iter().map(query_row_to_json).collect();
    format!(
        "{{\"relation\":{},\"columns\":[{}],\"rows\":[{}]}}",
        json_str(&qr.relation),
        cols.join(","),
        rows.join(",")
    )
}
