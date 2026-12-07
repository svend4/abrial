//! Temporal Core (`B-5`, `B-20`, `A-27`):
//! - Interval validity (`@VALID(start..end)`) and TTL expiry (`@TTL(secs[, "Event"])`)
//! - Point-in-time queries (`query_at_time`), historical diff (`past_not_present`), and `sweep_expired`
//! - Discrete-time Linear Temporal Logic verifier (`ALWAYS`, `EVENTUALLY`, `NEVER`, `UNTIL`, `IMPLIES_EVENTUALLY`)

use crate::ddl::ast::FactAst;
use crate::ddl::{parse_query_atom, resolve_fact_args};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{FactId, Value};
use crate::storage::Network;
use crate::vr::{QueryOptions, QueryResult};
use std::collections::{BTreeSet, HashMap};

/// Optional temporal validity & TTL metadata attached to a `FactId`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalMeta {
    /// Inclusive lower bound (Unix seconds or logical tick). `None` = valid from `-∞`.
    pub valid_from: Option<i64>,
    /// Inclusive upper bound (Unix seconds or logical tick). `None` = valid until `+∞`.
    pub valid_to: Option<i64>,
    /// Creation timestamp used together with `ttl_seconds`.
    pub created_at: i64,
    /// Optional time-to-live in seconds (`FACT_TTL`).
    pub ttl_seconds: Option<u64>,
    /// Optional transient event expression fired via `assert_event_tx` right before expiry deletion.
    pub on_expire_event: Option<String>,
}

impl TemporalMeta {
    /// Effective upper bound combining `valid_to` and `created_at + ttl_seconds`.
    pub fn effective_end(&self) -> Option<i64> {
        let ttl_end = self
            .ttl_seconds
            .map(|ttl| self.created_at.saturating_add(ttl as i64));
        match (self.valid_to, ttl_end) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    /// Returns `true` if the fact is active at `at_ts`.
    pub fn is_active_at(&self, at_ts: i64) -> bool {
        if let Some(start) = self.valid_from {
            if at_ts < start {
                return false;
            }
        }
        if let Some(end) = self.effective_end() {
            if at_ts > end {
                return false;
            }
        }
        true
    }

    /// Returns `true` if the fact has expired strictly past its TTL/validity end at `now_ts`.
    pub fn is_expired_at(&self, now_ts: i64) -> bool {
        match self.effective_end() {
            Some(end) => now_ts > end,
            None => false,
        }
    }
}

/// Summary report returned by `Network::sweep_expired`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SweepReport {
    pub now_ts: i64,
    pub expired_fact_ids: Vec<u64>,
    pub expired_facts: Vec<String>,
    pub triggered_events: Vec<String>,
    pub errors: Vec<String>,
}

/// Result of `Network::past_not_present(rel, past_ts, now_ts)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastNotPresentReport {
    pub relation: String,
    pub past_ts: i64,
    pub now_ts: i64,
    pub disappeared_fact_ids: Vec<u64>,
    pub disappeared_facts: Vec<String>,
}

/// Discrete-time LTL formula evaluated over ordered timeline snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LtlFormula {
    Always(String),
    Eventually(String),
    Never(String),
    Until { p: String, q: String },
    ImpliesEventually { p: String, q: String },
}

impl LtlFormula {
    pub fn kind_name(&self) -> &'static str {
        match self {
            LtlFormula::Always(_) => "ALWAYS",
            LtlFormula::Eventually(_) => "EVENTUALLY",
            LtlFormula::Never(_) => "NEVER",
            LtlFormula::Until { .. } => "UNTIL",
            LtlFormula::ImpliesEventually { .. } => "IMPLIES_EVENTUALLY",
        }
    }
}

/// One sampled timeline state evaluated during LTL model checking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LtlStepEval {
    pub timestamp: i64,
    pub p_holds: bool,
    pub q_holds: Option<bool>,
}

/// Verification report returned by `Network::verify_ltl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LtlReport {
    pub kind: String,
    pub satisfied: bool,
    pub checked_timestamps: Vec<i64>,
    pub witness_or_counterexample_ts: Option<i64>,
    pub detail: String,
    pub trace: Vec<LtlStepEval>,
}

impl Network {
    /// Returns the temporal metadata attached to `fid`, if any.
    pub fn fact_temporal(&self, fid: FactId) -> Option<&TemporalMeta> {
        self.fact_temporal.get(&fid)
    }

    /// Attaches or updates temporal validity/TTL metadata on an existing fact.
    pub fn set_fact_temporal(&mut self, fid: FactId, meta: TemporalMeta) -> AbrialResult<()> {
        if self.config().strict_v16 {
            return Err(AbrialError::Schema(
                "temporal metadata (@VALID/@TTL) is disabled in strict_v16 mode".to_string(),
            ));
        }
        if self.fact(fid).is_none() {
            return Err(AbrialError::Schema(format!("fact #{fid} not found")));
        }
        if let (Some(a), Some(b)) = (meta.valid_from, meta.valid_to) {
            if a > b {
                return Err(AbrialError::Schema(format!(
                    "invalid @VALID interval: valid_from ({a}) > valid_to ({b})"
                )));
            }
        }
        self.set_fact_temporal_internal(fid, Some(meta));
        Ok(())
    }

    /// Builds an isolated point-in-time snapshot clone containing only facts active at `at_ts`.
    pub fn snapshot_at_time(&self, at_ts: i64) -> Network {
        let mut clone = self.clone();
        let inactive: Vec<FactId> = clone
            .fact_temporal
            .iter()
            .filter(|(_, m)| !m.is_active_at(at_ts))
            .map(|(&fid, _)| fid)
            .collect();
        for fid in inactive {
            let _ = clone.retract_fact(fid);
        }
        clone
    }

    /// Evaluates a query expression against the point-in-time slice active at `at_ts`.
    pub fn query_at_time(
        &self,
        expr: &str,
        at_ts: i64,
        options: QueryOptions,
    ) -> AbrialResult<QueryResult> {
        let snap = self.snapshot_at_time(at_ts);
        snap.query_str(expr, options)
    }

    /// Retracts all facts whose TTL or validity interval has expired before `now_ts`,
    /// firing optional `on_expire_event` through the rule engine before deletion.
    pub fn sweep_expired(&mut self, now_ts: i64, run_rules: bool) -> AbrialResult<SweepReport> {
        let mut expired: Vec<(FactId, Option<String>)> = self
            .fact_temporal
            .iter()
            .filter(|(&fid, m)| self.fact(fid).is_some() && m.is_expired_at(now_ts))
            .map(|(&fid, m)| (fid, m.on_expire_event.clone()))
            .collect();
        expired.sort_by_key(|(fid, _)| fid.get());

        let mut report = SweepReport {
            now_ts,
            ..Default::default()
        };

        for (fid, ev_expr) in expired {
            // Pilot Stage 0: an expiry was scheduled by whoever wrote the TTL, not by the user who
            // runs the sweep, so its on-expire event and retraction run without an actor
            // (`ACTOR(X)` fails for them instead of borrowing the sweeper's identity).
            let _no_actor = crate::actor_context::enter_actor_scope(None);
            if self.fact(fid).is_none() {
                continue;
            }
            let desc = self.format_fact_display(fid);
            if let Some(ev) = ev_expr {
                if run_rules {
                    match parse_query_atom(&ev) {
                        Ok(atom) => {
                            let fact_ast = FactAst {
                                rel_name: atom.rel_name,
                                args: atom.args,
                                arg_roles: atom.arg_roles,
                                meta: None,
                                span: atom.span,
                            };
                            let mut smap = HashMap::new();
                            match resolve_fact_args(self, &fact_ast, &mut smap) {
                                Ok((lid, args)) => match self.assert_event_tx(lid, args) {
                                    Ok(_) => report.triggered_events.push(ev),
                                    Err(e) => report
                                        .errors
                                        .push(format!("on_expire_event '{ev}' failed: {e}")),
                                },
                                Err(e) => report
                                    .errors
                                    .push(format!("on_expire_event '{ev}' resolve failed: {e}")),
                            }
                        }
                        Err(e) => report
                            .errors
                            .push(format!("on_expire_event '{ev}' parse failed: {e}")),
                    }
                }
            }
            if self.fact(fid).is_some() {
                if run_rules && !self.rules.is_empty() {
                    match self.retract_fact_tx(fid) {
                        Ok(_) => {
                            report.expired_fact_ids.push(fid.get());
                            report.expired_facts.push(desc);
                        }
                        Err(e) => report
                            .errors
                            .push(format!("retract expired fact #{fid} failed: {e}")),
                    }
                } else {
                    self.retract_fact(fid)?;
                    report.expired_fact_ids.push(fid.get());
                    report.expired_facts.push(desc);
                }
            }
        }

        Ok(report)
    }

    /// Returns facts of `rel_name` that were active at `past_ts` but are no longer active at `now_ts`.
    pub fn past_not_present(
        &self,
        rel_name: &str,
        past_ts: i64,
        now_ts: i64,
    ) -> AbrialResult<PastNotPresentReport> {
        let Some(lid) = self.link_id(rel_name) else {
            return Err(AbrialError::Schema(format!(
                "unknown relation '{rel_name}'"
            )));
        };
        let mut ids = Vec::new();
        let mut labels = Vec::new();
        for fid in self.facts_of_link(lid) {
            let active_past = self
                .fact_temporal
                .get(&fid)
                .map(|m| m.is_active_at(past_ts))
                .unwrap_or(true);
            let active_now = self
                .fact_temporal
                .get(&fid)
                .map(|m| m.is_active_at(now_ts))
                .unwrap_or(true);
            if active_past && !active_now {
                ids.push(fid.get());
                labels.push(self.format_fact_display(fid));
            }
        }
        Ok(PastNotPresentReport {
            relation: rel_name.to_string(),
            past_ts,
            now_ts,
            disappeared_fact_ids: ids,
            disappeared_facts: labels,
        })
    }

    /// Collects sorted critical timestamps from all `TemporalMeta` intervals in the database.
    pub fn collect_temporal_breakpoints(&self) -> Vec<i64> {
        let mut pts = BTreeSet::new();
        for meta in self.fact_temporal.values() {
            if let Some(s) = meta.valid_from {
                pts.insert(s);
            }
            if let Some(e) = meta.effective_end() {
                pts.insert(e);
                pts.insert(e.saturating_add(1));
            }
            if meta.ttl_seconds.is_some() {
                pts.insert(meta.created_at);
            }
        }
        if pts.is_empty() {
            pts.insert(0);
        }
        pts.into_iter().collect()
    }

    /// Verifies a discrete-time LTL formula across `timestamps` (or auto-discovered breakpoints).
    pub fn verify_ltl(
        &self,
        formula: &LtlFormula,
        timestamps: &[i64],
        options: QueryOptions,
    ) -> AbrialResult<LtlReport> {
        let mut timeline: Vec<i64> = if timestamps.is_empty() {
            self.collect_temporal_breakpoints()
        } else {
            timestamps.to_vec()
        };
        timeline.sort_unstable();
        timeline.dedup();

        let eval_holds = |snap: &Network, expr: &str| -> AbrialResult<bool> {
            let res = snap.query_str(expr, options)?;
            Ok(res.is_true())
        };

        let mut trace = Vec::with_capacity(timeline.len());
        for &ts in &timeline {
            let snap = self.snapshot_at_time(ts);
            let (p_holds, q_holds) = match formula {
                LtlFormula::Always(p) | LtlFormula::Eventually(p) | LtlFormula::Never(p) => {
                    (eval_holds(&snap, p)?, None)
                }
                LtlFormula::Until { p, q } | LtlFormula::ImpliesEventually { p, q } => {
                    (eval_holds(&snap, p)?, Some(eval_holds(&snap, q)?))
                }
            };
            trace.push(LtlStepEval {
                timestamp: ts,
                p_holds,
                q_holds,
            });
        }

        let (satisfied, witness, detail) = match formula {
            LtlFormula::Always(p) => {
                if let Some(fail) = trace.iter().find(|s| !s.p_holds) {
                    (
                        false,
                        Some(fail.timestamp),
                        format!("ALWAYS({p}) violated at t={}", fail.timestamp),
                    )
                } else {
                    (
                        true,
                        timeline.first().copied(),
                        format!("ALWAYS({p}) holds across all {} point(s)", timeline.len()),
                    )
                }
            }
            LtlFormula::Never(p) => {
                if let Some(fail) = trace.iter().find(|s| s.p_holds) {
                    (
                        false,
                        Some(fail.timestamp),
                        format!("NEVER({p}) violated at t={}", fail.timestamp),
                    )
                } else {
                    (
                        true,
                        timeline.last().copied(),
                        format!("NEVER({p}) holds across all {} point(s)", timeline.len()),
                    )
                }
            }
            LtlFormula::Eventually(p) => {
                if let Some(wit) = trace.iter().find(|s| s.p_holds) {
                    (
                        true,
                        Some(wit.timestamp),
                        format!("EVENTUALLY({p}) witnessed at t={}", wit.timestamp),
                    )
                } else {
                    (
                        false,
                        timeline.last().copied(),
                        format!(
                            "EVENTUALLY({p}) never held across {} point(s)",
                            timeline.len()
                        ),
                    )
                }
            }
            LtlFormula::Until { p, q } => {
                let mut ok = false;
                let mut wit = None;
                let mut failed_at = None;
                for s in &trace {
                    if s.q_holds == Some(true) {
                        ok = true;
                        wit = Some(s.timestamp);
                        break;
                    }
                    if !s.p_holds {
                        failed_at = Some(s.timestamp);
                        break;
                    }
                }
                if ok {
                    (
                        true,
                        wit,
                        format!("UNTIL({p}, {q}) satisfied with Q at t={}", wit.unwrap_or(0)),
                    )
                } else {
                    let ts = failed_at.or_else(|| timeline.last().copied());
                    (
                        false,
                        ts,
                        format!("UNTIL({p}, {q}) violated at t={}", ts.unwrap_or(0)),
                    )
                }
            }
            LtlFormula::ImpliesEventually { p, q } => {
                let mut violation = None;
                for (i, s) in trace.iter().enumerate() {
                    if s.p_holds {
                        let resolved = trace[i..].iter().any(|later| later.q_holds == Some(true));
                        if !resolved {
                            violation = Some(s.timestamp);
                            break;
                        }
                    }
                }
                if let Some(vts) = violation {
                    (
                        false,
                        Some(vts),
                        format!(
                            "IMPLIES_EVENTUALLY({p} -> {q}) violated: P held at t={vts} without subsequent Q"
                        ),
                    )
                } else {
                    (
                        true,
                        timeline.last().copied(),
                        format!(
                            "IMPLIES_EVENTUALLY({p} -> {q}) holds across all {} point(s)",
                            timeline.len()
                        ),
                    )
                }
            }
        };

        Ok(LtlReport {
            kind: formula.kind_name().to_string(),
            satisfied,
            checked_timestamps: timeline,
            witness_or_counterexample_ts: witness,
            detail,
            trace,
        })
    }

    pub(crate) fn format_fact_display(&self, fid: FactId) -> String {
        let Some(f) = self.fact(fid) else {
            return format!("#{fid}");
        };
        let rel = self
            .link_def(f.link_id)
            .map(|l| l.name.as_str())
            .unwrap_or("?");
        let args: Vec<String> = f
            .args
            .iter()
            .map(|&oid| {
                if let Some(val) = self.object(oid).and_then(|o| o.value.as_ref()) {
                    match val {
                        Value::Int(i) => i.to_string(),
                        Value::Num(n) => format!("{n}"),
                        Value::Str(s) => format!("\"{s}\""),
                    }
                } else {
                    self.display_object(oid)
                }
            })
            .collect();
        format!("{rel}({})", args.join(", "))
    }
}
