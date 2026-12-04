//! 5-Factor Confidence Calibration, Escalation Policy, Causal `do`-Calculus,
//! and Automated Root-Cause Analysis (RCA) (`A-9`, `A-28`, `B-28`, `A-29`, `B-16`).

use crate::ddl::ast::FactAst;
use crate::ddl::{parse_query_atom, resolve_fact_args};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::FactId;
use crate::storage::Network;
use crate::vr::QueryOptions;
use std::collections::{HashMap, HashSet};

/// 5 orthogonal calibration factors (`B-28`), each normalized to `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfidenceFactors {
    pub data_quality: f64,
    pub rule_validity: f64,
    pub model_agreement: f64,
    pub data_freshness: f64,
    pub semantic_coverage: f64,
}

impl Default for ConfidenceFactors {
    fn default() -> Self {
        Self {
            data_quality: 1.0,
            rule_validity: 1.0,
            model_agreement: 1.0,
            data_freshness: 1.0,
            semantic_coverage: 1.0,
        }
    }
}

impl ConfidenceFactors {
    pub fn uniform(score: f64) -> Self {
        let s = score.clamp(0.0, 1.0);
        Self {
            data_quality: s,
            rule_validity: s,
            model_agreement: s,
            data_freshness: s,
            semantic_coverage: s,
        }
    }

    pub fn clamped(&self) -> Self {
        Self {
            data_quality: self.data_quality.clamp(0.0, 1.0),
            rule_validity: self.rule_validity.clamp(0.0, 1.0),
            model_agreement: self.model_agreement.clamp(0.0, 1.0),
            data_freshness: self.data_freshness.clamp(0.0, 1.0),
            semantic_coverage: self.semantic_coverage.clamp(0.0, 1.0),
        }
    }

    /// Weighted composite score reflecting domain reliability priorities.
    pub fn composite_score(&self) -> f64 {
        let c = self.clamped();
        (0.28 * c.data_quality
            + 0.25 * c.rule_validity
            + 0.17 * c.model_agreement
            + 0.15 * c.data_freshness
            + 0.15 * c.semantic_coverage)
            .clamp(0.0, 1.0)
    }

    /// Computes a heuristic 95% confidence interval reflecting inter-factor spread.
    pub fn confidence_interval(&self) -> (f64, f64) {
        let c = self.clamped();
        let score = c.composite_score();
        let vals = [
            c.data_quality,
            c.rule_validity,
            c.model_agreement,
            c.data_freshness,
            c.semantic_coverage,
        ];
        let mean = vals.iter().sum::<f64>() / 5.0;
        let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / 5.0;
        let half_width = (var.sqrt() * 0.85 + 0.02).min(0.35);
        (
            (score - half_width).clamp(0.0, 1.0),
            (score + half_width).clamp(0.0, 1.0),
        )
    }
}

/// Cost-weighted decision policy over calibrated confidence (`B-28`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscalationDecision {
    Approve,
    ManualReview,
    Decline,
}

impl EscalationDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            EscalationDecision::Approve => "APPROVE",
            EscalationDecision::ManualReview => "MANUAL_REVIEW",
            EscalationDecision::Decline => "DECLINE",
        }
    }
}

/// Stored 5-factor confidence annotation attached to a `FactId`.
#[derive(Debug, Clone, PartialEq)]
pub struct FactConfidence {
    pub factors: ConfidenceFactors,
    pub source: Option<String>,
    pub approve_threshold: f64,
    pub decline_threshold: f64,
}

impl Default for FactConfidence {
    fn default() -> Self {
        Self {
            factors: ConfidenceFactors::default(),
            source: None,
            approve_threshold: 0.80,
            decline_threshold: 0.45,
        }
    }
}

/// Evaluated confidence report for a fact (incorporating temporal freshness & rule provenance).
#[derive(Debug, Clone, PartialEq)]
pub struct ConfidenceEvalReport {
    pub fact_id: u64,
    pub fact: String,
    pub score: f64,
    pub ci_low: f64,
    pub ci_high: f64,
    pub decision: String,
    pub factors: ConfidenceFactors,
    pub source: Option<String>,
    pub propagated_from_rule: Option<String>,
}

/// Causal `do(X = x)` intervention simulation report (`A-29`).
#[derive(Debug, Clone, PartialEq)]
pub struct InterventionReport {
    pub intervention_expr: String,
    pub is_event: bool,
    pub target_query: String,
    pub committed: bool,
    pub rollback_reason: Option<String>,
    pub baseline_rows: Vec<String>,
    pub post_intervention_rows: Vec<String>,
    pub added_rows: Vec<String>,
    pub removed_rows: Vec<String>,
    pub causal_effect_detected: bool,
    pub rule_steps: usize,
}

/// One ranked candidate root cause discovered by `root_cause_analysis`.
#[derive(Debug, Clone, PartialEq)]
pub struct RcaCandidate {
    pub entity_or_fact: String,
    pub relation: String,
    pub kind: String,
    pub causal_path: Vec<String>,
    pub attribution_score: f64,
    pub confidence: f64,
    pub detail: String,
}

/// Automated Root-Cause Analysis report fusing provenance, rule dependency graph,
/// 5-factor confidence, and temporal bounds (`B-16`).
#[derive(Debug, Clone, PartialEq)]
pub struct RcaReport {
    pub target: String,
    pub derived_by_rule: Option<String>,
    pub root_trigger: Option<String>,
    pub candidates: Vec<RcaCandidate>,
    pub upstream_relations: Vec<String>,
}

impl Network {
    /// Returns stored confidence metadata for `fid`, if any.
    pub fn fact_confidence(&self, fid: FactId) -> Option<&FactConfidence> {
        self.fact_confidence.get(&fid)
    }

    /// Sets or updates 5-factor confidence metadata on `fid`.
    pub fn set_fact_confidence(&mut self, fid: FactId, conf: FactConfidence) -> AbrialResult<()> {
        if self.config().strict_v16 {
            return Err(AbrialError::Schema(
                "confidence metadata (@CONF) is disabled in strict_v16 mode".to_string(),
            ));
        }
        if self.fact(fid).is_none() {
            return Err(AbrialError::Schema(format!("fact #{fid} not found")));
        }
        self.set_fact_confidence_internal(fid, Some(conf));
        Ok(())
    }

    /// Evaluates calibrated 5-factor confidence for `fid` at reference time `now_ts`,
    /// automatically adjusting `data_freshness` from `TemporalMeta` and `semantic_coverage`
    /// from incident object attributes.
    pub fn evaluate_fact_confidence(
        &self,
        fid: FactId,
        now_ts: Option<i64>,
    ) -> AbrialResult<ConfidenceEvalReport> {
        let Some(fact) = self.fact(fid) else {
            return Err(AbrialError::Schema(format!("fact #{fid} not found")));
        };
        let stored = self.fact_confidence.get(&fid).cloned().unwrap_or_default();
        let mut factors = stored.factors.clamped();

        // Automatically decay data_freshness when TemporalMeta is present and `now_ts` is supplied.
        if let (Some(now), Some(tmeta)) = (now_ts, self.fact_temporal.get(&fid)) {
            if let Some(ttl) = tmeta.ttl_seconds {
                if ttl > 0 {
                    let age = (now - tmeta.created_at).max(0) as f64;
                    let remaining_ratio = (1.0 - age / (ttl as f64)).clamp(0.0, 1.0);
                    factors.data_freshness =
                        factors.data_freshness.min(0.2 + 0.8 * remaining_ratio);
                }
            } else if !tmeta.is_active_at(now) {
                factors.data_freshness = 0.1;
            }
        }

        // Factor in provenance rule validity if derived by a production rule.
        let prov = self.why_fact(fid);
        let propagated_from_rule = prov.and_then(|p| p.derived_by_rule.clone());
        if let Some(p) = prov {
            if !p.rejected_alternatives.is_empty() {
                // Slight epistemic caution when backtracking rejected alternatives.
                factors.model_agreement = (factors.model_agreement * 0.95).clamp(0.0, 1.0);
            }
        }

        // Estimate semantic coverage from non-empty domain aspects of the primary object.
        if let Some(&first_oid) = fact.args.first() {
            if let Some(obj) = self.object(first_oid) {
                if let Some(cdef) = self.class_def(obj.class_id) {
                    if !cdef.columns.is_empty() {
                        let filled = cdef
                            .columns
                            .iter()
                            .filter(|col| {
                                self.link_id(&col.link_name)
                                    .and_then(|lid| {
                                        let ldef = self.link_def(lid)?;
                                        let idx = ldef.aspect_index(&col.aspect_name)?;
                                        Some(
                                            !self
                                                .facts_for_slot_arg(lid, idx, first_oid)
                                                .is_empty(),
                                        )
                                    })
                                    .unwrap_or(false)
                            })
                            .count();
                        let cov = filled as f64 / cdef.columns.len() as f64;
                        factors.semantic_coverage =
                            (0.5 * factors.semantic_coverage + 0.5 * cov).clamp(0.0, 1.0);
                    }
                }
            }
        }

        let score = factors.composite_score();
        let (ci_low, ci_high) = factors.confidence_interval();
        let decision = if score >= stored.approve_threshold {
            EscalationDecision::Approve
        } else if score < stored.decline_threshold {
            EscalationDecision::Decline
        } else {
            EscalationDecision::ManualReview
        };

        Ok(ConfidenceEvalReport {
            fact_id: fid.get(),
            fact: self.format_fact_display(fid),
            score,
            ci_low,
            ci_high,
            decision: decision.as_str().to_string(),
            factors,
            source: stored.source,
            propagated_from_rule,
        })
    }

    /// Pearl `do(X = x)` intervention simulation: compares baseline `target_query` results against
    /// applying `do_expr` (as a ground fact or transient event) on an isolated clone with rules active.
    pub fn intervene_predict(
        &self,
        do_expr: &str,
        target_query: &str,
        is_event: bool,
    ) -> AbrialResult<InterventionReport> {
        let qopts = QueryOptions {
            allow_open_scan: true,
            ..QueryOptions::default()
        };
        let baseline_rows = format_query_rows(&self.query_str(target_query, qopts)?);

        let atom = parse_query_atom(do_expr)?;
        let fact_ast = FactAst {
            rel_name: atom.rel_name,
            args: atom.args,
            arg_roles: atom.arg_roles,
            meta: None,
            span: atom.span,
        };

        let mut clone = self.clone();
        let mut smap = HashMap::new();
        let (link_id, args) = resolve_fact_args(&mut clone, &fact_ast, &mut smap)?;

        // For `do(Rel(subj, val))` on a UNIQ binary relation, sever prior value cleanly before intervening.
        if !is_event {
            if let Some(ldef) = clone.link_def(link_id).cloned() {
                if ldef.aspects.len() == 2
                    && ldef.aspects[0].form.aspect_type == crate::ids::AspectType::Uniq
                {
                    let prior = clone.facts_for_slot_arg(link_id, 0, args[0]);
                    for pfid in prior {
                        let _ = clone.retract_fact(pfid);
                    }
                }
            }
        }

        let tx_res = if is_event {
            clone.assert_event_tx(link_id, args)
        } else {
            clone.assert_fact_tx(link_id, args)
        };

        match tx_res {
            Ok(tx) => {
                let post_rows = format_query_rows(&clone.query_str(target_query, qopts)?);
                let base_set: HashSet<&String> = baseline_rows.iter().collect();
                let post_set: HashSet<&String> = post_rows.iter().collect();
                let added: Vec<String> = post_rows
                    .iter()
                    .filter(|r| !base_set.contains(*r))
                    .cloned()
                    .collect();
                let removed: Vec<String> = baseline_rows
                    .iter()
                    .filter(|r| !post_set.contains(*r))
                    .cloned()
                    .collect();
                let changed = !added.is_empty() || !removed.is_empty();
                Ok(InterventionReport {
                    intervention_expr: do_expr.to_string(),
                    is_event,
                    target_query: target_query.to_string(),
                    committed: true,
                    rollback_reason: None,
                    baseline_rows,
                    post_intervention_rows: post_rows,
                    added_rows: added,
                    removed_rows: removed,
                    causal_effect_detected: changed,
                    rule_steps: tx.steps,
                })
            }
            Err(AbrialError::TransactionRollback { reason, .. }) => Ok(InterventionReport {
                intervention_expr: do_expr.to_string(),
                is_event,
                target_query: target_query.to_string(),
                committed: false,
                rollback_reason: Some(reason),
                baseline_rows: baseline_rows.clone(),
                post_intervention_rows: baseline_rows,
                added_rows: Vec::new(),
                removed_rows: Vec::new(),
                causal_effect_detected: false,
                rule_steps: 0,
            }),
            Err(other) => Err(other),
        }
    }

    /// Automated Root-Cause Analysis (RCA) for either a specific `FactId` or a relation/fact expression.
    pub fn root_cause_analysis(
        &self,
        fact_id: Option<FactId>,
        expr: Option<&str>,
    ) -> AbrialResult<RcaReport> {
        let mut derived_by_rule = None;
        let mut root_trigger = None;
        let mut candidates: Vec<RcaCandidate> = Vec::new();

        let (target_label, target_rel) = if let Some(fid) = fact_id {
            let Some(fact) = self.fact(fid) else {
                return Err(AbrialError::Schema(format!("fact #{fid} not found")));
            };
            let label = self.format_fact_display(fid);
            let rel = self.link_def(fact.link_id).map(|l| l.name.clone());

            if let Some(prov) = self.why_fact(fid) {
                derived_by_rule = prov.derived_by_rule.clone();
                root_trigger = Some(prov.root_trigger.clone());
                let conf = self
                    .evaluate_fact_confidence(fid, None)
                    .map(|c| c.score)
                    .unwrap_or(1.0);
                candidates.push(RcaCandidate {
                    entity_or_fact: prov.root_trigger.clone(),
                    relation: prov
                        .root_trigger
                        .split('(')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                    kind: "provenance_root_trigger".to_string(),
                    causal_path: prov.steps_summary.clone(),
                    attribution_score: 0.95,
                    confidence: conf,
                    detail: format!(
                        "Direct transaction trigger that derived '{}' via rule '{}'",
                        label,
                        prov.derived_by_rule.as_deref().unwrap_or("direct")
                    ),
                });
            }
            (label, rel)
        } else if let Some(ex) = expr {
            let label = ex.trim().to_string();
            let rel = ex.split('(').next().unwrap_or(ex).trim().to_string();
            (label, Some(rel))
        } else {
            return Err(AbrialError::Schema(
                "root_cause_analysis requires either fact_id or expr".to_string(),
            ));
        };

        // Walk rule/VR dependency graph backwards from `target_rel` to locate upstream causes!
        let analysis = self.analyze_rules();
        let mut upstream_rels: Vec<String> = Vec::new();
        if let Some(ref rel) = target_rel {
            let mut visited: HashSet<String> = HashSet::new();
            let mut queue: Vec<(String, Vec<String>)> = vec![(rel.clone(), vec![rel.clone()])];
            visited.insert(rel.clone());

            while let Some((curr, path)) = queue.pop() {
                // Case 1: RULE writing/retracting `curr` depends on its LHS reads.
                for edge in &analysis.edges {
                    if edge.to == curr
                        && (edge.edge_kind.contains("write") || edge.edge_kind.contains("retract"))
                    {
                        let writer = edge.from.clone();
                        for r_edge in &analysis.edges {
                            if r_edge.from == writer && r_edge.edge_kind.contains("read") {
                                let src = r_edge.to.clone();
                                if visited.insert(src.clone()) {
                                    upstream_rels.push(src.clone());
                                    let mut next_path = vec![src.clone(), writer.clone()];
                                    next_path.extend(path.iter().cloned());
                                    let depth = next_path.len().max(1) as f64;
                                    let low_conf_facts = self.lowest_confidence_fact_of(&src);
                                    let (fact_desc, conf_val) = match low_conf_facts {
                                        Some((d, c)) => (d, c),
                                        None => (src.clone(), 1.0),
                                    };
                                    // Lower confidence upstream facts get higher root-cause suspicion!
                                    let score = ((0.85 / depth.sqrt()) + 0.25 * (1.0 - conf_val))
                                        .clamp(0.05, 0.92);
                                    candidates.push(RcaCandidate {
                                        entity_or_fact: fact_desc,
                                        relation: src.clone(),
                                        kind: "upstream_rule_dependency".to_string(),
                                        causal_path: next_path.clone(),
                                        attribution_score: score,
                                        confidence: conf_val,
                                        detail: format!(
                                            "Upstream input '{}' feeds rule '{}' affecting '{}'",
                                            src, writer, curr
                                        ),
                                    });
                                    queue.push((src, next_path));
                                }
                            }
                        }
                    } else if edge.from == curr
                        && edge.from_kind == "VR"
                        && edge.edge_kind.contains("read")
                    {
                        // Case 2: Virtual association `curr` depends on body predicate `edge.to`.
                        let src = edge.to.clone();
                        if visited.insert(src.clone()) {
                            upstream_rels.push(src.clone());
                            let mut next_path = vec![src.clone()];
                            next_path.extend(path.iter().cloned());
                            let depth = next_path.len().max(1) as f64;
                            let low_conf_facts = self.lowest_confidence_fact_of(&src);
                            let (fact_desc, conf_val) = match low_conf_facts {
                                Some((d, c)) => (d, c),
                                None => (src.clone(), 1.0),
                            };
                            let score =
                                ((0.82 / depth.sqrt()) + 0.25 * (1.0 - conf_val)).clamp(0.05, 0.90);
                            candidates.push(RcaCandidate {
                                entity_or_fact: fact_desc,
                                relation: src.clone(),
                                kind: "upstream_vr_dependency".to_string(),
                                causal_path: next_path.clone(),
                                attribution_score: score,
                                confidence: conf_val,
                                detail: format!("Virtual relation '{}' depends on '{}'", curr, src),
                            });
                            queue.push((src, next_path));
                        }
                    }
                }
            }
        }

        candidates.sort_by(|a, b| b.attribution_score.total_cmp(&a.attribution_score));
        Ok(RcaReport {
            target: target_label,
            derived_by_rule,
            root_trigger,
            candidates,
            upstream_relations: upstream_rels,
        })
    }

    fn lowest_confidence_fact_of(&self, rel_name: &str) -> Option<(String, f64)> {
        let lid = self.link_id(rel_name)?;
        let mut best: Option<(String, f64)> = None;
        for fid in self.facts_of_link(lid) {
            let score = self
                .evaluate_fact_confidence(fid, None)
                .map(|r| r.score)
                .unwrap_or(1.0);
            let label = self.format_fact_display(fid);
            if best.as_ref().is_none_or(|(_, prev)| score < *prev) {
                best = Some((label, score));
            }
        }
        best
    }
}

fn format_query_rows(res: &crate::vr::QueryResult) -> Vec<String> {
    let mut out = Vec::with_capacity(res.rows.len());
    for row in &res.rows {
        if row.bindings.is_empty() {
            out.push("TRUE".to_string());
        } else {
            let parts: Vec<String> = row
                .bindings
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            out.push(parts.join(", "));
        }
    }
    out.sort();
    out.dedup();
    out
}
