use crate::ddl::LoadReport;
use crate::graph::{GraphEdge, GraphNode, GraphPayload};
use crate::ids::Value;
use crate::nav::{AspectSummary, NavVirtualTuple};
use crate::rules::TxReport;
use crate::schema::{AssociationDef, ClassDef, FactRecord, LinkDef, RuleDef};
use crate::storage::{Network, NetworkStats};
use crate::tx::TxTraceEvent;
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
        "{{\"id\":{},\"name\":{},\"lhs_count\":{},\"alternatives_count\":{},\"is_nucleo\":{}}}",
        r.id.get(),
        json_str(&r.name),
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
