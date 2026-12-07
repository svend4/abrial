use crate::ddl::ast::{AssociationClause, CondAtomAst, Quantifier, TermAst};
use crate::ddl::parse_query_atom;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, FactId, LinkType, ObjectId, Value};
use crate::primitives::{
    apply_construct_or_convert, apply_mutating_op, coerce_for_let, eval_comparison, values_equal,
    PrimitiveOp,
};
use crate::storage::Network;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One argument in a query against a `REAL`, `VIRT`, `EVENT`, or `PRIM` relation.
#[derive(Debug, Clone, PartialEq)]
pub enum QueryArg {
    BoundObj(ObjectId),
    BoundVal(Value),
    Var(String),
    Wildcard,
}

/// Evaluation options for virtual association & relational queries.
#[derive(Debug, Clone, Copy)]
pub struct QueryOptions {
    /// When `false` (classic Abrial default, `vr.htm:430-463`), rejects unbound scans of virtual associations.
    pub allow_open_scan: bool,
    /// When `true`, attaches a full derivation/provenance tree to every returned row.
    pub record_trace: bool,
    pub max_depth: usize,
    pub max_steps: usize,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            allow_open_scan: false,
            record_trace: false,
            max_depth: 64,
            max_steps: 100_000,
        }
    }
}

/// Provenance derivation node showing how a query tuple was proved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivationNode {
    pub atom: String,
    pub kind: String,
    pub fact_id: Option<FactId>,
    pub object_ids: Vec<ObjectId>,
    pub bindings: BTreeMap<String, String>,
    pub children: Vec<DerivationNode>,
}

/// One resolved answer row (may have 0 columns when all query arguments are ground, per `vr.htm:474-481`).
#[derive(Debug, Clone, PartialEq)]
pub struct QueryRow {
    pub bindings: BTreeMap<String, String>,
    pub object_ids: BTreeMap<String, ObjectId>,
    pub values: BTreeMap<String, Value>,
    pub trace: Option<DerivationNode>,
}

/// Query result table returned by `Network::query`.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryResult {
    pub relation: String,
    pub columns: Vec<String>,
    pub rows: Vec<QueryRow>,
}

impl QueryResult {
    pub fn is_true(&self) -> bool {
        !self.rows.is_empty()
    }
}

#[derive(Debug, Clone)]
enum Binding {
    Obj(ObjectId),
    Temp(usize),
}

#[derive(Debug, Clone)]
struct EvalFrame {
    env: BTreeMap<String, Binding>,
    temps: Vec<Value>,
}

impl EvalFrame {
    fn new() -> Self {
        Self {
            env: BTreeMap::new(),
            temps: Vec::new(),
        }
    }

    fn alloc_temp(&mut self, val: Value) -> usize {
        let idx = self.temps.len();
        self.temps.push(val);
        idx
    }

    fn get_obj(&self, var: &str) -> Option<ObjectId> {
        match self.env.get(var) {
            Some(Binding::Obj(id)) => Some(*id),
            _ => None,
        }
    }

    fn get_val(&self, net: &Network, var: &str) -> Option<Value> {
        match self.env.get(var) {
            Some(Binding::Temp(idx)) => self.temps.get(*idx).cloned(),
            Some(Binding::Obj(id)) => net.object(*id).and_then(|o| o.value.clone()),
            None => None,
        }
    }

    fn unify_obj(&mut self, net: &Network, var: &str, oid: ObjectId) -> bool {
        match self.env.get(var) {
            Some(Binding::Obj(prev_oid)) => net.objects_equal(*prev_oid, oid),
            Some(Binding::Temp(tidx)) => {
                let pv = &self.temps[*tidx];
                net.object(oid)
                    .and_then(|o| o.value.as_ref())
                    .is_some_and(|v| values_equal(v, pv))
            }
            None => {
                self.env.insert(var.to_string(), Binding::Obj(oid));
                true
            }
        }
    }

    fn unify_val(&mut self, net: &Network, var: &str, val: Value) -> bool {
        match self.env.get(var) {
            Some(Binding::Obj(prev_oid)) => net
                .object(*prev_oid)
                .and_then(|o| o.value.as_ref())
                .is_some_and(|v| values_equal(v, &val)),
            Some(Binding::Temp(tidx)) => values_equal(&self.temps[*tidx], &val),
            None => {
                let tidx = self.alloc_temp(val);
                self.env.insert(var.to_string(), Binding::Temp(tidx));
                true
            }
        }
    }

    fn display_binding(&self, net: &Network, b: &Binding) -> String {
        match b {
            Binding::Obj(id) => net.display_object(*id),
            Binding::Temp(idx) => self
                .temps
                .get(*idx)
                .map(|v| v.format_ddl())
                .unwrap_or_else(|| "<unset>".to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum CanonicalArg {
    Obj(ObjectId),
    Val(Value),
    Free,
}

type GoalKey = (ObjectId, Vec<CanonicalArg>);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum TupleSlot {
    Obj(ObjectId),
    Val(Value),
}

struct VrEvaluator<'a> {
    net: &'a Network,
    options: QueryOptions,
    steps: usize,
    /// Active recursive `VIRT` goals on the current call stack (cycle detection / tabling).
    active_goals: HashSet<GoalKey>,
    /// Goals that encountered a recursive cycle during their current evaluation pass.
    hit_cycles: HashSet<GoalKey>,
    /// Tabling cache mapping a recursive `GoalKey` to its discovered positional answer tuples.
    memo: HashMap<GoalKey, Vec<Vec<Option<TupleSlot>>>>,
}

impl<'a> VrEvaluator<'a> {
    fn tick(&mut self) -> AbrialResult<()> {
        self.steps += 1;
        if self.steps > self.options.max_steps {
            return Err(AbrialError::StepLimitExceeded(self.options.max_steps));
        }
        Ok(())
    }

    fn eval_call(
        &mut self,
        rel_name: &str,
        args: &[QueryArg],
        depth: usize,
    ) -> AbrialResult<Vec<(EvalFrame, Option<DerivationNode>)>> {
        self.tick()?;
        if depth > self.options.max_depth {
            return Err(AbrialError::StepLimitExceeded(self.options.max_depth));
        }

        // Check built-in primitive first (respecting arity & strict_v16 so 3-ary Nucleo `NAME`
        // or user-defined `MOD`/`STRLEN` in strict v1.6 mode are not shadowed).
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            rel_name,
            args.len(),
            self.net.config().strict_v16,
        ) {
            let mut frame = EvalFrame::new();
            let atom_terms: Vec<TermAst> = args.iter().map(query_arg_to_term).collect();
            let atom = CondAtomAst {
                quantifier: Quantifier::None,
                rel_name: rel_name.to_string(),
                args: atom_terms,
                arg_roles: Vec::new(),
                span: Default::default(),
            };
            let ok = self.eval_primitive(op, &atom, &mut frame)?;
            if ok {
                let trace = self.make_trace(&atom, "PRIM", &frame, Vec::new());
                return Ok(vec![(frame, trace)]);
            }
            return Ok(Vec::new());
        }

        let link_id = self
            .net
            .link_id(rel_name)
            .ok_or_else(|| AbrialError::Query(format!("unknown relation '{rel_name}'")))?;
        let ldef = &self.net.links[&link_id];
        if args.len() != ldef.arity() {
            return Err(AbrialError::ArityMismatch {
                relation: rel_name.to_string(),
                expected: ldef.arity(),
                actual: args.len(),
            });
        }

        match ldef.ltype {
            LinkType::Real | LinkType::Event => self.eval_real_call(link_id, args),
            LinkType::Virt => self.eval_virt_call(link_id, args, depth),
            LinkType::Prim => self.eval_custom_prim_call(rel_name, args),
        }
    }

    fn eval_custom_prim_call(
        &mut self,
        rel_name: &str,
        args: &[QueryArg],
    ) -> AbrialResult<Vec<(EvalFrame, Option<DerivationNode>)>> {
        let Some(def) = self.net.custom_primitive(rel_name) else {
            return Err(AbrialError::Query(format!(
                "primitive '{rel_name}' has no executable implementation"
            )));
        };
        let n_in = def.inputs.len();
        if args.len() != n_in + 1 {
            return Err(AbrialError::ArityMismatch {
                relation: rel_name.to_string(),
                expected: n_in + 1,
                actual: args.len(),
            });
        }
        let mut input_vals = Vec::with_capacity(n_in);
        for arg in &args[..n_in] {
            let val = match arg {
                QueryArg::BoundVal(v) => v.clone(),
                QueryArg::BoundObj(oid) => self
                    .net
                    .object(*oid)
                    .and_then(|o| o.value.clone())
                    .unwrap_or_else(|| Value::Str(self.net.display_object(*oid))),
                QueryArg::Var(_) | QueryArg::Wildcard => {
                    return Err(AbrialError::Query(format!(
                        "custom primitive '{rel_name}' requires all {} input argument(s) to be bound",
                        n_in
                    )));
                }
            };
            input_vals.push(val);
        }

        let outputs = crate::custom_prim::eval_custom_primitive(def, &input_vals)?;
        let out_arg = &args[n_in];
        let mut rows = Vec::new();
        for out_val in outputs {
            let mut frame = EvalFrame::new();
            let matched = match out_arg {
                QueryArg::Wildcard => true,
                QueryArg::Var(v) => frame.unify_val(self.net, v, out_val),
                QueryArg::BoundVal(expected) => values_equal(expected, &out_val),
                QueryArg::BoundObj(oid) => self
                    .net
                    .object(*oid)
                    .and_then(|o| o.value.as_ref())
                    .is_some_and(|v| values_equal(v, &out_val)),
            };
            if matched {
                let trace = if self.options.record_trace {
                    let atom_terms: Vec<TermAst> = args.iter().map(query_arg_to_term).collect();
                    let atom = CondAtomAst {
                        quantifier: Quantifier::None,
                        rel_name: rel_name.to_string(),
                        args: atom_terms,
                        arg_roles: Vec::new(),
                        span: Default::default(),
                    };
                    self.make_trace(&atom, "CUSTOM_PRIM", &frame, Vec::new())
                } else {
                    None
                };
                rows.push((frame, trace));
            }
        }
        Ok(rows)
    }

    fn eval_real_call(
        &mut self,
        link_id: ObjectId,
        args: &[QueryArg],
    ) -> AbrialResult<Vec<(EvalFrame, Option<DerivationNode>)>> {
        self.tick()?;
        let ldef = &self.net.links[&link_id];

        // Choose the most selective bound slot for symmetric O(1) index lookup.
        let mut best_candidates: Option<Vec<crate::ids::FactId>> = None;
        for (idx, arg) in args.iter().enumerate() {
            let cands = match arg {
                QueryArg::BoundObj(oid) => Some(self.net.facts_for_slot_arg(link_id, idx, *oid)),
                QueryArg::BoundVal(val) => {
                    let mut list = self.net.facts_for_slot_value(link_id, idx, val);
                    let alt_val = match val {
                        Value::Int(i) => Some(Value::num(*i as f64)),
                        Value::Num(n)
                            if n.is_finite()
                                && (n - n.trunc()).abs() < 1e-12
                                && *n >= (i64::MIN as f64)
                                && *n <= (i64::MAX as f64) =>
                        {
                            Some(Value::Int(n.trunc() as i64))
                        }
                        _ => None,
                    };
                    if let Some(av) = alt_val {
                        for fid in self.net.facts_for_slot_value(link_id, idx, &av) {
                            if !list.contains(&fid) {
                                list.push(fid);
                            }
                        }
                    }
                    Some(list)
                }
                QueryArg::Var(_) | QueryArg::Wildcard => None,
            };
            if let Some(list) = cands {
                let replace = match &best_candidates {
                    None => true,
                    Some(prev) => list.len() < prev.len(),
                };
                if replace {
                    best_candidates = Some(list);
                }
            }
        }

        let candidates = best_candidates.unwrap_or_else(|| self.net.facts_of_link(link_id));
        let mut results = Vec::new();

        for fid in candidates {
            let Some(fact) = self.net.fact(fid) else {
                continue;
            };
            let mut frame = EvalFrame::new();
            let mut matched = true;
            for (arg, &fact_oid) in args.iter().zip(fact.args.iter()) {
                match arg {
                    QueryArg::Wildcard => {}
                    QueryArg::BoundObj(expected) => {
                        if !self.net.objects_equal(*expected, fact_oid) {
                            matched = false;
                            break;
                        }
                    }
                    QueryArg::BoundVal(expected_val) => {
                        let actual = self.net.object(fact_oid).and_then(|o| o.value.as_ref());
                        if !actual.is_some_and(|v| values_equal(v, expected_val)) {
                            matched = false;
                            break;
                        }
                    }
                    QueryArg::Var(vname) => {
                        if let Some(prev) = frame.env.get(vname) {
                            match prev {
                                Binding::Obj(prev_oid) => {
                                    if !self.net.objects_equal(*prev_oid, fact_oid) {
                                        matched = false;
                                        break;
                                    }
                                }
                                Binding::Temp(tidx) => {
                                    let pv = &frame.temps[*tidx];
                                    let av =
                                        self.net.object(fact_oid).and_then(|o| o.value.as_ref());
                                    if !av.is_some_and(|v| values_equal(v, pv)) {
                                        matched = false;
                                        break;
                                    }
                                }
                            }
                        } else {
                            frame.env.insert(vname.clone(), Binding::Obj(fact_oid));
                        }
                    }
                }
            }
            if matched {
                let trace = if self.options.record_trace {
                    let arg_strs: Vec<String> = fact
                        .args
                        .iter()
                        .map(|&id| self.net.display_object(id))
                        .collect();
                    Some(DerivationNode {
                        atom: format!("{}({})", ldef.name, arg_strs.join(", ")),
                        kind: ldef.ltype.as_str().to_string(),
                        fact_id: Some(fid),
                        object_ids: fact.args.clone(),
                        bindings: frame
                            .env
                            .iter()
                            .map(|(k, b)| (k.clone(), frame.display_binding(self.net, b)))
                            .collect(),
                        children: Vec::new(),
                    })
                } else {
                    None
                };
                results.push((frame, trace));
            }
        }
        Ok(results)
    }

    fn eval_virt_call(
        &mut self,
        link_id: ObjectId,
        args: &[QueryArg],
        depth: usize,
    ) -> AbrialResult<Vec<(EvalFrame, Option<DerivationNode>)>> {
        let ldef = &self.net.links[&link_id];

        // Check Abrial computability rule (`ddl.htm:273-276`, `vr.htm:430-463`):
        // all `*` source aspects MUST be bound AND at least one non-target aspect MUST be bound.
        if !self.options.allow_open_scan {
            let mut has_bound_non_target = false;
            for (asp, arg) in ldef.aspects.iter().zip(args.iter()) {
                let is_bound = matches!(arg, QueryArg::BoundObj(_) | QueryArg::BoundVal(_));
                if asp.form.is_source && !is_bound {
                    return Err(AbrialError::UnboundAssociation(ldef.name.clone()));
                }
                if asp.form.aspect_type != AspectType::Target && is_bound {
                    has_bound_non_target = true;
                }
            }
            if !has_bound_non_target {
                return Err(AbrialError::UnboundAssociation(ldef.name.clone()));
            }
        }

        let Some(assoc) = self.net.associations.get(&link_id) else {
            return Ok(Vec::new());
        };
        let clauses: Vec<AssociationClause> = assoc.clauses.clone();

        // Build canonical tabling key for recursive cycle detection (handles both cyclic graphs
        // and left-recursive VRs via iterative fixpoint without hitting `StepLimitExceeded`).
        let key: GoalKey = (
            link_id,
            args.iter()
                .enumerate()
                .map(|(idx, arg)| {
                    let asp = &ldef.aspects[idx];
                    if asp.form.aspect_type == AspectType::Target && !asp.form.is_source {
                        return CanonicalArg::Free;
                    }
                    match arg {
                        QueryArg::BoundObj(id) => CanonicalArg::Obj(*id),
                        QueryArg::BoundVal(v) => CanonicalArg::Val(v.clone()),
                        QueryArg::Var(_) | QueryArg::Wildcard => CanonicalArg::Free,
                    }
                })
                .collect(),
        );

        // If this exact goal is already active on the call stack, record the cycle hit and
        // project whatever converged tuples have been discovered so far in `memo`.
        if self.active_goals.contains(&key) {
            self.hit_cycles.insert(key.clone());
            let cached = self.memo.get(&key).cloned().unwrap_or_default();
            return Ok(self.project_tuples_onto_caller(link_id, &cached, args));
        }

        self.active_goals.insert(key.clone());
        self.hit_cycles.remove(&key);

        let final_results;
        loop {
            let pass_rows = self.eval_virt_clauses_once(link_id, &clauses, args, depth)?;
            let cycled = self.hit_cycles.remove(&key);

            if !cycled && !self.memo.contains_key(&key) {
                // Ordinary acyclic VR: preserve exact bag semantics & full provenance traces.
                final_results = pass_rows
                    .into_iter()
                    .map(|(frame, _, trace)| (frame, trace))
                    .collect();
                break;
            }

            // Recursive cycle detected: collect unique positional tuples and iterate until fixpoint.
            let mut unique_set: HashSet<Vec<Option<TupleSlot>>> = HashSet::new();
            let mut unique_tuples: Vec<Vec<Option<TupleSlot>>> = Vec::new();
            let mut unique_results: Vec<(EvalFrame, Option<DerivationNode>)> = Vec::new();

            if let Some(prev) = self.memo.get(&key) {
                for t in prev {
                    if unique_set.insert(t.clone()) {
                        unique_tuples.push(t.clone());
                    }
                }
            }
            let prev_len = unique_tuples.len();

            for (frame, tuple, trace) in pass_rows {
                if unique_set.insert(tuple.clone()) {
                    unique_tuples.push(tuple);
                    unique_results.push((frame, trace));
                }
            }

            if unique_tuples.len() > prev_len {
                self.memo.insert(key.clone(), unique_tuples);
                self.tick()?;
                continue;
            }

            // Fixpoint reached! Project the converged unique tuples cleanly onto caller's args.
            if self.memo.contains_key(&key) {
                let converged = self.memo.get(&key).cloned().unwrap_or_default();
                final_results = self.project_tuples_onto_caller(link_id, &converged, args);
            } else {
                final_results = unique_results;
            }
            break;
        }

        self.active_goals.remove(&key);
        // Clear partial memo entries when returning inside an enclosing recursive SCC.
        if !self.active_goals.is_empty() {
            self.memo.remove(&key);
        }
        Ok(final_results)
    }

    fn eval_virt_clauses_once(
        &mut self,
        link_id: ObjectId,
        clauses: &[AssociationClause],
        args: &[QueryArg],
        depth: usize,
    ) -> AbrialResult<Vec<(EvalFrame, Vec<Option<TupleSlot>>, Option<DerivationNode>)>> {
        let ldef = &self.net.links[&link_id];
        let mut all_results = Vec::new();

        for clause in clauses {
            // Build local clause frame by unifying head args with caller's `args`.
            let mut local_frame = EvalFrame::new();
            let mut head_vars = HashSet::new();
            let mut unify_ok = true;

            for (idx, (head_term, call_arg)) in clause.head_args.iter().zip(args.iter()).enumerate()
            {
                let asp = &ldef.aspects[idx];
                let dom_cls = asp.form.domain_class;
                // Pure `TARGET` aspects (`[T]`, not `[*T]`) are computed by the body and verified
                // against `call_arg` at exit projection so ground queries like `LR(W1, 5)` succeed!
                let is_pure_target =
                    asp.form.aspect_type == AspectType::Target && !asp.form.is_source;
                if let Some(hvar) = head_term.simple_ident().filter(|&v| v != "_") {
                    head_vars.insert(hvar.to_string());
                    if is_pure_target {
                        continue;
                    }
                    match call_arg {
                        QueryArg::BoundObj(oid) => {
                            if !local_frame.unify_obj(self.net, hvar, *oid) {
                                unify_ok = false;
                                break;
                            }
                        }
                        QueryArg::BoundVal(val) => {
                            if !local_frame.unify_val(self.net, hvar, val.clone()) {
                                unify_ok = false;
                                break;
                            }
                        }
                        QueryArg::Var(_) | QueryArg::Wildcard => {}
                    }
                } else {
                    // Constant in association head
                    let expected = self.resolve_constant_term(head_term, dom_cls)?;
                    match (expected, call_arg) {
                        (Some(QueryArg::BoundObj(eoid)), QueryArg::BoundObj(coid)) => {
                            if !self.net.objects_equal(eoid, *coid) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (Some(QueryArg::BoundVal(ev)), QueryArg::BoundVal(cv)) => {
                            if !values_equal(&ev, cv) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (Some(QueryArg::BoundVal(ev)), QueryArg::BoundObj(coid)) => {
                            let av = self.net.object(*coid).and_then(|o| o.value.as_ref());
                            if !av.is_some_and(|v| values_equal(v, &ev)) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (Some(QueryArg::BoundObj(eoid)), QueryArg::BoundVal(cv)) => {
                            let ev = self.net.object(eoid).and_then(|o| o.value.as_ref());
                            if !ev.is_some_and(|v| values_equal(v, cv)) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (None, _) => {
                            unify_ok = false;
                            break;
                        }
                        _ => {}
                    }
                }
            }
            if !unify_ok {
                continue;
            }

            // Evaluate body conjunction with dynamic atom scheduling & backtracking.
            let body_solutions =
                self.eval_body_pending(&clause.body, local_frame, &head_vars, depth + 1)?;

            // Project clause head bindings back onto caller's `QueryArg::Var`s.
            for (sol_frame, child_traces) in body_solutions {
                let mut caller_frame = EvalFrame::new();
                let mut tuple = Vec::with_capacity(args.len());
                let mut proj_ok = true;

                for (idx, (head_term, call_arg)) in
                    clause.head_args.iter().zip(args.iter()).enumerate()
                {
                    let dom_cls = ldef.aspects[idx].form.domain_class;
                    let resolved_head = if head_term.simple_ident() == Some("_") {
                        Some(QueryArg::Wildcard)
                    } else if let Some(hvar) = head_term.simple_ident() {
                        match sol_frame.env.get(hvar) {
                            Some(Binding::Obj(oid)) => Some(QueryArg::BoundObj(*oid)),
                            Some(Binding::Temp(tidx)) => {
                                Some(QueryArg::BoundVal(sol_frame.temps[*tidx].clone()))
                            }
                            None => None,
                        }
                    } else {
                        self.resolve_constant_term(head_term, dom_cls)?
                    };

                    tuple.push(match &resolved_head {
                        Some(QueryArg::BoundObj(oid)) => Some(TupleSlot::Obj(*oid)),
                        Some(QueryArg::BoundVal(v)) => Some(TupleSlot::Val(v.clone())),
                        _ => None,
                    });

                    match call_arg {
                        QueryArg::Wildcard => {}
                        QueryArg::BoundObj(expected) => match resolved_head {
                            Some(QueryArg::BoundObj(actual))
                                if self.net.objects_equal(*expected, actual) => {}
                            Some(QueryArg::BoundVal(actual_v))
                                if self
                                    .net
                                    .object(*expected)
                                    .and_then(|o| o.value.as_ref())
                                    .is_some_and(|ev| values_equal(ev, &actual_v)) => {}
                            _ => {
                                proj_ok = false;
                                break;
                            }
                        },
                        QueryArg::BoundVal(expected_v) => match resolved_head {
                            Some(QueryArg::BoundVal(actual_v))
                                if values_equal(expected_v, &actual_v) => {}
                            Some(QueryArg::BoundObj(actual_o))
                                if self
                                    .net
                                    .object(actual_o)
                                    .and_then(|o| o.value.as_ref())
                                    .is_some_and(|av| values_equal(expected_v, av)) => {}
                            _ => {
                                proj_ok = false;
                                break;
                            }
                        },
                        QueryArg::Var(cvar) => match resolved_head {
                            Some(QueryArg::BoundObj(oid)) => {
                                if !caller_frame.unify_obj(self.net, cvar, oid) {
                                    proj_ok = false;
                                    break;
                                }
                            }
                            Some(QueryArg::BoundVal(val)) => {
                                if !caller_frame.unify_val(self.net, cvar, val) {
                                    proj_ok = false;
                                    break;
                                }
                            }
                            _ => {
                                proj_ok = false;
                                break;
                            }
                        },
                    }
                }

                if proj_ok {
                    let trace = if self.options.record_trace {
                        let rendered_head: Vec<String> = clause
                            .head_args
                            .iter()
                            .map(|t| match t.simple_ident() {
                                Some(v) => sol_frame
                                    .env
                                    .get(v)
                                    .map(|b| sol_frame.display_binding(self.net, b))
                                    .unwrap_or_else(|| v.to_string()),
                                None => format!("{t:?}"),
                            })
                            .collect();
                        let head_obj_ids: Vec<ObjectId> = clause
                            .head_args
                            .iter()
                            .filter_map(|t| {
                                t.simple_ident()
                                    .filter(|&v| v != "_")
                                    .and_then(|v| sol_frame.get_obj(v))
                            })
                            .collect();
                        Some(DerivationNode {
                            atom: format!("{}({})", ldef.name, rendered_head.join(", ")),
                            kind: "VIRT".to_string(),
                            fact_id: None,
                            object_ids: head_obj_ids,
                            bindings: caller_frame
                                .env
                                .iter()
                                .map(|(k, b)| {
                                    (k.clone(), caller_frame.display_binding(self.net, b))
                                })
                                .collect(),
                            children: child_traces,
                        })
                    } else {
                        None
                    };
                    all_results.push((caller_frame, tuple, trace));
                }
            }
        }

        Ok(all_results)
    }

    fn project_tuples_onto_caller(
        &self,
        link_id: ObjectId,
        tuples: &[Vec<Option<TupleSlot>>],
        args: &[QueryArg],
    ) -> Vec<(EvalFrame, Option<DerivationNode>)> {
        let ldef = &self.net.links[&link_id];
        let mut out = Vec::new();
        for tuple in tuples {
            let mut caller_frame = EvalFrame::new();
            let mut ok = true;
            for (slot, call_arg) in tuple.iter().zip(args.iter()) {
                match call_arg {
                    QueryArg::Wildcard => {}
                    QueryArg::BoundObj(expected) => match slot {
                        Some(TupleSlot::Obj(actual))
                            if self.net.objects_equal(*expected, *actual) => {}
                        Some(TupleSlot::Val(av))
                            if self
                                .net
                                .object(*expected)
                                .and_then(|o| o.value.as_ref())
                                .is_some_and(|ev| values_equal(ev, av)) => {}
                        _ => {
                            ok = false;
                            break;
                        }
                    },
                    QueryArg::BoundVal(expected_v) => match slot {
                        Some(TupleSlot::Val(actual_v)) if values_equal(expected_v, actual_v) => {}
                        Some(TupleSlot::Obj(ao))
                            if self
                                .net
                                .object(*ao)
                                .and_then(|o| o.value.as_ref())
                                .is_some_and(|av| values_equal(expected_v, av)) => {}
                        _ => {
                            ok = false;
                            break;
                        }
                    },
                    QueryArg::Var(cvar) => match slot {
                        Some(TupleSlot::Obj(oid)) => {
                            if !caller_frame.unify_obj(self.net, cvar, *oid) {
                                ok = false;
                                break;
                            }
                        }
                        Some(TupleSlot::Val(val)) => {
                            if !caller_frame.unify_val(self.net, cvar, val.clone()) {
                                ok = false;
                                break;
                            }
                        }
                        None => {
                            ok = false;
                            break;
                        }
                    },
                }
            }
            if ok {
                let trace = if self.options.record_trace {
                    let rendered: Vec<String> = tuple
                        .iter()
                        .map(|s| match s {
                            Some(TupleSlot::Obj(oid)) => self.net.display_object(*oid),
                            Some(TupleSlot::Val(v)) => v.format_ddl(),
                            None => "_".to_string(),
                        })
                        .collect();
                    let obj_ids: Vec<ObjectId> = tuple
                        .iter()
                        .filter_map(|s| match s {
                            Some(TupleSlot::Obj(oid)) => Some(*oid),
                            _ => None,
                        })
                        .collect();
                    Some(DerivationNode {
                        atom: format!("{}({})", ldef.name, rendered.join(", ")),
                        kind: "VIRT".to_string(),
                        fact_id: None,
                        object_ids: obj_ids,
                        bindings: caller_frame
                            .env
                            .iter()
                            .map(|(k, b)| (k.clone(), caller_frame.display_binding(self.net, b)))
                            .collect(),
                        children: Vec::new(),
                    })
                } else {
                    None
                };
                out.push((caller_frame, trace));
            }
        }
        out
    }

    fn is_term_bound(&self, term: &TermAst, frame: &EvalFrame) -> bool {
        match term {
            TermAst::Int(_) | TermAst::Num(_) | TermAst::Str(_) | TermAst::StructId { .. } => true,
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                if class_qualifier.is_some() || path.len() > 1 {
                    return true;
                }
                let ident = &path[0];
                ident != "_" && frame.env.contains_key(ident)
            }
        }
    }

    /// Scores readiness of a body atom under the current `frame` for dynamic goal scheduling
    /// (`ddl.htm:523-530, 559-563`). Ties preserve original syntactic order.
    fn atom_priority(&self, atom: &CondAtomAst, frame: &EvalFrame) -> u32 {
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.net.config().strict_v16,
        ) {
            if op == PrimitiveOp::Cosine && atom.args.len() == 3 {
                let a_b = self.is_term_bound(&atom.args[0], frame);
                let b_b = self.is_term_bound(&atom.args[1], frame);
                return if a_b && b_b { 90 } else { 0 };
            }
            // Pilot Stage 0: schedule `ACTOR` early so its "RULE bodies only" error surfaces at once.
            if op == PrimitiveOp::Actor {
                return 100;
            }
            if atom.args.len() != 2 {
                return 1;
            }
            let lhs_bound = self.is_term_bound(&atom.args[0], frame);
            let rhs_bound = self.is_term_bound(&atom.args[1], frame);
            if op.is_comparison() {
                return if lhs_bound && rhs_bound { 100 } else { 0 };
            }
            if op.is_mutating_arith_or_cat() {
                return if lhs_bound && rhs_bound { 95 } else { 0 };
            }
            if op.is_constructor_or_converter() || op == PrimitiveOp::Name {
                return if rhs_bound { 92 } else { 0 };
            }
            if matches!(op, PrimitiveOp::Let | PrimitiveOp::Set) {
                return if rhs_bound { 90 } else { 0 };
            }
            return 1;
        }

        let Some(lid) = self.net.link_id(&atom.rel_name) else {
            return 1;
        };
        let ldef = &self.net.links[&lid];
        let total = atom.args.len();
        let bound_count = atom
            .args
            .iter()
            .filter(|t| self.is_term_bound(t, frame))
            .count();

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
                    let b = self.is_term_bound(term, frame);
                    if asp.form.is_source && !b {
                        sources_ok = false;
                        break;
                    }
                    if asp.form.aspect_type != AspectType::Target && b {
                        bound_non_target += 1;
                    }
                }
                if !sources_ok || (bound_non_target == 0 && !self.options.allow_open_scan) {
                    0
                } else {
                    60 + (bound_non_target as u32).min(10)
                }
            }
            LinkType::Prim => {
                if let Some(cdef) = self.net.custom_primitive(&atom.rel_name) {
                    let all_in_bound = atom
                        .args
                        .iter()
                        .take(cdef.inputs.len())
                        .all(|t| self.is_term_bound(t, frame));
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
                    // Run constructors like `INT(S, 0)` (92) before `@Sm(O, S)` (55).
                    base.min(55)
                }
            }
            Quantifier::Neg => {
                if base == 0 {
                    0
                } else if bound_count == total {
                    // Ground negation can filter early once all vars are bound.
                    85
                } else {
                    15
                }
            }
        }
    }

    fn atom_mutated_vars<'b>(&self, atom: &'b CondAtomAst) -> Vec<&'b str> {
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.net.config().strict_v16,
        ) {
            if op.is_mutating_arith_or_cat()
                || op.is_constructor_or_converter()
                || matches!(op, PrimitiveOp::Let | PrimitiveOp::Set | PrimitiveOp::Name)
            {
                return atom
                    .args
                    .first()
                    .and_then(|t| t.simple_ident())
                    .filter(|&v| v != "_")
                    .into_iter()
                    .collect();
            }
            return Vec::new();
        }
        if atom.quantifier == Quantifier::Rep {
            if let Some(lid) = self.net.link_id(&atom.rel_name) {
                let ldef = &self.net.links[&lid];
                if ldef.ltype == LinkType::Virt {
                    return ldef
                        .aspects
                        .iter()
                        .zip(atom.args.iter())
                        .filter_map(|(a, t)| {
                            if a.form.aspect_type == AspectType::Target && a.form.is_source {
                                t.simple_ident().filter(|&v| v != "_")
                            } else {
                                None
                            }
                        })
                        .collect();
                }
            }
        }
        Vec::new()
    }

    /// Prevents reordering an atom ahead of an earlier pending atom that mutates any variable it
    /// reads/writes (except an initializing `INT`/`NUM`/`STR` constructor for an unbound variable,
    /// as in `ddl.htm:559-563`).
    fn has_earlier_mutation_hazard(
        &self,
        pending: &[CondAtomAst],
        idx: usize,
        frame: &EvalFrame,
    ) -> bool {
        let atom = &pending[idx];
        let init_var = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.net.config().strict_v16,
        )
        .filter(|op| matches!(op, PrimitiveOp::Int | PrimitiveOp::Num | PrimitiveOp::Str))
        .and_then(|_| atom.args.first().and_then(|t| t.simple_ident()))
        .filter(|&v| v != "_" && !frame.env.contains_key(v));

        for earlier in &pending[..idx] {
            for mutated in self.atom_mutated_vars(earlier) {
                if init_var == Some(mutated) {
                    continue;
                }
                if atom.args.iter().any(|t| t.simple_ident() == Some(mutated)) {
                    return true;
                }
            }
        }
        false
    }

    fn pick_next_atom(&self, pending: &[CondAtomAst], frame: &EvalFrame) -> usize {
        let mut best_idx = 0usize;
        let mut best_prio = if self.has_earlier_mutation_hazard(pending, 0, frame) {
            0
        } else {
            self.atom_priority(&pending[0], frame)
        };
        for (i, atom) in pending.iter().enumerate().skip(1) {
            let p = if self.has_earlier_mutation_hazard(pending, i, frame) {
                0
            } else {
                self.atom_priority(atom, frame)
            };
            if p > best_prio {
                best_prio = p;
                best_idx = i;
            }
        }
        best_idx
    }

    fn eval_body_pending(
        &mut self,
        pending: &[CondAtomAst],
        frame: EvalFrame,
        head_vars: &HashSet<String>,
        depth: usize,
    ) -> AbrialResult<Vec<(EvalFrame, Vec<DerivationNode>)>> {
        self.tick()?;
        if pending.is_empty() {
            return Ok(vec![(frame, Vec::new())]);
        }

        let pick = self.pick_next_atom(pending, &frame);
        let atom = &pending[pick];
        let mut rest_pending = Vec::with_capacity(pending.len() - 1);
        rest_pending.extend_from_slice(&pending[..pick]);
        rest_pending.extend_from_slice(&pending[pick + 1..]);

        match atom.quantifier {
            Quantifier::Neg => {
                // Negation as failure (`~Cond`): succeeds iff `Cond` yields 0 solutions.
                let mut plain = atom.clone();
                plain.quantifier = Quantifier::None;
                let sub = self.eval_single_atom(&plain, &frame, head_vars, depth)?;
                if sub.is_empty() {
                    let mut rest =
                        self.eval_body_pending(&rest_pending, frame.clone(), head_vars, depth)?;
                    if self.options.record_trace {
                        let node = self.make_trace(atom, "NEG", &frame, Vec::new());
                        if let Some(n) = node {
                            for (_, traces) in &mut rest {
                                traces.insert(0, n.clone());
                            }
                        }
                    }
                    Ok(rest)
                } else {
                    Ok(Vec::new())
                }
            }
            Quantifier::Once => {
                // Existential cut (`^Cond`): keep at most the first solution (`ddl.htm:541-545`).
                let mut plain = atom.clone();
                plain.quantifier = Quantifier::None;
                let sub = self.eval_single_atom(&plain, &frame, head_vars, depth)?;
                if let Some((next_frame, sub_trace)) = sub.into_iter().next() {
                    let mut rest =
                        self.eval_body_pending(&rest_pending, next_frame, head_vars, depth)?;
                    if self.options.record_trace {
                        let node =
                            self.make_trace(atom, "ONCE", &frame, sub_trace.into_iter().collect());
                        if let Some(n) = node {
                            for (_, traces) in &mut rest {
                                traces.insert(0, n.clone());
                            }
                        }
                    }
                    Ok(rest)
                } else {
                    Ok(Vec::new())
                }
            }
            Quantifier::Rep => {
                // Side-effect loop (`@Cond`, `ddl.htm:533-563`): runs `Cond` for all matches; always succeeds.
                // Mode A: `@Virt(..., S)` where `Virt` has `[*T]` (`Target + Source`) in-out accumulator slots
                // (canonical `SX(O,S):-@Sm(O,S),INT(S,0)` where `ADD(S,L)` lives inside `Sm`).
                if let Some((acc_frame, loop_children)) =
                    self.try_eval_virt_rep(atom, &frame, head_vars, depth)?
                {
                    let mut rest =
                        self.eval_body_pending(&rest_pending, acc_frame.clone(), head_vars, depth)?;
                    if self.options.record_trace {
                        let node = self.make_trace(atom, "REP", &acc_frame, loop_children);
                        if let Some(n) = node {
                            for (_, traces) in &mut rest {
                                traces.insert(0, n.clone());
                            }
                        }
                    }
                    return Ok(rest);
                }

                // Mode B: inline `@Real(O,V), ADD(S,V)` loop over outer temp accumulators.
                let mut plain = atom.clone();
                plain.quantifier = Quantifier::None;
                let sub = self.eval_single_atom(&plain, &frame, head_vars, depth)?;

                let mut accum_end = 0usize;
                while accum_end < rest_pending.len() {
                    let next_atom = &rest_pending[accum_end];
                    if next_atom.quantifier == Quantifier::None
                        && PrimitiveOp::resolve_for_call_with_config(
                            &next_atom.rel_name,
                            next_atom.args.len(),
                            self.net.config().strict_v16,
                        )
                        .is_some_and(|op| op.is_mutating_arith_or_cat())
                        && next_atom
                            .args
                            .first()
                            .and_then(|t| t.simple_ident())
                            .is_some_and(|v| frame.env.contains_key(v))
                    {
                        accum_end += 1;
                    } else {
                        break;
                    }
                }

                let mut acc_frame = frame.clone();
                let mut loop_children = Vec::new();
                for (mut iter_frame, sub_trace) in sub {
                    for (k, b) in &acc_frame.env {
                        if let Binding::Temp(tidx) = b {
                            if let Some(val) = acc_frame.temps.get(*tidx) {
                                if let Some(Binding::Temp(itidx)) = iter_frame.env.get(k) {
                                    if *itidx < iter_frame.temps.len() {
                                        iter_frame.temps[*itidx] = val.clone();
                                    }
                                }
                            }
                        }
                    }
                    if let Some(st) = sub_trace {
                        loop_children.push(st);
                    }
                    for step_atom in &rest_pending[..accum_end] {
                        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
                            &step_atom.rel_name,
                            step_atom.args.len(),
                            self.net.config().strict_v16,
                        ) {
                            let _ = self.eval_primitive(op, step_atom, &mut iter_frame)?;
                        }
                    }
                    for (k, b) in &acc_frame.env {
                        if let Binding::Temp(tidx) = b {
                            if let Some(Binding::Temp(itidx)) = iter_frame.env.get(k) {
                                if let Some(v) = iter_frame.temps.get(*itidx).cloned() {
                                    acc_frame.temps[*tidx] = v;
                                }
                            }
                        }
                    }
                }

                let mut rest = self.eval_body_pending(
                    &rest_pending[accum_end..],
                    acc_frame.clone(),
                    head_vars,
                    depth,
                )?;
                if self.options.record_trace {
                    let node = self.make_trace(atom, "REP", &acc_frame, loop_children);
                    if let Some(n) = node {
                        for (_, traces) in &mut rest {
                            traces.insert(0, n.clone());
                        }
                    }
                }
                Ok(rest)
            }
            Quantifier::None => {
                let sub = self.eval_single_atom(atom, &frame, head_vars, depth)?;
                let mut out = Vec::new();
                for (next_frame, sub_trace) in sub {
                    let mut rest =
                        self.eval_body_pending(&rest_pending, next_frame, head_vars, depth)?;
                    if let Some(st) = sub_trace {
                        for (_, traces) in &mut rest {
                            traces.insert(0, st.clone());
                        }
                    }
                    out.extend(rest);
                }
                Ok(out)
            }
        }
    }

    /// Evaluates `@Virt(...)` when the target virtual relation declares `[*T]` (`Target + Source`)
    /// in-out accumulator aspect(s), threading mutable accumulator values across every body solution
    /// sequentially (`ddl.htm:534-563`: `SX(O,S):-@Sm(O,S),INT(S,0)`).
    fn try_eval_virt_rep(
        &mut self,
        atom: &CondAtomAst,
        frame: &EvalFrame,
        head_vars: &HashSet<String>,
        depth: usize,
    ) -> AbrialResult<Option<(EvalFrame, Vec<DerivationNode>)>> {
        let Some(link_id) = self.net.link_id(&atom.rel_name) else {
            return Ok(None);
        };
        let ldef = &self.net.links[&link_id];
        if ldef.ltype != LinkType::Virt || atom.args.len() != ldef.arity() {
            return Ok(None);
        }
        let inout_slots: Vec<usize> = ldef
            .aspects
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                if a.form.aspect_type == AspectType::Target && a.form.is_source {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        if inout_slots.is_empty() {
            return Ok(None);
        }

        // Convert call arguments & identify outer mutable temp slots corresponding to `[*T]`.
        let mut acc_frame = frame.clone();
        let mut call_args = Vec::with_capacity(atom.args.len());
        let mut accum_vars: Vec<(usize, String)> = Vec::new();

        for (idx, term) in atom.args.iter().enumerate() {
            let dom_cls = ldef.aspects[idx].form.domain_class;
            if inout_slots.contains(&idx) {
                if let Some(vname) = term.simple_ident().filter(|&v| v != "_") {
                    if let Some(cur_val) = acc_frame.get_val(self.net, vname) {
                        // Ensure the outer accumulator variable lives in a mutable `Temp` cell.
                        if !matches!(acc_frame.env.get(vname), Some(Binding::Temp(_))) {
                            let tidx = acc_frame.alloc_temp(cur_val.clone());
                            acc_frame.env.insert(vname.to_string(), Binding::Temp(tidx));
                        }
                        accum_vars.push((idx, vname.to_string()));
                        call_args.push(QueryArg::BoundVal(cur_val));
                        continue;
                    }
                }
            }
            match self.term_to_query_arg(term, dom_cls, &acc_frame, head_vars)? {
                Some(qa) => call_args.push(qa),
                None => return Ok(Some((acc_frame, Vec::new()))),
            }
        }
        if accum_vars.is_empty() {
            return Ok(None);
        }

        let Some(assoc) = self.net.associations.get(&link_id) else {
            return Ok(Some((acc_frame, Vec::new())));
        };
        let clauses: Vec<AssociationClause> = assoc.clauses.clone();
        let mut loop_children = Vec::new();

        for clause in &clauses {
            let mut local_frame = EvalFrame::new();
            let mut clause_head_vars = HashSet::new();
            let mut local_accum_map: Vec<(String, String)> = Vec::new();
            let mut unify_ok = true;

            for (idx, (head_term, call_arg)) in
                clause.head_args.iter().zip(call_args.iter()).enumerate()
            {
                let dom_cls = ldef.aspects[idx].form.domain_class;
                if let Some(hvar) = head_term.simple_ident().filter(|&v| v != "_") {
                    clause_head_vars.insert(hvar.to_string());
                    if let Some((_, outer_v)) = accum_vars.iter().find(|(s, _)| *s == idx) {
                        local_accum_map.push((hvar.to_string(), outer_v.clone()));
                        if let Some(cur_v) = acc_frame.get_val(self.net, outer_v) {
                            let tidx = local_frame.alloc_temp(cur_v);
                            local_frame
                                .env
                                .insert(hvar.to_string(), Binding::Temp(tidx));
                        }
                        continue;
                    }
                    match call_arg {
                        QueryArg::BoundObj(oid) => {
                            if !local_frame.unify_obj(self.net, hvar, *oid) {
                                unify_ok = false;
                                break;
                            }
                        }
                        QueryArg::BoundVal(val) => {
                            if !local_frame.unify_val(self.net, hvar, val.clone()) {
                                unify_ok = false;
                                break;
                            }
                        }
                        QueryArg::Var(_) | QueryArg::Wildcard => {}
                    }
                } else {
                    let expected = self.resolve_constant_term(head_term, dom_cls)?;
                    match (expected, call_arg) {
                        (Some(QueryArg::BoundObj(eoid)), QueryArg::BoundObj(coid)) => {
                            if !self.net.objects_equal(eoid, *coid) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (Some(QueryArg::BoundVal(ev)), QueryArg::BoundVal(cv)) => {
                            if !values_equal(&ev, cv) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (Some(QueryArg::BoundVal(ev)), QueryArg::BoundObj(coid)) => {
                            let av = self.net.object(*coid).and_then(|o| o.value.as_ref());
                            if !av.is_some_and(|v| values_equal(v, &ev)) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (Some(QueryArg::BoundObj(eoid)), QueryArg::BoundVal(cv)) => {
                            let ev = self.net.object(eoid).and_then(|o| o.value.as_ref());
                            if !ev.is_some_and(|v| values_equal(v, cv)) {
                                unify_ok = false;
                                break;
                            }
                        }
                        (None, _) => {
                            unify_ok = false;
                            break;
                        }
                        _ => {}
                    }
                }
            }
            if !unify_ok {
                continue;
            }

            // Execute the clause body threading mutable accumulator values across EVERY branch!
            self.eval_body_accum(
                &clause.body,
                local_frame,
                &clause_head_vars,
                &local_accum_map,
                &mut acc_frame,
                &mut loop_children,
                depth + 1,
            )?;
        }

        Ok(Some((acc_frame, loop_children)))
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_body_accum(
        &mut self,
        pending: &[CondAtomAst],
        mut frame: EvalFrame,
        head_vars: &HashSet<String>,
        accum_map: &[(String, String)],
        outer_frame: &mut EvalFrame,
        traces_out: &mut Vec<DerivationNode>,
        depth: usize,
    ) -> AbrialResult<()> {
        self.tick()?;
        // Sync latest outer accumulator values into `frame` before executing the next step.
        for (lvar, ovar) in accum_map {
            if let Some(val) = outer_frame.get_val(self.net, ovar) {
                match frame.env.get(lvar).cloned() {
                    Some(Binding::Temp(tidx)) => frame.temps[tidx] = val,
                    _ => {
                        let tidx = frame.alloc_temp(val);
                        frame.env.insert(lvar.clone(), Binding::Temp(tidx));
                    }
                }
            }
        }

        if pending.is_empty() {
            return Ok(());
        }

        let pick = self.pick_next_atom(pending, &frame);
        let atom = &pending[pick];
        let mut rest_pending = Vec::with_capacity(pending.len() - 1);
        rest_pending.extend_from_slice(&pending[..pick]);
        rest_pending.extend_from_slice(&pending[pick + 1..]);

        let sub = match atom.quantifier {
            Quantifier::Neg => {
                let mut plain = atom.clone();
                plain.quantifier = Quantifier::None;
                if self
                    .eval_single_atom(&plain, &frame, head_vars, depth)?
                    .is_empty()
                {
                    vec![(
                        frame.clone(),
                        self.make_trace(atom, "NEG", &frame, Vec::new()),
                    )]
                } else {
                    Vec::new()
                }
            }
            Quantifier::Once => {
                let mut plain = atom.clone();
                plain.quantifier = Quantifier::None;
                self.eval_single_atom(&plain, &frame, head_vars, depth)?
                    .into_iter()
                    .take(1)
                    .collect()
            }
            Quantifier::Rep => {
                let Some((next_f, ch)) = self.try_eval_virt_rep(atom, &frame, head_vars, depth)?
                else {
                    return Ok(());
                };
                traces_out.extend(ch);
                vec![(next_f, None)]
            }
            Quantifier::None => self.eval_single_atom(atom, &frame, head_vars, depth)?,
        };

        let mutated_accum = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.net.config().strict_v16,
        )
        .is_some_and(|op| {
            op.is_mutating_arith_or_cat() || matches!(op, PrimitiveOp::Let | PrimitiveOp::Set)
        }) && atom
            .args
            .first()
            .and_then(|t| t.simple_ident())
            .is_some_and(|v| accum_map.iter().any(|(lv, _)| lv == v));

        for (next_frame, sub_trace) in sub {
            if let Some(st) = sub_trace {
                traces_out.push(st);
            }
            if mutated_accum {
                for (lvar, ovar) in accum_map {
                    if let Some(new_val) = next_frame.get_val(self.net, lvar) {
                        if let Some(Binding::Temp(otidx)) = outer_frame.env.get(ovar).cloned() {
                            outer_frame.temps[otidx] = new_val;
                        }
                    }
                }
            }
            self.eval_body_accum(
                &rest_pending,
                next_frame,
                head_vars,
                accum_map,
                outer_frame,
                traces_out,
                depth,
            )?;
        }
        Ok(())
    }

    fn eval_single_atom(
        &mut self,
        atom: &CondAtomAst,
        frame: &EvalFrame,
        head_vars: &HashSet<String>,
        depth: usize,
    ) -> AbrialResult<Vec<(EvalFrame, Option<DerivationNode>)>> {
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            self.net.config().strict_v16,
        ) {
            let mut next = frame.clone();
            if self.eval_primitive(op, atom, &mut next)? {
                let trace = self.make_trace(atom, "PRIM", &next, Vec::new());
                return Ok(vec![(next, trace)]);
            }
            return Ok(Vec::new());
        }

        let link_id = self.net.link_id(&atom.rel_name).ok_or_else(|| {
            AbrialError::Query(format!("unknown relation '{}' in clause", atom.rel_name))
        })?;
        let ldef = &self.net.links[&link_id];
        if atom.args.len() != ldef.arity() {
            return Err(AbrialError::ArityMismatch {
                relation: atom.rel_name.clone(),
                expected: ldef.arity(),
                actual: atom.args.len(),
            });
        }

        // Convert AST terms into QueryArgs using current `frame` bindings & domain constant lookup.
        let mut call_args = Vec::with_capacity(atom.args.len());
        for (idx, term) in atom.args.iter().enumerate() {
            let dom_cls = ldef.aspects[idx].form.domain_class;
            match self.term_to_query_arg(term, dom_cls, frame, head_vars)? {
                Some(qa) => call_args.push(qa),
                None => return Ok(Vec::new()), // constant doesn't exist in DB -> 0 matches
            }
        }

        let matches = self.eval_call(&atom.rel_name, &call_args, depth)?;
        let mut merged = Vec::with_capacity(matches.len());
        for (sub_frame, trace) in matches {
            let mut next = frame.clone();
            let mut ok = true;
            for (var, binding) in sub_frame.env {
                match binding {
                    Binding::Obj(oid) => {
                        if !next.unify_obj(self.net, &var, oid) {
                            ok = false;
                            break;
                        }
                    }
                    Binding::Temp(tidx) => {
                        let val = sub_frame.temps[tidx].clone();
                        if !next.unify_val(self.net, &var, val) {
                            ok = false;
                            break;
                        }
                    }
                }
            }
            if ok {
                merged.push((next, trace));
            }
        }
        Ok(merged)
    }

    fn term_to_query_arg(
        &self,
        term: &TermAst,
        domain_cls: ObjectId,
        frame: &EvalFrame,
        head_vars: &HashSet<String>,
    ) -> AbrialResult<Option<QueryArg>> {
        match term {
            TermAst::Int(i) => Ok(Some(QueryArg::BoundVal(Value::Int(*i)))),
            TermAst::Num(n) => Ok(Some(QueryArg::BoundVal(Value::num(*n)))),
            TermAst::Str(s) => Ok(Some(QueryArg::BoundVal(Value::Str(s.clone())))),
            TermAst::StructId { id: raw, .. } => Ok(ObjectId::new(*raw).map(QueryArg::BoundObj)),
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                // Qualified `Obj:Class` or compound path `A\B`: always a constant lookup.
                if class_qualifier.is_some() || path.len() > 1 {
                    return self.resolve_constant_term(term, domain_cls);
                }
                let ident = &path[0];
                if ident == "_" {
                    return Ok(Some(QueryArg::Wildcard));
                }
                // Already bound in current frame -> pass bound value/object.
                if let Some(binding) = frame.env.get(ident) {
                    return Ok(Some(match binding {
                        Binding::Obj(oid) => QueryArg::BoundObj(*oid),
                        Binding::Temp(tidx) => QueryArg::BoundVal(frame.temps[*tidx].clone()),
                    }));
                }
                // Per `ddl.htm:507-516`, unqualified identifiers inside association clauses
                // are ALWAYS variables (constant objects must be qualified as `Obj:Class`).
                let _ = (domain_cls, head_vars);
                Ok(Some(QueryArg::Var(ident.clone())))
            }
        }
    }

    fn resolve_constant_term(
        &self,
        term: &TermAst,
        default_domain: ObjectId,
    ) -> AbrialResult<Option<QueryArg>> {
        match term {
            TermAst::Int(i) => Ok(Some(QueryArg::BoundVal(Value::Int(*i)))),
            TermAst::Num(n) => Ok(Some(QueryArg::BoundVal(Value::num(*n)))),
            TermAst::Str(s) => Ok(Some(QueryArg::BoundVal(Value::Str(s.clone())))),
            TermAst::StructId { id: raw, .. } => Ok(ObjectId::new(*raw).map(QueryArg::BoundObj)),
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                let cls_id = if let Some(q) = class_qualifier {
                    match self.net.class_id(q) {
                        Some(id) => id,
                        None => return Ok(None),
                    }
                } else {
                    default_domain
                };
                if path.len() == 1 {
                    if cls_id == self.net.nucleo().class {
                        return Ok(self.net.class_id(&path[0]).map(QueryArg::BoundObj));
                    }
                    if cls_id == self.net.nucleo().link {
                        return Ok(self.net.link_id(&path[0]).map(QueryArg::BoundObj));
                    }
                    return Ok(self.net.find_item(cls_id, &path[0]).map(QueryArg::BoundObj));
                }
                // Resolve local compound path `A\B\C` read-only using GENLK chain.
                let found = self.net.resolve_local_path_in_class(path, cls_id);
                if class_qualifier.is_some() {
                    Ok(found
                        .filter(|&oid| {
                            self.net
                                .object(oid)
                                .is_some_and(|o| self.net.is_subclass_of(o.class_id, cls_id))
                        })
                        .map(QueryArg::BoundObj))
                } else {
                    Ok(found.map(QueryArg::BoundObj))
                }
            }
        }
    }

    fn eval_primitive(
        &self,
        op: PrimitiveOp,
        atom: &CondAtomAst,
        frame: &mut EvalFrame,
    ) -> AbrialResult<bool> {
        // Pilot Stage 0: `ACTOR(X)` depends on the caller of a transaction. VR clauses and queries
        // are cached and caller-independent, so the primitive is rejected here with a clear message.
        if op == PrimitiveOp::Actor {
            return Err(AbrialError::Query(format!(
                "{}(...) is only available inside RULE bodies, not in VR clauses or queries",
                atom.rel_name
            )));
        }
        if op == PrimitiveOp::Cosine {
            if atom.args.len() != 3 {
                return Err(AbrialError::ArityMismatch {
                    relation: atom.rel_name.clone(),
                    expected: 3,
                    actual: atom.args.len(),
                });
            }
            let (a_obj, a_val) = self.eval_term_readonly(&atom.args[0], frame);
            let (b_obj, b_val) = self.eval_term_readonly(&atom.args[1], frame);
            let a_ref = if let Some(oid) = a_obj {
                crate::neuro::EitherObjOrVal::Obj(oid)
            } else if let Some(ref v) = a_val {
                crate::neuro::EitherObjOrVal::Val(v)
            } else {
                return Ok(false);
            };
            let b_ref = if let Some(oid) = b_obj {
                crate::neuro::EitherObjOrVal::Obj(oid)
            } else if let Some(ref v) = b_val {
                crate::neuro::EitherObjOrVal::Val(v)
            } else {
                return Ok(false);
            };
            let sim_val = Value::num(self.net.compute_cosine_between(a_ref, b_ref));
            let out_term = &atom.args[2];
            return match out_term {
                TermAst::Ident {
                    path,
                    class_qualifier: None,
                } if path.len() == 1 => {
                    let vname = &path[0];
                    if vname == "_" {
                        Ok(true)
                    } else {
                        Ok(frame.unify_val(self.net, vname, sim_val))
                    }
                }
                _ => {
                    let (_, out_val) = self.eval_term_readonly(out_term, frame);
                    Ok(out_val.is_some_and(|v| values_equal(&v, &sim_val)))
                }
            };
        }

        if atom.args.len() != 2 {
            return Err(AbrialError::ArityMismatch {
                relation: atom.rel_name.clone(),
                expected: 2,
                actual: atom.args.len(),
            });
        }
        let lhs = &atom.args[0];
        let rhs = &atom.args[1];

        if op.is_comparison() {
            let (a_obj, a_val) = self.eval_term_readonly(lhs, frame);
            let (b_obj, b_val) = self.eval_term_readonly(rhs, frame);
            return Ok(eval_comparison(
                self.net,
                op,
                a_obj,
                a_val.as_ref(),
                b_obj,
                b_val.as_ref(),
            ));
        }

        if op == PrimitiveOp::Name {
            let (rhs_obj, rhs_val) = self.eval_term_readonly(rhs, frame);
            let name_str = if let Some(oid) = rhs_obj {
                self.net.display_object(oid)
            } else if let Some(rv) = rhs_val {
                rv.to_abrial_string()
            } else {
                return Ok(false);
            };
            let constructed = Value::Str(name_str);
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                let (_, lv) = self.eval_term_readonly(lhs, frame);
                return Ok(lhs.simple_ident() == Some("_")
                    || lv.is_some_and(|v| values_equal(&v, &constructed)));
            };
            return Ok(frame.unify_val(self.net, var, constructed));
        }

        if op.is_constructor_or_converter() {
            let (_, rhs_val) = self.eval_term_readonly(rhs, frame);
            let Some(rv) = rhs_val else {
                return Ok(false);
            };
            let Some(constructed) = apply_construct_or_convert(op, &rv) else {
                return Ok(false);
            };
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                let (_, lv) = self.eval_term_readonly(lhs, frame);
                return Ok(lhs.simple_ident() == Some("_")
                    || lv.is_some_and(|v| values_equal(&v, &constructed)));
            };
            if matches!(
                op,
                PrimitiveOp::ToInt | PrimitiveOp::ToNum | PrimitiveOp::ToStr
            ) {
                // `TOINT`/`TONUM`/`TOSTR` write the converted value into `var` (overwriting prior value, `vr.htm:345-370`).
                match frame.env.get(var).cloned() {
                    Some(Binding::Temp(tidx)) => frame.temps[tidx] = constructed,
                    _ => {
                        let tidx = frame.alloc_temp(constructed);
                        frame.env.insert(var.to_string(), Binding::Temp(tidx));
                    }
                }
                return Ok(true);
            }
            return Ok(frame.unify_val(self.net, var, constructed));
        }

        if op.is_mutating_arith_or_cat() {
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                return Ok(false);
            };
            let Some(lv) = frame.get_val(self.net, var) else {
                return Ok(false);
            };
            let (_, rhs_val) = self.eval_term_readonly(rhs, frame);
            let Some(rv) = rhs_val else {
                return Ok(false);
            };
            let Some(updated) = apply_mutating_op(op, &lv, &rv)? else {
                return Ok(false);
            };
            match frame.env.get(var).cloned() {
                Some(Binding::Temp(tidx)) => {
                    frame.temps[tidx] = updated;
                    Ok(true)
                }
                Some(Binding::Obj(_)) => {
                    let tidx = frame.alloc_temp(updated);
                    frame.env.insert(var.to_string(), Binding::Temp(tidx));
                    Ok(true)
                }
                None => Ok(false),
            }
        } else if matches!(op, PrimitiveOp::Let | PrimitiveOp::Set) {
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                return Ok(lhs.simple_ident() == Some("_"));
            };
            let (_, rhs_val) = self.eval_term_readonly(rhs, frame);
            let Some(rv) = rhs_val else {
                return Ok(false);
            };
            let new_val = if op == PrimitiveOp::Let {
                match frame.get_val(self.net, var) {
                    Some(cur) => match coerce_for_let(&cur, &rv) {
                        Some(v) => v,
                        None => return Ok(false),
                    },
                    None => rv,
                }
            } else {
                rv
            };
            match frame.env.get(var).cloned() {
                Some(Binding::Temp(tidx)) => {
                    frame.temps[tidx] = new_val;
                }
                _ => {
                    let tidx = frame.alloc_temp(new_val);
                    frame.env.insert(var.to_string(), Binding::Temp(tidx));
                }
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn eval_term_readonly(
        &self,
        term: &TermAst,
        frame: &EvalFrame,
    ) -> (Option<ObjectId>, Option<Value>) {
        match term {
            TermAst::Int(i) => (None, Some(Value::Int(*i))),
            TermAst::Num(n) => (None, Some(Value::num(*n))),
            TermAst::Str(s) => (None, Some(Value::Str(s.clone()))),
            TermAst::StructId { id: raw, .. } => {
                let oid = ObjectId::new(*raw);
                let val = oid.and_then(|id| self.net.object(id).and_then(|o| o.value.clone()));
                (oid, val)
            }
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                if class_qualifier.is_none() && path.len() == 1 {
                    let name = &path[0];
                    if let Some(binding) = frame.env.get(name) {
                        return match binding {
                            Binding::Obj(id) => (
                                Some(*id),
                                self.net.object(*id).and_then(|o| o.value.clone()),
                            ),
                            Binding::Temp(tidx) => (None, frame.temps.get(*tidx).cloned()),
                        };
                    }
                }
                match self.resolve_constant_term(term, self.net.nucleo().tobj) {
                    Ok(Some(QueryArg::BoundObj(id))) => {
                        (Some(id), self.net.object(id).and_then(|o| o.value.clone()))
                    }
                    Ok(Some(QueryArg::BoundVal(v))) => (None, Some(v)),
                    _ => (None, None),
                }
            }
        }
    }

    fn make_trace(
        &self,
        atom: &CondAtomAst,
        kind: &str,
        frame: &EvalFrame,
        children: Vec<DerivationNode>,
    ) -> Option<DerivationNode> {
        if !self.options.record_trace {
            return None;
        }
        Some(DerivationNode {
            atom: format!("{}({} args)", atom.rel_name, atom.args.len()),
            kind: kind.to_string(),
            fact_id: None,
            object_ids: Vec::new(),
            bindings: frame
                .env
                .iter()
                .map(|(k, b)| (k.clone(), frame.display_binding(self.net, b)))
                .collect(),
            children,
        })
    }
}

fn query_arg_to_term(arg: &QueryArg) -> TermAst {
    match arg {
        QueryArg::BoundVal(Value::Int(i)) => TermAst::Int(*i),
        QueryArg::BoundVal(Value::Num(n)) => TermAst::Num(*n),
        QueryArg::BoundVal(Value::Str(s)) => TermAst::Str(s.clone()),
        QueryArg::BoundObj(id) => TermAst::StructId {
            id: id.get(),
            class_qualifier: None,
        },
        QueryArg::Var(v) => TermAst::Ident {
            path: vec![v.clone()],
            class_qualifier: None,
        },
        QueryArg::Wildcard => TermAst::Ident {
            path: vec!["_".to_string()],
            class_qualifier: None,
        },
    }
}

impl Network {
    /// Evaluates a programmatic query against any `REAL`, `VIRT`, `EVENT`, or `PRIM` relation.
    pub fn query(
        &self,
        rel_name: &str,
        args: &[QueryArg],
        options: QueryOptions,
    ) -> AbrialResult<QueryResult> {
        let (res, _) = self.query_with_steps(rel_name, args, options)?;
        Ok(res)
    }

    pub(crate) fn query_with_steps(
        &self,
        rel_name: &str,
        args: &[QueryArg],
        options: QueryOptions,
    ) -> AbrialResult<(QueryResult, usize)> {
        let mut columns = Vec::new();
        for arg in args {
            if let QueryArg::Var(v) = arg {
                if !columns.contains(v) {
                    columns.push(v.clone());
                }
            }
        }

        let mut evaluator = VrEvaluator {
            net: self,
            options,
            steps: 0,
            active_goals: HashSet::new(),
            hit_cycles: HashSet::new(),
            memo: HashMap::new(),
        };
        let raw_rows = evaluator.eval_call(rel_name, args, 0)?;
        let steps = evaluator.steps;

        let mut rows = Vec::with_capacity(raw_rows.len());
        for (frame, trace) in raw_rows {
            let mut bindings = BTreeMap::new();
            let mut object_ids = BTreeMap::new();
            let mut values = BTreeMap::new();
            for col in &columns {
                if let Some(b) = frame.env.get(col) {
                    bindings.insert(col.clone(), frame.display_binding(self, b));
                    match b {
                        Binding::Obj(oid) => {
                            object_ids.insert(col.clone(), *oid);
                            if let Some(val) = self.object(*oid).and_then(|o| o.value.clone()) {
                                values.insert(col.clone(), val);
                            }
                        }
                        Binding::Temp(tidx) => {
                            if let Some(val) = frame.temps.get(*tidx).cloned() {
                                values.insert(col.clone(), val);
                            }
                        }
                    }
                }
            }
            rows.push(QueryRow {
                bindings,
                object_ids,
                values,
                trace,
            });
        }

        Ok((
            QueryResult {
                relation: rel_name.to_string(),
                columns,
                rows,
            },
            steps,
        ))
    }

    /// Parses and evaluates a textual Abrial query like `"Брат(Иван, X)"` or `"Beg(W1, B)"`.
    /// Qualified identifiers (`Obj:Class`) or existing domain objects become bound arguments;
    /// unbound identifiers become query variables.
    pub fn query_str(&self, expr: &str, options: QueryOptions) -> AbrialResult<QueryResult> {
        let (res, _) = self.query_str_with_steps(expr, options)?;
        Ok(res)
    }

    pub(crate) fn query_str_with_steps(
        &self,
        expr: &str,
        options: QueryOptions,
    ) -> AbrialResult<(QueryResult, usize)> {
        let (rel_name, args) = self.resolve_query_str_args(expr)?;
        self.query_with_steps(&rel_name, &args, options)
    }

    pub(crate) fn resolve_query_str_args(
        &self,
        expr: &str,
    ) -> AbrialResult<(String, Vec<QueryArg>)> {
        let mut atom = parse_query_atom(expr)?;
        let ldef = self.link_id(&atom.rel_name).map(|id| &self.links[&id]);
        if atom.arg_roles.iter().any(Option::is_some) {
            let Some(ld) = ldef else {
                return Err(AbrialError::Query(format!(
                    "named role arguments require a declared relation, not '{}'",
                    atom.rel_name
                )));
            };
            atom.args = crate::ddl::reorder_named_args(
                ld,
                &atom.arg_roles,
                &atom.args,
                true,
                self.config().strict_v16,
            )?;
            atom.arg_roles.clear();
        }
        let mut args = Vec::with_capacity(atom.args.len());

        for (idx, term) in atom.args.iter().enumerate() {
            let dom_cls = ldef
                .and_then(|l| l.aspects.get(idx))
                .map(|a| a.form.domain_class)
                .unwrap_or(self.nucleo().tobj);
            match term {
                TermAst::Int(i) => args.push(QueryArg::BoundVal(Value::Int(*i))),
                TermAst::Num(n) => args.push(QueryArg::BoundVal(Value::num(*n))),
                TermAst::Str(s) => args.push(QueryArg::BoundVal(Value::Str(s.clone()))),
                TermAst::StructId { id: raw, .. } => {
                    let oid = ObjectId::new(*raw)
                        .ok_or_else(|| AbrialError::Query(format!("invalid object id '#{raw}'")))?;
                    args.push(QueryArg::BoundObj(oid));
                }
                TermAst::Ident {
                    path,
                    class_qualifier,
                } => {
                    if let Some(qname) = class_qualifier {
                        let cid = self.class_id(qname).ok_or_else(|| {
                            AbrialError::Query(format!("unknown qualifier class '{qname}'"))
                        })?;
                        let oid = if cid == self.nucleo().class && path.len() == 1 {
                            self.class_id(&path[0])
                        } else if cid == self.nucleo().link && path.len() == 1 {
                            self.link_id(&path[0])
                        } else if path.len() == 1 {
                            self.find_item(cid, &path[0])
                        } else {
                            self.resolve_local_path_in_class(path, cid).filter(|&oid| {
                                self.object(oid)
                                    .is_some_and(|o| self.is_subclass_of(o.class_id, cid))
                            })
                        }
                        .ok_or_else(|| {
                            AbrialError::Query(format!(
                                "object '{}:{qname}' not found",
                                path.join("\\")
                            ))
                        })?;
                        args.push(QueryArg::BoundObj(oid));
                    } else if path.len() == 1 {
                        let ident = &path[0];
                        if ident == "_" {
                            args.push(QueryArg::Wildcard);
                        } else if dom_cls == self.nucleo().class {
                            if let Some(cid) = self.class_id(ident) {
                                args.push(QueryArg::BoundObj(cid));
                            } else {
                                args.push(QueryArg::Var(ident.clone()));
                            }
                        } else if dom_cls == self.nucleo().link {
                            if let Some(lid) = self.link_id(ident) {
                                args.push(QueryArg::BoundObj(lid));
                            } else {
                                args.push(QueryArg::Var(ident.clone()));
                            }
                        } else if let Some(oid) = self.find_item(dom_cls, ident) {
                            args.push(QueryArg::BoundObj(oid));
                        } else {
                            args.push(QueryArg::Var(ident.clone()));
                        }
                    } else {
                        let oid =
                            self.resolve_local_path_in_class(path, dom_cls)
                                .ok_or_else(|| {
                                    AbrialError::Query(format!(
                                        "local object '{}' not found",
                                        path.join("\\")
                                    ))
                                })?;
                        args.push(QueryArg::BoundObj(oid));
                    }
                }
            }
        }

        Ok((atom.rel_name, args))
    }

    /// Resolves a compound local path `A\B\C` read-only by walking the `GENLK` class chain
    /// upwards from `target_cls` so `Link\Slot` disambiguates class/link name collisions cleanly.
    pub(crate) fn resolve_local_path_in_class(
        &self,
        path: &[String],
        target_cls: ObjectId,
    ) -> Option<ObjectId> {
        if path.is_empty() {
            return None;
        }
        let mut class_chain = vec![target_cls];
        let mut curr_cls = target_cls;
        let str_cls = self.nucleo().str_cls;
        for _ in 0..(path.len() - 1) {
            let parent_cls = self
                .class_def(curr_cls)
                .and_then(|c| c.genlk_id)
                .and_then(|lid| self.link_def(lid))
                .and_then(|ldef| {
                    ldef.aspects
                        .iter()
                        .find(|a| a.form.domain_class != curr_cls && a.form.domain_class != str_cls)
                        .or_else(|| ldef.aspects.iter().find(|a| a.form.domain_class != str_cls))
                        .map(|a| a.form.domain_class)
                })
                .unwrap_or(self.nucleo().tobj);
            class_chain.push(parent_cls);
            curr_cls = parent_cls;
        }
        class_chain.reverse();

        let mut curr: Option<ObjectId> = None;
        for (i, seg) in path.iter().enumerate() {
            if i == 0 {
                let root_cls = class_chain[0];
                curr = if root_cls == self.nucleo().link {
                    self.link_id(seg)
                } else if root_cls == self.nucleo().class {
                    self.class_id(seg)
                } else {
                    self.find_item(root_cls, seg).or_else(|| {
                        self.global_dict
                            .iter()
                            .find(|((_, n), _)| n == seg)
                            .map(|(_, &id)| id)
                    })
                };
            } else if let Some(p) = curr {
                curr = self
                    .local_dict
                    .get(&(p, class_chain[i], seg.clone()))
                    .copied()
                    .or_else(|| {
                        self.local_dict
                            .iter()
                            .find(|((par, _, n), _)| *par == p && n == seg)
                            .map(|(_, &id)| id)
                    });
            }
        }
        curr
    }

    /// Evaluates `@Virt(..., S)` where `Virt` has `[*T]` in-out accumulator aspect(s), returning
    /// updated scalar values for accumulator variables so production rule LHS can reuse VR `@` logic.
    pub(crate) fn eval_virt_rep_atom(
        &self,
        atom: &CondAtomAst,
        bound_objs: &BTreeMap<String, ObjectId>,
        options: QueryOptions,
    ) -> AbrialResult<Option<BTreeMap<String, Value>>> {
        let mut frame = EvalFrame::new();
        for (k, &oid) in bound_objs {
            frame.env.insert(k.clone(), Binding::Obj(oid));
        }
        let head_vars: HashSet<String> = bound_objs.keys().cloned().collect();
        let mut evaluator = VrEvaluator {
            net: self,
            options,
            steps: 0,
            active_goals: HashSet::new(),
            hit_cycles: HashSet::new(),
            memo: HashMap::new(),
        };
        let Some((acc_frame, _)) = evaluator.try_eval_virt_rep(atom, &frame, &head_vars, 0)? else {
            return Ok(None);
        };
        let mut updates = BTreeMap::new();
        for (k, b) in &acc_frame.env {
            if let Binding::Temp(tidx) = b {
                if let Some(val) = acc_frame.temps.get(*tidx) {
                    updates.insert(k.clone(), val.clone());
                }
            }
        }
        Ok(Some(updates))
    }
}
