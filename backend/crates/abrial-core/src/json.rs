use crate::ai2dtab::{CombineCardsReport, Matrix2D, MatrixAxisItem, MatrixCard};
use crate::analysis::{AnalysisReport, DependencyEdge, ImpactReport, RuleConflict};
use crate::crdt::{CrdtConflict, CrdtOp, CrdtOpKind, CrdtSyncReport};
use crate::custom_prim::CustomPrimitiveDef;
use crate::dataflow::{
    parse_quantifier, quantifier_to_str, DataflowEdge, DataflowEdgeKind, DataflowGraph,
    DataflowKind, DataflowLane, DataflowNode, DataflowPreviewReport,
};
use crate::ddl::LoadReport;
use crate::dialog4::{
    ActionLogEntry, Dialog4CommandResult, Dialog4State, DistillReport, DraftCell, DraftCellStatus,
    StreamMessage,
};
use crate::explain::{ExplainClausePlan, ExplainStep, QueryPlan};
use crate::explain_levels::{
    AnalystProjection, AuditorBundleCheck, AuditorProjection, EvidenceFactItem, EvidenceProjection,
    ExecutiveProjection, GovernanceLineage, ManagerProjection, ProvenanceLevelsReport,
};
use crate::graph::{GraphEdge, GraphNode, GraphPayload};
use crate::ids::{FactId, Value};
use crate::living_docs::LivingDocReport;
use crate::matrix_graph::AnchorDriftReport;
use crate::matrix_graph::{
    AnchorImpactReport, CoverageDenominator, MatrixGraphEdge, MatrixGraphProjection,
    MatrixVerifyReport, PairwiseCellDiff, PairwiseCompareReport, SourceAnchor,
};
use crate::merge::{MergeConflict, MergeReport};
use crate::nav::{AspectSummary, NavVirtualTuple};
use crate::neuro::{EmbeddingRecord, NlCompileReport, NlExampleOutcome, SemanticHit};
use crate::prob_causal::{
    ConfidenceEvalReport, ConfidenceFactors, FactConfidence, InterventionReport, RcaCandidate,
    RcaReport,
};
use crate::provenance::{FactProvenance, WhyNotReport, WhyNotSuggestion};
use crate::rules::{TestCaseReport, TestSuiteReport, TxReport};
use crate::schema::{AssociationDef, ClassDef, FactRecord, LinkDef, RuleDef};
use crate::storage::{Network, NetworkStats};
use crate::temporal::{LtlReport, LtlStepEval, PastNotPresentReport, SweepReport, TemporalMeta};
use crate::trust::{
    ActorKind, ActorRecord, AppealOutcome, AppealRecord, GovernanceProposal, InvalidTrustEvent,
    ProposalStatus, SignedTrustEvent, TrustRole, TrustStore, TrustVerificationReport,
};
use crate::tx::TxTraceEvent;
use crate::ukif::UkifImportReport;
use crate::views::{
    CellValue, ColumnViewSpec, FormFieldSpec, HypertablePage, HypertableRow, ObjectFormSpec,
    RefCandidate,
};
use crate::vr::{DerivationNode, QueryResult, QueryRow};
use std::collections::BTreeMap;

// =============================================================================
// Zero-dependency RFC 8259 JSON Value & Parser
// =============================================================================

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        self.as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0)
            .map(|n| n as u64)
    }

    pub fn as_i64(&self) -> Option<i64> {
        self.as_f64()
            .filter(|n| n.is_finite() && n.fract() == 0.0)
            .map(|n| n as i64)
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            JsonValue::Object(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object().and_then(|m| m.get(key))
    }
}

/// Parses an RFC 8259 JSON document into `JsonValue`.
pub fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = JsonParser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!(
            "unexpected trailing characters at byte {}",
            parser.pos
        ));
    }
    Ok(val)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        if depth > 128 {
            return Err("JSON nesting depth exceeded".to_string());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
            Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(c) => Err(format!(
                "unexpected byte '{}' at position {}",
                c as char, self.pos
            )),
            None => Err("unexpected end of JSON input".to_string()),
        }
    }

    fn parse_literal(&mut self, lit: &[u8], val: JsonValue) -> Result<JsonValue, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("invalid JSON literal at byte {}", self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.next() != Some(b'"') {
            return Err("expected '\"'".to_string());
        }
        let mut out = String::new();
        while let Some(b) = self.next() {
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self
                        .next()
                        .ok_or_else(|| "unterminated escape sequence".to_string())?;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.next() != Some(b'\\') || self.next() != Some(b'u') {
                                    return Err("expected low surrogate escape".to_string());
                                }
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("invalid low surrogate".to_string());
                                }
                                let cp = 0x10000
                                    + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                let ch = char::from_u32(cp)
                                    .ok_or_else(|| "invalid unicode codepoint".to_string())?;
                                out.push(ch);
                            } else {
                                let ch = char::from_u32(code as u32)
                                    .ok_or_else(|| "invalid unicode codepoint".to_string())?;
                                out.push(ch);
                            }
                        }
                        other => return Err(format!("invalid escape '\\{}'", other as char)),
                    }
                }
                0x00..=0x1F => {
                    return Err(format!("unescaped control character at byte {}", self.pos))
                }
                _ => {
                    // Decode UTF-8 sequence starting at `self.pos - 1`.
                    let start = self.pos - 1;
                    let rest = std::str::from_utf8(&self.bytes[start..])
                        .map_err(|e| format!("invalid UTF-8 in JSON string: {e}"))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| "unexpected EOF in string".to_string())?;
                    self.pos = start + ch.len_utf8();
                    out.push(ch);
                }
            }
        }
        Err("unterminated JSON string".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("incomplete \\uXXXX escape".to_string());
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid hex digits".to_string())?;
        self.pos += 4;
        u16::from_str_radix(hex, 16).map_err(|_| format!("invalid hex '{hex}'"))
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let int_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == int_start {
            return Err(format!("invalid JSON number at byte {start}"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(format!("invalid fraction in JSON number at byte {start}"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(format!("invalid exponent in JSON number at byte {start}"));
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap();
        let num = s
            .parse::<f64>()
            .map_err(|e| format!("invalid JSON number '{s}': {e}"))?;
        Ok(JsonValue::Number(num))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.pos += 1; // `[`
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.next() {
                Some(b',') => continue,
                Some(b']') => return Ok(JsonValue::Array(items)),
                _ => return Err(format!("expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.pos += 1; // `{`
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.next() != Some(b':') {
                return Err(format!(
                    "expected ':' after key '{key}' at byte {}",
                    self.pos
                ));
            }
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.next() {
                Some(b',') => continue,
                Some(b'}') => return Ok(JsonValue::Object(map)),
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

// =============================================================================
// RFC 8259 JSON Serializers for Abrial Core Types
// =============================================================================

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

pub fn json_opt_str(opt: Option<&str>) -> String {
    match opt {
        Some(s) => json_str(s),
        None => "null".to_string(),
    }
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
        "{{\"classes_loaded\":{},\"links_loaded\":{},\"objects_loaded\":{},\"facts_loaded\":{},\"associations_loaded\":{},\"rules_loaded\":{},\"tests_loaded\":{},\"primitives_loaded\":{}}}",
        r.classes_loaded,
        r.links_loaded,
        r.objects_loaded,
        r.facts_loaded,
        r.associations_loaded,
        r.rules_loaded,
        r.tests_loaded,
        r.primitives_loaded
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

pub fn class_def_to_json(net: &Network, c: &ClassDef) -> String {
    let parents: Vec<String> = c
        .parents
        .iter()
        .filter_map(|&pid| net.class_def(pid).map(|p| json_str(&p.name)))
        .collect();
    format!(
        "{{\"id\":{},\"name\":{},\"categ\":{},\"parents\":[{}],\"genlk\":{},\"is_nucleo\":{}}}",
        c.id.get(),
        json_str(&c.name),
        json_str(c.categ.as_str()),
        parents.join(","),
        json_opt_str(c.genlk_name.as_deref()),
        c.is_nucleo
    )
}

pub fn link_def_to_json(l: &LinkDef) -> String {
    let aspects: Vec<String> = l
        .aspects
        .iter()
        .map(|a| {
            format!(
                "{{\"id\":{},\"index\":{},\"name\":{},\"aspect_type\":{},\"form\":{},\"domain\":{},\"hold\":{},\"is_ref\":{},\"is_source\":{},\"is_poly\":{},\"is_local\":{}}}",
                a.id.get(),
                a.index,
                json_str(&a.name),
                json_str(a.form.aspect_type.as_str()),
                json_str(&a.form.format_ddl()),
                json_str(&a.form.domain_name),
                a.form.hold,
                a.form.is_ref,
                a.form.is_source,
                a.form.is_poly,
                a.form.is_local
            )
        })
        .collect();
    let keys: Vec<String> = l
        .keys
        .iter()
        .map(|group| {
            let names: Vec<String> = group
                .iter()
                .filter_map(|&idx| l.aspects.get(idx).map(|a| json_str(&a.name)))
                .collect();
            format!("[{}]", names.join(","))
        })
        .collect();
    format!(
        "{{\"id\":{},\"name\":{},\"ltype\":{},\"arity\":{},\"aspects\":[{}],\"keys\":[{}],\"is_nucleo\":{}}}",
        l.id.get(),
        json_str(&l.name),
        json_str(l.ltype.as_str()),
        l.arity(),
        aspects.join(","),
        keys.join(","),
        l.is_nucleo
    )
}

pub fn association_def_to_json(a: &AssociationDef) -> String {
    format!(
        "{{\"link_id\":{},\"link_name\":{},\"clause_count\":{}}}",
        a.link_id.get(),
        json_str(&a.link_name),
        a.clauses.len()
    )
}

pub fn rule_def_to_json(r: &RuleDef) -> String {
    format!(
        "{{\"id\":{},\"name\":{},\"priority\":{},\"enabled\":{},\"require_count\":{},\"ensure_count\":{},\"lhs_count\":{},\"alternatives_count\":{},\"is_nucleo\":{}}}",
        r.id.get(),
        json_str(&r.name),
        r.ast.priority,
        r.ast.enabled,
        r.ast.require.len(),
        r.ast.ensure.len(),
        r.ast.lhs.len(),
        r.ast.alternatives.len(),
        r.is_nucleo
    )
}

pub fn fact_record_to_json(net: &Network, f: &FactRecord) -> String {
    let ldef = net.link_def(f.link_id);
    let rel_name = ldef.map(|l| l.name.as_str()).unwrap_or("?");
    let args: Vec<String> = f
        .args
        .iter()
        .enumerate()
        .map(|(idx, &oid)| {
            let aspect = ldef
                .and_then(|l| l.aspects.get(idx))
                .map(|a| a.name.as_str())
                .unwrap_or("arg");
            let class_name = net
                .object(oid)
                .and_then(|o| net.class_def(o.class_id))
                .map(|c| c.name.as_str())
                .unwrap_or("TOBJ");
            format!(
                "{{\"aspect\":{},\"object_id\":{},\"display\":{},\"class_name\":{}}}",
                json_str(aspect),
                oid.get(),
                json_str(&net.display_object(oid)),
                json_str(class_name)
            )
        })
        .collect();
    format!(
        "{{\"id\":{},\"link_id\":{},\"relation\":{},\"arity\":{},\"args\":[{}],\"is_nucleo\":{},\"is_event\":{}}}",
        f.id.get(),
        f.link_id.get(),
        json_str(rel_name),
        f.args.len(),
        args.join(","),
        f.is_nucleo,
        f.is_event
    )
}

pub fn tx_trace_event_to_json(ev: &TxTraceEvent) -> String {
    let alt_idx = match ev.alt_index {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    let alt_tot = match ev.alt_total {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    let bindings: Vec<String> = ev
        .bindings
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    format!(
        "{{\"step\":{},\"depth\":{},\"kind\":{},\"rule_name\":{},\"alt_index\":{},\"alt_total\":{},\"bindings\":{{{}}},\"detail\":{}}}",
        ev.step,
        ev.depth,
        json_str(&ev.kind),
        json_opt_str(ev.rule_name.as_deref()),
        alt_idx,
        alt_tot,
        bindings.join(","),
        json_str(&ev.detail)
    )
}

pub fn tx_report_to_json(r: &TxReport) -> String {
    let rf = match r.root_fact {
        Some(fid) => fid.get().to_string(),
        None => "null".to_string(),
    };
    let trace: Vec<String> = r.trace.iter().map(|s| json_str(s)).collect();
    let events: Vec<String> = r.events.iter().map(tx_trace_event_to_json).collect();
    format!(
        "{{\"root_fact\":{},\"committed\":{},\"steps\":{},\"trace\":[{}],\"events\":[{}]}}",
        rf,
        r.committed,
        r.steps,
        trace.join(","),
        events.join(",")
    )
}

pub fn aspect_summary_to_json(a: &AspectSummary) -> String {
    format!(
        "{{\"link_id\":{},\"link_name\":{},\"aspect_idx\":{},\"aspect_name\":{},\"aspect_type\":{},\"count\":{},\"is_virtual\":{}}}",
        a.link_id.get(),
        json_str(&a.link_name),
        a.aspect_idx,
        json_str(&a.aspect_name),
        json_str(a.aspect_type.as_str()),
        a.count,
        a.is_virtual
    )
}

pub fn nav_virtual_tuple_to_json(t: &NavVirtualTuple) -> String {
    let args: Vec<String> = t
        .args
        .iter()
        .map(|a| {
            format!(
                "{{\"aspect\":{},\"object_id\":{},\"display\":{},\"class_name\":{}}}",
                json_str(&a.aspect),
                a.object_id.map(|o| o.get()).unwrap_or(0),
                json_str(&a.display),
                json_str(&a.class_name)
            )
        })
        .collect();
    format!(
        "{{\"id\":0,\"link_id\":{},\"relation\":{},\"arity\":{},\"args\":[{}],\"is_nucleo\":false,\"is_event\":false,\"is_virtual\":true}}",
        t.link_id.get(),
        json_str(&t.relation),
        t.args.len(),
        args.join(",")
    )
}

pub fn graph_node_to_json(n: &GraphNode) -> String {
    let oid = match n.object_id {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    format!(
        "{{\"id\":{},\"object_id\":{},\"kind\":{},\"label\":{},\"class_name\":{},\"categ\":{},\"is_nucleo\":{}}}",
        json_str(&n.id),
        oid,
        json_str(&n.kind),
        json_str(&n.label),
        json_str(&n.class_name),
        json_opt_str(n.categ.as_deref()),
        n.is_nucleo
    )
}

pub fn graph_edge_to_json(e: &GraphEdge) -> String {
    let fid = match e.fact_id {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    format!(
        "{{\"id\":{},\"source\":{},\"target\":{},\"relation\":{},\"aspect_name\":{},\"aspect_form\":{},\"fact_id\":{}}}",
        json_str(&e.id),
        json_str(&e.source),
        json_str(&e.target),
        json_str(&e.relation),
        json_str(&e.aspect_name),
        json_str(&e.aspect_form),
        fid
    )
}

pub fn graph_payload_to_json(g: &GraphPayload) -> String {
    let nodes: Vec<String> = g.nodes.iter().map(graph_node_to_json).collect();
    let edges: Vec<String> = g.edges.iter().map(graph_edge_to_json).collect();
    let focus = match g.focus_object_id {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    let hops = match g.hops {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    format!(
        "{{\"mode\":{},\"truncated\":{},\"total_nodes\":{},\"total_edges\":{},\"focus_object_id\":{},\"hops\":{},\"nodes\":[{}],\"edges\":[{}]}}",
        json_str(&g.mode),
        g.truncated,
        g.total_nodes,
        g.total_edges,
        focus,
        hops,
        nodes.join(","),
        edges.join(",")
    )
}

pub fn derivation_to_json(node: &DerivationNode) -> String {
    let bindings: Vec<String> = node
        .bindings
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    let children: Vec<String> = node.children.iter().map(derivation_to_json).collect();
    let fid = match node.fact_id {
        Some(f) => f.get().to_string(),
        None => "null".to_string(),
    };
    let oids: Vec<String> = node
        .object_ids
        .iter()
        .map(|o| o.get().to_string())
        .collect();
    format!(
        "{{\"atom\":{},\"kind\":{},\"fact_id\":{},\"object_ids\":[{}],\"bindings\":{{{}}},\"children\":[{}]}}",
        json_str(&node.atom),
        json_str(&node.kind),
        fid,
        oids.join(","),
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

pub fn dependency_edge_to_json(e: &DependencyEdge) -> String {
    format!(
        "{{\"from\":{},\"from_kind\":{},\"to\":{},\"edge_kind\":{},\"negative\":{}}}",
        json_str(&e.from),
        json_str(&e.from_kind),
        json_str(&e.to),
        json_str(&e.edge_kind),
        e.negative
    )
}

pub fn rule_conflict_to_json(c: &RuleConflict) -> String {
    format!(
        "{{\"rule_a\":{},\"rule_b\":{},\"trigger_relation\":{},\"target_relation\":{},\"reason\":{}}}",
        json_str(&c.rule_a),
        json_str(&c.rule_b),
        json_str(&c.trigger_relation),
        json_str(&c.target_relation),
        json_str(&c.reason)
    )
}

pub fn analysis_report_to_json(r: &AnalysisReport) -> String {
    let strata: Vec<String> = r
        .strata
        .iter()
        .map(|(k, v)| format!("{}:{v}", json_str(k)))
        .collect();
    let neg_cycles: Vec<String> = r
        .negative_cycles
        .iter()
        .map(|c| {
            let items: Vec<String> = c.iter().map(|s| json_str(s)).collect();
            format!("[{}]", items.join(","))
        })
        .collect();
    let rule_cycles: Vec<String> = r
        .rule_cycles
        .iter()
        .map(|c| {
            let items: Vec<String> = c.iter().map(|s| json_str(s)).collect();
            format!("[{}]", items.join(","))
        })
        .collect();
    let conflicts: Vec<String> = r.conflicts.iter().map(rule_conflict_to_json).collect();
    let edges: Vec<String> = r.edges.iter().map(dependency_edge_to_json).collect();
    let warnings: Vec<String> = r.warnings.iter().map(|w| json_str(w)).collect();
    format!(
        "{{\"stratified\":{},\"strata\":{{{}}},\"negative_cycles\":[{}],\"rule_cycles\":[{}],\"conflicts\":[{}],\"edges\":[{}],\"warnings\":[{}]}}",
        r.stratified,
        strata.join(","),
        neg_cycles.join(","),
        rule_cycles.join(","),
        conflicts.join(","),
        edges.join(","),
        warnings.join(",")
    )
}

pub fn impact_report_to_json(r: &ImpactReport) -> String {
    let dv: Vec<String> = r.direct_vrs.iter().map(|s| json_str(s)).collect();
    let tv: Vec<String> = r.transitive_vrs.iter().map(|s| json_str(s)).collect();
    let dr: Vec<String> = r.direct_rules.iter().map(|s| json_str(s)).collect();
    let tr: Vec<String> = r.transitive_rules.iter().map(|s| json_str(s)).collect();
    let ar: Vec<String> = r.affected_relations.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"relation\":{},\"direct_vrs\":[{}],\"transitive_vrs\":[{}],\"direct_rules\":[{}],\"transitive_rules\":[{}],\"affected_relations\":[{}]}}",
        json_str(&r.relation),
        dv.join(","),
        tv.join(","),
        dr.join(","),
        tr.join(","),
        ar.join(",")
    )
}

pub fn test_case_report_to_json(r: &TestCaseReport) -> String {
    format!(
        "{{\"name\":{},\"passed\":{},\"message\":{},\"steps\":{}}}",
        json_str(&r.name),
        r.passed,
        json_str(&r.message),
        r.steps
    )
}

pub fn test_suite_report_to_json(r: &TestSuiteReport) -> String {
    let res: Vec<String> = r.results.iter().map(test_case_report_to_json).collect();
    format!(
        "{{\"total\":{},\"passed\":{},\"failed\":{},\"results\":[{}]}}",
        r.total,
        r.passed,
        r.failed,
        res.join(",")
    )
}

pub fn explain_step_to_json(s: &ExplainStep) -> String {
    let est = match s.estimated_rows {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    let bvars: Vec<String> = s.bound_vars.iter().map(|v| json_str(v)).collect();
    format!(
        "{{\"order\":{},\"atom\":{},\"kind\":{},\"strategy\":{},\"priority\":{},\"estimated_rows\":{},\"bound_vars\":[{}]}}",
        s.order,
        json_str(&s.atom),
        json_str(&s.kind),
        json_str(&s.strategy),
        s.priority,
        est,
        bvars.join(",")
    )
}

pub fn explain_clause_to_json(c: &ExplainClausePlan) -> String {
    let steps: Vec<String> = c.steps.iter().map(explain_step_to_json).collect();
    format!(
        "{{\"clause_index\":{},\"head\":{},\"recursive\":{},\"steps\":[{}]}}",
        c.clause_index,
        json_str(&c.head),
        c.recursive,
        steps.join(",")
    )
}

pub fn query_plan_to_json(p: &QueryPlan) -> String {
    let clauses: Vec<String> = p.clauses.iter().map(explain_clause_to_json).collect();
    let recs: Vec<String> = p.recommendations.iter().map(|s| json_str(s)).collect();
    let arows = p
        .actual_rows
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string());
    let asteps = p
        .actual_steps
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string());
    let elapsed = p
        .elapsed_us
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"expr\":{},\"relation\":{},\"relation_type\":{},\"strategy\":{},\"selected_slot\":{},\"estimated_rows\":{},\"uses_tabling\":{},\"clauses\":[{}],\"recommendations\":[{}],\"analyzed\":{},\"actual_rows\":{},\"actual_steps\":{},\"elapsed_us\":{}}}",
        json_str(&p.expr),
        json_str(&p.relation),
        json_str(&p.relation_type),
        json_str(&p.strategy),
        json_opt_str(p.selected_slot.as_deref()),
        p.estimated_rows,
        p.uses_tabling,
        clauses.join(","),
        recs.join(","),
        p.analyzed,
        arows,
        asteps,
        elapsed
    )
}

pub fn fact_provenance_to_json(p: &FactProvenance) -> String {
    let steps: Vec<String> = p.steps_summary.iter().map(|s| json_str(s)).collect();
    let rejected: Vec<String> = p
        .rejected_alternatives
        .iter()
        .map(|s| json_str(s))
        .collect();
    format!(
        "{{\"fact_id\":{},\"root_trigger\":{},\"derived_by_rule\":{},\"steps_summary\":[{}],\"rejected_alternatives\":[{}],\"tx_hash\":{}}}",
        p.fact_id.get(),
        json_str(&p.root_trigger),
        json_opt_str(p.derived_by_rule.as_deref()),
        steps.join(","),
        rejected.join(","),
        json_str(&p.tx_hash)
    )
}

pub fn why_not_suggestion_to_json(s: &WhyNotSuggestion) -> String {
    format!(
        "{{\"target\":{},\"description\":{},\"candidate_expr\":{},\"verified\":{}}}",
        json_str(&s.target),
        json_str(&s.description),
        json_opt_str(s.candidate_expr.as_deref()),
        s.verified
    )
}

pub fn why_not_report_to_json(r: &WhyNotReport) -> String {
    let trace: Vec<String> = r.trace.iter().map(|s| json_str(s)).collect();
    let suggestions: Vec<String> = r
        .suggestions
        .iter()
        .map(why_not_suggestion_to_json)
        .collect();
    format!(
        "{{\"expr\":{},\"is_event\":{},\"succeeded\":{},\"rollback_reason\":{},\"failed_rule\":{},\"failed_contract\":{},\"trace\":[{}],\"suggestions\":[{}]}}",
        json_str(&r.expr),
        r.is_event,
        r.succeeded,
        json_opt_str(r.rollback_reason.as_deref()),
        json_opt_str(r.failed_rule.as_deref()),
        json_opt_str(r.failed_contract.as_deref()),
        trace.join(","),
        suggestions.join(",")
    )
}

pub fn merge_conflict_to_json(c: &MergeConflict) -> String {
    format!(
        "{{\"kind\":{},\"entity\":{},\"detail\":{},\"ours_value\":{},\"theirs_value\":{},\"resolved_by\":{}}}",
        json_str(c.kind.as_str()),
        json_str(&c.entity),
        json_str(&c.detail),
        json_opt_str(c.ours_value.as_deref()),
        json_opt_str(c.theirs_value.as_deref()),
        json_opt_str(c.resolved_by.as_deref())
    )
}

pub fn merge_report_to_json(r: &MergeReport) -> String {
    let conflicts: Vec<String> = r.conflicts.iter().map(merge_conflict_to_json).collect();
    format!(
        "{{\"ok\":{},\"dry_run\":{},\"strategy\":{},\"conflicts\":[{}],\"stats\":{{\"classes_merged\":{},\"links_merged\":{},\"objects_merged\":{},\"facts_merged\":{},\"associations_merged\":{},\"rules_merged\":{},\"tests_merged\":{}}},\"merged_ddl\":{}}}",
        r.ok,
        r.dry_run,
        json_str(r.strategy.as_str()),
        conflicts.join(","),
        r.stats.classes_merged,
        r.stats.links_merged,
        r.stats.objects_merged,
        r.stats.facts_merged,
        r.stats.associations_merged,
        r.stats.rules_merged,
        r.stats.tests_merged,
        json_opt_str(r.merged_ddl.as_deref())
    )
}

fn json_opt_i64(v: Option<i64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

fn json_opt_u64(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

fn json_opt_bool(v: Option<bool>) -> String {
    match v {
        Some(b) => b.to_string(),
        None => "null".to_string(),
    }
}

fn json_opt_val(v: Option<&Value>) -> String {
    match v {
        Some(val) => value_to_json(val),
        None => "null".to_string(),
    }
}

pub fn column_view_spec_to_json(c: &ColumnViewSpec) -> String {
    format!(
        "{{\"key\":{},\"link_name\":{},\"link_type\":{},\"subject_aspect\":{},\"subject_index\":{},\"target_aspect\":{},\"target_index\":{},\"aspect_type\":{},\"domain_class\":{},\"domain_categ\":{},\"title\":{},\"reverse_title\":{},\"mask\":{},\"empty_text\":{},\"width\":{},\"wide_detail\":{},\"is_root_attr\":{},\"is_body_attr\":{},\"is_class_column\":{},\"editable\":{},\"arity\":{}}}",
        json_str(&c.key),
        json_str(&c.link_name),
        json_str(&c.link_type),
        json_str(&c.subject_aspect),
        c.subject_index,
        json_str(&c.target_aspect),
        c.target_index,
        json_str(&c.aspect_type),
        json_str(&c.domain_class),
        json_str(&c.domain_categ),
        json_str(&c.title),
        json_opt_str(c.reverse_title.as_deref()),
        json_opt_str(c.mask.as_deref()),
        json_opt_str(c.empty_text.as_deref()),
        json_opt_i64(c.width),
        json_opt_i64(c.wide_detail),
        c.is_root_attr,
        c.is_body_attr,
        c.is_class_column,
        c.editable,
        c.arity
    )
}

pub fn cell_value_to_json(c: &CellValue) -> String {
    format!(
        "{{\"fact_id\":{},\"object_id\":{},\"display\":{},\"raw_value\":{},\"is_object_ref\":{}}}",
        json_opt_u64(c.fact_id),
        json_opt_u64(c.object_id),
        json_str(&c.display),
        json_opt_val(c.raw_value.as_ref()),
        c.is_object_ref
    )
}

pub fn hypertable_row_to_json(r: &HypertableRow) -> String {
    let cells: Vec<String> = r
        .cells
        .iter()
        .map(|(k, vals)| {
            let arr: Vec<String> = vals.iter().map(cell_value_to_json).collect();
            format!("{}:[{}]", json_str(k), arr.join(","))
        })
        .collect();
    format!(
        "{{\"object_id\":{},\"name\":{},\"class_name\":{},\"value\":{},\"cells\":{{{}}}}}",
        r.object_id,
        json_str(&r.name),
        json_str(&r.class_name),
        json_opt_val(r.value.as_ref()),
        cells.join(",")
    )
}

pub fn hypertable_page_to_json(p: &HypertablePage) -> String {
    let parents: Vec<String> = p.parents.iter().map(|s| json_str(s)).collect();
    let subclasses: Vec<String> = p.subclasses.iter().map(|s| json_str(s)).collect();
    let cols: Vec<String> = p.columns.iter().map(column_view_spec_to_json).collect();
    let rows: Vec<String> = p.rows.iter().map(hypertable_row_to_json).collect();
    format!(
        "{{\"class_name\":{},\"class_categ\":{},\"parents\":[{}],\"subclasses\":[{}],\"columns\":[{}],\"rows\":[{}],\"total_rows\":{},\"offset\":{},\"limit\":{},\"has_ui_metadata\":{}}}",
        json_str(&p.class_name),
        json_str(&p.class_categ),
        parents.join(","),
        subclasses.join(","),
        cols.join(","),
        rows.join(","),
        p.total_rows,
        p.offset,
        p.limit,
        p.has_ui_metadata
    )
}

pub fn ref_candidate_to_json(c: &RefCandidate) -> String {
    format!(
        "{{\"object_id\":{},\"label\":{},\"class_name\":{}}}",
        c.object_id,
        json_str(&c.label),
        json_str(&c.class_name)
    )
}

pub fn form_field_spec_to_json(f: &FormFieldSpec) -> String {
    let vals: Vec<String> = f.values.iter().map(cell_value_to_json).collect();
    let cands: Vec<String> = f.candidates.iter().map(ref_candidate_to_json).collect();
    format!(
        "{{\"section\":{},\"column\":{},\"values\":[{}],\"candidates\":[{}]}}",
        json_str(&f.section),
        column_view_spec_to_json(&f.column),
        vals.join(","),
        cands.join(",")
    )
}

pub fn object_form_to_json(f: &ObjectFormSpec) -> String {
    let root: Vec<String> = f.root_fields.iter().map(form_field_spec_to_json).collect();
    let body: Vec<String> = f.body_fields.iter().map(form_field_spec_to_json).collect();
    let other: Vec<String> = f.other_fields.iter().map(form_field_spec_to_json).collect();
    format!(
        "{{\"object_id\":{},\"name\":{},\"class_name\":{},\"class_categ\":{},\"value\":{},\"root_fields\":[{}],\"body_fields\":[{}],\"other_fields\":[{}]}}",
        f.object_id,
        json_str(&f.name),
        json_str(&f.class_name),
        json_str(&f.class_categ),
        json_opt_val(f.value.as_ref()),
        root.join(","),
        body.join(","),
        other.join(",")
    )
}

pub fn custom_primitive_to_json(cp: &CustomPrimitiveDef) -> String {
    let inputs: Vec<String> = cp
        .inputs
        .iter()
        .map(|p| {
            format!(
                "{{\"name\":{},\"domain\":{}}}",
                json_str(&p.name),
                json_str(&p.domain_name)
            )
        })
        .collect();
    format!(
        "{{\"name\":{},\"inputs\":[{}],\"output\":{{\"name\":{},\"domain\":{}}},\"multi\":{},\"expr\":{},\"doc\":{},\"version\":{},\"author\":{},\"ddl\":{}}}",
        json_str(&cp.name),
        inputs.join(","),
        json_str(&cp.output.name),
        json_str(&cp.output.domain_name),
        cp.multi,
        json_str(&cp.expr),
        json_opt_str(cp.doc.as_deref()),
        cp.version,
        json_opt_str(cp.author.as_deref()),
        json_str(&cp.format_ddl())
    )
}

pub fn ukif_import_report_to_json(r: &UkifImportReport) -> String {
    let warnings: Vec<String> = r.warnings.iter().map(|w| json_str(w)).collect();
    format!(
        "{{\"ukif_version\":{},\"classes_imported\":{},\"links_imported\":{},\"custom_primitives_imported\":{},\"objects_imported\":{},\"facts_imported\":{},\"associations_imported\":{},\"rules_imported\":{},\"tests_imported\":{},\"provenances_restored\":{},\"checksum_verified\":{},\"warnings\":[{}]}}",
        json_str(&r.ukif_version),
        r.classes_imported,
        r.links_imported,
        r.custom_primitives_imported,
        r.objects_imported,
        r.facts_imported,
        r.associations_imported,
        r.rules_imported,
        r.tests_imported,
        r.provenances_restored,
        json_opt_bool(r.checksum_verified),
        warnings.join(",")
    )
}

// =============================================================================
// Stage 9D: Temporal, Confidence/Causal, Neuro-Symbolic, AI2DTab & CRDT JSON
// =============================================================================

fn json_f64(v: f64) -> String {
    if v.is_finite() {
        let s = format!("{v:.6}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() || trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        "0".to_string()
    }
}

pub fn temporal_meta_to_json(t: &TemporalMeta) -> String {
    format!(
        "{{\"valid_from\":{},\"valid_to\":{},\"created_at\":{},\"ttl_seconds\":{},\"effective_end\":{},\"on_expire_event\":{}}}",
        json_opt_i64(t.valid_from),
        json_opt_i64(t.valid_to),
        t.created_at,
        json_opt_u64(t.ttl_seconds),
        json_opt_i64(t.effective_end()),
        json_opt_str(t.on_expire_event.as_deref())
    )
}

pub fn sweep_report_to_json(r: &SweepReport) -> String {
    let ids: Vec<String> = r.expired_fact_ids.iter().map(|id| id.to_string()).collect();
    let facts: Vec<String> = r.expired_facts.iter().map(|f| json_str(f)).collect();
    let evs: Vec<String> = r.triggered_events.iter().map(|e| json_str(e)).collect();
    let errs: Vec<String> = r.errors.iter().map(|e| json_str(e)).collect();
    format!(
        "{{\"now_ts\":{},\"expired_fact_ids\":[{}],\"expired_facts\":[{}],\"triggered_events\":[{}],\"errors\":[{}]}}",
        r.now_ts,
        ids.join(","),
        facts.join(","),
        evs.join(","),
        errs.join(",")
    )
}

pub fn past_not_present_to_json(r: &PastNotPresentReport) -> String {
    let ids: Vec<String> = r
        .disappeared_fact_ids
        .iter()
        .map(|id| id.to_string())
        .collect();
    let facts: Vec<String> = r.disappeared_facts.iter().map(|f| json_str(f)).collect();
    format!(
        "{{\"relation\":{},\"past_ts\":{},\"now_ts\":{},\"disappeared_fact_ids\":[{}],\"disappeared_facts\":[{}]}}",
        json_str(&r.relation),
        r.past_ts,
        r.now_ts,
        ids.join(","),
        facts.join(",")
    )
}

pub fn ltl_step_to_json(s: &LtlStepEval) -> String {
    format!(
        "{{\"timestamp\":{},\"p_holds\":{},\"q_holds\":{}}}",
        s.timestamp,
        s.p_holds,
        json_opt_bool(s.q_holds)
    )
}

pub fn ltl_report_to_json(r: &LtlReport) -> String {
    let ts: Vec<String> = r.checked_timestamps.iter().map(|t| t.to_string()).collect();
    let trace: Vec<String> = r.trace.iter().map(ltl_step_to_json).collect();
    format!(
        "{{\"kind\":{},\"satisfied\":{},\"checked_timestamps\":[{}],\"witness_or_counterexample_ts\":{},\"detail\":{},\"trace\":[{}]}}",
        json_str(&r.kind),
        r.satisfied,
        ts.join(","),
        json_opt_i64(r.witness_or_counterexample_ts),
        json_str(&r.detail),
        trace.join(",")
    )
}

pub fn confidence_factors_to_json(f: &ConfidenceFactors) -> String {
    format!(
        "{{\"data_quality\":{},\"rule_validity\":{},\"model_agreement\":{},\"data_freshness\":{},\"semantic_coverage\":{}}}",
        json_f64(f.data_quality),
        json_f64(f.rule_validity),
        json_f64(f.model_agreement),
        json_f64(f.data_freshness),
        json_f64(f.semantic_coverage)
    )
}

pub fn fact_confidence_to_json(c: &FactConfidence) -> String {
    format!(
        "{{\"factors\":{},\"source\":{},\"approve_threshold\":{},\"decline_threshold\":{}}}",
        confidence_factors_to_json(&c.factors),
        json_opt_str(c.source.as_deref()),
        json_f64(c.approve_threshold),
        json_f64(c.decline_threshold)
    )
}

pub fn confidence_eval_to_json(r: &ConfidenceEvalReport) -> String {
    format!(
        "{{\"fact_id\":{},\"fact\":{},\"score\":{},\"ci_low\":{},\"ci_high\":{},\"decision\":{},\"factors\":{},\"source\":{},\"propagated_from_rule\":{}}}",
        r.fact_id,
        json_str(&r.fact),
        json_f64(r.score),
        json_f64(r.ci_low),
        json_f64(r.ci_high),
        json_str(&r.decision),
        confidence_factors_to_json(&r.factors),
        json_opt_str(r.source.as_deref()),
        json_opt_str(r.propagated_from_rule.as_deref())
    )
}

pub fn intervention_report_to_json(r: &InterventionReport) -> String {
    let base: Vec<String> = r.baseline_rows.iter().map(|s| json_str(s)).collect();
    let post: Vec<String> = r
        .post_intervention_rows
        .iter()
        .map(|s| json_str(s))
        .collect();
    let added: Vec<String> = r.added_rows.iter().map(|s| json_str(s)).collect();
    let removed: Vec<String> = r.removed_rows.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"intervention_expr\":{},\"is_event\":{},\"target_query\":{},\"committed\":{},\"rollback_reason\":{},\"baseline_rows\":[{}],\"post_intervention_rows\":[{}],\"added_rows\":[{}],\"removed_rows\":[{}],\"causal_effect_detected\":{},\"rule_steps\":{}}}",
        json_str(&r.intervention_expr),
        r.is_event,
        json_str(&r.target_query),
        r.committed,
        json_opt_str(r.rollback_reason.as_deref()),
        base.join(","),
        post.join(","),
        added.join(","),
        removed.join(","),
        r.causal_effect_detected,
        r.rule_steps
    )
}

pub fn rca_candidate_to_json(c: &RcaCandidate) -> String {
    let path: Vec<String> = c.causal_path.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"entity_or_fact\":{},\"relation\":{},\"kind\":{},\"causal_path\":[{}],\"attribution_score\":{},\"confidence\":{},\"detail\":{}}}",
        json_str(&c.entity_or_fact),
        json_str(&c.relation),
        json_str(&c.kind),
        path.join(","),
        json_f64(c.attribution_score),
        json_f64(c.confidence),
        json_str(&c.detail)
    )
}

pub fn rca_report_to_json(r: &RcaReport) -> String {
    let cands: Vec<String> = r.candidates.iter().map(rca_candidate_to_json).collect();
    let ups: Vec<String> = r.upstream_relations.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"target\":{},\"derived_by_rule\":{},\"root_trigger\":{},\"candidates\":[{}],\"upstream_relations\":[{}]}}",
        json_str(&r.target),
        json_opt_str(r.derived_by_rule.as_deref()),
        json_opt_str(r.root_trigger.as_deref()),
        cands.join(","),
        ups.join(",")
    )
}

pub fn embedding_record_to_json(e: &EmbeddingRecord) -> String {
    format!(
        "{{\"object_id\":{},\"model\":{},\"dimensions\":{}}}",
        e.object_id.get(),
        json_str(&e.model),
        e.vector.len()
    )
}

pub fn semantic_hit_to_json(h: &SemanticHit) -> String {
    format!(
        "{{\"object_id\":{},\"name\":{},\"class_name\":{},\"similarity\":{},\"model\":{},\"snippet\":{}}}",
        h.object_id,
        json_str(&h.name),
        json_str(&h.class_name),
        json_f64(h.similarity),
        json_str(&h.model),
        json_str(&h.snippet)
    )
}

pub fn nl_example_outcome_to_json(o: &NlExampleOutcome) -> String {
    format!(
        "{{\"label\":{},\"passed\":{},\"detail\":{}}}",
        json_str(&o.label),
        o.passed,
        json_str(&o.detail)
    )
}

pub fn nl_compile_report_to_json(r: &NlCompileReport) -> String {
    let rels: Vec<String> = r.inferred_relations.iter().map(|s| json_str(s)).collect();
    let exs: Vec<String> = r
        .example_results
        .iter()
        .map(nl_example_outcome_to_json)
        .collect();
    let warns: Vec<String> = r.warnings.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"rule_name\":{},\"generated_ddl\":{},\"inferred_relations\":[{}],\"syntax_ok\":{},\"schema_ok\":{},\"stratified\":{},\"conflicts_count\":{},\"example_results\":[{}],\"all_verified\":{},\"warnings\":[{}]}}",
        json_str(&r.rule_name),
        json_str(&r.generated_ddl),
        rels.join(","),
        r.syntax_ok,
        r.schema_ok,
        r.stratified,
        r.conflicts_count,
        exs.join(","),
        r.all_verified,
        warns.join(",")
    )
}

pub fn matrix_axis_item_to_json(a: &MatrixAxisItem) -> String {
    format!(
        "{{\"object_id\":{},\"label\":{},\"class_name\":{}}}",
        a.object_id,
        json_str(&a.label),
        json_str(&a.class_name)
    )
}

pub fn matrix_card_to_json(c: &MatrixCard) -> String {
    let rules: Vec<String> = c.impacted_rules.iter().map(|r| json_str(r)).collect();
    let attrs: Vec<String> = c
        .attributes
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    format!(
        "{{\"card_id\":{},\"fact_id\":{},\"row_id\":{},\"col_id\":{},\"title\":{},\"summary\":{},\"score_10\":{},\"confidence\":{},\"linked_fact_count\":{},\"impacted_rules\":[{}],\"attributes\":{{{}}}}}",
        json_str(&c.card_id),
        json_opt_u64(c.fact_id),
        c.row_id,
        c.col_id,
        json_str(&c.title),
        json_str(&c.summary),
        json_f64(c.score_10),
        json_f64(c.confidence),
        c.linked_fact_count,
        rules.join(","),
        attrs.join(",")
    )
}

pub fn matrix2d_to_json(m: &Matrix2D) -> String {
    let rows: Vec<String> = m.rows.iter().map(matrix_axis_item_to_json).collect();
    let cols: Vec<String> = m.cols.iter().map(matrix_axis_item_to_json).collect();
    let cells: Vec<String> = m
        .cells
        .iter()
        .map(|(k, list)| {
            let cards: Vec<String> = list.iter().map(matrix_card_to_json).collect();
            format!("{}:[{}]", json_str(k), cards.join(","))
        })
        .collect();
    format!(
        "{{\"row_class\":{},\"col_class\":{},\"cell_link\":{},\"rows\":[{}],\"cols\":[{}],\"cells\":{{{}}},\"total_cards\":{},\"avg_score_10\":{}}}",
        json_str(&m.row_class),
        json_str(&m.col_class),
        json_str(&m.cell_link),
        rows.join(","),
        cols.join(","),
        cells.join(","),
        m.total_cards,
        json_f64(m.avg_score_10)
    )
}

pub fn combine_cards_report_to_json(r: &CombineCardsReport) -> String {
    let attrs: Vec<String> = r
        .merged_attributes
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    let conflicts: Vec<String> = r.resolved_conflicts.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"target_name\":{},\"target_object_id\":{},\"source_a\":{},\"source_b\":{},\"combined_score_10\":{},\"combined_confidence\":{},\"merged_attributes\":{{{}}},\"resolved_conflicts\":[{}],\"facts_written\":{}}}",
        json_str(&r.target_name),
        r.target_object_id,
        json_str(&r.source_a),
        json_str(&r.source_b),
        json_f64(r.combined_score_10),
        json_f64(r.combined_confidence),
        attrs.join(","),
        conflicts.join(","),
        r.facts_written
    )
}

pub fn crdt_op_to_json(op: &CrdtOp) -> String {
    let payload = match &op.kind {
        CrdtOpKind::AssertFact { expr } => {
            format!("\"kind\":\"assert_fact\",\"expr\":{}", json_str(expr))
        }
        CrdtOpKind::RetractFact { expr } => {
            format!("\"kind\":\"retract_fact\",\"expr\":{}", json_str(expr))
        }
        CrdtOpKind::UpsertObject { name, class_name } => format!(
            "\"kind\":\"upsert_object\",\"name\":{},\"class_name\":{}",
            json_str(name),
            json_str(class_name)
        ),
        CrdtOpKind::LoadDdl { ddl } => {
            format!("\"kind\":\"load_ddl\",\"ddl\":{}", json_str(ddl))
        }
    };
    format!(
        "{{\"op_id\":{},\"peer_id\":{},\"lamport_clock\":{},{}}}",
        json_str(&op.op_id),
        json_str(&op.peer_id),
        op.lamport_clock,
        payload
    )
}

pub fn crdt_conflict_to_json(c: &CrdtConflict) -> String {
    format!(
        "{{\"op_id\":{},\"peer_id\":{},\"lamport_clock\":{},\"reason\":{}}}",
        json_str(&c.op_id),
        json_str(&c.peer_id),
        c.lamport_clock,
        json_str(&c.reason)
    )
}

pub fn crdt_sync_report_to_json(r: &CrdtSyncReport) -> String {
    let conflicts: Vec<String> = r.conflicts.iter().map(crdt_conflict_to_json).collect();
    let delta: Vec<String> = r.delta_for_peer.iter().map(crdt_op_to_json).collect();
    format!(
        "{{\"local_peer\":{},\"server_clock\":{},\"applied_count\":{},\"skipped_duplicates\":{},\"conflicts\":[{}],\"delta_for_peer\":[{}]}}",
        json_str(&r.local_peer),
        r.server_clock,
        r.applied_count,
        r.skipped_duplicates,
        conflicts.join(","),
        delta.join(",")
    )
}

pub fn parse_crdt_op_json(v: &JsonValue) -> Result<CrdtOp, String> {
    let peer_id = v
        .get("peer_id")
        .and_then(JsonValue::as_str)
        .unwrap_or("remote")
        .to_string();
    let lamport_clock = v
        .get("lamport_clock")
        .and_then(JsonValue::as_u64)
        .unwrap_or(1);
    let op_id = v
        .get("op_id")
        .and_then(JsonValue::as_str)
        .map(String::from)
        .unwrap_or_else(|| format!("{peer_id}#{lamport_clock}"));
    let kind_str = v
        .get("kind")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "CRDT op missing 'kind'".to_string())?;
    let kind = match kind_str {
        "assert_fact" => CrdtOpKind::AssertFact {
            expr: v
                .get("expr")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "assert_fact CRDT op missing 'expr'".to_string())?
                .to_string(),
        },
        "retract_fact" => CrdtOpKind::RetractFact {
            expr: v
                .get("expr")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "retract_fact CRDT op missing 'expr'".to_string())?
                .to_string(),
        },
        "upsert_object" => CrdtOpKind::UpsertObject {
            name: v
                .get("name")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "upsert_object CRDT op missing 'name'".to_string())?
                .to_string(),
            class_name: v
                .get("class_name")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "upsert_object CRDT op missing 'class_name'".to_string())?
                .to_string(),
        },
        "load_ddl" => CrdtOpKind::LoadDdl {
            ddl: v
                .get("ddl")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "load_ddl CRDT op missing 'ddl'".to_string())?
                .to_string(),
        },
        other => return Err(format!("unknown CRDT op kind '{other}'")),
    };
    Ok(CrdtOp {
        op_id,
        peer_id,
        lamport_clock,
        kind,
    })
}

// =============================================================================
// Stage 10: Graph-Matrix Specification & Evidence Workbench JSON
// =============================================================================

pub fn source_anchor_to_json(a: &SourceAnchor) -> String {
    format!(
        "{{\"file\":{},\"anchor\":{},\"version\":{},\"content_hash\":{},\"note\":{}}}",
        json_str(&a.file),
        json_str(&a.anchor),
        json_str(&a.version),
        json_opt_str(a.content_hash.as_deref()),
        json_opt_str(a.note.as_deref())
    )
}

pub fn matrix_graph_edge_to_json(e: &MatrixGraphEdge) -> String {
    let via: Vec<String> = e.via.iter().map(|s| json_str(s)).collect();
    let via_edges: Vec<String> = e.via_edges.iter().map(|s| json_str(s)).collect();
    let sources: Vec<String> = e.sources.iter().map(source_anchor_to_json).collect();
    let pwarns: Vec<String> = e.path_warnings.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"id\":{},\"fact_id\":{},\"from_id\":{},\"from_label\":{},\"to_id\":{},\"to_label\":{},\"relation\":{},\"action\":{},\"kind\":{},\"status\":{},\"scope_edition\":{},\"scope_version\":{},\"role\":{},\"condition\":{},\"author\":{},\"reviewer\":{},\"via\":[{}],\"via_edges\":[{}],\"sources\":[{}],\"observation\":{},\"confidence\":{},\"position\":{},\"path_warnings\":[{}]}}",
        json_str(&e.id),
        json_opt_u64(e.fact_id),
        e.from_id,
        json_str(&e.from_label),
        e.to_id,
        json_str(&e.to_label),
        json_str(&e.relation),
        json_str(&e.action),
        json_str(e.kind.as_str()),
        json_str(e.status.as_str()),
        json_opt_str(e.scope_edition.as_deref()),
        json_opt_str(e.scope_version.as_deref()),
        json_opt_str(e.role.as_deref()),
        json_opt_str(e.condition.as_deref()),
        json_opt_str(e.author.as_deref()),
        json_opt_str(e.reviewer.as_deref()),
        via.join(","),
        via_edges.join(","),
        sources.join(","),
        json_opt_str(e.observation.as_deref()),
        json_f64(e.confidence),
        e.position,
        pwarns.join(",")
    )
}

pub fn coverage_denominator_to_json(d: &CoverageDenominator) -> String {
    format!(
        "{{\"in_scope\":{},\"discovered\":{},\"direct_count\":{},\"derived_count\":{},\"planned\":{},\"executed\":{},\"measured\":{},\"passed\":{},\"failed\":{},\"unmeasured\":{},\"stale\":{},\"mentioned\":{},\"human_verified\":{},\"coverage_summary\":{}}}",
        d.in_scope,
        d.discovered,
        d.direct_count,
        d.derived_count,
        d.planned,
        d.executed,
        d.measured,
        d.passed,
        d.failed,
        d.unmeasured,
        d.stale,
        d.mentioned,
        d.human_verified,
        json_str(&d.coverage_summary)
    )
}

pub fn matrix_graph_projection_to_json(p: &MatrixGraphProjection) -> String {
    let rows: Vec<String> = p.rows.iter().map(matrix_axis_item_to_json).collect();
    let cols: Vec<String> = p.cols.iter().map(matrix_axis_item_to_json).collect();
    let cells: Vec<String> = p
        .cells
        .iter()
        .map(|(k, list)| {
            let items: Vec<String> = list.iter().map(matrix_graph_edge_to_json).collect();
            format!("{}:[{}]", json_str(k), items.join(","))
        })
        .collect();
    let edges: Vec<String> = p.edges.iter().map(matrix_graph_edge_to_json).collect();
    let warns: Vec<String> = p.warnings.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"title\":{},\"row_class\":{},\"col_class\":{},\"rows\":[{}],\"cols\":[{}],\"cells\":{{{}}},\"edges\":[{}],\"empty_meaning\":{},\"denominator\":{},\"warnings\":[{}]}}",
        json_str(&p.title),
        json_str(&p.row_class),
        json_str(&p.col_class),
        rows.join(","),
        cols.join(","),
        cells.join(","),
        edges.join(","),
        json_str(&p.empty_meaning),
        coverage_denominator_to_json(&p.denominator),
        warns.join(",")
    )
}

pub fn matrix_verify_report_to_json(r: &MatrixVerifyReport) -> String {
    let errs: Vec<String> = r.errors.iter().map(|s| json_str(s)).collect();
    let warns: Vec<String> = r.warnings.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"reversible_ok\":{},\"unique_ids_ok\":{},\"unique_anchors_ok\":{},\"paths_compatible_ok\":{},\"independent_review_ok\":{},\"all_ok\":{},\"checked_edges\":{},\"checked_anchors\":{},\"errors\":[{}],\"warnings\":[{}]}}",
        r.reversible_ok,
        r.unique_ids_ok,
        r.unique_anchors_ok,
        r.paths_compatible_ok,
        r.independent_review_ok,
        r.all_ok,
        r.checked_edges,
        r.checked_anchors,
        errs.join(","),
        warns.join(",")
    )
}

pub fn anchor_impact_report_to_json(r: &AnchorImpactReport) -> String {
    let dir: Vec<String> = r.affected_direct_ids.iter().map(|s| json_str(s)).collect();
    let der: Vec<String> = r.affected_derived_ids.iter().map(|s| json_str(s)).collect();
    let fids: Vec<String> = r.affected_fact_ids.iter().map(|n| n.to_string()).collect();
    let nodes: Vec<String> = r.affected_nodes.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"file\":{},\"anchor\":{},\"new_hash\":{},\"affected_direct_ids\":[{}],\"affected_derived_ids\":[{}],\"affected_fact_ids\":[{}],\"affected_nodes\":[{}],\"marked_stale_count\":{}}}",
        json_str(&r.file),
        json_opt_str(r.anchor.as_deref()),
        json_opt_str(r.new_hash.as_deref()),
        dir.join(","),
        der.join(","),
        fids.join(","),
        nodes.join(","),
        r.marked_stale_count
    )
}

/// Pilot Stage 0: JSON form of an anchor drift check (`POST /kb/{id}/matrix-graph/drift`).
pub fn anchor_drift_report_to_json(r: &AnchorDriftReport) -> String {
    let strs = |v: &[String]| v.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(",");
    let changed: Vec<String> = r
        .changed
        .iter()
        .map(|c| {
            format!(
                "{{\"anchor\":{},\"stored_hash\":{},\"current_hash\":{}}}",
                json_str(&c.anchor),
                json_str(&c.stored_hash),
                json_str(&c.current_hash)
            )
        })
        .collect();
    let fids: Vec<String> = r.affected_fact_ids.iter().map(|n| n.to_string()).collect();
    format!(
        "{{\"file\":{},\"checked\":{},\"unchanged\":[{}],\"changed\":[{}],\"unknown_in_kb\":[{}],\"missing_in_request\":[{}],\"affected_direct_ids\":[{}],\"affected_derived_ids\":[{}],\"affected_fact_ids\":[{}],\"marked_stale_count\":{},\"unlinked\":[{}],\"rebaselined\":[{}]}}",
        json_str(&r.file),
        r.checked,
        strs(&r.unchanged),
        changed.join(","),
        strs(&r.unknown_in_kb),
        strs(&r.missing_in_request),
        strs(&r.affected_direct_ids),
        strs(&r.affected_derived_ids),
        fids.join(","),
        r.marked_stale_count,
        strs(&r.unlinked),
        strs(&r.rebaselined)
    )
}

pub fn pairwise_cell_diff_to_json(d: &PairwiseCellDiff) -> String {
    format!(
        "{{\"cell_key\":{},\"from_label\":{},\"to_label\":{},\"relation\":{},\"left_status\":{},\"right_status\":{},\"left_observation\":{},\"right_observation\":{},\"verdict\":{},\"detail\":{}}}",
        json_str(&d.cell_key),
        json_str(&d.from_label),
        json_str(&d.to_label),
        json_str(&d.relation),
        json_opt_str(d.left_status.as_deref()),
        json_opt_str(d.right_status.as_deref()),
        json_opt_str(d.left_observation.as_deref()),
        json_opt_str(d.right_observation.as_deref()),
        json_str(d.verdict.as_str()),
        json_str(&d.detail)
    )
}

pub fn pairwise_compare_report_to_json(r: &PairwiseCompareReport) -> String {
    let diffs: Vec<String> = r.diffs.iter().map(pairwise_cell_diff_to_json).collect();
    format!(
        "{{\"left_label\":{},\"right_label\":{},\"row_class\":{},\"col_class\":{},\"left_denominator\":{},\"right_denominator\":{},\"match_count\":{},\"improved_count\":{},\"regression_count\":{},\"both_diverged_count\":{},\"unmeasured_count\":{},\"only_left_count\":{},\"only_right_count\":{},\"diffs\":[{}]}}",
        json_str(&r.left_label),
        json_str(&r.right_label),
        json_str(&r.row_class),
        json_str(&r.col_class),
        coverage_denominator_to_json(&r.left_denominator),
        coverage_denominator_to_json(&r.right_denominator),
        r.match_count,
        r.improved_count,
        r.regression_count,
        r.both_diverged_count,
        r.unmeasured_count,
        r.only_left_count,
        r.only_right_count,
        diffs.join(",")
    )
}

// =============================================================================
// Stage 11: Cryptographic Trust, Governance & 5-Level Provenance JSON
// =============================================================================

pub fn actor_record_to_json(a: &ActorRecord) -> String {
    let rev_at = a
        .revoked_at
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"actor_id\":{},\"display_name\":{},\"kind\":{},\"role\":{},\"public_key_hex\":{},\"registered_at\":{},\"revoked\":{},\"revoked_at\":{},\"revoked_reason\":{}}}",
        json_str(&a.actor_id),
        json_str(&a.display_name),
        json_str(a.kind.as_str()),
        json_str(a.role.as_str()),
        json_str(&a.public_key_hex),
        a.registered_at,
        a.revoked,
        rev_at,
        json_opt_str(a.revoked_reason.as_deref())
    )
}

pub fn parse_actor_record_json(v: &JsonValue) -> Result<ActorRecord, String> {
    let actor_id = v
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .ok_or("missing actor_id")?
        .to_string();
    let display_name = v
        .get("display_name")
        .and_then(JsonValue::as_str)
        .unwrap_or(&actor_id)
        .to_string();
    let kind = v
        .get("kind")
        .and_then(JsonValue::as_str)
        .and_then(ActorKind::parse)
        .ok_or("invalid actor kind")?;
    let role = v
        .get("role")
        .and_then(JsonValue::as_str)
        .and_then(TrustRole::parse)
        .ok_or("invalid actor role")?;
    let public_key_hex = v
        .get("public_key_hex")
        .and_then(JsonValue::as_str)
        .ok_or("missing public_key_hex")?
        .to_string();
    Ok(ActorRecord {
        actor_id,
        display_name,
        kind,
        role,
        public_key_hex,
        registered_at: v
            .get("registered_at")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        revoked: v
            .get("revoked")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        revoked_at: v.get("revoked_at").and_then(JsonValue::as_u64),
        revoked_reason: v
            .get("revoked_reason")
            .and_then(JsonValue::as_str)
            .map(String::from),
    })
}

pub fn appeal_record_to_json(a: &AppealRecord) -> String {
    let res_at = a
        .resolved_at
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"appeal_id\":{},\"appellant_id\":{},\"rationale\":{},\"filed_at\":{},\"appellant_signature_hex\":{},\"outcome\":{},\"resolver_id\":{},\"resolution_note\":{},\"resolved_at\":{},\"resolver_signature_hex\":{}}}",
        json_str(&a.appeal_id),
        json_str(&a.appellant_id),
        json_str(&a.rationale),
        a.filed_at,
        json_str(&a.appellant_signature_hex),
        json_str(a.outcome.as_str()),
        json_opt_str(a.resolver_id.as_deref()),
        json_opt_str(a.resolution_note.as_deref()),
        res_at,
        json_opt_str(a.resolver_signature_hex.as_deref())
    )
}

pub fn parse_appeal_record_json(v: &JsonValue) -> Result<AppealRecord, String> {
    Ok(AppealRecord {
        appeal_id: v
            .get("appeal_id")
            .and_then(JsonValue::as_str)
            .ok_or("missing appeal_id")?
            .to_string(),
        appellant_id: v
            .get("appellant_id")
            .and_then(JsonValue::as_str)
            .ok_or("missing appellant_id")?
            .to_string(),
        rationale: v
            .get("rationale")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        filed_at: v.get("filed_at").and_then(JsonValue::as_u64).unwrap_or(0),
        appellant_signature_hex: v
            .get("appellant_signature_hex")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        outcome: v
            .get("outcome")
            .and_then(JsonValue::as_str)
            .and_then(AppealOutcome::parse)
            .unwrap_or(AppealOutcome::Pending),
        resolver_id: v
            .get("resolver_id")
            .and_then(JsonValue::as_str)
            .map(String::from),
        resolution_note: v
            .get("resolution_note")
            .and_then(JsonValue::as_str)
            .map(String::from),
        resolved_at: v.get("resolved_at").and_then(JsonValue::as_u64),
        resolver_signature_hex: v
            .get("resolver_signature_hex")
            .and_then(JsonValue::as_str)
            .map(String::from),
    })
}

pub fn parse_source_anchor_json(v: &JsonValue) -> Result<SourceAnchor, String> {
    let file = v
        .get("file")
        .and_then(JsonValue::as_str)
        .ok_or("missing anchor file")?
        .to_string();
    let anchor = v
        .get("anchor")
        .and_then(JsonValue::as_str)
        .ok_or("missing anchor text")?
        .to_string();
    Ok(SourceAnchor {
        file,
        anchor,
        version: v
            .get("version")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        content_hash: v
            .get("content_hash")
            .and_then(JsonValue::as_str)
            .map(String::from),
        note: v.get("note").and_then(JsonValue::as_str).map(String::from),
    })
}

pub fn governance_proposal_to_json(p: &GovernanceProposal) -> String {
    let anchors: Vec<String> = p.source_anchors.iter().map(source_anchor_to_json).collect();
    let fids: Vec<String> = p
        .applied_fact_ids
        .iter()
        .map(|f| f.get().to_string())
        .collect();
    let appeals: Vec<String> = p.appeals.iter().map(appeal_record_to_json).collect();
    let rev_at = p
        .reviewed_at
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_string());
    let prior = p.prior_status_before_appeal.map(ProposalStatus::as_str);
    format!(
        "{{\"id\":{},\"title\":{},\"ddl\":{},\"rationale\":{},\"source_anchors\":[{}],\"author_id\":{},\"author_kind\":{},\"status\":{},\"prior_status_before_appeal\":{},\"created_at\":{},\"author_signature_hex\":{},\"reviewer_id\":{},\"review_note\":{},\"reviewed_at\":{},\"review_signature_hex\":{},\"applied_fact_ids\":[{}],\"applied_tx_hash\":{},\"appeals\":[{}]}}",
        json_str(&p.id),
        json_str(&p.title),
        json_str(&p.ddl),
        json_str(&p.rationale),
        anchors.join(","),
        json_str(&p.author_id),
        json_str(p.author_kind.as_str()),
        json_str(p.status.as_str()),
        json_opt_str(prior),
        p.created_at,
        json_str(&p.author_signature_hex),
        json_opt_str(p.reviewer_id.as_deref()),
        json_opt_str(p.review_note.as_deref()),
        rev_at,
        json_opt_str(p.review_signature_hex.as_deref()),
        fids.join(","),
        json_opt_str(p.applied_tx_hash.as_deref()),
        appeals.join(",")
    )
}

pub fn parse_governance_proposal_json(v: &JsonValue) -> Result<GovernanceProposal, String> {
    let anchors = v
        .get("source_anchors")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| parse_source_anchor_json(x).ok())
                .collect()
        })
        .unwrap_or_default();
    let applied_fact_ids = v
        .get("applied_fact_ids")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_u64)
                .filter_map(FactId::new)
                .collect()
        })
        .unwrap_or_default();
    let appeals = v
        .get("appeals")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| parse_appeal_record_json(x).ok())
                .collect()
        })
        .unwrap_or_default();
    Ok(GovernanceProposal {
        id: v
            .get("id")
            .and_then(JsonValue::as_str)
            .ok_or("missing proposal id")?
            .to_string(),
        title: v
            .get("title")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        ddl: v
            .get("ddl")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        rationale: v
            .get("rationale")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        source_anchors: anchors,
        author_id: v
            .get("author_id")
            .and_then(JsonValue::as_str)
            .ok_or("missing author_id")?
            .to_string(),
        author_kind: v
            .get("author_kind")
            .and_then(JsonValue::as_str)
            .and_then(ActorKind::parse)
            .unwrap_or(ActorKind::Human),
        status: v
            .get("status")
            .and_then(JsonValue::as_str)
            .and_then(ProposalStatus::parse)
            .unwrap_or(ProposalStatus::Draft),
        prior_status_before_appeal: v
            .get("prior_status_before_appeal")
            .and_then(JsonValue::as_str)
            .and_then(ProposalStatus::parse),
        created_at: v.get("created_at").and_then(JsonValue::as_u64).unwrap_or(0),
        author_signature_hex: v
            .get("author_signature_hex")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        reviewer_id: v
            .get("reviewer_id")
            .and_then(JsonValue::as_str)
            .map(String::from),
        review_note: v
            .get("review_note")
            .and_then(JsonValue::as_str)
            .map(String::from),
        reviewed_at: v.get("reviewed_at").and_then(JsonValue::as_u64),
        review_signature_hex: v
            .get("review_signature_hex")
            .and_then(JsonValue::as_str)
            .map(String::from),
        applied_fact_ids,
        applied_tx_hash: v
            .get("applied_tx_hash")
            .and_then(JsonValue::as_str)
            .map(String::from),
        appeals,
    })
}

pub fn signed_trust_event_to_json(e: &SignedTrustEvent) -> String {
    format!(
        "{{\"seq\":{},\"timestamp\":{},\"action\":{},\"actor_id\":{},\"actor_kind\":{},\"proposal_id\":{},\"summary\":{},\"payload_hash\":{},\"prev_hash\":{},\"event_hash\":{},\"public_key_hex\":{},\"signature_hex\":{}}}",
        e.seq,
        e.timestamp,
        json_str(&e.action),
        json_str(&e.actor_id),
        json_str(e.actor_kind.as_str()),
        json_opt_str(e.proposal_id.as_deref()),
        json_str(&e.summary),
        json_str(&e.payload_hash),
        json_str(&e.prev_hash),
        json_str(&e.event_hash),
        json_str(&e.public_key_hex),
        json_str(&e.signature_hex)
    )
}

pub fn parse_signed_trust_event_json(v: &JsonValue) -> Result<SignedTrustEvent, String> {
    Ok(SignedTrustEvent {
        seq: v
            .get("seq")
            .and_then(JsonValue::as_u64)
            .ok_or("missing seq")?,
        timestamp: v.get("timestamp").and_then(JsonValue::as_u64).unwrap_or(0),
        action: v
            .get("action")
            .and_then(JsonValue::as_str)
            .ok_or("missing action")?
            .to_string(),
        actor_id: v
            .get("actor_id")
            .and_then(JsonValue::as_str)
            .ok_or("missing actor_id")?
            .to_string(),
        actor_kind: v
            .get("actor_kind")
            .and_then(JsonValue::as_str)
            .and_then(ActorKind::parse)
            .unwrap_or(ActorKind::Human),
        proposal_id: v
            .get("proposal_id")
            .and_then(JsonValue::as_str)
            .map(String::from),
        summary: v
            .get("summary")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        payload_hash: v
            .get("payload_hash")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        prev_hash: v
            .get("prev_hash")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        event_hash: v
            .get("event_hash")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        public_key_hex: v
            .get("public_key_hex")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        signature_hex: v
            .get("signature_hex")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

pub fn trust_store_to_json(s: &TrustStore) -> String {
    let actors: Vec<String> = s.actors.values().map(actor_record_to_json).collect();
    let props: Vec<String> = s
        .proposals
        .values()
        .map(governance_proposal_to_json)
        .collect();
    let ledger: Vec<String> = s.ledger.iter().map(signed_trust_event_to_json).collect();
    format!(
        "{{\"version\":1,\"next_proposal_seq\":{},\"next_appeal_seq\":{},\"actors\":[{}],\"proposals\":[{}],\"ledger\":[{}]}}",
        s.next_proposal_seq,
        s.next_appeal_seq,
        actors.join(","),
        props.join(","),
        ledger.join(",")
    )
}

pub fn parse_trust_store_json(v: &JsonValue) -> Result<TrustStore, String> {
    let mut store = TrustStore {
        next_proposal_seq: v
            .get("next_proposal_seq")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        next_appeal_seq: v
            .get("next_appeal_seq")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        ..TrustStore::default()
    };
    if let Some(arr) = v.get("actors").and_then(JsonValue::as_array) {
        for item in arr {
            let rec = parse_actor_record_json(item)?;
            store.actors.insert(rec.actor_id.clone(), rec);
        }
    }
    if let Some(arr) = v.get("proposals").and_then(JsonValue::as_array) {
        for item in arr {
            let prop = parse_governance_proposal_json(item)?;
            store.proposals.insert(prop.id.clone(), prop);
        }
    }
    if let Some(arr) = v.get("ledger").and_then(JsonValue::as_array) {
        for item in arr {
            store.ledger.push(parse_signed_trust_event_json(item)?);
        }
    }
    store.rebuild_indexes();
    Ok(store)
}

pub fn invalid_trust_event_to_json(e: &InvalidTrustEvent) -> String {
    format!(
        "{{\"seq\":{},\"action\":{},\"actor_id\":{},\"reason\":{}}}",
        e.seq,
        json_str(&e.action),
        json_str(&e.actor_id),
        json_str(&e.reason)
    )
}

pub fn trust_verification_report_to_json(r: &TrustVerificationReport) -> String {
    let inv: Vec<String> = r
        .invalid_events
        .iter()
        .map(invalid_trust_event_to_json)
        .collect();
    format!(
        "{{\"valid\":{},\"checked_events\":{},\"valid_signatures\":{},\"invalid_events\":[{}],\"head_hash\":{},\"actors_count\":{},\"proposals_count\":{}}}",
        r.valid,
        r.checked_events,
        r.valid_signatures,
        inv.join(","),
        json_str(&r.head_hash),
        r.actors_count,
        r.proposals_count
    )
}

pub fn executive_projection_to_json(e: &ExecutiveProjection) -> String {
    let recs: Vec<String> = e.recommendations.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"headline\":{},\"summary\":{},\"verdict\":{},\"confidence_score\":{:.4},\"escalation_decision\":{},\"signed_by_human_guardian\":{},\"has_active_appeal\":{},\"recommendations\":[{}]}}",
        json_str(&e.headline),
        json_str(&e.summary),
        json_str(&e.verdict),
        e.confidence_score,
        json_str(&e.escalation_decision),
        e.signed_by_human_guardian,
        e.has_active_appeal,
        recs.join(",")
    )
}

pub fn governance_lineage_to_json(g: &GovernanceLineage) -> String {
    format!(
        "{{\"proposal_id\":{},\"title\":{},\"status\":{},\"author_id\":{},\"author_kind\":{},\"reviewer_id\":{},\"review_note\":{},\"appeals_count\":{},\"active_appeal\":{},\"contested\":{}}}",
        json_str(&g.proposal_id),
        json_str(&g.title),
        json_str(&g.status),
        json_str(&g.author_id),
        json_str(&g.author_kind),
        json_opt_str(g.reviewer_id.as_deref()),
        json_opt_str(g.review_note.as_deref()),
        g.appeals_count,
        g.active_appeal,
        g.contested
    )
}

pub fn manager_projection_to_json(m: &ManagerProjection) -> String {
    let rej: Vec<String> = m
        .rejected_alternatives
        .iter()
        .map(|s| json_str(s))
        .collect();
    let fixes: Vec<String> = m
        .counterfactual_fixes
        .iter()
        .map(why_not_suggestion_to_json)
        .collect();
    let gov = m
        .governance
        .as_ref()
        .map(governance_lineage_to_json)
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"root_trigger\":{},\"derived_by_rule\":{},\"failed_rule\":{},\"failed_contract\":{},\"rollback_reason\":{},\"rejected_alternatives\":[{}],\"counterfactual_fixes\":[{}],\"governance\":{},\"operational_summary\":{}}}",
        json_opt_str(m.root_trigger.as_deref()),
        json_opt_str(m.derived_by_rule.as_deref()),
        json_opt_str(m.failed_rule.as_deref()),
        json_opt_str(m.failed_contract.as_deref()),
        json_opt_str(m.rollback_reason.as_deref()),
        rej.join(","),
        fixes.join(","),
        gov,
        json_str(&m.operational_summary)
    )
}

pub fn analyst_projection_to_json(a: &AnalystProjection) -> String {
    let temp = a
        .temporal
        .as_ref()
        .map(temporal_meta_to_json)
        .unwrap_or_else(|| "null".to_string());
    let trees: Vec<String> = a.derivation_trees.iter().map(derivation_to_json).collect();
    let rows: Vec<String> = a.matched_rows.iter().map(|s| json_str(s)).collect();
    let trace: Vec<String> = a.execution_trace.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"confidence_score\":{:.4},\"ci_low\":{:.4},\"ci_high\":{:.4},\"confidence_factors\":{},\"confidence_source\":{},\"temporal\":{},\"derivation_trees\":[{}],\"matched_rows\":[{}],\"execution_trace\":[{}]}}",
        a.confidence_score,
        a.ci_low,
        a.ci_high,
        confidence_factors_to_json(&a.confidence_factors),
        json_opt_str(a.confidence_source.as_deref()),
        temp,
        trees.join(","),
        rows.join(","),
        trace.join(",")
    )
}

pub fn evidence_fact_item_to_json(f: &EvidenceFactItem) -> String {
    format!(
        "{{\"fact_id\":{},\"relation\":{},\"fact_text\":{},\"epistemic_status\":{},\"is_applicable_claim\":{},\"proposal_id\":{}}}",
        f.fact_id,
        json_str(&f.relation),
        json_str(&f.fact_text),
        json_str(&f.epistemic_status),
        f.is_applicable_claim,
        json_opt_str(f.proposal_id.as_deref())
    )
}

pub fn evidence_projection_to_json(e: &EvidenceProjection) -> String {
    let facts: Vec<String> = e
        .supporting_facts
        .iter()
        .map(evidence_fact_item_to_json)
        .collect();
    let anchors: Vec<String> = e.source_anchors.iter().map(source_anchor_to_json).collect();
    let rats: Vec<String> = e.review_rationales.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"supporting_facts\":[{}],\"source_anchors\":[{}],\"epistemic_warning\":{},\"review_rationales\":[{}]}}",
        facts.join(","),
        anchors.join(","),
        json_opt_str(e.epistemic_warning.as_deref()),
        rats.join(",")
    )
}

pub fn auditor_projection_to_json(a: &AuditorProjection) -> String {
    let fdig: Vec<String> = a
        .supporting_fact_digests
        .iter()
        .map(|s| json_str(s))
        .collect();
    let evs: Vec<String> = a
        .related_trust_events
        .iter()
        .map(signed_trust_event_to_json)
        .collect();
    format!(
        "{{\"bundle_version\":{},\"target_kind\":{},\"target_summary\":{},\"verdict\":{},\"tx_hash\":{},\"trust_ledger_head_hash\":{},\"trust_ledger_valid\":{},\"checked_signatures\":{},\"ed25519_all_valid\":{},\"supporting_fact_digests\":[{}],\"related_trust_events\":[{}],\"bundle_sha256\":{},\"bundle_signer_id\":{},\"bundle_signer_pubkey_hex\":{},\"bundle_signature_hex\":{},\"markdown_report\":{}}}",
        json_str(&a.bundle_version),
        json_str(&a.target_kind),
        json_str(&a.target_summary),
        json_str(&a.verdict),
        json_opt_str(a.tx_hash.as_deref()),
        json_str(&a.trust_ledger_head_hash),
        a.trust_ledger_valid,
        a.checked_signatures,
        a.ed25519_all_valid,
        fdig.join(","),
        evs.join(","),
        json_str(&a.bundle_sha256),
        json_opt_str(a.bundle_signer_id.as_deref()),
        json_opt_str(a.bundle_signer_pubkey_hex.as_deref()),
        json_opt_str(a.bundle_signature_hex.as_deref()),
        json_str(&a.markdown_report)
    )
}

pub fn provenance_levels_report_to_json(r: &ProvenanceLevelsReport) -> String {
    let exec = r
        .executive
        .as_ref()
        .map(executive_projection_to_json)
        .unwrap_or_else(|| "null".to_string());
    let mgr = r
        .manager
        .as_ref()
        .map(manager_projection_to_json)
        .unwrap_or_else(|| "null".to_string());
    let ana = r
        .analyst
        .as_ref()
        .map(analyst_projection_to_json)
        .unwrap_or_else(|| "null".to_string());
    let evi = r
        .evidence
        .as_ref()
        .map(evidence_projection_to_json)
        .unwrap_or_else(|| "null".to_string());
    let aud = r
        .auditor
        .as_ref()
        .map(auditor_projection_to_json)
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"target_kind\":{},\"target_summary\":{},\"locale\":{},\"verdict\":{},\"executive\":{},\"manager\":{},\"analyst\":{},\"evidence\":{},\"auditor\":{}}}",
        json_str(&r.target_kind),
        json_str(&r.target_summary),
        json_str(&r.locale),
        json_str(&r.verdict),
        exec,
        mgr,
        ana,
        evi,
        aud
    )
}

pub fn auditor_bundle_check_to_json(c: &AuditorBundleCheck) -> String {
    let sig_valid = match c.bundle_signature_valid {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    };
    let errs: Vec<String> = c.errors.iter().map(|s| json_str(s)).collect();
    format!(
        "{{\"valid\":{},\"bundle_sha256_valid\":{},\"bundle_signature_present\":{},\"bundle_signature_valid\":{},\"checked_events\":{},\"valid_event_signatures\":{},\"errors\":[{}]}}",
        c.valid,
        c.bundle_sha256_valid,
        c.bundle_signature_present,
        sig_valid,
        c.checked_events,
        c.valid_event_signatures,
        errs.join(",")
    )
}

// =============================================================================
// Stage 12: 4-Beat AI2DTab Dialog (`L1 -> L2 -> L3 -> L4`) JSON
// =============================================================================

pub fn stream_message_to_json(m: &StreamMessage) -> String {
    let tags: Vec<String> = m.tags.iter().map(|t| json_str(t)).collect();
    format!(
        "{{\"id\":{},\"speaker\":{},\"actor_id\":{},\"text\":{},\"timestamp\":{},\"source_query\":{},\"tags\":[{}]}}",
        json_str(&m.id),
        json_str(m.speaker.as_str()),
        json_str(&m.actor_id),
        json_str(&m.text),
        m.timestamp,
        json_opt_str(m.source_query.as_deref()),
        tags.join(",")
    )
}

pub fn parse_stream_message_json(v: &JsonValue) -> Result<StreamMessage, String> {
    let tags = v
        .get("tags")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    Ok(StreamMessage {
        id: v
            .get("id")
            .and_then(JsonValue::as_str)
            .ok_or("missing message id")?
            .to_string(),
        speaker: v
            .get("speaker")
            .and_then(JsonValue::as_str)
            .and_then(ActorKind::parse)
            .unwrap_or(ActorKind::Human),
        actor_id: v
            .get("actor_id")
            .and_then(JsonValue::as_str)
            .unwrap_or("anonymous")
            .to_string(),
        text: v
            .get("text")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        timestamp: v.get("timestamp").and_then(JsonValue::as_u64).unwrap_or(0),
        source_query: v
            .get("source_query")
            .and_then(JsonValue::as_str)
            .map(String::from),
        tags,
    })
}

pub fn draft_cell_to_json(c: &DraftCell) -> String {
    let l1s: Vec<String> = c.source_l1_ids.iter().map(|s| json_str(s)).collect();
    let fids: Vec<String> = c
        .applied_fact_ids
        .iter()
        .map(|f| f.get().to_string())
        .collect();
    format!(
        "{{\"cell_id\":{},\"row_label\":{},\"col_label\":{},\"title\":{},\"candidate_ddl\":{},\"note\":{},\"source_l1_ids\":[{}],\"author_id\":{},\"author_kind\":{},\"status\":{},\"score_10\":{:.1},\"dry_run_ok\":{},\"dry_run_error\":{},\"linked_proposal_id\":{},\"applied_fact_ids\":[{}],\"created_at\":{}}}",
        json_str(&c.cell_id),
        json_str(&c.row_label),
        json_str(&c.col_label),
        json_str(&c.title),
        json_str(&c.candidate_ddl),
        json_str(&c.note),
        l1s.join(","),
        json_str(&c.author_id),
        json_str(c.author_kind.as_str()),
        json_str(c.status.as_str()),
        c.score_10,
        c.dry_run_ok,
        json_opt_str(c.dry_run_error.as_deref()),
        json_opt_str(c.linked_proposal_id.as_deref()),
        fids.join(","),
        c.created_at
    )
}

pub fn parse_draft_cell_json(v: &JsonValue) -> Result<DraftCell, String> {
    let source_l1_ids = v
        .get("source_l1_ids")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let applied_fact_ids = v
        .get("applied_fact_ids")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_u64)
                .filter_map(FactId::new)
                .collect()
        })
        .unwrap_or_default();
    Ok(DraftCell {
        cell_id: v
            .get("cell_id")
            .and_then(JsonValue::as_str)
            .ok_or("missing cell_id")?
            .to_string(),
        row_label: v
            .get("row_label")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        col_label: v
            .get("col_label")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        title: v
            .get("title")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        candidate_ddl: v
            .get("candidate_ddl")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        note: v
            .get("note")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        source_l1_ids,
        author_id: v
            .get("author_id")
            .and_then(JsonValue::as_str)
            .unwrap_or("ai_extractor")
            .to_string(),
        author_kind: v
            .get("author_kind")
            .and_then(JsonValue::as_str)
            .and_then(ActorKind::parse)
            .unwrap_or(ActorKind::Machine),
        status: v
            .get("status")
            .and_then(JsonValue::as_str)
            .and_then(DraftCellStatus::parse)
            .unwrap_or(DraftCellStatus::Planted),
        score_10: v.get("score_10").and_then(JsonValue::as_f64).unwrap_or(0.0),
        dry_run_ok: v
            .get("dry_run_ok")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        dry_run_error: v
            .get("dry_run_error")
            .and_then(JsonValue::as_str)
            .map(String::from),
        linked_proposal_id: v
            .get("linked_proposal_id")
            .and_then(JsonValue::as_str)
            .map(String::from),
        applied_fact_ids,
        created_at: v.get("created_at").and_then(JsonValue::as_u64).unwrap_or(0),
    })
}

pub fn action_log_entry_to_json(a: &ActionLogEntry) -> String {
    format!(
        "{{\"action_id\":{},\"kind\":{},\"expr\":{},\"ok\":{},\"summary\":{},\"output_preview\":{},\"timestamp\":{}}}",
        json_str(&a.action_id),
        json_str(&a.kind),
        json_str(&a.expr),
        a.ok,
        json_str(&a.summary),
        json_str(&a.output_preview),
        a.timestamp
    )
}

pub fn parse_action_log_entry_json(v: &JsonValue) -> Result<ActionLogEntry, String> {
    Ok(ActionLogEntry {
        action_id: v
            .get("action_id")
            .and_then(JsonValue::as_str)
            .ok_or("missing action_id")?
            .to_string(),
        kind: v
            .get("kind")
            .and_then(JsonValue::as_str)
            .unwrap_or("query")
            .to_string(),
        expr: v
            .get("expr")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        ok: v.get("ok").and_then(JsonValue::as_bool).unwrap_or(true),
        summary: v
            .get("summary")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        output_preview: v
            .get("output_preview")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        timestamp: v.get("timestamp").and_then(JsonValue::as_u64).unwrap_or(0),
    })
}

pub fn dialog4_state_to_json(s: &Dialog4State) -> String {
    let stream: Vec<String> = s.stream.iter().map(stream_message_to_json).collect();
    let cells: Vec<String> = s.cells.values().map(draft_cell_to_json).collect();
    let actions: Vec<String> = s.actions.iter().map(action_log_entry_to_json).collect();
    let rows: Vec<String> = s.rows().iter().map(|r| json_str(r)).collect();
    let cols: Vec<String> = s.cols().iter().map(|c| json_str(c)).collect();
    format!(
        "{{\"version\":1,\"rows\":[{}],\"cols\":[{}],\"avg_score_10\":{:.1},\"next_msg_seq\":{},\"next_cell_seq\":{},\"next_action_seq\":{},\"stream\":[{}],\"cells\":[{}],\"actions\":[{}]}}",
        rows.join(","),
        cols.join(","),
        s.avg_score_10(),
        s.next_msg_seq,
        s.next_cell_seq,
        s.next_action_seq,
        stream.join(","),
        cells.join(","),
        actions.join(",")
    )
}

pub fn parse_dialog4_state_json(v: &JsonValue) -> Result<Dialog4State, String> {
    let mut state = Dialog4State {
        next_msg_seq: v
            .get("next_msg_seq")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        next_cell_seq: v
            .get("next_cell_seq")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        next_action_seq: v
            .get("next_action_seq")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        ..Dialog4State::default()
    };
    if let Some(arr) = v.get("stream").and_then(JsonValue::as_array) {
        for item in arr {
            state.stream.push(parse_stream_message_json(item)?);
        }
    }
    if let Some(arr) = v.get("cells").and_then(JsonValue::as_array) {
        for item in arr {
            let cell = parse_draft_cell_json(item)?;
            state.cells.insert(cell.cell_id.clone(), cell);
        }
    }
    if let Some(arr) = v.get("actions").and_then(JsonValue::as_array) {
        for item in arr {
            state.actions.push(parse_action_log_entry_json(item)?);
        }
    }
    state.rebuild_counters();
    Ok(state)
}

pub fn dialog4_command_result_to_json(r: &Dialog4CommandResult) -> String {
    let lines: Vec<String> = r.output_lines.iter().map(|l| json_str(l)).collect();
    let cnt = r
        .count_value
        .map(|n| n.to_string())
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"command\":{},\"verb\":{},\"ok\":{},\"summary\":{},\"output_lines\":[{}],\"created_message_id\":{},\"affected_cell_id\":{},\"linked_proposal_id\":{},\"action_id\":{},\"count_value\":{}}}",
        json_str(&r.command),
        json_str(&r.verb),
        r.ok,
        json_str(&r.summary),
        lines.join(","),
        json_opt_str(r.created_message_id.as_deref()),
        json_opt_str(r.affected_cell_id.as_deref()),
        json_opt_str(r.linked_proposal_id.as_deref()),
        json_opt_str(r.action_id.as_deref()),
        cnt
    )
}

pub fn distill_report_to_json(r: &DistillReport) -> String {
    let cells: Vec<String> = r.planted_cells.iter().map(draft_cell_to_json).collect();
    let notes: Vec<String> = r.notes.iter().map(|n| json_str(n)).collect();
    format!(
        "{{\"scanned_messages\":{},\"planted_count\":{},\"planted_cells\":[{}],\"notes\":[{}]}}",
        r.scanned_messages,
        r.planted_cells.len(),
        cells.join(","),
        notes.join(",")
    )
}

// =============================================================================
// Stage 13: Visual Dataflow Rule/VR Builder & Living Documentation JSON
// =============================================================================

pub fn dataflow_node_to_json(n: &DataflowNode) -> String {
    let args: Vec<String> = n.args.iter().map(|a| json_str(a)).collect();
    let roles: Vec<String> = n
        .arg_roles
        .iter()
        .map(|r| json_opt_str(r.as_deref()))
        .collect();
    format!(
        "{{\"id\":{},\"lane\":{},\"quantifier\":{},\"relation\":{},\"args\":[{}],\"arg_roles\":[{}],\"x\":{},\"y\":{}}}",
        json_str(&n.id),
        json_str(&n.lane.to_lane_string()),
        json_str(quantifier_to_str(n.quantifier)),
        json_str(&n.relation),
        args.join(","),
        roles.join(","),
        json_f64(n.x),
        json_f64(n.y)
    )
}

pub fn dataflow_edge_to_json(e: &DataflowEdge) -> String {
    format!(
        "{{\"id\":{},\"from_node\":{},\"to_node\":{},\"kind\":{},\"label\":{}}}",
        json_str(&e.id),
        json_str(&e.from_node),
        json_str(&e.to_node),
        json_str(e.kind.as_str()),
        json_str(&e.label)
    )
}

pub fn dataflow_graph_to_json(g: &DataflowGraph) -> String {
    let head_args: Vec<String> = g.head_args.iter().map(|a| json_str(a)).collect();
    let nodes: Vec<String> = g.nodes.iter().map(dataflow_node_to_json).collect();
    let edges: Vec<String> = g.edges.iter().map(dataflow_edge_to_json).collect();
    format!(
        "{{\"kind\":{},\"name\":{},\"priority\":{},\"enabled\":{},\"head_args\":[{}],\"nodes\":[{}],\"edges\":[{}],\"canonical_ddl\":{},\"narrative_ru\":{},\"narrative_en\":{},\"mermaid_flowchart\":{}}}",
        json_str(g.kind.as_str()),
        json_str(&g.name),
        g.priority,
        g.enabled,
        head_args.join(","),
        nodes.join(","),
        edges.join(","),
        json_str(&g.canonical_ddl),
        json_str(&g.narrative_ru),
        json_str(&g.narrative_en),
        json_str(&g.mermaid_flowchart)
    )
}

pub fn parse_dataflow_graph_json(v: &JsonValue) -> Result<DataflowGraph, String> {
    let kind = v
        .get("kind")
        .and_then(JsonValue::as_str)
        .and_then(DataflowKind::parse)
        .unwrap_or(DataflowKind::Rule);
    let name = v
        .get("name")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("DataflowGraph missing non-empty 'name'")?
        .to_string();
    let priority = v.get("priority").and_then(JsonValue::as_i64).unwrap_or(0) as i32;
    let enabled = v
        .get("enabled")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let head_args: Vec<String> = v
        .get("head_args")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let mut nodes = Vec::new();
    if let Some(arr) = v.get("nodes").and_then(JsonValue::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let id = item
                .get("id")
                .and_then(JsonValue::as_str)
                .map(String::from)
                .unwrap_or_else(|| format!("n{}", idx + 1));
            let lane_raw = item
                .get("lane")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| format!("node '{id}' missing 'lane'"))?;
            let lane = DataflowLane::parse(lane_raw)
                .ok_or_else(|| format!("node '{id}' has unknown lane '{lane_raw}'"))?;
            let quantifier = item
                .get("quantifier")
                .and_then(JsonValue::as_str)
                .map(parse_quantifier)
                .unwrap_or(crate::ddl::ast::Quantifier::None);
            let relation = item
                .get("relation")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("node '{id}' missing 'relation'"))?
                .to_string();
            let args: Vec<String> = item
                .get("args")
                .and_then(JsonValue::as_array)
                .map(|a| {
                    a.iter()
                        .map(|x| match x {
                            JsonValue::String(s) => s.clone(),
                            JsonValue::Number(n) => {
                                if n.fract() == 0.0 {
                                    format!("{}", *n as i64)
                                } else {
                                    format!("{n}")
                                }
                            }
                            JsonValue::Bool(b) => b.to_string(),
                            _ => "_".to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let arg_roles: Vec<Option<String>> = item
                .get("arg_roles")
                .and_then(JsonValue::as_array)
                .map(|a| a.iter().map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let x = item.get("x").and_then(JsonValue::as_f64).unwrap_or(40.0);
            let y = item
                .get("y")
                .and_then(JsonValue::as_f64)
                .unwrap_or(40.0 + (idx as f64) * 76.0);
            nodes.push(DataflowNode {
                id,
                lane,
                quantifier,
                relation,
                args,
                arg_roles,
                x,
                y,
            });
        }
    }

    let mut edges = Vec::new();
    if let Some(arr) = v.get("edges").and_then(JsonValue::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            if let (Some(from_node), Some(to_node)) = (
                item.get("from_node").and_then(JsonValue::as_str),
                item.get("to_node").and_then(JsonValue::as_str),
            ) {
                edges.push(DataflowEdge {
                    id: item
                        .get("id")
                        .and_then(JsonValue::as_str)
                        .map(String::from)
                        .unwrap_or_else(|| format!("e{}", idx + 1)),
                    from_node: from_node.to_string(),
                    to_node: to_node.to_string(),
                    kind: item
                        .get("kind")
                        .and_then(JsonValue::as_str)
                        .and_then(DataflowEdgeKind::parse)
                        .unwrap_or(DataflowEdgeKind::Sequence),
                    label: item
                        .get("label")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string(),
                });
            }
        }
    }

    Ok(DataflowGraph {
        kind,
        name,
        priority,
        enabled,
        head_args,
        nodes,
        edges,
        canonical_ddl: v
            .get("canonical_ddl")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        narrative_ru: v
            .get("narrative_ru")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        narrative_en: v
            .get("narrative_en")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
        mermaid_flowchart: v
            .get("mermaid_flowchart")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

pub fn dataflow_preview_to_json(r: &DataflowPreviewReport) -> String {
    let warns: Vec<String> = r.analysis_warnings.iter().map(|w| json_str(w)).collect();
    let trace: Vec<String> = r.trace.iter().map(|t| json_str(t)).collect();
    format!(
        "{{\"compiled_ddl\":{},\"valid\":{},\"parse_error\":{},\"analysis_warnings\":[{}],\"trigger_expr\":{},\"committed\":{},\"steps\":{},\"trace\":[{}],\"trigger_error\":{}}}",
        json_str(&r.compiled_ddl),
        r.valid,
        json_opt_str(r.parse_error.as_deref()),
        warns.join(","),
        json_opt_str(r.trigger_expr.as_deref()),
        json_opt_bool(r.committed),
        r.steps,
        trace.join(","),
        json_opt_str(r.trigger_error.as_deref())
    )
}

pub fn living_doc_report_to_json(r: &LivingDocReport) -> String {
    format!(
        "{{\"title\":{},\"locale\":{},\"generated_at\":{},\"classes_count\":{},\"links_count\":{},\"facts_count\":{},\"rules_count\":{},\"associations_count\":{},\"tests_passed\":{},\"tests_total\":{},\"stratified\":{},\"trust_valid\":{},\"trust_signatures\":{},\"doc_sha256\":{},\"signer_id\":{},\"signer_pubkey_hex\":{},\"signature_hex\":{},\"markdown\":{},\"html\":{}}}",
        json_str(&r.title),
        json_str(&r.locale),
        r.generated_at,
        r.classes_count,
        r.links_count,
        r.facts_count,
        r.rules_count,
        r.associations_count,
        r.tests_passed,
        r.tests_total,
        r.stratified,
        r.trust_valid,
        r.trust_signatures,
        json_str(&r.doc_sha256),
        json_opt_str(r.signer_id.as_deref()),
        json_opt_str(r.signer_pubkey_hex.as_deref()),
        json_opt_str(r.signature_hex.as_deref()),
        json_str(&r.markdown),
        json_str(&r.html)
    )
}
