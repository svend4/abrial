//! Query execution planner & `EXPLAIN [ANALYZE]` diagnostics (`B3`, `C5`).

use crate::ddl::ast::{AssociationClause, CondAtomAst, Quantifier, TermAst};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, LinkType, ObjectId};
use crate::primitives::PrimitiveOp;
use crate::storage::Network;
use crate::vr::{QueryArg, QueryOptions};
use std::collections::HashSet;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[cfg(not(target_arch = "wasm32"))]
struct ExplainTimer(Instant);

#[cfg(not(target_arch = "wasm32"))]
impl ExplainTimer {
    fn start() -> Self {
        Self(Instant::now())
    }
    fn elapsed_us(&self) -> u64 {
        self.0.elapsed().as_micros() as u64
    }
}

#[cfg(target_arch = "wasm32")]
struct ExplainTimer;

#[cfg(target_arch = "wasm32")]
impl ExplainTimer {
    fn start() -> Self {
        Self
    }
    fn elapsed_us(&self) -> u64 {
        0
    }
}

/// One scheduled step inside a `VIRT` clause execution plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainStep {
    pub order: usize,
    pub atom: String,
    pub kind: String,
    pub strategy: String,
    pub priority: u32,
    pub estimated_rows: Option<usize>,
    pub bound_vars: Vec<String>,
}

/// Simulated execution schedule for one Horn clause of a `VIRT` association.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainClausePlan {
    pub clause_index: usize,
    pub head: String,
    pub recursive: bool,
    pub steps: Vec<ExplainStep>,
}

/// Complete `EXPLAIN` / `EXPLAIN ANALYZE` plan for a relational or virtual query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryPlan {
    pub expr: String,
    pub relation: String,
    pub relation_type: String,
    pub strategy: String,
    pub selected_slot: Option<String>,
    pub estimated_rows: usize,
    pub uses_tabling: bool,
    pub clauses: Vec<ExplainClausePlan>,
    pub recommendations: Vec<String>,
    pub analyzed: bool,
    pub actual_rows: Option<usize>,
    pub actual_steps: Option<usize>,
    pub elapsed_us: Option<u64>,
}

impl Network {
    /// Explains how `expr` will be executed (index selection, cardinality estimates, VR dynamic
    /// atom scheduling, tabling/recursion flags, and optimization hints). When `analyze == true`,
    /// also executes the query and reports actual row count, engine steps, and elapsed microseconds.
    pub fn explain_query(
        &self,
        expr: &str,
        options: QueryOptions,
        analyze: bool,
    ) -> AbrialResult<QueryPlan> {
        let (rel_name, args) = self.resolve_query_str_args(expr)?;
        let strict = self.config().strict_v16;
        let mut recommendations = Vec::new();

        // 1. Built-in primitive query
        if PrimitiveOp::resolve_for_call_with_config(&rel_name, args.len(), strict).is_some() {
            let mut plan = QueryPlan {
                expr: expr.to_string(),
                relation: rel_name,
                relation_type: "PRIM".to_string(),
                strategy: "PrimitiveEval".to_string(),
                selected_slot: None,
                estimated_rows: 1,
                uses_tabling: false,
                clauses: Vec::new(),
                recommendations,
                analyzed: analyze,
                actual_rows: None,
                actual_steps: None,
                elapsed_us: None,
            };
            if analyze {
                let t0 = ExplainTimer::start();
                let (res, steps) = self.query_str_with_steps(expr, options)?;
                plan.actual_rows = Some(res.rows.len());
                plan.actual_steps = Some(steps);
                plan.elapsed_us = Some(t0.elapsed_us());
            }
            return Ok(plan);
        }

        let link_id = self
            .link_id(&rel_name)
            .ok_or_else(|| AbrialError::Query(format!("unknown relation '{rel_name}'")))?;
        let ldef = &self.links[&link_id];
        if args.len() != ldef.arity() {
            return Err(AbrialError::ArityMismatch {
                relation: rel_name,
                expected: ldef.arity(),
                actual: args.len(),
            });
        }

        let mut plan = match ldef.ltype {
            LinkType::Real | LinkType::Event => {
                let (strategy, selected_slot, estimated_rows) =
                    self.estimate_real_lookup(link_id, &args);
                if selected_slot.is_none() && estimated_rows > 50 {
                    recommendations.push(format!(
                        "Full scan over {estimated_rows} facts of '{}'; bind at least one aspect slot to use O(1) AspectObjIndex/AspectValIndex",
                        ldef.name
                    ));
                }
                QueryPlan {
                    expr: expr.to_string(),
                    relation: ldef.name.clone(),
                    relation_type: ldef.ltype.as_str().to_string(),
                    strategy,
                    selected_slot,
                    estimated_rows,
                    uses_tabling: false,
                    clauses: Vec::new(),
                    recommendations,
                    analyzed: analyze,
                    actual_rows: None,
                    actual_steps: None,
                    elapsed_us: None,
                }
            }
            LinkType::Virt => {
                // Check computability constraints (`*` source aspects and non-target bound aspects).
                let mut missing_sources = Vec::new();
                let mut has_bound_non_target = false;
                for (asp, arg) in ldef.aspects.iter().zip(args.iter()) {
                    let is_bound = matches!(arg, QueryArg::BoundObj(_) | QueryArg::BoundVal(_));
                    if asp.form.is_source && !is_bound {
                        missing_sources.push(asp.name.clone());
                    }
                    if asp.form.aspect_type != AspectType::Target && is_bound {
                        has_bound_non_target = true;
                    }
                }
                if !options.allow_open_scan {
                    if !missing_sources.is_empty() {
                        recommendations.push(format!(
                            "Unbound required source aspect(s) (*): {} — bind them or set allow_open_scan=true",
                            missing_sources.join(", ")
                        ));
                    } else if !has_bound_non_target {
                        recommendations.push(format!(
                            "Virtual relation '{}' requires at least one bound non-target aspect (or allow_open_scan=true)",
                            ldef.name
                        ));
                    }
                }

                let clauses_ast = self
                    .associations
                    .get(&link_id)
                    .map(|a| a.clauses.as_slice())
                    .unwrap_or(&[]);
                let mut clauses = Vec::with_capacity(clauses_ast.len());
                let mut uses_tabling = false;
                let mut est_total = 0usize;

                for (cidx, clause) in clauses_ast.iter().enumerate() {
                    let cplan = self.plan_virt_clause(link_id, cidx, clause, &args, options);
                    if cplan.recursive {
                        uses_tabling = true;
                    }
                    let clause_est = cplan
                        .steps
                        .iter()
                        .filter_map(|s| s.estimated_rows)
                        .fold(1usize, |acc, r| acc.saturating_mul(r.max(1)).min(100_000));
                    est_total = est_total.saturating_add(clause_est);
                    if cplan.steps.iter().any(|s| s.priority == 0) {
                        recommendations.push(format!(
                            "Clause #{} of '{}' contains an unbound step (priority=0) under current input bindings",
                            cidx + 1,
                            ldef.name
                        ));
                    }
                    clauses.push(cplan);
                }

                if uses_tabling {
                    recommendations.push(format!(
                        "Recursive virtual relation '{}' detected — iterative fixpoint tabling prevents infinite cycles",
                        ldef.name
                    ));
                }

                QueryPlan {
                    expr: expr.to_string(),
                    relation: ldef.name.clone(),
                    relation_type: "VIRT".to_string(),
                    strategy: if uses_tabling {
                        "DynamicSchedule+Tabling".to_string()
                    } else {
                        "DynamicSchedule".to_string()
                    },
                    selected_slot: None,
                    estimated_rows: est_total,
                    uses_tabling,
                    clauses,
                    recommendations,
                    analyzed: analyze,
                    actual_rows: None,
                    actual_steps: None,
                    elapsed_us: None,
                }
            }
            LinkType::Prim => {
                let is_multi = self.custom_primitive(&ldef.name).is_some_and(|cp| cp.multi);
                QueryPlan {
                    expr: expr.to_string(),
                    relation: ldef.name.clone(),
                    relation_type: "CUSTOM_PRIM".to_string(),
                    strategy: if is_multi {
                        "CustomPrimitiveSandbox(Multi)".to_string()
                    } else {
                        "CustomPrimitiveSandbox".to_string()
                    },
                    selected_slot: None,
                    estimated_rows: 1,
                    uses_tabling: false,
                    clauses: Vec::new(),
                    recommendations,
                    analyzed: analyze,
                    actual_rows: None,
                    actual_steps: None,
                    elapsed_us: None,
                }
            }
        };

        if analyze {
            let t0 = ExplainTimer::start();
            let (res, steps) = self.query_str_with_steps(expr, options)?;
            plan.actual_rows = Some(res.rows.len());
            plan.actual_steps = Some(steps);
            plan.elapsed_us = Some(t0.elapsed_us());
        }

        Ok(plan)
    }

    fn estimate_real_lookup(
        &self,
        link_id: ObjectId,
        args: &[QueryArg],
    ) -> (String, Option<String>, usize) {
        let ldef = &self.links[&link_id];
        let mut best: Option<(String, String, usize)> = None;
        for (idx, arg) in args.iter().enumerate() {
            let asp_name = ldef
                .aspects
                .get(idx)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| format!("slot{idx}"));
            let candidate = match arg {
                QueryArg::BoundObj(oid) => {
                    let count = self.facts_for_slot_arg(link_id, idx, *oid).len();
                    Some((
                        format!("AspectObjIndex(slot {idx} '{asp_name}')"),
                        asp_name,
                        count,
                    ))
                }
                QueryArg::BoundVal(val) => {
                    let count = self.facts_for_slot_value_equiv(link_id, idx, val).len();
                    Some((
                        format!("AspectValIndex(slot {idx} '{asp_name}')"),
                        asp_name,
                        count,
                    ))
                }
                QueryArg::Var(_) | QueryArg::Wildcard => None,
            };
            if let Some((strat, slot, cnt)) = candidate {
                if best.as_ref().is_none_or(|(_, _, prev)| cnt < *prev) {
                    best = Some((strat, slot, cnt));
                }
            }
        }
        match best {
            Some((strat, slot, cnt)) => (strat, Some(slot), cnt),
            None => (
                "FullLinkScan".to_string(),
                None,
                self.facts_of_link(link_id).len(),
            ),
        }
    }

    fn plan_virt_clause(
        &self,
        link_id: ObjectId,
        clause_index: usize,
        clause: &AssociationClause,
        call_args: &[QueryArg],
        options: QueryOptions,
    ) -> ExplainClausePlan {
        let ldef = &self.links[&link_id];
        let mut bound_vars: HashSet<String> = HashSet::new();
        for (idx, (head_term, call_arg)) in
            clause.head_args.iter().zip(call_args.iter()).enumerate()
        {
            let is_pure_target = ldef
                .aspects
                .get(idx)
                .is_some_and(|a| a.form.aspect_type == AspectType::Target && !a.form.is_source);
            if !is_pure_target && matches!(call_arg, QueryArg::BoundObj(_) | QueryArg::BoundVal(_))
            {
                if let Some(v) = head_term.simple_ident().filter(|&v| v != "_") {
                    bound_vars.insert(v.to_string());
                }
            }
        }

        let recursive = clause.body.iter().any(|a| a.rel_name == clause.rel_name);

        let mut pending: Vec<CondAtomAst> = clause.body.clone();
        let mut steps = Vec::with_capacity(pending.len());
        let mut order = 0usize;

        while !pending.is_empty() {
            let mut best_idx = 0usize;
            let mut best_prio = self.plan_atom_priority(&pending[0], &bound_vars, options);
            for (i, atom) in pending.iter().enumerate().skip(1) {
                let p = self.plan_atom_priority(atom, &bound_vars, options);
                if p > best_prio {
                    best_prio = p;
                    best_idx = i;
                }
            }
            let atom = pending.remove(best_idx);
            order += 1;
            let (kind, strategy, est_rows) = self.describe_body_step(&atom, &bound_vars);

            // Positive atoms bind their variable arguments for subsequent steps.
            if atom.quantifier != Quantifier::Neg {
                for term in &atom.args {
                    if let Some(v) = term.simple_ident().filter(|&v| v != "_") {
                        bound_vars.insert(v.to_string());
                    }
                }
            }

            let mut sorted_bound: Vec<String> = bound_vars.iter().cloned().collect();
            sorted_bound.sort();
            steps.push(ExplainStep {
                order,
                atom: format_plan_atom(&atom),
                kind,
                strategy,
                priority: best_prio,
                estimated_rows: est_rows,
                bound_vars: sorted_bound,
            });
        }

        let head_args_str: Vec<String> = clause.head_args.iter().map(format_plan_term).collect();
        ExplainClausePlan {
            clause_index,
            head: format!("{}({})", clause.rel_name, head_args_str.join(", ")),
            recursive,
            steps,
        }
    }

    fn plan_atom_priority(
        &self,
        atom: &CondAtomAst,
        bound_vars: &HashSet<String>,
        options: QueryOptions,
    ) -> u32 {
        let is_bound = |t: &TermAst| -> bool {
            match t {
                TermAst::Int(_) | TermAst::Num(_) | TermAst::Str(_) | TermAst::StructId { .. } => {
                    true
                }
                TermAst::Ident {
                    path,
                    class_qualifier,
                } => {
                    class_qualifier.is_some()
                        || path.len() > 1
                        || (path[0] != "_" && bound_vars.contains(&path[0]))
                }
            }
        };

        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.config().strict_v16,
        ) {
            if op == PrimitiveOp::Cosine && atom.args.len() == 3 {
                return if is_bound(&atom.args[0]) && is_bound(&atom.args[1]) {
                    90
                } else {
                    0
                };
            }
            if atom.args.len() != 2 {
                return 1;
            }
            let lb = is_bound(&atom.args[0]);
            let rb = is_bound(&atom.args[1]);
            if op.is_comparison() {
                return if lb && rb { 100 } else { 0 };
            }
            if op.is_mutating_arith_or_cat() {
                return if lb && rb { 95 } else { 0 };
            }
            if op.is_constructor_or_converter() || op == PrimitiveOp::Name {
                return if rb { 92 } else { 0 };
            }
            if matches!(op, PrimitiveOp::Let | PrimitiveOp::Set) {
                return if rb { 90 } else { 0 };
            }
            return 1;
        }

        let Some(lid) = self.link_id(&atom.rel_name) else {
            return 1;
        };
        let ldef = &self.links[&lid];
        let total = atom.args.len();
        let bound_count = atom.args.iter().filter(|t| is_bound(t)).count();
        let base = match ldef.ltype {
            LinkType::Real | LinkType::Event => {
                if bound_count == total {
                    98
                } else if bound_count > 0 {
                    70 + (bound_count as u32).min(10)
                } else {
                    20
                }
            }
            LinkType::Virt => {
                let mut sources_ok = true;
                let mut bound_non_target = 0usize;
                for (asp, term) in ldef.aspects.iter().zip(atom.args.iter()) {
                    let b = is_bound(term);
                    if asp.form.is_source && !b {
                        sources_ok = false;
                        break;
                    }
                    if asp.form.aspect_type != AspectType::Target && b {
                        bound_non_target += 1;
                    }
                }
                if !sources_ok || (bound_non_target == 0 && !options.allow_open_scan) {
                    0
                } else {
                    60 + (bound_non_target as u32).min(10)
                }
            }
            LinkType::Prim => {
                if let Some(cdef) = self.custom_primitive(&atom.rel_name) {
                    let all_in_bound = atom
                        .args
                        .iter()
                        .take(cdef.inputs.len())
                        .all(|t| is_bound(t));
                    if all_in_bound {
                        90
                    } else {
                        0
                    }
                } else {
                    1
                }
            }
        };

        match atom.quantifier {
            Quantifier::None => base,
            Quantifier::Once => {
                if base == 0 {
                    0
                } else {
                    base.min(50)
                }
            }
            Quantifier::Rep => {
                if base == 0 {
                    0
                } else {
                    base.min(55)
                }
            }
            Quantifier::Neg => {
                if base == 0 {
                    0
                } else if bound_count == total {
                    85
                } else {
                    15
                }
            }
        }
    }

    fn describe_body_step(
        &self,
        atom: &CondAtomAst,
        bound_vars: &HashSet<String>,
    ) -> (String, String, Option<usize>) {
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.config().strict_v16,
        ) {
            let strat = if op.is_comparison() {
                "PrimitiveFilter"
            } else if op.is_mutating_arith_or_cat() {
                "PrimitiveMutate"
            } else {
                "PrimitiveConstruct"
            };
            return ("PRIM".to_string(), strat.to_string(), Some(1));
        }

        let Some(lid) = self.link_id(&atom.rel_name) else {
            return ("UNKNOWN".to_string(), "MissingRelation".to_string(), None);
        };
        let ldef = &self.links[&lid];
        let kind = match atom.quantifier {
            Quantifier::Neg => "NEG",
            Quantifier::Once => "ONCE",
            Quantifier::Rep => "REP",
            Quantifier::None => ldef.ltype.as_str(),
        }
        .to_string();

        match ldef.ltype {
            LinkType::Real | LinkType::Event => {
                let total_facts = self.facts_of_link(lid).len();
                let bound_slots: Vec<String> = atom
                    .args
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| {
                        let b = match t {
                            TermAst::Int(_)
                            | TermAst::Num(_)
                            | TermAst::Str(_)
                            | TermAst::StructId { .. } => true,
                            TermAst::Ident {
                                path,
                                class_qualifier,
                            } => {
                                class_qualifier.is_some()
                                    || path.len() > 1
                                    || (path[0] != "_" && bound_vars.contains(&path[0]))
                            }
                        };
                        if b {
                            Some(
                                ldef.aspects
                                    .get(i)
                                    .map(|a| format!("slot {i} '{}'", a.name))
                                    .unwrap_or_else(|| format!("slot {i}")),
                            )
                        } else {
                            None
                        }
                    })
                    .collect();
                if bound_slots.is_empty() {
                    (kind, "FullLinkScan".to_string(), Some(total_facts))
                } else {
                    let est = if total_facts == 0 {
                        0
                    } else if bound_slots.len() == ldef.arity() {
                        1
                    } else {
                        (total_facts / 4).max(1)
                    };
                    (
                        kind,
                        format!("IndexedLookup({})", bound_slots.join(", ")),
                        Some(est),
                    )
                }
            }
            LinkType::Virt => (kind, "VirtEval".to_string(), None),
            LinkType::Prim => (kind, "PrimitiveEval".to_string(), Some(1)),
        }
    }
}

fn format_plan_atom(atom: &CondAtomAst) -> String {
    let q = match atom.quantifier {
        Quantifier::None => "",
        Quantifier::Neg => "~",
        Quantifier::Once => "^",
        Quantifier::Rep => "@",
    };
    let args: Vec<String> = atom.args.iter().map(format_plan_term).collect();
    format!("{q}{}({})", atom.rel_name, args.join(", "))
}

fn format_plan_term(t: &TermAst) -> String {
    match t {
        TermAst::Int(i) => i.to_string(),
        TermAst::Num(n) => format!("{n}"),
        TermAst::Str(s) => format!("\"{s}\""),
        TermAst::StructId {
            id,
            class_qualifier,
        } => match class_qualifier {
            Some(c) => format!("#{id}:{c}"),
            None => format!("#{id}"),
        },
        TermAst::Ident {
            path,
            class_qualifier,
        } => match class_qualifier {
            Some(c) => format!("{}:{c}", path.join("\\")),
            None => path.join("\\"),
        },
    }
}
