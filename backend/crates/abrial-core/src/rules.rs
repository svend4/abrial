use crate::ddl::ast::{CondAtomAst, Quantifier, TermAst};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, FactId, LinkType, ObjectId, Value};
use crate::primitives::{
    apply_construct_or_convert, apply_mutating_op, coerce_for_let, eval_comparison, values_equal,
    PrimitiveOp,
};
use crate::storage::Network;
use crate::tx::TxTraceEvent;
use crate::vr::{QueryArg, QueryOptions};
use std::collections::{BTreeMap, HashSet};

/// Configuration for transactional production rule execution (`rules.htm:151-216`).
#[derive(Debug, Clone, Copy)]
pub struct RuleExecOptions {
    pub max_depth: usize,
    pub max_steps: usize,
}

impl Default for RuleExecOptions {
    fn default() -> Self {
        Self {
            max_depth: 64,
            max_steps: 20_000,
        }
    }
}

/// Result of a committed production-rule transaction, including full provenance trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxReport {
    pub root_fact: Option<FactId>,
    pub committed: bool,
    pub steps: usize,
    pub trace: Vec<String>,
    pub events: Vec<TxTraceEvent>,
}

type RuleEnv = BTreeMap<String, ObjectId>;

#[derive(Debug, Clone)]
struct Activation {
    rule_id: ObjectId,
    rule_name: String,
    env: RuleEnv,
}

#[derive(Debug, Clone)]
struct TxGuards {
    /// `(link_id, uniq_aspect_idx, entity_obj_id)` locked in the active transaction branch.
    touched_slots: HashSet<(ObjectId, usize, ObjectId)>,
    /// Value objects mutated in the active transaction branch (prevents ping-pong overwrites).
    touched_values: HashSet<ObjectId>,
}

impl TxGuards {
    fn new() -> Self {
        Self {
            touched_slots: HashSet::new(),
            touched_values: HashSet::new(),
        }
    }
}

struct RuleRunner {
    options: RuleExecOptions,
    steps: usize,
    trace: Vec<String>,
    events: Vec<TxTraceEvent>,
    last_failure: String,
}

impl RuleRunner {
    fn new(options: RuleExecOptions) -> Self {
        Self {
            options,
            steps: 0,
            trace: Vec::new(),
            events: Vec::new(),
            last_failure: String::new(),
        }
    }

    fn push_event(
        &mut self,
        depth: usize,
        kind: &str,
        rule_name: Option<String>,
        alt_index: Option<usize>,
        alt_total: Option<usize>,
        bindings: BTreeMap<String, String>,
        detail: String,
        trace_line: Option<String>,
    ) {
        let step = self.events.len() + 1;
        if let Some(line) = trace_line {
            self.trace.push(line);
        }
        self.events.push(TxTraceEvent {
            step,
            depth,
            kind: kind.to_string(),
            rule_name,
            alt_index,
            alt_total,
            bindings,
            detail,
        });
    }

    fn tick(&mut self) -> AbrialResult<()> {
        self.steps += 1;
        if self.steps > self.options.max_steps {
            return Err(AbrialError::StepLimitExceeded(self.options.max_steps));
        }
        Ok(())
    }

    /// Triggers all rules whose LHS contains `fact.link_id`, running full transactional backtracking
    /// across both rule alternatives (`|`) and downstream triggered activations (`rules.htm:178-202`).
    fn trigger_fact(
        &mut self,
        net: &mut Network,
        fid: FactId,
        guards: &TxGuards,
        depth: usize,
    ) -> AbrialResult<Option<TxGuards>> {
        self.tick()?;
        if depth > self.options.max_depth {
            return Err(AbrialError::StepLimitExceeded(self.options.max_depth));
        }

        let Some(fact) = net.fact(fid).cloned() else {
            return Ok(Some(guards.clone()));
        };
        let rule_ids: Vec<ObjectId> = net
            .rules_by_predicate
            .get(&fact.link_id)
            .cloned()
            .unwrap_or_default();
        if rule_ids.is_empty() {
            return Ok(Some(guards.clone()));
        }

        // Collect all rule activations matching this triggering fact (predicate-indexed; no full-DB rule scan).
        let mut activations = Vec::new();
        for rid in rule_ids {
            let Some(rdef) = net.rules.get(&rid).cloned() else {
                continue;
            };
            let lhs_len = rdef.ast.lhs.len();
            for atom_idx in 0..lhs_len {
                let atom = &rdef.ast.lhs[atom_idx];
                if atom.quantifier != Quantifier::None {
                    continue;
                }
                if net.link_id(&atom.rel_name) != Some(fact.link_id) {
                    continue;
                }
                if let Some(seed_env) = unify_atom_with_fact(net, atom, &fact.args) {
                    // Solve all remaining LHS atoms around the bound triggering atom.
                    let remaining: Vec<CondAtomAst> = rdef
                        .ast
                        .lhs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, a)| if i != atom_idx { Some(a.clone()) } else { None })
                        .collect();
                    let sp_probe = net.savepoint();
                    let envs = self.match_lhs_atoms(net, &remaining, 0, seed_env)?;
                    if envs.is_empty() {
                        net.rollback_to(sp_probe);
                    }
                    for env in envs {
                        activations.push(Activation {
                            rule_id: rid,
                            rule_name: rdef.name.clone(),
                            env,
                        });
                    }
                }
            }
        }

        if activations.is_empty() {
            return Ok(Some(guards.clone()));
        }

        self.run_activations(net, &activations, 0, guards, depth)
    }

    /// Recursively satisfies `activations[idx..]` so that a downstream failure backtracks into
    /// the next `|` alternative of an earlier activation.
    fn run_activations(
        &mut self,
        net: &mut Network,
        activations: &[Activation],
        idx: usize,
        guards: &TxGuards,
        depth: usize,
    ) -> AbrialResult<Option<TxGuards>> {
        self.tick()?;
        if idx >= activations.len() {
            return Ok(Some(guards.clone()));
        }

        let act = &activations[idx];
        let Some(rdef) = net.rules.get(&act.rule_id).cloned() else {
            return self.run_activations(net, activations, idx + 1, guards, depth);
        };

        // Re-verify LHS still holds in the current state (an earlier activation may have resolved the violation,
        // e.g., `Rule3` after `Rule1`/`Rule2` already fixed `End`!). Roll back probe savepoint so no temp objects leak.
        let sp_verify = net.savepoint();
        let still_holds = !self
            .match_lhs_atoms(net, &rdef.ast.lhs, 0, act.env.clone())?
            .is_empty();
        net.rollback_to(sp_verify);
        if !still_holds {
            return self.run_activations(net, activations, idx + 1, guards, depth);
        }

        for (alt_idx, alt_actions) in rdef.ast.alternatives.iter().enumerate() {
            let sp = net.savepoint();
            let branch_guards = guards.clone();
            let env_map: BTreeMap<String, String> = act
                .env
                .iter()
                .map(|(k, &oid)| (k.clone(), net.display_object(oid)))
                .collect();
            let line = format!(
                "[d={depth}] try {} alt #{}/{} ({})",
                act.rule_name,
                alt_idx + 1,
                rdef.ast.alternatives.len(),
                format_env(net, &act.env)
            );
            self.push_event(
                depth,
                "try_rule",
                Some(act.rule_name.clone()),
                Some(alt_idx + 1),
                Some(rdef.ast.alternatives.len()),
                env_map.clone(),
                format!(
                    "Try {} branch #{}/{}",
                    act.rule_name,
                    alt_idx + 1,
                    rdef.ast.alternatives.len()
                ),
                Some(line),
            );

            if let Some(after_alt_guards) = self.exec_actions(
                net,
                alt_actions,
                0,
                act.env.clone(),
                &branch_guards,
                depth + 1,
            )? {
                // Continue to remaining activations; if any later activation fails, backtrack to next `|` here!
                if let Some(final_guards) =
                    self.run_activations(net, activations, idx + 1, &after_alt_guards, depth)?
                {
                    return Ok(Some(final_guards));
                }
            }

            net.rollback_to(sp);
            let bt_line = format!(
                "[d={depth}] backtrack {} alt #{}",
                act.rule_name,
                alt_idx + 1
            );
            let detail = if self.last_failure.is_empty() {
                format!(
                    "Backtrack {} branch #{}/{}",
                    act.rule_name,
                    alt_idx + 1,
                    rdef.ast.alternatives.len()
                )
            } else {
                format!(
                    "Backtrack {} branch #{}/{}: {}",
                    act.rule_name,
                    alt_idx + 1,
                    rdef.ast.alternatives.len(),
                    self.last_failure
                )
            };
            self.push_event(
                depth,
                "backtrack",
                Some(act.rule_name.clone()),
                Some(alt_idx + 1),
                Some(rdef.ast.alternatives.len()),
                env_map,
                detail,
                Some(bt_line),
            );
        }

        self.last_failure = format!(
            "rule '{}' failed all {} alternative(s) for ({})",
            act.rule_name,
            rdef.ast.alternatives.len(),
            format_env(net, &act.env)
        );
        Ok(None)
    }

    /// Executes an ordered sequence of RHS actions in one rule alternative (`rules.htm:85-93`).
    fn exec_actions(
        &mut self,
        net: &mut Network,
        actions: &[CondAtomAst],
        idx: usize,
        mut env: RuleEnv,
        guards: &TxGuards,
        depth: usize,
    ) -> AbrialResult<Option<TxGuards>> {
        self.tick()?;
        if idx >= actions.len() {
            return Ok(Some(guards.clone()));
        }

        let atom = &actions[idx];

        // 1. Built-in primitive action (`INT`, `ADD`, `SUB`, `MUL`, `DIV`, `CAT`, `GT`, `LE`, `LET`, `SET`, ...)
        if let Some(op) = PrimitiveOp::resolve_for_call(&atom.rel_name, atom.args.len()) {
            if atom.quantifier == Quantifier::Neg {
                let sp = net.savepoint();
                let mut probe_env = env.clone();
                let (ok, _, _) =
                    self.exec_primitive_action(net, op, atom, &mut probe_env, guards, false)?;
                net.rollback_to(sp);
                if ok {
                    self.last_failure = format!(
                        "negated primitive ~{} failed at depth {depth}",
                        format_cond_atom(net, atom, &env)
                    );
                    return Ok(None);
                }
                return self.exec_actions(net, actions, idx + 1, env, guards, depth);
            }
            let (ok, new_guards, triggered_facts) =
                self.exec_primitive_action(net, op, atom, &mut env, guards, true)?;
            if !ok {
                self.last_failure = format!(
                    "primitive {} failed at depth {depth}",
                    format_cond_atom(net, atom, &env)
                );
                return Ok(None);
            }
            let mut cur_guards = new_guards;
            for tfid in triggered_facts {
                match self.trigger_fact(net, tfid, &cur_guards, depth + 1)? {
                    Some(g) => cur_guards = g,
                    None => return Ok(None),
                }
            }
            return self.exec_actions(net, actions, idx + 1, env, &cur_guards, depth);
        }

        // 2. Database fact or transient Event action
        let link_id = net.link_id(&atom.rel_name).ok_or_else(|| {
            AbrialError::Schema(format!(
                "rule action references unknown relation '{}'",
                atom.rel_name
            ))
        })?;
        let ldef = net.links[&link_id].clone();
        if atom.args.len() != ldef.arity() {
            return Err(AbrialError::ArityMismatch {
                relation: ldef.name.clone(),
                expected: ldef.arity(),
                actual: atom.args.len(),
            });
        }

        let mut resolved_args = Vec::with_capacity(atom.args.len());
        for (i, term) in atom.args.iter().enumerate() {
            let dom_cls = ldef.aspects[i].form.domain_class;
            let oid = resolve_rule_term_mut(net, term, dom_cls, &env)?;
            resolved_args.push(oid);
        }

        // Negated action `~Rel(...)`: retract matching fact.
        if atom.quantifier == Quantifier::Neg {
            if let Some(fid) = net.find_matching_fact(link_id, &resolved_args) {
                let fact_text = format_fact_str(net, fid);
                net.retract_fact(fid)?;
                self.push_event(
                    depth,
                    "retract_fact",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    fact_text.clone(),
                    Some(format!("[d={depth}] retract {fact_text}")),
                );
            }
            return self.exec_actions(net, actions, idx + 1, env, guards, depth);
        }

        // Transient Event action (`rules.htm:92-93`, e.g., `IsLen`, `DoLess`):
        if ldef.ltype == LinkType::Event {
            let ev_fid = net.assert_event(link_id, resolved_args)?;
            let fact_text = format_fact_str(net, ev_fid);
            self.push_event(
                depth,
                "event",
                None,
                None,
                None,
                BTreeMap::new(),
                fact_text.clone(),
                Some(format!("[d={depth}] event {fact_text}")),
            );
            let Some(after_ev) = self.trigger_fact(net, ev_fid, guards, depth + 1)? else {
                return Ok(None);
            };
            return self.exec_actions(net, actions, idx + 1, env, &after_ev, depth);
        }

        // REAL link action: handle idempotent match, UNIQ slot update/conflict, or fresh insert.
        if net.find_matching_fact(link_id, &resolved_args).is_some() {
            // Exact fact already holds — no-op.
            return self.exec_actions(net, actions, idx + 1, env, guards, depth);
        }

        let mut cur_guards = guards.clone();

        // Check for UNIQ aspect collisions (`Beg(W, bx)` replacing `Beg(W, old_b)` per `ddl.htm:728-731`).
        let mut uniq_collision: Option<(usize, ObjectId, FactId)> = None;
        for (i, (&arg_id, asp)) in resolved_args.iter().zip(ldef.aspects.iter()).enumerate() {
            if asp.form.aspect_type == AspectType::Uniq
                && net.object(arg_id).and_then(|o| o.value.as_ref()).is_none()
            {
                let existing = net.facts_for_slot_arg(link_id, i, arg_id);
                if let Some(&old_fid) = existing.first() {
                    uniq_collision = Some((i, arg_id, old_fid));
                    break;
                }
            }
        }

        let triggered_fid = if let Some((u_idx, entity_id, old_fid)) = uniq_collision {
            // Conflict if this UNIQ slot was already set/modified in the active transaction branch!
            if cur_guards
                .touched_slots
                .contains(&(link_id, u_idx, entity_id))
            {
                self.last_failure = format!(
                    "UNIQ conflict on '{}.{}' for {} (already modified in active transaction)",
                    ldef.name,
                    ldef.aspects[u_idx].name,
                    net.display_object(entity_id)
                );
                return Ok(None);
            }
            // Update value slots in-place when replacing a functional `Entity -> Value` fact,
            // otherwise retract old and assert new.
            let old_fact = net.facts[&old_fid].clone();
            let mut updated_in_place = false;
            if old_fact.args.len() == 2 && u_idx == 0 {
                let target_oid = old_fact.args[1];
                if let Some(new_val) = net.object(resolved_args[1]).and_then(|o| o.value.clone()) {
                    if net
                        .object(target_oid)
                        .and_then(|o| o.value.as_ref())
                        .is_some()
                    {
                        if cur_guards.touched_values.contains(&target_oid) {
                            self.last_failure = format!(
                                "value conflict on {} (already mutated in active transaction)",
                                net.display_object(target_oid)
                            );
                            return Ok(None);
                        }
                        net.set_object_value(target_oid, new_val)?;
                        cur_guards.touched_values.insert(target_oid);
                        cur_guards.touched_slots.insert((link_id, u_idx, entity_id));
                        updated_in_place = true;
                    }
                }
            }
            if updated_in_place {
                let fact_text = format_fact_str(net, old_fid);
                self.push_event(
                    depth,
                    "update_fact",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    fact_text.clone(),
                    Some(format!("[d={depth}] update {fact_text}")),
                );
                old_fid
            } else {
                net.retract_fact_internal(old_fid, false)?;
                let new_fid = match net.assert_fact(link_id, resolved_args.clone()) {
                    Ok(fid) => fid,
                    Err(e) => {
                        self.last_failure = e.to_string();
                        return Ok(None);
                    }
                };
                mark_fact_uniq_slots(net, new_fid, &mut cur_guards);
                let fact_text = format_fact_str(net, new_fid);
                self.push_event(
                    depth,
                    "replace_fact",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    fact_text.clone(),
                    Some(format!("[d={depth}] replace -> {fact_text}")),
                );
                new_fid
            }
        } else {
            let new_fid = match net.assert_fact(link_id, resolved_args) {
                Ok(fid) => fid,
                Err(e) => {
                    self.last_failure = e.to_string();
                    return Ok(None);
                }
            };
            mark_fact_uniq_slots(net, new_fid, &mut cur_guards);
            let fact_text = format_fact_str(net, new_fid);
            self.push_event(
                depth,
                "assert_fact",
                None,
                None,
                None,
                BTreeMap::new(),
                fact_text.clone(),
                Some(format!("[d={depth}] assert {fact_text}")),
            );
            new_fid
        };

        let Some(after_trigger) = self.trigger_fact(net, triggered_fid, &cur_guards, depth + 1)?
        else {
            return Ok(None);
        };
        self.exec_actions(net, actions, idx + 1, env, &after_trigger, depth)
    }

    fn exec_primitive_action(
        &mut self,
        net: &mut Network,
        op: PrimitiveOp,
        atom: &CondAtomAst,
        env: &mut RuleEnv,
        guards: &TxGuards,
        allow_db_mutation: bool,
    ) -> AbrialResult<(bool, TxGuards, Vec<FactId>)> {
        if atom.args.len() != 2 {
            return Err(AbrialError::ArityMismatch {
                relation: atom.rel_name.clone(),
                expected: 2,
                actual: atom.args.len(),
            });
        }
        let lhs = &atom.args[0];
        let rhs = &atom.args[1];
        let mut next_guards = guards.clone();

        if op.is_comparison() {
            let (ao, av) = resolve_term_for_prim(net, lhs, env);
            let (bo, bv) = resolve_term_for_prim(net, rhs, env);
            let ok = eval_comparison(net, op, ao, av.as_ref(), bo, bv.as_ref());
            return Ok((ok, next_guards, Vec::new()));
        }

        if op == PrimitiveOp::Name {
            let (ro, rv_opt) = resolve_term_for_prim(net, rhs, env);
            let name_str = if let Some(oid) = ro {
                net.display_object(oid)
            } else if let Some(rv) = rv_opt {
                rv.to_abrial_string()
            } else {
                return Ok((false, next_guards, Vec::new()));
            };
            let val = Value::Str(name_str);
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                let (_, lv_opt) = resolve_term_for_prim(net, lhs, env);
                return Ok((
                    lhs.simple_ident() == Some("_")
                        || lv_opt.is_some_and(|lv| values_equal(&lv, &val)),
                    next_guards,
                    Vec::new(),
                ));
            };
            let oid = net.create_value_object(val);
            env.insert(var.to_string(), oid);
            return Ok((true, next_guards, Vec::new()));
        }

        if op.is_constructor_or_converter() {
            let (_, rv_opt) = resolve_term_for_prim(net, rhs, env);
            let Some(rv) = rv_opt else {
                return Ok((false, next_guards, Vec::new()));
            };
            let Some(val) = apply_construct_or_convert(op, &rv) else {
                return Ok((false, next_guards, Vec::new()));
            };
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                let (_, lv_opt) = resolve_term_for_prim(net, lhs, env);
                return Ok((
                    lhs.simple_ident() == Some("_")
                        || lv_opt.is_some_and(|lv| values_equal(&lv, &val)),
                    next_guards,
                    Vec::new(),
                ));
            };
            let oid = net.create_value_object(val);
            env.insert(var.to_string(), oid);
            return Ok((true, next_guards, Vec::new()));
        }

        if op.is_mutating_arith_or_cat() {
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                return Ok((false, next_guards, Vec::new()));
            };
            let Some(&lhs_oid) = env.get(var) else {
                return Ok((false, next_guards, Vec::new()));
            };
            let Some(lv) = net.object(lhs_oid).and_then(|o| o.value.clone()) else {
                return Ok((false, next_guards, Vec::new()));
            };
            let (_, rv_opt) = resolve_term_for_prim(net, rhs, env);
            let Some(rv) = rv_opt else {
                return Ok((false, next_guards, Vec::new()));
            };
            let Some(updated) = apply_mutating_op(op, &lv, &rv)? else {
                return Ok((false, next_guards, Vec::new()));
            };
            let incident = net.obj_facts.get(&lhs_oid).map(|v| v.len()).unwrap_or(0);
            if !allow_db_mutation && incident > 0 {
                // During LHS matching, never mutate a live DB fact's value object in place;
                // fork an unattached local temp value instead.
                let tid = net.create_value_object(updated);
                env.insert(var.to_string(), tid);
                return Ok((true, next_guards, Vec::new()));
            }
            if incident > 0 && next_guards.touched_values.contains(&lhs_oid) {
                return Ok((false, next_guards, Vec::new()));
            }
            let affected = net.set_object_value(lhs_oid, updated)?;
            if !affected.is_empty() {
                next_guards.touched_values.insert(lhs_oid);
                for &fid in &affected {
                    mark_fact_uniq_slots(net, fid, &mut next_guards);
                }
            }
            return Ok((true, next_guards, affected));
        }

        if matches!(op, PrimitiveOp::Let | PrimitiveOp::Set) {
            let Some(var) = lhs.simple_ident().filter(|&v| v != "_") else {
                return Ok((lhs.simple_ident() == Some("_"), next_guards, Vec::new()));
            };
            let (_, rv_opt) = resolve_term_for_prim(net, rhs, env);
            let Some(rv) = rv_opt else {
                return Ok((false, next_guards, Vec::new()));
            };
            let Some(&lhs_oid) = env.get(var) else {
                let oid = net.create_value_object(rv);
                env.insert(var.to_string(), oid);
                return Ok((true, next_guards, Vec::new()));
            };
            let incident = net.obj_facts.get(&lhs_oid).map(|v| v.len()).unwrap_or(0);
            if !allow_db_mutation && incident > 0 {
                // Never allow `LET`/`SET` to mutate a live DB value during LHS probing.
                return Ok((false, next_guards, Vec::new()));
            }
            let Some(cur_val) = net.object(lhs_oid).and_then(|o| o.value.clone()) else {
                return Ok((false, next_guards, Vec::new()));
            };
            let coerced = if op == PrimitiveOp::Let {
                match coerce_for_let(&cur_val, &rv) {
                    Some(v) => v,
                    None => return Ok((false, next_guards, Vec::new())),
                }
            } else {
                rv
            };
            if values_equal(&cur_val, &coerced) {
                return Ok((true, next_guards, Vec::new()));
            }
            if next_guards.touched_values.contains(&lhs_oid) {
                self.last_failure = format!(
                    "LET conflict: value {} already mutated in active transaction",
                    net.display_object(lhs_oid)
                );
                return Ok((false, next_guards, Vec::new()));
            }
            // Also check if the owning fact's UNIQ slot is already locked.
            if let Some(inc) = net.obj_facts.get(&lhs_oid) {
                for &(fid, _) in inc {
                    if is_fact_uniq_locked(net, fid, &next_guards) {
                        return Ok((false, next_guards, Vec::new()));
                    }
                }
            }
            let affected = net.set_object_value(lhs_oid, coerced)?;
            next_guards.touched_values.insert(lhs_oid);
            for &fid in &affected {
                mark_fact_uniq_slots(net, fid, &mut next_guards);
            }
            // `LET` triggers network re-verification; `SET` mutates directly without triggering (`vr.htm:418-429`).
            let triggers = if op == PrimitiveOp::Let {
                affected
            } else {
                Vec::new()
            };
            return Ok((true, next_guards, triggers));
        }

        Ok((false, next_guards, Vec::new()))
    }

    /// Evaluates remaining LHS conditions of a rule (supports REAL links, VR associations, EVENTs,
    /// built-in primitives like `INT`/`ADD`/`SUB`/`NE` in `Rule3`, and `~` negation).
    fn match_lhs_atoms(
        &mut self,
        net: &mut Network,
        atoms: &[CondAtomAst],
        idx: usize,
        env: RuleEnv,
    ) -> AbrialResult<Vec<RuleEnv>> {
        self.tick()?;
        if idx >= atoms.len() {
            return Ok(vec![env]);
        }

        let atom = &atoms[idx];
        // Handle `~` negation in LHS (`ddl.htm:744-749`).
        if atom.quantifier == Quantifier::Neg {
            let mut plain = atom.clone();
            plain.quantifier = Quantifier::None;
            let sp = net.savepoint();
            let sub = self.match_lhs_single(net, &plain, env.clone())?;
            net.rollback_to(sp);
            if sub.is_empty() {
                return self.match_lhs_atoms(net, atoms, idx + 1, env);
            }
            return Ok(Vec::new());
        }

        // Handle `^` existential once-cut in LHS (`ddl.htm:541-545`).
        if atom.quantifier == Quantifier::Once {
            let mut plain = atom.clone();
            plain.quantifier = Quantifier::None;
            let sub = self.match_lhs_single(net, &plain, env)?;
            if let Some(first_env) = sub.into_iter().next() {
                return self.match_lhs_atoms(net, atoms, idx + 1, first_env);
            }
            return Ok(Vec::new());
        }

        let next_envs = self.match_lhs_single(net, atom, env)?;
        let mut results = Vec::new();
        for nenv in next_envs {
            let sp_branch = net.savepoint();
            let sub = self.match_lhs_atoms(net, atoms, idx + 1, nenv)?;
            if sub.is_empty() {
                net.rollback_to(sp_branch);
            } else {
                results.extend(sub);
            }
        }
        Ok(results)
    }

    fn match_lhs_single(
        &mut self,
        net: &mut Network,
        atom: &CondAtomAst,
        mut env: RuleEnv,
    ) -> AbrialResult<Vec<RuleEnv>> {
        // Primitive inside rule LHS (e.g., `INT(bx,1), ADD(bx,E), SUB(bx,L), NE(B,bx)` in `ddl.htm:728`).
        if let Some(op) = PrimitiveOp::resolve_for_call(&atom.rel_name, atom.args.len()) {
            let dummy_guards = TxGuards::new();
            let (ok, _, _) =
                self.exec_primitive_action(net, op, atom, &mut env, &dummy_guards, false)?;
            return Ok(if ok { vec![env] } else { Vec::new() });
        }

        let Some(link_id) = net.link_id(&atom.rel_name) else {
            return Ok(Vec::new());
        };
        let ldef = net.links[&link_id].clone();
        if atom.args.len() != ldef.arity() {
            return Err(AbrialError::ArityMismatch {
                relation: ldef.name.clone(),
                expected: ldef.arity(),
                actual: atom.args.len(),
            });
        }

        // Convert LHS atom terms into QueryArgs using `env` bindings.
        // Per `ddl.htm:700-706`, unqualified identifiers inside rules are ALWAYS variables,
        // while constant objects are explicitly qualified as `Obj:Class`.
        let mut qargs = Vec::with_capacity(atom.args.len());
        for term in &atom.args {
            match term {
                TermAst::Int(v) => qargs.push(QueryArg::BoundVal(Value::Int(*v))),
                TermAst::Num(v) => qargs.push(QueryArg::BoundVal(Value::num(*v))),
                TermAst::Str(s) => qargs.push(QueryArg::BoundVal(Value::Str(s.clone()))),
                TermAst::StructId(raw) => {
                    if let Some(oid) = ObjectId::new(*raw) {
                        qargs.push(QueryArg::BoundObj(oid));
                    } else {
                        return Ok(Vec::new());
                    }
                }
                TermAst::Ident {
                    path,
                    class_qualifier,
                } => {
                    if let Some(q) = class_qualifier {
                        let Some(cid) = net.class_id(q) else {
                            return Ok(Vec::new());
                        };
                        let Some(oid) = net.find_item(cid, &path[0]) else {
                            return Ok(Vec::new());
                        };
                        qargs.push(QueryArg::BoundObj(oid));
                    } else if path.len() == 1 {
                        let name = &path[0];
                        if name == "_" {
                            qargs.push(QueryArg::Wildcard);
                        } else if let Some(&oid) = env.get(name) {
                            qargs.push(QueryArg::BoundObj(oid));
                        } else {
                            qargs.push(QueryArg::Var(name.clone()));
                        }
                    } else {
                        return Ok(Vec::new());
                    }
                }
            }
        }

        let qr = net.query(
            &atom.rel_name,
            &qargs,
            QueryOptions {
                allow_open_scan: false,
                record_trace: false,
                max_depth: self.options.max_depth,
                max_steps: self.options.max_steps,
            },
        )?;

        let mut out = Vec::with_capacity(qr.rows.len());
        for row in qr.rows {
            let mut next_env = env.clone();
            for (var, oid) in row.object_ids {
                next_env.insert(var, oid);
            }
            for (var, val) in row.values {
                next_env
                    .entry(var)
                    .or_insert_with(|| net.create_value_object(val));
            }
            out.push(next_env);
        }
        Ok(out)
    }
}

fn unify_atom_with_fact(net: &Network, atom: &CondAtomAst, args: &[ObjectId]) -> Option<RuleEnv> {
    if atom.args.len() != args.len() {
        return None;
    }
    let mut env = RuleEnv::new();
    for (term, &fact_oid) in atom.args.iter().zip(args.iter()) {
        match term {
            TermAst::Int(v) => {
                if !net
                    .object(fact_oid)
                    .and_then(|o| o.value.as_ref())
                    .is_some_and(|fv| values_equal(fv, &Value::Int(*v)))
                {
                    return None;
                }
            }
            TermAst::Num(v) => {
                if !net
                    .object(fact_oid)
                    .and_then(|o| o.value.as_ref())
                    .is_some_and(|fv| values_equal(fv, &Value::num(*v)))
                {
                    return None;
                }
            }
            TermAst::Str(s) => {
                if !net
                    .object(fact_oid)
                    .and_then(|o| o.value.as_ref())
                    .is_some_and(|fv| values_equal(fv, &Value::Str(s.clone())))
                {
                    return None;
                }
            }
            TermAst::StructId(raw) => {
                if ObjectId::new(*raw) != Some(fact_oid) {
                    return None;
                }
            }
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                if let Some(q) = class_qualifier {
                    let cid = net.class_id(q)?;
                    let expected = net.find_item(cid, &path[0])?;
                    if !net.objects_equal(expected, fact_oid) {
                        return None;
                    }
                } else if path.len() == 1 {
                    let ident = &path[0];
                    if ident == "_" {
                        continue;
                    }
                    if let Some(&prev) = env.get(ident) {
                        if !net.objects_equal(prev, fact_oid) {
                            return None;
                        }
                    } else {
                        env.insert(ident.clone(), fact_oid);
                    }
                } else {
                    return None;
                }
            }
        }
    }
    Some(env)
}

fn resolve_term_for_prim(
    net: &Network,
    term: &TermAst,
    env: &RuleEnv,
) -> (Option<ObjectId>, Option<Value>) {
    match term {
        TermAst::Int(i) => (None, Some(Value::Int(*i))),
        TermAst::Num(n) => (None, Some(Value::num(*n))),
        TermAst::Str(s) => (None, Some(Value::Str(s.clone()))),
        TermAst::StructId(raw) => {
            let oid = ObjectId::new(*raw);
            let val = oid.and_then(|id| net.object(id).and_then(|o| o.value.clone()));
            (oid, val)
        }
        TermAst::Ident {
            path,
            class_qualifier,
        } => {
            if class_qualifier.is_none() && path.len() == 1 {
                if let Some(&oid) = env.get(&path[0]) {
                    let val = net.object(oid).and_then(|o| o.value.clone());
                    return (Some(oid), val);
                }
            }
            if let Some(q) = class_qualifier {
                if let Some(cid) = net.class_id(q) {
                    if let Some(oid) = net.find_item(cid, &path[0]) {
                        return (Some(oid), None);
                    }
                }
            }
            (None, None)
        }
    }
}

fn resolve_rule_term_mut(
    net: &mut Network,
    term: &TermAst,
    domain_cls: ObjectId,
    env: &RuleEnv,
) -> AbrialResult<ObjectId> {
    match term {
        TermAst::Int(i) => Ok(net.create_value_object(Value::Int(*i))),
        TermAst::Num(n) => Ok(net.create_value_object(Value::num(*n))),
        TermAst::Str(s) => Ok(net.create_value_object(Value::Str(s.clone()))),
        TermAst::StructId(raw) => ObjectId::new(*raw)
            .ok_or_else(|| AbrialError::Schema(format!("invalid struct id '#{raw}'"))),
        TermAst::Ident {
            path,
            class_qualifier,
        } => {
            if class_qualifier.is_none() && path.len() == 1 {
                if let Some(&oid) = env.get(&path[0]) {
                    return Ok(oid);
                }
            }
            let target_cls = if let Some(q) = class_qualifier {
                net.class_id(q)
                    .ok_or_else(|| AbrialError::Schema(format!("unknown class '{q}'")))?
            } else {
                domain_cls
            };
            net.resolve_or_create_path(path, target_cls)
        }
    }
}

fn mark_fact_uniq_slots(net: &Network, fid: FactId, guards: &mut TxGuards) {
    if let Some(fact) = net.fact(fid) {
        if let Some(ldef) = net.link_def(fact.link_id) {
            for (i, (&oid, asp)) in fact.args.iter().zip(ldef.aspects.iter()).enumerate() {
                if asp.form.aspect_type == AspectType::Uniq
                    && net.object(oid).and_then(|o| o.value.as_ref()).is_none()
                {
                    guards.touched_slots.insert((fact.link_id, i, oid));
                }
            }
        }
    }
}

fn is_fact_uniq_locked(net: &Network, fid: FactId, guards: &TxGuards) -> bool {
    if let Some(fact) = net.fact(fid) {
        if let Some(ldef) = net.link_def(fact.link_id) {
            for (i, (&oid, asp)) in fact.args.iter().zip(ldef.aspects.iter()).enumerate() {
                if asp.form.aspect_type == AspectType::Uniq
                    && guards.touched_slots.contains(&(fact.link_id, i, oid))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn format_env(net: &Network, env: &RuleEnv) -> String {
    env.iter()
        .map(|(k, &v)| format!("{k}={}", net.display_object(v)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_fact_str(net: &Network, fid: FactId) -> String {
    let Some(f) = net.fact(fid) else {
        return fid.to_string();
    };
    let lname = net
        .link_def(f.link_id)
        .map(|l| l.name.as_str())
        .unwrap_or("?");
    let args: Vec<String> = f.args.iter().map(|&id| net.display_object(id)).collect();
    format!("{lname}({})", args.join(", "))
}

fn format_cond_atom(net: &Network, atom: &CondAtomAst, env: &RuleEnv) -> String {
    let args: Vec<String> = atom
        .args
        .iter()
        .map(|t| match t.simple_ident() {
            Some(v) => env
                .get(v)
                .map(|&id| format!("{v}={}", net.display_object(id)))
                .unwrap_or_else(|| v.to_string()),
            None => format!("{t:?}"),
        })
        .collect();
    format!("{}({})", atom.rel_name, args.join(", "))
}

impl Network {
    /// Asserts a fact inside a full rule-checked transaction with automatic backtracking and rollback.
    pub fn assert_fact_tx(
        &mut self,
        link_id: ObjectId,
        args: Vec<ObjectId>,
    ) -> AbrialResult<TxReport> {
        self.assert_fact_tx_with_options(link_id, args, RuleExecOptions::default())
    }

    /// Asserts a fact with explicit rule execution options.
    pub fn assert_fact_tx_with_options(
        &mut self,
        link_id: ObjectId,
        args: Vec<ObjectId>,
        options: RuleExecOptions,
    ) -> AbrialResult<TxReport> {
        let root_sp = self.begin_transaction();
        let mut guards = TxGuards::new();
        let mut runner = RuleRunner::new(options);

        // If a functional UNIQ fact already exists for the entity, update its value in place
        // so user edits like changing `Beg(W1, 10)` -> `Beg(W1, 12)` trigger rule repair!
        let ldef = self
            .link_def(link_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown relation {link_id}")))?
            .clone();

        let fid = if let Some(existing) = self.find_matching_fact(link_id, &args) {
            existing
        } else {
            let mut updated_existing: Option<FactId> = None;
            if args.len() == 2 && ldef.aspects[0].form.aspect_type == AspectType::Uniq {
                let existing = self.facts_for_slot_arg(link_id, 0, args[0]);
                if let Some(&old_fid) = existing.first() {
                    let old_val_oid = self.facts[&old_fid].args[1];
                    if let Some(new_val) = self.object(args[1]).and_then(|o| o.value.clone()) {
                        if self
                            .object(old_val_oid)
                            .and_then(|o| o.value.as_ref())
                            .is_some()
                        {
                            self.set_object_value(old_val_oid, new_val)?;
                            guards.touched_values.insert(old_val_oid);
                            updated_existing = Some(old_fid);
                        }
                    }
                }
            }
            if let Some(ufid) = updated_existing {
                ufid
            } else {
                match self.assert_fact(link_id, args) {
                    Ok(f) => f,
                    Err(e) => {
                        self.abort_transaction(root_sp);
                        return Err(e);
                    }
                }
            }
        };

        mark_fact_uniq_slots(self, fid, &mut guards);
        let root_text = format_fact_str(self, fid);
        runner.push_event(
            0,
            "root",
            None,
            None,
            None,
            BTreeMap::new(),
            root_text.clone(),
            Some(format!("[root] {root_text}")),
        );

        match runner.trigger_fact(self, fid, &guards, 0) {
            Ok(Some(_)) => {
                self.commit_transaction()?;
                runner.push_event(
                    0,
                    "commit",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    format!("Transaction committed ({} rule steps)", runner.steps),
                    None,
                );
                Ok(TxReport {
                    root_fact: Some(fid),
                    committed: true,
                    steps: runner.steps,
                    trace: runner.trace,
                    events: runner.events,
                })
            }
            Ok(None) => {
                self.abort_transaction(root_sp);
                let reason = if runner.last_failure.is_empty() {
                    "rule constraints could not be satisfied".to_string()
                } else {
                    runner.last_failure.clone()
                };
                runner.push_event(
                    0,
                    "rollback",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    reason.clone(),
                    None,
                );
                Err(AbrialError::TransactionRollback {
                    reason,
                    trace: runner.trace,
                    events: runner.events,
                })
            }
            Err(e) => {
                self.abort_transaction(root_sp);
                Err(e)
            }
        }
    }

    /// Emits a transient external event inside a transaction, propagates rules, and cleans up the event on commit.
    pub fn assert_event_tx(
        &mut self,
        link_id: ObjectId,
        args: Vec<ObjectId>,
    ) -> AbrialResult<TxReport> {
        let root_sp = self.begin_transaction();
        let guards = TxGuards::new();
        let mut runner = RuleRunner::new(RuleExecOptions::default());

        let ev_fid = match self.assert_event(link_id, args) {
            Ok(f) => f,
            Err(e) => {
                self.abort_transaction(root_sp);
                return Err(e);
            }
        };
        let ev_text = format_fact_str(self, ev_fid);
        runner.push_event(
            0,
            "root_event",
            None,
            None,
            None,
            BTreeMap::new(),
            ev_text.clone(),
            Some(format!("[root event] {ev_text}")),
        );

        match runner.trigger_fact(self, ev_fid, &guards, 0) {
            Ok(Some(_)) => {
                self.commit_transaction()?;
                runner.push_event(
                    0,
                    "commit",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    format!(
                        "Transient event committed and cleaned up ({} steps)",
                        runner.steps
                    ),
                    None,
                );
                Ok(TxReport {
                    root_fact: None,
                    committed: true,
                    steps: runner.steps,
                    trace: runner.trace,
                    events: runner.events,
                })
            }
            Ok(None) => {
                self.abort_transaction(root_sp);
                let reason = if runner.last_failure.is_empty() {
                    "event rule constraints could not be satisfied".to_string()
                } else {
                    runner.last_failure.clone()
                };
                runner.push_event(
                    0,
                    "rollback",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    reason.clone(),
                    None,
                );
                Err(AbrialError::TransactionRollback {
                    reason,
                    trace: runner.trace,
                    events: runner.events,
                })
            }
            Err(e) => {
                self.abort_transaction(root_sp);
                Err(e)
            }
        }
    }

    /// Updates an existing scalar `Value` object inside a rule-checked transaction (`rules.htm:154-158`).
    pub fn update_value_tx(&mut self, obj_id: ObjectId, new_val: Value) -> AbrialResult<TxReport> {
        let root_sp = self.begin_transaction();
        let mut guards = TxGuards::new();
        let mut runner = RuleRunner::new(RuleExecOptions::default());

        let affected = match self.set_object_value(obj_id, new_val) {
            Ok(fids) => fids,
            Err(e) => {
                self.abort_transaction(root_sp);
                return Err(e);
            }
        };
        guards.touched_values.insert(obj_id);
        for &fid in &affected {
            mark_fact_uniq_slots(self, fid, &mut guards);
            let upd_text = format_fact_str(self, fid);
            runner.push_event(
                0,
                "root_update",
                None,
                None,
                None,
                BTreeMap::new(),
                upd_text.clone(),
                Some(format!("[root update] {upd_text}")),
            );
        }

        let mut cur_guards = guards;
        for fid in affected {
            match runner.trigger_fact(self, fid, &cur_guards, 0) {
                Ok(Some(g)) => cur_guards = g,
                Ok(None) => {
                    self.abort_transaction(root_sp);
                    let reason = if runner.last_failure.is_empty() {
                        "rule constraints could not be satisfied".to_string()
                    } else {
                        runner.last_failure.clone()
                    };
                    runner.push_event(
                        0,
                        "rollback",
                        None,
                        None,
                        None,
                        BTreeMap::new(),
                        reason.clone(),
                        None,
                    );
                    return Err(AbrialError::TransactionRollback {
                        reason,
                        trace: runner.trace,
                        events: runner.events,
                    });
                }
                Err(e) => {
                    self.abort_transaction(root_sp);
                    return Err(e);
                }
            }
        }

        self.commit_transaction()?;
        runner.push_event(
            0,
            "commit",
            None,
            None,
            None,
            BTreeMap::new(),
            format!("Value update committed ({} steps)", runner.steps),
            None,
        );
        Ok(TxReport {
            root_fact: None,
            committed: true,
            steps: runner.steps,
            trace: runner.trace,
            events: runner.events,
        })
    }
}
