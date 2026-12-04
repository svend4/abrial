use crate::ddl::ast::{FactAst, TermAst};
use crate::ddl::{parse_query_atom, resolve_fact_args};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{FactId, ObjectId, Value};
use crate::storage::Network;
use std::collections::{HashMap, HashSet};

/// Persistent provenance record for a fact created or updated by a production rule transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactProvenance {
    pub fact_id: FactId,
    pub root_trigger: String,
    pub derived_by_rule: Option<String>,
    pub steps_summary: Vec<String>,
    pub rejected_alternatives: Vec<String>,
    pub tx_hash: String,
}

/// One counterfactual suggestion computed and optionally verified on a cloned `Network`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhyNotSuggestion {
    pub target: String,
    pub description: String,
    pub candidate_expr: Option<String>,
    pub verified: bool,
}

/// Result of a counterfactual `Why-Not / What-If` rollback analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhyNotReport {
    pub expr: String,
    pub is_event: bool,
    pub succeeded: bool,
    pub rollback_reason: Option<String>,
    pub failed_rule: Option<String>,
    pub failed_contract: Option<String>,
    pub trace: Vec<String>,
    pub suggestions: Vec<WhyNotSuggestion>,
}

impl Network {
    /// Returns the rule-transaction provenance record for `fid`, if it was derived/updated by rules.
    pub fn why_fact(&self, fid: FactId) -> Option<&FactProvenance> {
        self.fact_provenance.get(&fid)
    }

    /// Runs `expr` (as a ground fact or transient event) on an isolated clone of `self`.
    /// When the transaction rolls back, diagnoses the failing rule/contract and computes
    /// counterfactual numeric adjustments, formally verifying each candidate fix on a clone!
    pub fn explain_why_not(&self, expr: &str, is_event: bool) -> AbrialResult<WhyNotReport> {
        let atom = parse_query_atom(expr)?;
        let fact_ast = FactAst {
            rel_name: atom.rel_name.clone(),
            args: atom.args.clone(),
            arg_roles: atom.arg_roles.clone(),
            meta: None,
            span: atom.span,
        };

        let mut probe = self.clone();
        let mut smap = HashMap::new();
        let (link_id, resolved_args) = resolve_fact_args(&mut probe, &fact_ast, &mut smap)?;

        let outcome = if is_event {
            probe.assert_event_tx(link_id, resolved_args)
        } else {
            probe.assert_fact_tx(link_id, resolved_args)
        };

        match outcome {
            Ok(report) => Ok(WhyNotReport {
                expr: expr.to_string(),
                is_event,
                succeeded: true,
                rollback_reason: None,
                failed_rule: None,
                failed_contract: None,
                trace: report.trace,
                suggestions: Vec::new(),
            }),
            Err(AbrialError::TransactionRollback {
                reason,
                trace,
                events,
            }) => {
                // Identify the deepest failing contract or rule from the rollback event stream.
                let mut failed_rule: Option<String> = None;
                let mut failed_contract: Option<String> = None;
                let mut captured_bindings: Vec<(String, String)> = Vec::new();
                for ev in events.iter().rev() {
                    if ev.kind == "contract_require_fail" || ev.kind == "contract_ensure_fail" {
                        if failed_contract.is_none() {
                            failed_contract = Some(ev.detail.clone());
                        }
                        if failed_rule.is_none() {
                            failed_rule = ev.rule_name.clone();
                        }
                        if captured_bindings.is_empty() && !ev.bindings.is_empty() {
                            captured_bindings = ev
                                .bindings
                                .iter()
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect();
                        }
                    } else if ev.kind == "backtrack" || ev.kind == "try_rule" {
                        if failed_rule.is_none() {
                            failed_rule = ev.rule_name.clone();
                        }
                        if captured_bindings.is_empty() && !ev.bindings.is_empty() {
                            captured_bindings = ev
                                .bindings
                                .iter()
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect();
                        }
                    }
                }

                // Collect numeric anchor hints from captured rule bindings (e.g. `Bf=100`).
                let mut numeric_anchors: Vec<i64> = vec![0, 1];
                for (_, val_str) in &captured_bindings {
                    if let Ok(iv) = val_str.trim().parse::<i64>() {
                        if !numeric_anchors.contains(&iv) {
                            numeric_anchors.push(iv);
                        }
                        for adj in [iv.saturating_sub(1), iv.saturating_add(1)] {
                            if !numeric_anchors.contains(&adj) {
                                numeric_anchors.push(adj);
                            }
                        }
                    }
                }

                let ldef = self.link_def(link_id).cloned();
                let normalized_args = if let Some(ref ld) = ldef {
                    crate::ddl::reorder_named_args(
                        ld,
                        &fact_ast.arg_roles,
                        &fact_ast.args,
                        false,
                        self.config().strict_v16,
                    )
                    .unwrap_or_else(|_| fact_ast.args.clone())
                } else {
                    fact_ast.args.clone()
                };

                let mut suggestions = Vec::new();

                // Strategy A: Counterfactual adjustment of numeric arguments in `expr` with exact binary search.
                for (arg_idx, term) in normalized_args.iter().enumerate() {
                    let orig_int = match term {
                        TermAst::Int(v) => Some(*v),
                        TermAst::Num(n) if n.is_finite() && (n - n.trunc()).abs() < 1e-9 => {
                            Some(n.trunc() as i64)
                        }
                        _ => None,
                    };
                    let Some(orig_v) = orig_int else {
                        continue;
                    };

                    let aspect_name = ldef
                        .as_ref()
                        .and_then(|l| l.aspects.get(arg_idx))
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| format!("arg{}", arg_idx + 1));

                    let test_arg_val = |cand_v: i64| -> bool {
                        let mut c_args = normalized_args.clone();
                        c_args[arg_idx] = match term {
                            TermAst::Num(_) => TermAst::Num(cand_v as f64),
                            _ => TermAst::Int(cand_v),
                        };
                        let cf = FactAst {
                            rel_name: fact_ast.rel_name.clone(),
                            args: c_args,
                            arg_roles: Vec::new(),
                            meta: None,
                            span: fact_ast.span,
                        };
                        try_exec_fact_on_clone(self, &cf, is_event)
                    };

                    let mut candidates: Vec<i64> = numeric_anchors.clone();
                    for delta in [-1, 1, -10, 10, -100, 100] {
                        candidates.push(orig_v.saturating_add(delta));
                    }
                    if orig_v > 0 {
                        candidates.push(orig_v / 2);
                    } else if orig_v < 0 {
                        candidates.push(orig_v.saturating_neg());
                    }

                    // Pick the succeeding candidate closest to `orig_v` and binary-search to the exact boundary!
                    let mut best_ok: Option<i64> = None;
                    for c in candidates {
                        if c == orig_v {
                            continue;
                        }
                        if test_arg_val(c) {
                            let closer = match best_ok {
                                None => true,
                                Some(prev) => {
                                    (c as i128 - orig_v as i128).abs()
                                        < (prev as i128 - orig_v as i128).abs()
                                }
                            };
                            if closer {
                                best_ok = Some(c);
                            }
                        }
                    }

                    if let Some(mut ok_v) = best_ok {
                        // Binary search between `ok_v` (succeeds) and `orig_v` (fails) for exact boundary.
                        let mut bad_v = orig_v;
                        for _ in 0..24 {
                            let diff = bad_v as i128 - ok_v as i128;
                            if diff.abs() <= 1 {
                                break;
                            }
                            let mid = (ok_v as i128 + diff / 2) as i64;
                            if mid == ok_v || mid == bad_v {
                                break;
                            }
                            if test_arg_val(mid) {
                                ok_v = mid;
                            } else {
                                bad_v = mid;
                            }
                        }

                        let delta = ok_v as i128 - orig_v as i128;
                        let direction = if delta < 0 {
                            format!(
                                "Decrease {aspect_name} from {orig_v} to <= {ok_v} (delta {delta})"
                            )
                        } else {
                            format!("Increase {aspect_name} from {orig_v} to >= {ok_v} (delta +{delta})")
                        };
                        let mut cand_args = normalized_args.clone();
                        cand_args[arg_idx] = match term {
                            TermAst::Num(_) => TermAst::Num(ok_v as f64),
                            _ => TermAst::Int(ok_v),
                        };
                        let cand_str = format_fact_preview(&fact_ast.rel_name, &cand_args);
                        suggestions.push(WhyNotSuggestion {
                            target: format!("arg #{} ({aspect_name})", arg_idx + 1),
                            description: direction,
                            candidate_expr: Some(cand_str),
                            verified: true,
                        });
                    }
                }

                // Strategy B: Counterfactual adjustment of existing DB numeric facts involving entities in `expr`.
                let mut expr_entity_oids: HashSet<ObjectId> = HashSet::new();
                for (arg_idx, term) in normalized_args.iter().enumerate() {
                    if let TermAst::Ident { path, .. } = term {
                        if path.len() == 1 {
                            if let Some(ref ld) = ldef {
                                if let Some(asp) = ld.aspects.get(arg_idx) {
                                    if let Some(oid) =
                                        self.find_item(asp.form.domain_class, &path[0])
                                    {
                                        expr_entity_oids.insert(oid);
                                    }
                                }
                            }
                        }
                    }
                }
                let expr_nums: Vec<i64> = normalized_args
                    .iter()
                    .filter_map(|t| match t {
                        TermAst::Int(v) => Some(*v),
                        TermAst::Num(n) if n.is_finite() => Some(n.trunc() as i64),
                        _ => None,
                    })
                    .collect();

                let mut seen_db_vals: HashSet<ObjectId> = HashSet::new();
                for &ent_oid in &expr_entity_oids {
                    let Some(inc) = self.obj_facts.get(&ent_oid) else {
                        continue;
                    };
                    for &(fid, _) in inc {
                        let Some(f) = self.fact(fid) else {
                            continue;
                        };
                        if f.is_nucleo
                            || f.is_event
                            || self.nucleo().is_auto_reflexive_link(f.link_id)
                        {
                            continue;
                        }
                        for &slot_oid in &f.args {
                            if !seen_db_vals.insert(slot_oid) {
                                continue;
                            }
                            let Some(Value::Int(cur_v)) =
                                self.object(slot_oid).and_then(|o| o.value.clone())
                            else {
                                continue;
                            };

                            let test_db_val = |new_db_v: i64| -> bool {
                                let mut cl = self.clone();
                                if cl.set_object_value(slot_oid, Value::Int(new_db_v)).is_err() {
                                    return false;
                                }
                                let cf = FactAst {
                                    rel_name: fact_ast.rel_name.clone(),
                                    args: normalized_args.clone(),
                                    arg_roles: Vec::new(),
                                    meta: None,
                                    span: fact_ast.span,
                                };
                                try_exec_fact_on_clone(&cl, &cf, is_event)
                            };

                            let mut db_cands = Vec::new();
                            for &ev in &expr_nums {
                                db_cands.push(ev);
                                db_cands.push(cur_v.saturating_add(ev));
                                db_cands.push(cur_v.saturating_sub(ev));
                            }
                            db_cands.push(cur_v.saturating_add(100));
                            db_cands.push(cur_v.saturating_sub(100));

                            let mut best_db_ok: Option<i64> = None;
                            for c in db_cands {
                                if c == cur_v {
                                    continue;
                                }
                                if test_db_val(c) {
                                    let closer = match best_db_ok {
                                        None => true,
                                        Some(prev) => {
                                            (c as i128 - cur_v as i128).abs()
                                                < (prev as i128 - cur_v as i128).abs()
                                        }
                                    };
                                    if closer {
                                        best_db_ok = Some(c);
                                    }
                                }
                            }

                            if let Some(mut ok_v) = best_db_ok {
                                let mut bad_v = cur_v;
                                for _ in 0..24 {
                                    let diff = bad_v as i128 - ok_v as i128;
                                    if diff.abs() <= 1 {
                                        break;
                                    }
                                    let mid = (ok_v as i128 + diff / 2) as i64;
                                    if mid == ok_v || mid == bad_v {
                                        break;
                                    }
                                    if test_db_val(mid) {
                                        ok_v = mid;
                                    } else {
                                        bad_v = mid;
                                    }
                                }
                                let rel = self
                                    .link_def(f.link_id)
                                    .map(|l| l.name.as_str())
                                    .unwrap_or("?");
                                let f_args: Vec<String> =
                                    f.args.iter().map(|&id| self.display_object(id)).collect();
                                let fact_label = format!("{rel}({})", f_args.join(", "));
                                let delta = ok_v as i128 - cur_v as i128;
                                let desc = if delta > 0 {
                                    format!(
                                        "Increase {fact_label} from {cur_v} to >= {ok_v} (delta +{delta})"
                                    )
                                } else {
                                    format!(
                                        "Decrease {fact_label} from {cur_v} to <= {ok_v} (delta {delta})"
                                    )
                                };
                                let updated_fact_args: Vec<String> = f
                                    .args
                                    .iter()
                                    .map(|&id| {
                                        if id == slot_oid {
                                            ok_v.to_string()
                                        } else {
                                            self.display_object(id)
                                        }
                                    })
                                    .collect();
                                suggestions.push(WhyNotSuggestion {
                                    target: fact_label,
                                    description: desc,
                                    candidate_expr: Some(format!(
                                        "{rel}({})",
                                        updated_fact_args.join(", ")
                                    )),
                                    verified: true,
                                });
                            }
                        }
                    }
                }

                // Strategy C: Diagnostic fallback if no verified numeric fix exists.
                if suggestions.is_empty() {
                    let target = failed_rule
                        .clone()
                        .unwrap_or_else(|| fact_ast.rel_name.clone());
                    let desc = if let Some(ref fc) = failed_contract {
                        format!("Satisfy failing contract before retrying: {fc}")
                    } else {
                        format!("Resolve rollback constraint: {reason}")
                    };
                    suggestions.push(WhyNotSuggestion {
                        target,
                        description: desc,
                        candidate_expr: None,
                        verified: false,
                    });
                }

                Ok(WhyNotReport {
                    expr: expr.to_string(),
                    is_event,
                    succeeded: false,
                    rollback_reason: Some(reason),
                    failed_rule,
                    failed_contract,
                    trace,
                    suggestions,
                })
            }
            Err(other) => Err(other),
        }
    }
}

fn try_exec_fact_on_clone(net: &Network, fact: &FactAst, is_event: bool) -> bool {
    let mut cl = net.clone();
    let mut smap = HashMap::new();
    let Ok((lid, args)) = resolve_fact_args(&mut cl, fact, &mut smap) else {
        return false;
    };
    if is_event {
        cl.assert_event_tx(lid, args).is_ok()
    } else {
        cl.assert_fact_tx(lid, args).is_ok()
    }
}

fn format_fact_preview(rel_name: &str, args: &[TermAst]) -> String {
    let rendered: Vec<String> = args
        .iter()
        .map(|t| match t {
            TermAst::Int(i) => i.to_string(),
            TermAst::Num(n) => format!("{n}"),
            TermAst::Str(s) => format!("\"{s}\""),
            TermAst::StructId { id, .. } => format!("#{id}"),
            TermAst::Ident {
                path,
                class_qualifier,
            } => match class_qualifier {
                Some(q) => format!("{}:{q}", path.join("\\")),
                None => path.join("\\"),
            },
        })
        .collect();
    format!("{rel_name}({})", rendered.join(", "))
}
