//! Neuro-Symbolic Embeddings (`EMBED` / `COSINE`), Hybrid Semantic Search,
//! and Schema-Aware Verified NL→DDL Rule Compiler (`B-3`, `C3`, `C8`, `B-19`).

use crate::analysis::AnalysisReport;
use crate::ddl::ast::FactAst;
use crate::ddl::{load_ddl, parse_ddl, parse_query_atom, resolve_fact_args};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{LinkType, ObjectId, Value};
use crate::storage::Network;
use crate::vr::QueryOptions;
use std::collections::HashMap;

pub const LOCAL_EMBED_DIM: usize = 64;

/// Stored vector embedding attached to an `ObjectId` (either local deterministic or external model).
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddingRecord {
    pub object_id: ObjectId,
    pub model: String,
    pub vector: Vec<f32>,
}

/// One ranked hybrid semantic-search hit returned by `Network::semantic_nearest`.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticHit {
    pub object_id: u64,
    pub name: String,
    pub class_name: String,
    pub similarity: f64,
    pub model: String,
    pub snippet: String,
}

/// Positive or negative verification example supplied to `compile_nl_to_rule`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NlRuleExample {
    pub label: String,
    pub setup_facts: Vec<String>,
    pub trigger_expr: String,
    pub is_event: bool,
    pub expect_query: Option<String>,
    pub expect_empty: Option<String>,
    pub expect_rollback: bool,
}

/// Per-example verification result from the mandatory 4-step rule compiler gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NlExampleOutcome {
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

/// Output of `Network::compile_nl_to_rule` including generated DDL and 4-step verification audit.
#[derive(Debug, Clone, PartialEq)]
pub struct NlCompileReport {
    pub rule_name: String,
    pub generated_ddl: String,
    pub inferred_relations: Vec<String>,
    pub syntax_ok: bool,
    pub schema_ok: bool,
    pub stratified: bool,
    pub conflicts_count: usize,
    pub example_results: Vec<NlExampleOutcome>,
    pub all_verified: bool,
    pub warnings: Vec<String>,
}

/// Deterministic zero-dependency 64-dim L2-normalized semantic vector built from Unicode tokens,
/// bigrams, and character 3-grams (works uniformly across Latin, Cyrillic, and technical tokens).
pub fn compute_local_embedding(text: &str) -> Vec<f32> {
    let mut vec = vec![0.0f32; LOCAL_EMBED_DIM];
    let lower = text.to_lowercase();
    let tokens: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();

    let add_feature = |buf: &mut [f32], feat: &str, weight: f32| {
        let h = fnv1a_64(feat.as_bytes());
        let idx = (h as usize) % LOCAL_EMBED_DIM;
        let sign = if ((h >> 63) & 1) == 0 {
            1.0f32
        } else {
            -1.0f32
        };
        buf[idx] += sign * weight;
    };

    for tok in &tokens {
        add_feature(&mut vec, tok, 2.2);
        let chars: Vec<char> = tok.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3) {
                let g: String = win.iter().collect();
                add_feature(&mut vec, &format!("#{g}"), 1.0);
            }
        }
    }
    for pair in tokens.windows(2) {
        add_feature(&mut vec, &format!("{}_{}", pair[0], pair[1]), 1.5);
    }

    normalize_l2(&mut vec);
    vec
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn normalize_l2(v: &mut [f32]) {
    let norm = v
        .iter()
        .map(|x| (*x as f64) * (*x as f64))
        .sum::<f64>()
        .sqrt();
    if norm > 1e-12 {
        for x in v.iter_mut() {
            *x = ((*x as f64) / norm) as f32;
        }
    }
}

/// Computes cosine similarity in `[-1.0, 1.0]` between two vectors (pads/truncates gracefully if dims differ).
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    let len = a.len().min(b.len());
    if len == 0 {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for i in 0..len {
        let xa = a[i] as f64;
        let xb = b[i] as f64;
        dot += xa * xb;
        na += xa * xa;
        nb += xb * xb;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-12 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

impl Network {
    /// Stores an explicit external or local embedding vector for `oid`.
    pub fn set_embedding(
        &mut self,
        oid: ObjectId,
        model: String,
        mut vector: Vec<f32>,
    ) -> AbrialResult<()> {
        if self.config().strict_v16 {
            return Err(AbrialError::Schema(
                "embeddings are disabled in strict_v16 mode".to_string(),
            ));
        }
        if self.object(oid).is_none() {
            return Err(AbrialError::Schema(format!("object #{oid} not found")));
        }
        if vector.is_empty() {
            return Err(AbrialError::Schema(
                "embedding vector cannot be empty".to_string(),
            ));
        }
        normalize_l2(&mut vector);
        self.embeddings.insert(
            oid,
            EmbeddingRecord {
                object_id: oid,
                model,
                vector,
            },
        );
        Ok(())
    }

    /// Returns an explicit stored embedding record for `oid`, if present.
    pub fn get_embedding(&self, oid: ObjectId) -> Option<&EmbeddingRecord> {
        self.embeddings.get(&oid)
    }

    /// Builds a rich text representation of an object (name, class, and incident scalar/object facts)
    /// used by the zero-dep local deterministic embedder.
    pub fn object_semantic_text(&self, oid: ObjectId) -> String {
        let Some(obj) = self.object(oid) else {
            return String::new();
        };
        if let Some(Value::Str(s)) = &obj.value {
            return s.clone();
        }
        if let Some(val) = &obj.value {
            return format!("{val:?}");
        }
        let mut parts = Vec::new();
        parts.push(self.display_object(oid));
        if let Some(cdef) = self.class_def(obj.class_id) {
            parts.push(cdef.name.clone());
        }
        if let Some(inc) = self.obj_facts.get(&oid) {
            for &(fid, _) in inc.iter().take(16) {
                if let Some(f) = self.fact(fid) {
                    if f.is_nucleo || self.nucleo().is_auto_reflexive_link(f.link_id) {
                        continue;
                    }
                    if let Some(ldef) = self.link_def(f.link_id) {
                        parts.push(ldef.name.clone());
                        for &arg_oid in &f.args {
                            if arg_oid != oid {
                                if let Some(Value::Str(s)) =
                                    self.object(arg_oid).and_then(|o| o.value.as_ref())
                                {
                                    parts.push(s.clone());
                                } else {
                                    parts.push(self.display_object(arg_oid));
                                }
                            }
                        }
                    }
                }
            }
        }
        parts.join(" ")
    }

    /// Resolves the vector for an object or string literal (preferring explicitly stored `EmbeddingRecord`).
    pub fn resolve_object_embedding(&self, oid: ObjectId) -> (String, Vec<f32>) {
        if let Some(rec) = self.embeddings.get(&oid) {
            return (rec.model.clone(), rec.vector.clone());
        }
        let text = self.object_semantic_text(oid);
        (
            "abrial-local-64d".to_string(),
            compute_local_embedding(&text),
        )
    }

    /// Computes cosine similarity between two objects/values (backing the `COSINE(A, B, Sim)` primitive).
    pub fn compute_cosine_between(&self, a: EitherObjOrVal<'_>, b: EitherObjOrVal<'_>) -> f64 {
        let va = match a {
            EitherObjOrVal::Obj(oid) => self.resolve_object_embedding(oid).1,
            EitherObjOrVal::Val(v) => compute_local_embedding(&val_to_text(v)),
        };
        let vb = match b {
            EitherObjOrVal::Obj(oid) => self.resolve_object_embedding(oid).1,
            EitherObjOrVal::Val(v) => compute_local_embedding(&val_to_text(v)),
        };
        let raw = cosine_similarity(&va, &vb);
        (raw * 10_000.0).round() / 10_000.0
    }

    /// Hybrid vector + symbolic class search returning top-K objects above `min_similarity`.
    pub fn semantic_nearest(
        &self,
        query_text: &str,
        class_filter: Option<&str>,
        top_k: usize,
        min_similarity: f64,
    ) -> AbrialResult<Vec<SemanticHit>> {
        let class_id_filter =
            match class_filter.map(str::trim).filter(|s| !s.is_empty()) {
                Some(cname) => Some(self.class_id(cname).ok_or_else(|| {
                    AbrialError::Schema(format!("unknown class filter '{cname}'"))
                })?),
                None => None,
            };
        let qvec = compute_local_embedding(query_text);
        let nuc = self.nucleo();
        let mut hits = Vec::new();

        for obj in self.objects() {
            if obj.is_nucleo || obj.value.is_some() || nuc.is_meta_class(obj.class_id) {
                continue;
            }
            if let Some(cid) = class_id_filter {
                if !self.is_subclass_of(obj.class_id, cid) {
                    continue;
                }
            }
            let (model, vec) = self.resolve_object_embedding(obj.id);
            let sim = (cosine_similarity(&qvec, &vec) * 10_000.0).round() / 10_000.0;
            if sim >= min_similarity {
                let cname = self
                    .class_def(obj.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                let snippet = self.object_semantic_text(obj.id);
                hits.push(SemanticHit {
                    object_id: obj.id.get(),
                    name: self.display_object(obj.id),
                    class_name: cname,
                    similarity: sim,
                    model,
                    snippet,
                });
            }
        }

        hits.sort_by(|a, b| {
            b.similarity
                .total_cmp(&a.similarity)
                .then_with(|| a.name.cmp(&b.name))
        });
        hits.truncate(top_k.clamp(1, 100));
        Ok(hits)
    }

    /// Offline schema-aware RU/EN NL→DDL Rule Compiler with mandatory 4-step verification gate:
    /// 1. Parse check (`parse_ddl`)
    /// 2. Schema & type validation on isolated clone (`load_ddl`)
    /// 3. Static stratification & conflict audit (`analyze_rules`)
    /// 4. Verification against positive examples and counterexamples
    pub fn compile_nl_to_rule(
        &self,
        prompt: &str,
        rule_name: Option<&str>,
        priority: Option<i32>,
        examples: &[NlRuleExample],
    ) -> AbrialResult<NlCompileReport> {
        let mut warnings = Vec::new();
        let clean_name = rule_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| "CompiledRule".to_string());

        // Split prompt into LHS (condition) and RHS (action) across RU/EN markers.
        let (lhs_text, rhs_text) = split_if_then(prompt);

        // Discover schema relations mentioned in LHS and RHS (longest names first).
        let mut user_links: Vec<&crate::schema::LinkDef> = self
            .links()
            .filter(|l| {
                !l.is_nucleo && matches!(l.ltype, LinkType::Real | LinkType::Virt | LinkType::Event)
            })
            .collect();
        user_links.sort_by(|a, b| b.name.len().cmp(&a.name.len()));

        let mut inferred_relations = Vec::new();
        let mut lhs_atoms: Vec<String> = Vec::new();
        let mut rhs_atoms: Vec<String> = Vec::new();

        // Check if prompt already provides direct Abrial syntax `... => ...`
        let generated_ddl = if prompt.contains("=>") {
            let trimmed = prompt.trim();
            if trimmed.contains(":RULE(") {
                trimmed.to_string()
            } else {
                let hdr = match priority.filter(|&p| p != 0) {
                    Some(p) => format!("PRIORITY={p}; "),
                    None => String::new(),
                };
                format!("{clean_name}:RULE({hdr}{trimmed})")
            }
        } else {
            let mut val_var_idx = 0usize;
            let mut last_num_var: Option<String> = None;

            for ldef in &user_links {
                let in_lhs = contains_ci(&lhs_text, &ldef.name);
                let in_rhs = contains_ci(&rhs_text, &ldef.name);
                if in_lhs {
                    inferred_relations.push(ldef.name.clone());
                    let negated = is_negated_before(&lhs_text, &ldef.name);
                    let prefix = if negated { "~" } else { "" };
                    let atom_str = match ldef.arity() {
                        1 => format!("{prefix}{}(X)", ldef.name),
                        2 => {
                            val_var_idx += 1;
                            let v = format!("V{val_var_idx}");
                            let is_num =
                                matches!(ldef.aspects[1].form.domain_name.as_str(), "INT" | "NUM");
                            if is_num && !negated {
                                last_num_var = Some(v.clone());
                            }
                            format!("{prefix}{}(X, {v})", ldef.name)
                        }
                        n => {
                            let vars: Vec<String> = (0..n)
                                .map(|i| {
                                    if i == 0 {
                                        "X".to_string()
                                    } else {
                                        format!("A{i}")
                                    }
                                })
                                .collect();
                            format!("{prefix}{}({})", ldef.name, vars.join(", "))
                        }
                    };
                    lhs_atoms.push(atom_str);
                }
                if in_rhs {
                    if !inferred_relations.contains(&ldef.name) {
                        inferred_relations.push(ldef.name.clone());
                    }
                    let negated = is_negated_before(&rhs_text, &ldef.name);
                    let prefix = if negated { "~" } else { "" };
                    let atom_str = match ldef.arity() {
                        1 => format!("{prefix}{}(X)", ldef.name),
                        2 => {
                            let dom = ldef.aspects[1].form.domain_name.as_str();
                            if dom == "STR" {
                                let lit = extract_quoted_or_word(&rhs_text)
                                    .unwrap_or_else(|| "flagged".to_string());
                                format!("{prefix}{}(X, \"{lit}\")", ldef.name)
                            } else if dom == "INT" || dom == "NUM" {
                                let num = extract_first_number(&rhs_text)
                                    .unwrap_or_else(|| "1".to_string());
                                format!("{prefix}{}(X, {num})", ldef.name)
                            } else {
                                format!("{prefix}{}(X, Target)", ldef.name)
                            }
                        }
                        n => {
                            let vars: Vec<String> = (0..n)
                                .map(|i| {
                                    if i == 0 {
                                        "X".to_string()
                                    } else {
                                        format!("A{i}")
                                    }
                                })
                                .collect();
                            format!("{prefix}{}({})", ldef.name, vars.join(", "))
                        }
                    };
                    rhs_atoms.push(atom_str);
                }
            }

            // Detect numeric comparison operator + threshold in LHS (e.g., "> 100", "< 50", "меньше 50", "at least 10").
            if let Some(ref num_var) = last_num_var {
                if let Some((prim_op, num_lit)) = extract_comparison(&lhs_text) {
                    lhs_atoms.push(format!("{prim_op}({num_var}, {num_lit})"));
                }
            }
            // Detect numeric constraint in RHS if RHS has comparison and no relation action (invariant rule!).
            if rhs_atoms.is_empty() {
                if let Some(ref num_var) = last_num_var {
                    if let Some((prim_op, num_lit)) = extract_comparison(&rhs_text) {
                        rhs_atoms.push(format!("{prim_op}({num_var}, {num_lit})"));
                    }
                }
            }

            if lhs_atoms.is_empty() {
                warnings.push(
                    "Could not infer LHS relations from prompt against current schema; include exact LINK names (e.g. 'If Balance < 50 then ...')".to_string(),
                );
            }
            if rhs_atoms.is_empty() {
                warnings.push(
                    "Could not infer RHS action from prompt; include a target LINK or comparison (e.g. 'GE(V1, 0)')".to_string(),
                );
            }

            let hdr = match priority.filter(|&p| p != 0) {
                Some(p) => format!("PRIORITY={p}; "),
                None => String::new(),
            };
            format!(
                "{clean_name}:RULE({hdr}{} => {})",
                lhs_atoms.join(", "),
                rhs_atoms.join(", ")
            )
        };

        // Mandatory 4-step verification gate on an isolated clone!
        let syntax_ok = parse_ddl(&generated_ddl).is_ok();
        let mut schema_ok = false;
        let mut stratified = false;
        let mut conflicts_count = 0usize;
        let mut example_results = Vec::new();

        if syntax_ok {
            let mut probe = self.clone();
            match load_ddl(&mut probe, &generated_ddl, false) {
                Ok(_) => {
                    schema_ok = true;
                    let analysis: AnalysisReport = probe.analyze_rules();
                    stratified = analysis.stratified;
                    conflicts_count = analysis.conflicts.len();
                    if !stratified {
                        warnings.push(
                            "Generated rule introduces a non-stratifiable negative cycle"
                                .to_string(),
                        );
                    }
                    if conflicts_count > 0 {
                        warnings.push(format!(
                            "Static analyzer flagged {conflicts_count} potential rule conflict(s)"
                        ));
                    }
                    for ex in examples {
                        example_results.push(run_nl_example(&probe, ex));
                    }
                }
                Err(e) => {
                    warnings.push(format!("Schema validation failed: {e}"));
                }
            }
        } else {
            warnings.push(format!(
                "Generated DDL failed syntax check: {generated_ddl}"
            ));
        }

        let all_examples_ok = example_results.iter().all(|r| r.passed);
        let all_verified = syntax_ok && schema_ok && stratified && all_examples_ok;

        Ok(NlCompileReport {
            rule_name: clean_name,
            generated_ddl,
            inferred_relations,
            syntax_ok,
            schema_ok,
            stratified,
            conflicts_count,
            example_results,
            all_verified,
            warnings,
        })
    }
}

/// Argument wrapper passed to `Network::compute_cosine_between`.
pub enum EitherObjOrVal<'a> {
    Obj(ObjectId),
    Val(&'a Value),
}

fn val_to_text(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        Value::Num(n) => format!("{n}"),
        Value::Str(s) => s.clone(),
    }
}

fn run_nl_example(base_with_rule: &Network, ex: &NlRuleExample) -> NlExampleOutcome {
    let mut clone = base_with_rule.clone();
    for fact_ddl in &ex.setup_facts {
        if let Err(e) = load_ddl(&mut clone, fact_ddl, false) {
            return NlExampleOutcome {
                label: ex.label.clone(),
                passed: false,
                detail: format!("setup fact '{fact_ddl}' failed: {e}"),
            };
        }
    }
    let atom = match parse_query_atom(&ex.trigger_expr) {
        Ok(a) => a,
        Err(e) => {
            return NlExampleOutcome {
                label: ex.label.clone(),
                passed: false,
                detail: format!("invalid trigger '{}': {e}", ex.trigger_expr),
            };
        }
    };
    let fact_ast = FactAst {
        rel_name: atom.rel_name,
        args: atom.args,
        arg_roles: atom.arg_roles,
        meta: None,
        span: atom.span,
    };
    let mut smap = HashMap::new();
    let (lid, args) = match resolve_fact_args(&mut clone, &fact_ast, &mut smap) {
        Ok(v) => v,
        Err(e) => {
            return NlExampleOutcome {
                label: ex.label.clone(),
                passed: false,
                detail: format!("trigger resolve failed: {e}"),
            };
        }
    };
    let tx_res = if ex.is_event {
        clone.assert_event_tx(lid, args)
    } else {
        clone.assert_fact_tx(lid, args)
    };

    match tx_res {
        Err(AbrialError::TransactionRollback { reason, .. }) => {
            if ex.expect_rollback {
                NlExampleOutcome {
                    label: ex.label.clone(),
                    passed: true,
                    detail: format!("rolled back as expected ({reason})"),
                }
            } else {
                NlExampleOutcome {
                    label: ex.label.clone(),
                    passed: false,
                    detail: format!("unexpected rollback: {reason}"),
                }
            }
        }
        Err(e) => NlExampleOutcome {
            label: ex.label.clone(),
            passed: false,
            detail: format!("execution error: {e}"),
        },
        Ok(_) => {
            if ex.expect_rollback {
                return NlExampleOutcome {
                    label: ex.label.clone(),
                    passed: false,
                    detail: "expected transaction rollback, but committed".to_string(),
                };
            }
            let opts = QueryOptions {
                allow_open_scan: true,
                ..QueryOptions::default()
            };
            if let Some(ref q) = ex.expect_query {
                match clone.query_str(q, opts) {
                    Ok(res) if res.is_true() => {}
                    Ok(_) => {
                        return NlExampleOutcome {
                            label: ex.label.clone(),
                            passed: false,
                            detail: format!("expected non-empty result for '{q}'"),
                        };
                    }
                    Err(e) => {
                        return NlExampleOutcome {
                            label: ex.label.clone(),
                            passed: false,
                            detail: format!("query '{q}' failed: {e}"),
                        };
                    }
                }
            }
            if let Some(ref q) = ex.expect_empty {
                match clone.query_str(q, opts) {
                    Ok(res) if !res.is_true() => {}
                    Ok(_) => {
                        return NlExampleOutcome {
                            label: ex.label.clone(),
                            passed: false,
                            detail: format!("expected empty result for '{q}'"),
                        };
                    }
                    Err(e) => {
                        return NlExampleOutcome {
                            label: ex.label.clone(),
                            passed: false,
                            detail: format!("query '{q}' failed: {e}"),
                        };
                    }
                }
            }
            NlExampleOutcome {
                label: ex.label.clone(),
                passed: true,
                detail: "verified on isolated clone".to_string(),
            }
        }
    }
}

fn split_if_then(prompt: &str) -> (String, String) {
    let lower = prompt.to_lowercase();
    for sep in [" then ", " то ", " -> ", " => ", " иначе "] {
        if let Some(idx) = lower.find(sep) {
            let lhs = prompt[..idx].to_string();
            let rhs = prompt[idx + sep.len()..].to_string();
            return (lhs, rhs);
        }
    }
    (prompt.to_string(), String::new())
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

fn is_negated_before(text: &str, term: &str) -> bool {
    let lower = text.to_lowercase();
    let needle = term.to_lowercase();
    if let Some(pos) = lower.find(&needle) {
        let prefix = &lower[..pos];
        let tail: Vec<&str> = prefix.split_whitespace().rev().take(2).collect();
        return tail
            .iter()
            .any(|w| matches!(*w, "not" | "no" | "without" | "не" | "нет" | "без" | "~"));
    }
    false
}

fn extract_comparison(text: &str) -> Option<(&'static str, String)> {
    let lower = text.to_lowercase();
    let patterns: &[(&str, &str)] = &[
        (">=", "GE"),
        ("<=", "LE"),
        ("!=", "NE"),
        ("==", "EQ"),
        (">", "GT"),
        ("<", "LT"),
        ("at least", "GE"),
        ("не меньше", "GE"),
        ("at most", "LE"),
        ("не больше", "LE"),
        ("greater than", "GT"),
        ("more than", "GT"),
        ("больше", "GT"),
        ("выше", "GT"),
        ("less than", "LT"),
        ("below", "LT"),
        ("меньше", "LT"),
        ("ниже", "LT"),
    ];
    for &(pat, op) in patterns {
        if let Some(pos) = lower.find(pat) {
            let after = &text[pos + pat.len()..];
            if let Some(num) = extract_first_number(after) {
                return Some((op, num));
            }
        }
    }
    None
}

fn extract_first_number(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let is_neg = chars[i] == '-' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit());
        if chars[i].is_ascii_digit() || is_neg {
            let start = i;
            if is_neg {
                i += 1;
            }
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            return Some(s.trim_end_matches('.').to_string());
        }
        i += 1;
    }
    None
}

fn extract_quoted_or_word(text: &str) -> Option<String> {
    if let Some(s) = text.find('"') {
        if let Some(e) = text[s + 1..].find('"') {
            return Some(text[s + 1..s + 1 + e].to_string());
        }
    }
    if let Some(s) = text.find('\'') {
        if let Some(e) = text[s + 1..].find('\'') {
            return Some(text[s + 1..s + 1 + e].to_string());
        }
    }
    None
}
