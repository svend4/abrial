use crate::ddl::ast::{CondAtomAst, Quantifier, TermAst, TestActionAst, TestExpectAst};
use crate::ddl::resolve_fact_args;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, FactId, LinkType, ObjectId, Value};
use crate::primitives::{
    apply_construct_or_convert, apply_mutating_op, coerce_for_let, eval_comparison, values_equal,
    PrimitiveOp,
};
use crate::provenance::FactProvenance;
use crate::sha256::sha256_hex;
use crate::storage::Network;
use crate::tx::{TxTraceEvent, UndoEntry};
use crate::vr::{QueryArg, QueryOptions};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

const MAX_UPDATES_PER_OBJECT: usize = 8;

/// Outcome of one declarative `Name:TEST(...)` verification case (`Dir 22`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCaseReport {
    pub name: String,
    pub passed: bool,
    pub message: String,
    pub steps: usize,
}

/// Summary report returned by `Network::run_tests()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSuiteReport {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub results: Vec<TestCaseReport>,
}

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
    priority: i32,
    env: RuleEnv,
}

#[derive(Debug, Clone)]
struct EnsureSpec {
    rule_name: String,
    alt_index: usize,
    alt_total: usize,
    conditions: Vec<CondAtomAst>,
}

#[derive(Debug, Clone)]
struct ActionOutcome {
    guards: TxGuards,
    asserted: Vec<FactId>,
    retracted: Vec<(ObjectId, Vec<ObjectId>)>,
}

#[derive(Debug, Clone)]
enum PendingWork {
    /// Execute `actions[idx..]` of a rule alternative with its `env` at `depth`.
    Actions {
        actions: Vec<CondAtomAst>,
        idx: usize,
        env: RuleEnv,
        depth: usize,
        active_rule: Option<String>,
        post_ensure: Option<Box<EnsureSpec>>,
    },
    /// Satisfy a triggered rule activation (re-verify LHS, check `REQUIRE`, then try `|` alternatives
    /// against the full remaining transaction continuation).
    Activation { act: Activation, depth: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum GuardArg {
    Obj(ObjectId),
    Val(Value),
}

#[derive(Debug, Clone)]
struct TxGuards {
    /// Root user-asserted `(link_id, uniq_aspect_idx, entity_obj_id)` slots that rules may NOT revert/overwrite.
    root_slots: HashSet<(ObjectId, usize, ObjectId)>,
    /// Root user-mutated `Value` `ObjectId`s that rules may NOT revert/overwrite.
    root_values: HashSet<ObjectId>,
    /// Root user-retracted `(link_id, args)` tuples that rules may NOT immediately re-assert.
    root_retracted: HashSet<(ObjectId, Vec<GuardArg>)>,
    /// Visited scalar values per mutated `Value` object in this branch: prevents ping-pong cycles
    /// (`10 -> 15 -> 10`) while allowing monotonic multi-updates in diamond DAGs (`W1 -> {W2, W3} -> W4`).
    value_history: HashMap<ObjectId, Vec<Value>>,
    /// Visited argument tuples per mutated `UNIQ` slot in this branch.
    slot_history: HashMap<(ObjectId, usize, ObjectId), Vec<Vec<ObjectId>>>,
    /// Surviving `(FactId, deriving_rule_name)` records along this branch for commit provenance stamping.
    touched_facts: Vec<(FactId, Option<String>)>,
}

impl TxGuards {
    fn new() -> Self {
        Self {
            root_slots: HashSet::new(),
            root_values: HashSet::new(),
            root_retracted: HashSet::new(),
            value_history: HashMap::new(),
            slot_history: HashMap::new(),
            touched_facts: Vec::new(),
        }
    }

    fn record_touched_fact(&mut self, fid: FactId, rule: Option<String>) {
        self.touched_facts.push((fid, rule));
    }

    fn can_mutate_value(&self, net: &Network, val_oid: ObjectId, new_val: &Value) -> bool {
        if self.root_values.contains(&val_oid) {
            return false;
        }
        if let Some(inc) = net.obj_facts.get(&val_oid) {
            for &(fid, _) in inc {
                if is_fact_root_locked(net, fid, self) {
                    return false;
                }
            }
        }
        if let Some(hist) = self.value_history.get(&val_oid) {
            if hist.len() >= MAX_UPDATES_PER_OBJECT {
                return false;
            }
            if hist.iter().any(|v| values_equal(v, new_val)) {
                return false;
            }
        }
        true
    }

    fn record_value_mutation(&mut self, val_oid: ObjectId, old_val: Value, new_val: Value) {
        let hist = self
            .value_history
            .entry(val_oid)
            .or_insert_with(|| vec![old_val]);
        hist.push(new_val);
    }

    fn can_replace_slot(&self, key: (ObjectId, usize, ObjectId), new_args: &[ObjectId]) -> bool {
        if self.root_slots.contains(&key) {
            return false;
        }
        if let Some(hist) = self.slot_history.get(&key) {
            if hist.len() >= MAX_UPDATES_PER_OBJECT {
                return false;
            }
            if hist.iter().any(|args| args.as_slice() == new_args) {
                return false;
            }
        }
        true
    }

    fn record_slot_replacement(
        &mut self,
        key: (ObjectId, usize, ObjectId),
        old_args: Vec<ObjectId>,
        new_args: Vec<ObjectId>,
    ) {
        let hist = self
            .slot_history
            .entry(key)
            .or_insert_with(|| vec![old_args]);
        hist.push(new_args);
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

    /// Collects all rule activations matching `fid` using predicate indexing (no full-DB rule scan).
    fn collect_fact_activations(
        &mut self,
        net: &mut Network,
        fid: FactId,
    ) -> AbrialResult<Vec<Activation>> {
        let Some(fact) = net.fact(fid).cloned() else {
            return Ok(Vec::new());
        };
        let rule_ids: Vec<ObjectId> = net
            .rules_by_predicate
            .get(&fact.link_id)
            .cloned()
            .unwrap_or_default();
        if rule_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut activations = Vec::new();
        for rid in rule_ids {
            let Some(rdef) = net.rules.get(&rid).cloned() else {
                continue;
            };
            if !rdef.ast.enabled {
                continue;
            }
            let lhs_len = rdef.ast.lhs.len();
            for atom_idx in 0..lhs_len {
                let atom = &rdef.ast.lhs[atom_idx];
                if !matches!(atom.quantifier, Quantifier::None | Quantifier::Once) {
                    continue;
                }
                if net.link_id(&atom.rel_name) != Some(fact.link_id) {
                    continue;
                }
                if let Some(seed_env) = unify_atom_with_fact(net, atom, &fact.args) {
                    // Solve all remaining LHS atoms around the bound triggering atom using dynamic ordering.
                    let remaining: Vec<CondAtomAst> = rdef
                        .ast
                        .lhs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, a)| if i != atom_idx { Some(a.clone()) } else { None })
                        .collect();
                    let sp_probe = net.savepoint();
                    let envs = self.match_lhs_pending(net, &remaining, seed_env)?;
                    if envs.is_empty() {
                        net.rollback_to(sp_probe);
                    }
                    let take_iter: Vec<RuleEnv> = if atom.quantifier == Quantifier::Once {
                        envs.into_iter().take(1).collect()
                    } else {
                        envs
                    };
                    for env in take_iter {
                        activations.push(Activation {
                            rule_id: rid,
                            rule_name: rdef.name.clone(),
                            priority: rdef.ast.priority,
                            env,
                        });
                    }
                }
            }
        }
        sort_activations(&mut activations);
        Ok(activations)
    }

    /// Collects all rule activations triggered by retracting a `REAL` fact `(link_id, retracted_args)`
    /// via `neg_rules_by_predicate` (`~Rel(...)` guards in rule LHS becoming true after retraction).
    fn collect_retract_activations(
        &mut self,
        net: &mut Network,
        link_id: ObjectId,
        retracted_args: &[ObjectId],
    ) -> AbrialResult<Vec<Activation>> {
        let rule_ids: Vec<ObjectId> = net
            .neg_rules_by_predicate
            .get(&link_id)
            .cloned()
            .unwrap_or_default();
        if rule_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut activations = Vec::new();
        let mut seen: HashSet<(ObjectId, RuleEnv)> = HashSet::new();
        for rid in rule_ids {
            let Some(rdef) = net.rules.get(&rid).cloned() else {
                continue;
            };
            if !rdef.ast.enabled {
                continue;
            }
            let lhs_len = rdef.ast.lhs.len();
            for (atom_idx, atom) in rdef.ast.lhs.iter().enumerate() {
                if atom.quantifier != Quantifier::Neg {
                    continue;
                }
                if net.link_id(&atom.rel_name) != Some(link_id) {
                    continue;
                }
                let Some(raw_seed) = unify_atom_with_fact(net, atom, retracted_args) else {
                    continue;
                };
                // Keep variables shared with other LHS atoms so unbound existential vars inside
                // `~Rel(S, B)` stay free and verify that NO remaining tuple exists for `S`.
                let seed_env = if lhs_len > 1 {
                    let mut other_vars = HashSet::new();
                    for (j, other) in rdef.ast.lhs.iter().enumerate() {
                        if j != atom_idx {
                            collect_atom_vars(other, &mut other_vars);
                        }
                    }
                    let filtered: RuleEnv = raw_seed
                        .iter()
                        .filter(|(k, _)| other_vars.contains(*k))
                        .map(|(k, &v)| (k.clone(), v))
                        .collect();
                    if filtered.is_empty() {
                        raw_seed
                    } else {
                        filtered
                    }
                } else {
                    raw_seed
                };

                let sp_probe = net.savepoint();
                let envs = self.match_lhs_pending(net, &rdef.ast.lhs, seed_env)?;
                if envs.is_empty() {
                    net.rollback_to(sp_probe);
                }
                for env in envs {
                    if seen.insert((rid, env.clone())) {
                        activations.push(Activation {
                            rule_id: rid,
                            rule_name: rdef.name.clone(),
                            priority: rdef.ast.priority,
                            env,
                        });
                    }
                }
            }
        }
        sort_activations(&mut activations);
        Ok(activations)
    }

    /// Runs a transaction from one or more root facts using a unified `PendingWork` continuation
    /// queue so any downstream failure backtracks cleanly across nested child rule `|` alternatives
    /// (`rules.htm:178-202`).
    fn trigger_facts(
        &mut self,
        net: &mut Network,
        fids: &[FactId],
        guards: &TxGuards,
        depth: usize,
    ) -> AbrialResult<Option<TxGuards>> {
        let mut all_acts = Vec::new();
        for &fid in fids {
            all_acts.extend(self.collect_fact_activations(net, fid)?);
        }
        sort_activations(&mut all_acts);
        let mut queue = VecDeque::new();
        for act in all_acts {
            queue.push_back(PendingWork::Activation { act, depth });
        }
        self.run_work(net, queue, guards)
    }

    /// Evaluates a `REQUIRE(...)` or `ENSURE(...)` contract atom list without mutating DB state,
    /// returning `None` if satisfied or `Some(detail)` describing the first failing condition.
    fn check_contract(
        &mut self,
        net: &mut Network,
        conditions: &[CondAtomAst],
        env: &RuleEnv,
    ) -> AbrialResult<Option<String>> {
        if conditions.is_empty() {
            return Ok(None);
        }
        let sp = net.savepoint();
        let ok = !self
            .match_lhs_pending(net, conditions, env.clone())?
            .is_empty();
        net.rollback_to(sp);
        if ok {
            return Ok(None);
        }
        // Identify the specific condition that failed for precise diagnostics & Why-Not.
        let mut cur_envs = vec![env.clone()];
        for cond in conditions {
            let mut next_envs = Vec::new();
            for e in &cur_envs {
                let sp_step = net.savepoint();
                let res = self.match_lhs_pending(net, std::slice::from_ref(cond), e.clone())?;
                net.rollback_to(sp_step);
                next_envs.extend(res);
            }
            if next_envs.is_empty() {
                let sample_env = cur_envs.first().unwrap_or(env);
                return Ok(Some(format_cond_atom(net, cond, sample_env)));
            }
            cur_envs = next_envs;
        }
        Ok(Some(
            conditions
                .iter()
                .map(|c| format_cond_atom(net, c, env))
                .collect::<Vec<_>>()
                .join(", "),
        ))
    }

    /// Continuation-based transactional work executor providing true deep backtracking across
    /// chained rule activations and RHS action sequences (`rules.htm:178-202`).
    /// Uses an explicit loop for all deterministic steps so deep rule chains never overflow the stack.
    fn run_work(
        &mut self,
        net: &mut Network,
        mut queue: VecDeque<PendingWork>,
        initial_guards: &TxGuards,
    ) -> AbrialResult<Option<TxGuards>> {
        let mut guards = initial_guards.clone();
        loop {
            self.tick()?;
            let Some(work) = queue.pop_front() else {
                return Ok(Some(guards));
            };

            match work {
                PendingWork::Activation { act, depth } => {
                    if depth > self.options.max_depth {
                        return Err(AbrialError::StepLimitExceeded(self.options.max_depth));
                    }
                    let Some(rdef) = net.rules.get(&act.rule_id).cloned() else {
                        continue;
                    };
                    if !rdef.ast.enabled {
                        continue;
                    }

                    // Re-verify LHS still holds in the current state (an earlier activation may have
                    // resolved the violation, e.g. `Rule3` after `Rule1`/`Rule2` already fixed `End`!).
                    let sp_verify = net.savepoint();
                    let verified = self.match_lhs_pending(net, &rdef.ast.lhs, act.env.clone())?;
                    let Some(fresh_env) = verified.into_iter().next() else {
                        net.rollback_to(sp_verify);
                        continue;
                    };

                    let env_map: BTreeMap<String, String> = fresh_env
                        .iter()
                        .map(|(k, &oid)| (k.clone(), net.display_object(oid)))
                        .collect();

                    // Design by Contract: verify `REQUIRE(...)` precondition BEFORE trying `|` alternatives.
                    if let Some(failed_cond) =
                        self.check_contract(net, &rdef.ast.require, &fresh_env)?
                    {
                        let msg = format!(
                            "REQUIRE contract failed in rule '{}': {}",
                            act.rule_name, failed_cond
                        );
                        self.push_event(
                            depth,
                            "contract_require_fail",
                            Some(act.rule_name.clone()),
                            None,
                            Some(rdef.ast.alternatives.len()),
                            env_map,
                            msg.clone(),
                            Some(format!("[d={depth}] {msg}")),
                        );
                        net.rollback_to(sp_verify);
                        self.last_failure = msg;
                        return Ok(None);
                    }

                    for (alt_idx, alt_actions) in rdef.ast.alternatives.iter().enumerate() {
                        let sp = net.savepoint();
                        let line = format!(
                            "[d={depth}] try {} alt #{}/{} ({})",
                            act.rule_name,
                            alt_idx + 1,
                            rdef.ast.alternatives.len(),
                            format_env(net, &fresh_env)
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

                        // Push this branch's actions onto a clone of the FULL remaining continuation queue.
                        // If ANY later action, ENSURE postcondition, or sibling/child activation fails,
                        // we backtrack right here!
                        let post_ensure = if rdef.ast.ensure.is_empty() {
                            None
                        } else {
                            Some(Box::new(EnsureSpec {
                                rule_name: act.rule_name.clone(),
                                alt_index: alt_idx + 1,
                                alt_total: rdef.ast.alternatives.len(),
                                conditions: rdef.ast.ensure.clone(),
                            }))
                        };
                        let mut branch_queue = queue.clone();
                        branch_queue.push_front(PendingWork::Actions {
                            actions: alt_actions.clone(),
                            idx: 0,
                            env: fresh_env.clone(),
                            depth: depth + 1,
                            active_rule: Some(act.rule_name.clone()),
                            post_ensure,
                        });

                        if let Some(final_guards) = self.run_work(net, branch_queue, &guards)? {
                            return Ok(Some(final_guards));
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
                            env_map.clone(),
                            detail,
                            Some(bt_line),
                        );
                    }

                    net.rollback_to(sp_verify);
                    self.last_failure = format!(
                        "rule '{}' failed all {} alternative(s) for ({})",
                        act.rule_name,
                        rdef.ast.alternatives.len(),
                        format_env(net, &act.env)
                    );
                    return Ok(None);
                }
                PendingWork::Actions {
                    actions,
                    idx,
                    mut env,
                    depth,
                    active_rule,
                    post_ensure,
                } => {
                    if depth > self.options.max_depth {
                        return Err(AbrialError::StepLimitExceeded(self.options.max_depth));
                    }
                    if idx >= actions.len() {
                        if let Some(ens) = post_ensure {
                            if let Some(failed_cond) =
                                self.check_contract(net, &ens.conditions, &env)?
                            {
                                let env_map: BTreeMap<String, String> = env
                                    .iter()
                                    .map(|(k, &oid)| (k.clone(), net.display_object(oid)))
                                    .collect();
                                let msg = format!(
                                    "ENSURE contract failed in rule '{}' alt #{}/{}: {}",
                                    ens.rule_name, ens.alt_index, ens.alt_total, failed_cond
                                );
                                self.push_event(
                                    depth,
                                    "contract_ensure_fail",
                                    Some(ens.rule_name.clone()),
                                    Some(ens.alt_index),
                                    Some(ens.alt_total),
                                    env_map,
                                    msg.clone(),
                                    Some(format!("[d={depth}] {msg}")),
                                );
                                self.last_failure = msg;
                                return Ok(None);
                            }
                        }
                        continue;
                    }

                    let atom = actions[idx].clone();

                    // Quantifier `@` (`Rep`) in RHS: enumerate all matches of `atom` and execute the
                    // remaining RHS tail sequentially for every matching binding inside this transaction.
                    if atom.quantifier == Quantifier::Rep {
                        let mut base_atom = atom.clone();
                        base_atom.quantifier = Quantifier::None;
                        let sp_probe = net.savepoint();
                        let matched = self.match_lhs_single(net, &base_atom, env.clone())?;
                        if matched.is_empty() {
                            net.rollback_to(sp_probe);
                            if post_ensure.is_some() {
                                queue.push_front(PendingWork::Actions {
                                    actions: Vec::new(),
                                    idx: 0,
                                    env,
                                    depth,
                                    active_rule,
                                    post_ensure,
                                });
                            }
                            continue;
                        }
                        self.push_event(
                            depth,
                            "rhs_rep",
                            active_rule.clone(),
                            None,
                            None,
                            BTreeMap::new(),
                            format!(
                                "@{} matched {} binding(s)",
                                format_cond_atom(net, &base_atom, &env),
                                matched.len()
                            ),
                            Some(format!(
                                "[d={depth}] @{} -> {} iteration(s)",
                                format_cond_atom(net, &base_atom, &env),
                                matched.len()
                            )),
                        );
                        if post_ensure.is_some() {
                            queue.push_front(PendingWork::Actions {
                                actions: Vec::new(),
                                idx: 0,
                                env,
                                depth,
                                active_rule: active_rule.clone(),
                                post_ensure,
                            });
                        }
                        if idx + 1 < actions.len() {
                            let tail = actions[idx + 1..].to_vec();
                            for iter_env in matched.into_iter().rev() {
                                queue.push_front(PendingWork::Actions {
                                    actions: tail.clone(),
                                    idx: 0,
                                    env: iter_env,
                                    depth,
                                    active_rule: active_rule.clone(),
                                    post_ensure: None,
                                });
                            }
                        }
                        continue;
                    }

                    // Quantifier `^` (`Once`) on a query atom with unbound variables in RHS:
                    // bind ONLY the first match (cut) with no backtracking to later matches.
                    let is_prim = PrimitiveOp::resolve_for_call_with_config(
                        &atom.rel_name,
                        atom.args.len(),
                        net.config().strict_v16,
                    )
                    .is_some();
                    if atom.quantifier == Quantifier::Once
                        && !is_prim
                        && atom_has_unbound_var(&atom, &env)
                    {
                        let mut base_atom = atom.clone();
                        base_atom.quantifier = Quantifier::None;
                        let sp_probe = net.savepoint();
                        let matched = self.match_lhs_single(net, &base_atom, env.clone())?;
                        let Some(first_env) = matched.into_iter().next() else {
                            net.rollback_to(sp_probe);
                            self.last_failure = format!(
                                "once-cut ^{} matched 0 rows at depth {depth}",
                                format_cond_atom(net, &base_atom, &env)
                            );
                            return Ok(None);
                        };
                        self.push_event(
                            depth,
                            "rhs_once",
                            active_rule.clone(),
                            None,
                            None,
                            BTreeMap::new(),
                            format!(
                                "^{} committed to first match",
                                format_cond_atom(net, &base_atom, &first_env)
                            ),
                            Some(format!(
                                "[d={depth}] ^{} (cut)",
                                format_cond_atom(net, &base_atom, &first_env)
                            )),
                        );
                        if idx + 1 < actions.len() || post_ensure.is_some() {
                            queue.push_front(PendingWork::Actions {
                                actions,
                                idx: idx + 1,
                                env: first_env,
                                depth,
                                active_rule,
                                post_ensure,
                            });
                        }
                        continue;
                    }

                    // Unquantified REAL/VIRT query atom with unbound variables in RHS:
                    // enumerate matching bindings with full backtracking (unlike `^` which cuts on first match).
                    if atom.quantifier == Quantifier::None
                        && !is_prim
                        && atom_has_unbound_var(&atom, &env)
                    {
                        let sp_probe = net.savepoint();
                        let matched = self.match_lhs_single(net, &atom, env.clone())?;
                        if matched.is_empty() {
                            net.rollback_to(sp_probe);
                            self.last_failure = format!(
                                "RHS lookup {} matched 0 rows at depth {depth}",
                                format_cond_atom(net, &atom, &env)
                            );
                            return Ok(None);
                        }
                        for cand_env in matched {
                            let sp_cand = net.savepoint();
                            let mut cand_queue = queue.clone();
                            if idx + 1 < actions.len() || post_ensure.is_some() {
                                cand_queue.push_front(PendingWork::Actions {
                                    actions: actions.clone(),
                                    idx: idx + 1,
                                    env: cand_env,
                                    depth,
                                    active_rule: active_rule.clone(),
                                    post_ensure: post_ensure.clone(),
                                });
                            }
                            if let Some(final_guards) = self.run_work(net, cand_queue, &guards)? {
                                return Ok(Some(final_guards));
                            }
                            net.rollback_to(sp_cand);
                        }
                        net.rollback_to(sp_probe);
                        return Ok(None);
                    }

                    let Some(mut outcome) = self.exec_single_action(
                        net,
                        &atom,
                        &mut env,
                        &guards,
                        depth,
                        active_rule.as_deref(),
                    )?
                    else {
                        return Ok(None);
                    };

                    for &tfid in &outcome.asserted {
                        if net.fact(tfid).is_some_and(|f| !f.is_event) {
                            outcome
                                .guards
                                .record_touched_fact(tfid, active_rule.clone());
                        }
                    }

                    let mut child_acts = Vec::new();
                    for tfid in outcome.asserted {
                        child_acts.extend(self.collect_fact_activations(net, tfid)?);
                    }
                    for (r_lid, r_args) in outcome.retracted {
                        child_acts.extend(self.collect_retract_activations(net, r_lid, &r_args)?);
                    }
                    sort_activations(&mut child_acts);

                    // If `^` (Once cut) was placed on an event/fact assertion in RHS, commit to the
                    // first succeeding solution of its child activations before continuing the parent.
                    if atom.quantifier == Quantifier::Once && !child_acts.is_empty() {
                        let mut cut_queue = VecDeque::new();
                        for cact in child_acts {
                            cut_queue.push_back(PendingWork::Activation {
                                act: cact,
                                depth: depth + 1,
                            });
                        }
                        let Some(cut_guards) = self.run_work(net, cut_queue, &outcome.guards)?
                        else {
                            return Ok(None);
                        };
                        if idx + 1 < actions.len() || post_ensure.is_some() {
                            queue.push_front(PendingWork::Actions {
                                actions,
                                idx: idx + 1,
                                env,
                                depth,
                                active_rule,
                                post_ensure,
                            });
                        }
                        guards = cut_guards;
                        continue;
                    }

                    // Queue remaining actions (or post-ensure check) of this rule alternative first,
                    // then prepend newly triggered child activations in front so child rules run before
                    // `actions[idx+1]` / `ENSURE` while keeping all choice points live for deep backtracking!
                    if idx + 1 < actions.len() || post_ensure.is_some() {
                        queue.push_front(PendingWork::Actions {
                            actions,
                            idx: idx + 1,
                            env,
                            depth,
                            active_rule,
                            post_ensure,
                        });
                    }

                    for cact in child_acts.into_iter().rev() {
                        queue.push_front(PendingWork::Activation {
                            act: cact,
                            depth: depth + 1,
                        });
                    }

                    guards = outcome.guards;
                }
            }
        }
    }

    /// Executes one RHS action atom (`rules.htm:85-93`), returning updated guards and any triggered facts.
    fn exec_single_action(
        &mut self,
        net: &mut Network,
        atom: &CondAtomAst,
        env: &mut RuleEnv,
        guards: &TxGuards,
        depth: usize,
        active_rule: Option<&str>,
    ) -> AbrialResult<Option<ActionOutcome>> {
        // 1. Built-in primitive action (`INT`, `ADD`, `SUB`, `MUL`, `DIV`, `CAT`, `GT`, `LE`, `LET`, `SET`, ...)
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            net.config().strict_v16,
        ) {
            if atom.quantifier == Quantifier::Neg {
                let sp = net.savepoint();
                let mut probe_env = env.clone();
                let (ok, _, _) =
                    self.exec_primitive_action(net, op, atom, &mut probe_env, guards, false)?;
                net.rollback_to(sp);
                if ok {
                    self.last_failure = format!(
                        "negated primitive ~{} failed at depth {depth}",
                        format_cond_atom(net, atom, env)
                    );
                    return Ok(None);
                }
                return Ok(Some(ActionOutcome {
                    guards: guards.clone(),
                    asserted: Vec::new(),
                    retracted: Vec::new(),
                }));
            }
            let (ok, new_guards, triggered_facts) =
                self.exec_primitive_action(net, op, atom, env, guards, true)?;
            if !ok {
                if self.last_failure.is_empty() {
                    self.last_failure = format!(
                        "primitive {} failed at depth {depth}",
                        format_cond_atom(net, atom, env)
                    );
                }
                return Ok(None);
            }
            return Ok(Some(ActionOutcome {
                guards: new_guards,
                asserted: triggered_facts,
                retracted: Vec::new(),
            }));
        }

        // 1B. DB-stored CUSTOM_PRIMITIVE action (`Name:PRIMITIVE(...)`)
        if let Some(cdef) = net.custom_primitive(&atom.rel_name).cloned() {
            if atom.args.len() != cdef.arity() {
                return Err(AbrialError::ArityMismatch {
                    relation: cdef.name.clone(),
                    expected: cdef.arity(),
                    actual: atom.args.len(),
                });
            }
            let n_in = cdef.inputs.len();
            let mut input_vals = Vec::with_capacity(n_in);
            for term in &atom.args[..n_in] {
                let Some(val) = resolve_term_value_in_env(net, term, env) else {
                    self.last_failure = format!(
                        "custom primitive '{}' has unbound input in {} at depth {depth}",
                        cdef.name,
                        format_cond_atom(net, atom, env)
                    );
                    return Ok(None);
                };
                input_vals.push(val);
            }
            let outputs = match crate::custom_prim::eval_custom_primitive(&cdef, &input_vals) {
                Ok(v) => v,
                Err(e) => {
                    self.last_failure = e.to_string();
                    return Ok(None);
                }
            };
            let out_term = &atom.args[n_in];
            let matched_val = if let Some(expected) = resolve_term_value_in_env(net, out_term, env)
            {
                outputs.into_iter().find(|v| values_equal(v, &expected))
            } else {
                outputs.into_iter().next()
            };

            if atom.quantifier == Quantifier::Neg {
                if matched_val.is_some() {
                    self.last_failure = format!(
                        "negated custom primitive ~{} failed at depth {depth}",
                        format_cond_atom(net, atom, env)
                    );
                    return Ok(None);
                }
                return Ok(Some(ActionOutcome {
                    guards: guards.clone(),
                    asserted: Vec::new(),
                    retracted: Vec::new(),
                }));
            }

            let Some(res_val) = matched_val else {
                self.last_failure = format!(
                    "custom primitive {} yielded no matching value at depth {depth}",
                    format_cond_atom(net, atom, env)
                );
                return Ok(None);
            };
            if let Some(vname) = out_term.simple_ident() {
                if vname != "_" && !env.contains_key(vname) {
                    let val_oid = net.create_value_object(res_val);
                    env.insert(vname.to_string(), val_oid);
                }
            }
            return Ok(Some(ActionOutcome {
                guards: guards.clone(),
                asserted: Vec::new(),
                retracted: Vec::new(),
            }));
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

        // Negated action `~Rel(...)`: match existing facts read-only (NEVER creating objects for
        // `_` or unbound variables!), enforce `TxGuards` root locks, and retract with backtracking.
        if atom.quantifier == Quantifier::Neg {
            let Some(pattern) = build_readonly_fact_pattern(net, &ldef, &atom.args, env) else {
                return Ok(Some(ActionOutcome {
                    guards: guards.clone(),
                    asserted: Vec::new(),
                    retracted: Vec::new(),
                }));
            };
            let matching_fids = find_facts_matching_pattern(net, link_id, &pattern);
            let mut retracted = Vec::new();
            for fid in matching_fids {
                if net.fact(fid).is_none() {
                    continue; // already removed by an earlier HOLD cascade in this loop
                }
                if is_fact_root_locked(net, fid, guards) {
                    self.last_failure = format!(
                        "cannot retract root-locked fact {} at depth {depth}",
                        format_fact_str(net, fid)
                    );
                    return Ok(None);
                }
                let fact_text = format_fact_str(net, fid);
                let sp_ret = net.savepoint();
                if let Err(e) = net.retract_fact(fid) {
                    self.last_failure = e.to_string();
                    return Ok(None);
                }
                for entry in net.undo_log.slice_since(sp_ret) {
                    if let UndoEntry::RestoreFact { record, .. } = entry {
                        if !record.is_event {
                            retracted.push((record.link_id, record.args.clone()));
                        }
                    }
                }
                self.push_event(
                    depth,
                    "retract_fact",
                    active_rule.map(str::to_string),
                    None,
                    None,
                    BTreeMap::new(),
                    fact_text.clone(),
                    Some(format!("[d={depth}] retract {fact_text}")),
                );
            }
            return Ok(Some(ActionOutcome {
                guards: guards.clone(),
                asserted: Vec::new(),
                retracted,
            }));
        }

        let mut resolved_args = Vec::with_capacity(atom.args.len());
        for (i, term) in atom.args.iter().enumerate() {
            let dom_cls = ldef.aspects[i].form.domain_class;
            let oid = resolve_rule_term_mut(net, term, dom_cls, env)?;
            resolved_args.push(oid);
        }

        // Transient Event action (`rules.htm:92-93`, e.g., `IsLen`, `DoLess`):
        if ldef.ltype == LinkType::Event {
            let ev_fid = match net.assert_event(link_id, resolved_args) {
                Ok(fid) => fid,
                Err(e) => {
                    self.last_failure = e.to_string();
                    return Ok(None);
                }
            };
            let fact_text = format_fact_str(net, ev_fid);
            self.push_event(
                depth,
                "event",
                active_rule.map(str::to_string),
                None,
                None,
                BTreeMap::new(),
                fact_text.clone(),
                Some(format!("[d={depth}] event {fact_text}")),
            );
            return Ok(Some(ActionOutcome {
                guards: guards.clone(),
                asserted: vec![ev_fid],
                retracted: Vec::new(),
            }));
        }

        // REAL link action: handle idempotent match, root_retracted guard, UNIQ update/conflict, or insert.
        if net.find_matching_fact(link_id, &resolved_args).is_some() {
            // Exact fact already holds — no-op.
            return Ok(Some(ActionOutcome {
                guards: guards.clone(),
                asserted: Vec::new(),
                retracted: Vec::new(),
            }));
        }

        let candidate_snap = snapshot_guard_tuple(net, link_id, &resolved_args, None);
        if guards.root_retracted.contains(&candidate_snap) {
            self.last_failure = format!(
                "cannot re-assert root-retracted fact {}({}) at depth {depth}",
                ldef.name,
                resolved_args
                    .iter()
                    .map(|&id| net.display_object(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            return Ok(None);
        }

        let mut cur_guards = guards.clone();
        let mut retracted_on_replace = Vec::new();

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
            let slot_key = (link_id, u_idx, entity_id);
            let old_fact = net.facts[&old_fid].clone();
            let mut updated_in_place = false;
            if old_fact.args.len() == 2 && u_idx == 0 {
                let target_oid = old_fact.args[1];
                if let Some(new_val) = net.object(resolved_args[1]).and_then(|o| o.value.clone()) {
                    if let Some(cur_val) = net.object(target_oid).and_then(|o| o.value.clone()) {
                        if !cur_guards.can_mutate_value(net, target_oid, &new_val) {
                            self.last_failure = format!(
                                "value conflict on '{}.{}' for {} (root-locked or cyclic update)",
                                ldef.name,
                                ldef.aspects[u_idx].name,
                                net.display_object(entity_id)
                            );
                            return Ok(None);
                        }
                        if let Err(e) = net.set_object_value(target_oid, new_val.clone()) {
                            self.last_failure = e.to_string();
                            return Ok(None);
                        }
                        if resolved_args[1] != target_oid {
                            net.cleanup_orphan_value(resolved_args[1]);
                        }
                        cur_guards.record_value_mutation(target_oid, cur_val, new_val);
                        updated_in_place = true;
                    }
                }
            }
            if updated_in_place {
                let fact_text = format_fact_str(net, old_fid);
                self.push_event(
                    depth,
                    "update_fact",
                    active_rule.map(str::to_string),
                    None,
                    None,
                    BTreeMap::new(),
                    fact_text.clone(),
                    Some(format!("[d={depth}] update {fact_text}")),
                );
                old_fid
            } else {
                if !cur_guards.can_replace_slot(slot_key, &resolved_args) {
                    self.last_failure = format!(
                        "UNIQ conflict on '{}.{}' for {} (root-locked or cyclic update)",
                        ldef.name,
                        ldef.aspects[u_idx].name,
                        net.display_object(entity_id)
                    );
                    return Ok(None);
                }
                let old_args_for_retract = old_fact.args.clone();
                if let Err(e) = net.retract_fact_internal(old_fid, false) {
                    self.last_failure = e.to_string();
                    return Ok(None);
                }
                let new_fid = match net.assert_fact(link_id, resolved_args.clone()) {
                    Ok(fid) => fid,
                    Err(e) => {
                        self.last_failure = e.to_string();
                        return Ok(None);
                    }
                };
                retracted_on_replace.push((link_id, old_args_for_retract));
                cur_guards.record_slot_replacement(slot_key, old_fact.args, resolved_args);
                let fact_text = format_fact_str(net, new_fid);
                self.push_event(
                    depth,
                    "replace_fact",
                    active_rule.map(str::to_string),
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
            let fact_text = format_fact_str(net, new_fid);
            self.push_event(
                depth,
                "assert_fact",
                active_rule.map(str::to_string),
                None,
                None,
                BTreeMap::new(),
                fact_text.clone(),
                Some(format!("[d={depth}] assert {fact_text}")),
            );
            new_fid
        };

        Ok(Some(ActionOutcome {
            guards: cur_guards,
            asserted: vec![triggered_fid],
            retracted: retracted_on_replace,
        }))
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
        if op == PrimitiveOp::Cosine {
            if atom.args.len() != 3 {
                return Err(AbrialError::ArityMismatch {
                    relation: atom.rel_name.clone(),
                    expected: 3,
                    actual: atom.args.len(),
                });
            }
            let (a_obj, a_val) = resolve_term_for_prim(net, &atom.args[0], env);
            let (b_obj, b_val) = resolve_term_for_prim(net, &atom.args[1], env);
            let a_ref = if let Some(oid) = a_obj {
                crate::neuro::EitherObjOrVal::Obj(oid)
            } else if let Some(ref v) = a_val {
                crate::neuro::EitherObjOrVal::Val(v)
            } else {
                return Ok((false, guards.clone(), Vec::new()));
            };
            let b_ref = if let Some(oid) = b_obj {
                crate::neuro::EitherObjOrVal::Obj(oid)
            } else if let Some(ref v) = b_val {
                crate::neuro::EitherObjOrVal::Val(v)
            } else {
                return Ok((false, guards.clone(), Vec::new()));
            };
            let sim_val = Value::num(net.compute_cosine_between(a_ref, b_ref));
            let out_term = &atom.args[2];
            if let Some(vname) = out_term.simple_ident() {
                if vname == "_" {
                    return Ok((true, guards.clone(), Vec::new()));
                }
                if let Some(&existing_oid) = env.get(vname) {
                    let ok = net
                        .object(existing_oid)
                        .and_then(|o| o.value.as_ref())
                        .is_some_and(|v| values_equal(v, &sim_val));
                    return Ok((ok, guards.clone(), Vec::new()));
                }
                let oid = net.create_value_object(sim_val);
                env.insert(vname.to_string(), oid);
                return Ok((true, guards.clone(), Vec::new()));
            }
            let (_, out_val) = resolve_term_for_prim(net, out_term, env);
            let ok = out_val.is_some_and(|v| values_equal(&v, &sim_val));
            return Ok((ok, guards.clone(), Vec::new()));
        }

        // Pilot Stage 0: `ACTOR(X)` reads the authenticated caller of the current transaction.
        // Unbound `X` is bound to the actor name; bound `X` (or a literal) is compared with it.
        // Without an actor context (CLI, WASM, boot replay, `TEST` runs) the primitive fails.
        if op == PrimitiveOp::Actor {
            if atom.args.len() != 1 {
                return Err(AbrialError::ArityMismatch {
                    relation: atom.rel_name.clone(),
                    expected: 1,
                    actual: atom.args.len(),
                });
            }
            let Some(actor) = crate::actor_context::current_actor() else {
                return Ok((false, guards.clone(), Vec::new()));
            };
            let term = &atom.args[0];
            if let Some(vname) = term.simple_ident() {
                if vname == "_" {
                    return Ok((true, guards.clone(), Vec::new()));
                }
                if let Some(&existing_oid) = env.get(vname) {
                    let ok = actor_matches_object(net, existing_oid, &actor);
                    return Ok((ok, guards.clone(), Vec::new()));
                }
                let oid = net.create_value_object(Value::Str(actor));
                env.insert(vname.to_string(), oid);
                return Ok((true, guards.clone(), Vec::new()));
            }
            let (obj, val) = resolve_term_for_prim(net, term, env);
            let ok = match (val, obj) {
                (Some(v), _) => values_equal(&v, &Value::Str(actor)),
                (None, Some(oid)) => actor_matches_object(net, oid, &actor),
                (None, None) => false,
            };
            return Ok((ok, guards.clone(), Vec::new()));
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
            if incident > 0 && !next_guards.can_mutate_value(net, lhs_oid, &updated) {
                return Ok((false, next_guards, Vec::new()));
            }
            let affected = match net.set_object_value(lhs_oid, updated.clone()) {
                Ok(fids) => fids,
                Err(e) => {
                    self.last_failure = e.to_string();
                    return Ok((false, next_guards, Vec::new()));
                }
            };
            if !affected.is_empty() {
                next_guards.record_value_mutation(lhs_oid, lv, updated);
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
            if !next_guards.can_mutate_value(net, lhs_oid, &coerced) {
                self.last_failure = format!(
                    "LET conflict: value {} root-locked or cyclic in active transaction",
                    net.display_object(lhs_oid)
                );
                return Ok((false, next_guards, Vec::new()));
            }
            let affected = match net.set_object_value(lhs_oid, coerced.clone()) {
                Ok(fids) => fids,
                Err(e) => {
                    self.last_failure = e.to_string();
                    return Ok((false, next_guards, Vec::new()));
                }
            };
            next_guards.record_value_mutation(lhs_oid, cur_val, coerced);
            // `LET` triggers network re-verification; `SET` mutates directly without triggering (`vr.htm:418-429`).
            let triggers = if op == PrimitiveOp::Let {
                affected
            } else {
                for &fid in &affected {
                    next_guards.record_touched_fact(fid, None);
                }
                Vec::new()
            };
            return Ok((true, next_guards, triggers));
        }

        Ok((false, next_guards, Vec::new()))
    }

    fn is_lhs_term_bound(term: &TermAst, env: &RuleEnv) -> bool {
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
                ident != "_" && env.contains_key(ident)
            }
        }
    }

    /// Scores readiness of a rule LHS atom under current `env` for dynamic adjacency ordering
    /// (`rules.htm:170-177`). Avoids full-table scans like `Beg(W2, B)` in `Rule4`.
    fn lhs_atom_priority(net: &Network, atom: &CondAtomAst, env: &RuleEnv) -> u32 {
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            net.config().strict_v16,
        ) {
            if op == PrimitiveOp::Cosine && atom.args.len() == 3 {
                let a_b = Self::is_lhs_term_bound(&atom.args[0], env);
                let b_b = Self::is_lhs_term_bound(&atom.args[1], env);
                return if a_b && b_b { 90 } else { 0 };
            }
            // Pilot Stage 0: a bound `ACTOR(R)` is a cheap check; a negated `~ACTOR(R)` must wait until
            // `R` is bound (otherwise it would bind `R` itself and the negation could never fire).
            if op == PrimitiveOp::Actor {
                let bound = atom
                    .args
                    .first()
                    .is_some_and(|t| Self::is_lhs_term_bound(t, env));
                return if bound {
                    100
                } else if atom.quantifier == Quantifier::Neg {
                    0
                } else {
                    90
                };
            }
            if atom.args.len() != 2 {
                return 1;
            }
            let lhs_b = Self::is_lhs_term_bound(&atom.args[0], env);
            let rhs_b = Self::is_lhs_term_bound(&atom.args[1], env);
            if op.is_comparison() {
                return if lhs_b && rhs_b { 100 } else { 0 };
            }
            if op.is_mutating_arith_or_cat() {
                return if lhs_b && rhs_b { 95 } else { 0 };
            }
            if op.is_constructor_or_converter() || op == PrimitiveOp::Name {
                return if rhs_b { 92 } else { 0 };
            }
            return if rhs_b { 90 } else { 0 };
        }

        let Some(lid) = net.link_id(&atom.rel_name) else {
            return 1;
        };
        let ldef = &net.links[&lid];
        let total = atom.args.len();
        let bound_count = atom
            .args
            .iter()
            .filter(|t| Self::is_lhs_term_bound(t, env))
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
                    let b = Self::is_lhs_term_bound(term, env);
                    if asp.form.is_source && !b {
                        sources_ok = false;
                        break;
                    }
                    if asp.form.aspect_type != AspectType::Target && b {
                        bound_non_target += 1;
                    }
                }
                if !sources_ok || bound_non_target == 0 {
                    0
                } else {
                    60 + (bound_non_target as u32).min(10)
                }
            }
            LinkType::Prim => {
                if let Some(cdef) = net.custom_primitive(&atom.rel_name) {
                    let all_in_bound = atom
                        .args
                        .iter()
                        .take(cdef.inputs.len())
                        .all(|t| Self::is_lhs_term_bound(t, env));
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
            Quantifier::Neg => {
                if base == 0 {
                    0
                } else if bound_count == total {
                    85
                } else {
                    15
                }
            }
            Quantifier::Rep => {
                if base == 0 {
                    0
                } else {
                    base.min(55)
                }
            }
        }
    }

    fn lhs_atom_mutated_var<'a>(net: &Network, atom: &'a CondAtomAst) -> Vec<&'a str> {
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            net.config().strict_v16,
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
            if let Some(lid) = net.link_id(&atom.rel_name) {
                let ldef = &net.links[&lid];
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

    fn has_earlier_lhs_hazard(
        net: &Network,
        pending: &[CondAtomAst],
        idx: usize,
        env: &RuleEnv,
    ) -> bool {
        let atom = &pending[idx];
        let init_var = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            net.config().strict_v16,
        )
        .filter(|op| matches!(op, PrimitiveOp::Int | PrimitiveOp::Num | PrimitiveOp::Str))
        .and_then(|_| atom.args.first().and_then(|t| t.simple_ident()))
        .filter(|&v| v != "_" && !env.contains_key(v));

        for earlier in &pending[..idx] {
            for mutated in Self::lhs_atom_mutated_var(net, earlier) {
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

    fn pick_next_lhs_atom(net: &Network, pending: &[CondAtomAst], env: &RuleEnv) -> usize {
        let mut best_idx = 0usize;
        let mut best_prio = if Self::has_earlier_lhs_hazard(net, pending, 0, env) {
            0
        } else {
            Self::lhs_atom_priority(net, &pending[0], env)
        };
        for (i, atom) in pending.iter().enumerate().skip(1) {
            let p = if Self::has_earlier_lhs_hazard(net, pending, i, env) {
                0
            } else {
                Self::lhs_atom_priority(net, atom, env)
            };
            if p > best_prio {
                best_prio = p;
                best_idx = i;
            }
        }
        best_idx
    }

    /// Evaluates remaining LHS conditions of a rule using dynamic bound-first scheduling
    /// (supports REAL links, VR associations, EVENTs, primitives like `Rule3`, `~`, `^`, and `@`).
    fn match_lhs_pending(
        &mut self,
        net: &mut Network,
        pending: &[CondAtomAst],
        env: RuleEnv,
    ) -> AbrialResult<Vec<RuleEnv>> {
        self.tick()?;
        if pending.is_empty() {
            return Ok(vec![env]);
        }

        let pick = Self::pick_next_lhs_atom(net, pending, &env);
        let atom = &pending[pick];
        let mut rest_pending = Vec::with_capacity(pending.len() - 1);
        rest_pending.extend_from_slice(&pending[..pick]);
        rest_pending.extend_from_slice(&pending[pick + 1..]);

        // Handle `~` negation in LHS (`ddl.htm:744-749`).
        if atom.quantifier == Quantifier::Neg {
            let mut plain = atom.clone();
            plain.quantifier = Quantifier::None;
            let sp = net.savepoint();
            let sub = self.match_lhs_single(net, &plain, env.clone())?;
            net.rollback_to(sp);
            if sub.is_empty() {
                return self.match_lhs_pending(net, &rest_pending, env);
            }
            return Ok(Vec::new());
        }

        // Handle `^` existential once-cut in LHS (`ddl.htm:541-545`).
        if atom.quantifier == Quantifier::Once {
            let mut plain = atom.clone();
            plain.quantifier = Quantifier::None;
            let sub = self.match_lhs_single(net, &plain, env)?;
            if let Some(first_env) = sub.into_iter().next() {
                return self.match_lhs_pending(net, &rest_pending, first_env);
            }
            return Ok(Vec::new());
        }

        // Handle `@` side-effect / accumulator loop in LHS (`ddl.htm:533-563`).
        if atom.quantifier == Quantifier::Rep {
            // Mode A: `@Virt(..., S)` where `Virt` declares `[*T]` in-out accumulator slot(s).
            if let Some(updates) = net.eval_virt_rep_atom(
                atom,
                &env,
                QueryOptions {
                    allow_open_scan: false,
                    record_trace: false,
                    max_depth: self.options.max_depth,
                    max_steps: self.options.max_steps,
                },
            )? {
                let mut acc_env = env;
                for (var, val) in updates {
                    let tid = net.create_value_object(val);
                    acc_env.insert(var, tid);
                }
                return self.match_lhs_pending(net, &rest_pending, acc_env);
            }

            // Mode B: `@Rel(O, V), ADD(S, V)...` inline accumulation over bound temp variables.
            let mut plain = atom.clone();
            plain.quantifier = Quantifier::None;
            let sub = self.match_lhs_single(net, &plain, env.clone())?;

            let mut accum_end = 0usize;
            while accum_end < rest_pending.len() {
                let next_atom = &rest_pending[accum_end];
                if next_atom.quantifier == Quantifier::None
                    && PrimitiveOp::resolve_for_call_with_config(
                        &next_atom.rel_name,
                        next_atom.args.len(),
                        net.config().strict_v16,
                    )
                    .is_some_and(|op| op.is_mutating_arith_or_cat())
                    && next_atom
                        .args
                        .first()
                        .and_then(|t| t.simple_ident())
                        .is_some_and(|v| env.contains_key(v))
                {
                    accum_end += 1;
                } else {
                    break;
                }
            }

            // Fork any accumulated variables that currently point to live DB facts into unattached
            // local temp Value objects so LHS `@` accumulation never mutates live facts in place.
            let mut acc_env = env.clone();
            let mut acc_vars: Vec<String> = Vec::new();
            for step_atom in &rest_pending[..accum_end] {
                if let Some(v) = step_atom
                    .args
                    .first()
                    .and_then(|t| t.simple_ident())
                    .filter(|&v| v != "_")
                {
                    if !acc_vars.iter().any(|x| x == v) {
                        acc_vars.push(v.to_string());
                        if let Some(&oid) = acc_env.get(v) {
                            let attached = net.obj_facts.get(&oid).is_some_and(|f| !f.is_empty());
                            if attached {
                                if let Some(val) = net.object(oid).and_then(|o| o.value.clone()) {
                                    let tid = net.create_value_object(val);
                                    acc_env.insert(v.to_string(), tid);
                                }
                            }
                        }
                    }
                }
            }

            let dummy_guards = TxGuards::new();
            for mut iter_env in sub {
                for av in &acc_vars {
                    if let Some(&acc_oid) = acc_env.get(av) {
                        iter_env.insert(av.clone(), acc_oid);
                    }
                }
                for step_atom in &rest_pending[..accum_end] {
                    if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
                        &step_atom.rel_name,
                        step_atom.args.len(),
                        net.config().strict_v16,
                    ) {
                        let _ = self.exec_primitive_action(
                            net,
                            op,
                            step_atom,
                            &mut iter_env,
                            &dummy_guards,
                            false,
                        )?;
                    }
                }
                for av in &acc_vars {
                    if let Some(&new_oid) = iter_env.get(av) {
                        acc_env.insert(av.clone(), new_oid);
                    }
                }
            }

            return self.match_lhs_pending(net, &rest_pending[accum_end..], acc_env);
        }

        let next_envs = self.match_lhs_single(net, atom, env)?;
        let mut results = Vec::new();
        for nenv in next_envs {
            let sp_branch = net.savepoint();
            let sub = self.match_lhs_pending(net, &rest_pending, nenv)?;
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
        if let Some(op) = PrimitiveOp::resolve_for_call_with_config(
            &atom.rel_name,
            atom.args.len(),
            net.config().strict_v16,
        ) {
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
        // while constant objects are explicitly qualified as `Obj:Class` or local paths `A\B`.
        let mut qargs = Vec::with_capacity(atom.args.len());
        for (i, term) in atom.args.iter().enumerate() {
            let dom_cls = ldef.aspects[i].form.domain_class;
            match term {
                TermAst::Int(v) => qargs.push(QueryArg::BoundVal(Value::Int(*v))),
                TermAst::Num(v) => qargs.push(QueryArg::BoundVal(Value::num(*v))),
                TermAst::Str(s) => qargs.push(QueryArg::BoundVal(Value::Str(s.clone()))),
                TermAst::StructId { id: raw, .. } => {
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
                        let Some(oid) = resolve_qualified_ident_readonly(net, path, q) else {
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
                        let Some(oid) = net.resolve_local_path_in_class(path, dom_cls) else {
                            return Ok(Vec::new());
                        };
                        qargs.push(QueryArg::BoundObj(oid));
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

fn collect_atom_vars(atom: &CondAtomAst, out: &mut HashSet<String>) {
    for term in &atom.args {
        if let Some(v) = term.simple_ident() {
            if v != "_" {
                out.insert(v.to_string());
            }
        }
    }
}

fn atom_has_unbound_var(atom: &CondAtomAst, env: &RuleEnv) -> bool {
    atom.args.iter().any(|t| {
        matches!(
            t,
            TermAst::Ident {
                path,
                class_qualifier: None
            } if path.len() == 1 && (path[0] == "_" || !env.contains_key(&path[0]))
        )
    })
}

fn resolve_qualified_ident_readonly(
    net: &Network,
    path: &[String],
    qname: &str,
) -> Option<ObjectId> {
    let cid = net.class_id(qname)?;
    if path.len() == 1 {
        if cid == net.nucleo().class {
            net.class_id(&path[0])
        } else if cid == net.nucleo().link {
            net.link_id(&path[0])
        } else {
            net.find_item(cid, &path[0])
        }
    } else {
        net.resolve_local_path_in_class(path, cid).filter(|&oid| {
            net.object(oid)
                .is_some_and(|o| net.is_subclass_of(o.class_id, cid))
        })
    }
}

fn build_readonly_fact_pattern(
    net: &Network,
    ldef: &crate::schema::LinkDef,
    terms: &[TermAst],
    env: &RuleEnv,
) -> Option<Vec<QueryArg>> {
    let mut pat = Vec::with_capacity(terms.len());
    for (i, term) in terms.iter().enumerate() {
        let dom_cls = ldef.aspects[i].form.domain_class;
        match term {
            TermAst::Int(v) => pat.push(QueryArg::BoundVal(Value::Int(*v))),
            TermAst::Num(v) => pat.push(QueryArg::BoundVal(Value::num(*v))),
            TermAst::Str(s) => pat.push(QueryArg::BoundVal(Value::Str(s.clone()))),
            TermAst::StructId { id: raw, .. } => {
                pat.push(QueryArg::BoundObj(ObjectId::new(*raw)?));
            }
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                if let Some(q) = class_qualifier {
                    pat.push(QueryArg::BoundObj(resolve_qualified_ident_readonly(
                        net, path, q,
                    )?));
                } else if path.len() == 1 {
                    let name = &path[0];
                    if name == "_" {
                        pat.push(QueryArg::Wildcard);
                    } else if let Some(&oid) = env.get(name) {
                        pat.push(QueryArg::BoundObj(oid));
                    } else {
                        // Unbound variable in `~Rel(...)` matches existing facts without creating objects.
                        pat.push(QueryArg::Var(name.clone()));
                    }
                } else {
                    pat.push(QueryArg::BoundObj(
                        net.resolve_local_path_in_class(path, dom_cls)?,
                    ));
                }
            }
        }
    }
    Some(pat)
}

fn find_facts_matching_pattern(
    net: &Network,
    link_id: ObjectId,
    pattern: &[QueryArg],
) -> Vec<FactId> {
    let mut best_cands: Option<Vec<FactId>> = None;
    for (idx, arg) in pattern.iter().enumerate() {
        let cands = match arg {
            QueryArg::BoundObj(oid) => Some(net.facts_for_slot_arg(link_id, idx, *oid)),
            QueryArg::BoundVal(val) => {
                let mut list = net.facts_for_slot_value(link_id, idx, val);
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
                    for fid in net.facts_for_slot_value(link_id, idx, &av) {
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
            if best_cands
                .as_ref()
                .is_none_or(|prev| list.len() < prev.len())
            {
                best_cands = Some(list);
            }
        }
    }
    let candidates = best_cands.unwrap_or_else(|| net.facts_of_link(link_id));
    let mut out = Vec::new();
    for fid in candidates {
        let Some(fact) = net.fact(fid) else {
            continue;
        };
        if fact.args.len() != pattern.len() {
            continue;
        }
        let mut local_vars: BTreeMap<&str, ObjectId> = BTreeMap::new();
        let mut matched = true;
        for (pat_arg, &fact_oid) in pattern.iter().zip(fact.args.iter()) {
            match pat_arg {
                QueryArg::Wildcard => {}
                QueryArg::BoundObj(expected) => {
                    if !net.objects_equal(*expected, fact_oid) {
                        matched = false;
                        break;
                    }
                }
                QueryArg::BoundVal(expected_val) => {
                    let actual = net.object(fact_oid).and_then(|o| o.value.as_ref());
                    if !actual.is_some_and(|v| values_equal(v, expected_val)) {
                        matched = false;
                        break;
                    }
                }
                QueryArg::Var(vname) => {
                    if let Some(&prev) = local_vars.get(vname.as_str()) {
                        if !net.objects_equal(prev, fact_oid) {
                            matched = false;
                            break;
                        }
                    } else {
                        local_vars.insert(vname.as_str(), fact_oid);
                    }
                }
            }
        }
        if matched {
            out.push(fid);
        }
    }
    out
}

fn snapshot_guard_tuple(
    net: &Network,
    link_id: ObjectId,
    args: &[ObjectId],
    restored_vals: Option<&HashMap<ObjectId, Value>>,
) -> (ObjectId, Vec<GuardArg>) {
    let gargs = args
        .iter()
        .map(|&oid| {
            if let Some(val) = net
                .object(oid)
                .and_then(|o| o.value.clone())
                .or_else(|| restored_vals.and_then(|m| m.get(&oid).cloned()))
            {
                GuardArg::Val(val)
            } else {
                GuardArg::Obj(oid)
            }
        })
        .collect();
    (link_id, gargs)
}

fn unify_atom_with_fact(net: &Network, atom: &CondAtomAst, args: &[ObjectId]) -> Option<RuleEnv> {
    if atom.args.len() != args.len() {
        return None;
    }
    let ldef = net
        .link_id(&atom.rel_name)
        .and_then(|lid| net.link_def(lid));
    let mut env = RuleEnv::new();
    for (idx, (term, &fact_oid)) in atom.args.iter().zip(args.iter()).enumerate() {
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
            TermAst::StructId { id: raw, .. } => {
                if ObjectId::new(*raw) != Some(fact_oid) {
                    return None;
                }
            }
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                if let Some(q) = class_qualifier {
                    let expected = resolve_qualified_ident_readonly(net, path, q)?;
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
                    let dom_cls = ldef
                        .and_then(|l| l.aspects.get(idx))
                        .map(|a| a.form.domain_class)
                        .unwrap_or(net.nucleo().tobj);
                    let expected = net.resolve_local_path_in_class(path, dom_cls)?;
                    if !net.objects_equal(expected, fact_oid) {
                        return None;
                    }
                }
            }
        }
    }
    Some(env)
}

/// Pilot Stage 0: compares an object bound in a rule with the current actor name — by scalar
/// value for `[STR]` slots, by object name for named entities.
fn actor_matches_object(net: &Network, oid: ObjectId, actor: &str) -> bool {
    match net.object(oid) {
        Some(o) => match o.value.as_ref() {
            Some(v) => values_equal(v, &Value::Str(actor.to_string())),
            None => net.display_object(oid) == actor,
        },
        None => false,
    }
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
        TermAst::StructId { id: raw, .. } => {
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
                if let Some(oid) = resolve_qualified_ident_readonly(net, path, q) {
                    let val = net.object(oid).and_then(|o| o.value.clone());
                    return (Some(oid), val);
                }
            } else if path.len() > 1 {
                if let Some(oid) = net.resolve_local_path_in_class(path, net.nucleo().tobj) {
                    let val = net.object(oid).and_then(|o| o.value.clone());
                    return (Some(oid), val);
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
        TermAst::StructId { id: raw, .. } => ObjectId::new(*raw)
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

fn mark_fact_root_slots(net: &Network, fid: FactId, guards: &mut TxGuards) {
    if let Some(fact) = net.fact(fid) {
        if let Some(ldef) = net.link_def(fact.link_id) {
            for (i, (&oid, asp)) in fact.args.iter().zip(ldef.aspects.iter()).enumerate() {
                if asp.form.aspect_type == AspectType::Uniq
                    && net.object(oid).and_then(|o| o.value.as_ref()).is_none()
                {
                    guards.root_slots.insert((fact.link_id, i, oid));
                }
            }
        }
    }
}

fn is_fact_root_locked(net: &Network, fid: FactId, guards: &TxGuards) -> bool {
    if let Some(fact) = net.fact(fid) {
        if fact.args.iter().any(|oid| guards.root_values.contains(oid)) {
            return true;
        }
        if let Some(ldef) = net.link_def(fact.link_id) {
            for (i, (&oid, asp)) in fact.args.iter().zip(ldef.aspects.iter()).enumerate() {
                if asp.form.aspect_type == AspectType::Uniq
                    && guards.root_slots.contains(&(fact.link_id, i, oid))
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
        // Validate relation BEFORE starting the transaction so early errors never leak `tx_active`.
        let ldef = self
            .link_def(link_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown relation {link_id}")))?
            .clone();

        let root_sp = self.begin_transaction();
        let mut guards = TxGuards::new();
        let mut runner = RuleRunner::new(options);

        // If a functional UNIQ fact already exists for the entity, update its value in place
        // so user edits like changing `Beg(W1, 10)` -> `Beg(W1, 12)` trigger rule repair!
        let mut replaced_temp_arg: Option<ObjectId> = None;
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
                            if let Err(e) = self.set_object_value(old_val_oid, new_val) {
                                self.abort_transaction(root_sp);
                                return Err(e);
                            }
                            guards.root_values.insert(old_val_oid);
                            if args[1] != old_val_oid {
                                replaced_temp_arg = Some(args[1]);
                            }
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

        mark_fact_root_slots(self, fid, &mut guards);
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

        match runner.trigger_facts(self, &[fid], &guards, 0) {
            Ok(Some(final_guards)) => {
                self.commit_transaction()?;
                if let Some(tid) = replaced_temp_arg {
                    self.cleanup_orphan_value(tid);
                }
                stamp_committed_provenance(self, &root_text, Some(fid), &final_guards, &runner);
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

        match runner.trigger_facts(self, &[ev_fid], &guards, 0) {
            Ok(Some(final_guards)) => {
                self.commit_transaction()?;
                stamp_committed_provenance(self, &ev_text, None, &final_guards, &runner);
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
        guards.root_values.insert(obj_id);
        let mut root_labels = Vec::new();
        for &fid in &affected {
            mark_fact_root_slots(self, fid, &mut guards);
            let upd_text = format_fact_str(self, fid);
            root_labels.push(upd_text.clone());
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

        let final_guards = match runner.trigger_facts(self, &affected, &guards, 0) {
            Ok(Some(fg)) => fg,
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
        };

        self.commit_transaction()?;
        let root_label = if root_labels.is_empty() {
            format!("update #{obj_id}")
        } else {
            root_labels.join(", ")
        };
        stamp_committed_provenance(
            self,
            &root_label,
            affected.first().copied(),
            &final_guards,
            &runner,
        );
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

    /// Retracts a fact inside a rule-checked transaction, activating any production rules whose
    /// negated LHS guards (`~Rel(...)`) become satisfied after retraction, and rolling back
    /// atomically (including cascaded `HOLD` deletions) if rule constraints fail.
    pub fn retract_fact_tx(&mut self, fid: FactId) -> AbrialResult<TxReport> {
        if self.fact(fid).is_none() {
            return Err(AbrialError::Schema(format!("unknown fact {fid}")));
        }
        let root_sp = self.begin_transaction();
        let mut guards = TxGuards::new();
        let mut runner = RuleRunner::new(RuleExecOptions::default());

        let fact_text = format_fact_str(self, fid);
        let sp_ret = self.savepoint();
        if let Err(e) = self.retract_fact(fid) {
            self.abort_transaction(root_sp);
            return Err(e);
        }
        let mut restored_vals: HashMap<ObjectId, Value> = HashMap::new();
        let mut retracted: Vec<(ObjectId, Vec<ObjectId>)> = Vec::new();
        for entry in self.undo_log.slice_since(sp_ret) {
            match entry {
                UndoEntry::RestoreObject { record } => {
                    if let Some(ref val) = record.value {
                        restored_vals.insert(record.id, val.clone());
                    }
                }
                UndoEntry::RestoreFact { record, .. } if !record.is_event => {
                    retracted.push((record.link_id, record.args.clone()));
                }
                _ => {}
            }
        }
        for (r_lid, r_args) in &retracted {
            guards.root_retracted.insert(snapshot_guard_tuple(
                self,
                *r_lid,
                r_args,
                Some(&restored_vals),
            ));
        }

        runner.push_event(
            0,
            "root_retract",
            None,
            None,
            None,
            BTreeMap::new(),
            fact_text.clone(),
            Some(format!("[root retract] {fact_text}")),
        );

        let mut all_acts = Vec::new();
        for (r_lid, r_args) in &retracted {
            let acts = match runner.collect_retract_activations(self, *r_lid, r_args) {
                Ok(a) => a,
                Err(e) => {
                    self.abort_transaction(root_sp);
                    return Err(e);
                }
            };
            all_acts.extend(acts);
        }
        sort_activations(&mut all_acts);
        let mut queue = VecDeque::new();
        for act in all_acts {
            queue.push_back(PendingWork::Activation { act, depth: 0 });
        }

        match runner.run_work(self, queue, &guards) {
            Ok(Some(final_guards)) => {
                self.commit_transaction()?;
                stamp_committed_provenance(
                    self,
                    &format!("~{fact_text}"),
                    None,
                    &final_guards,
                    &runner,
                );
                runner.push_event(
                    0,
                    "commit",
                    None,
                    None,
                    None,
                    BTreeMap::new(),
                    format!("Retraction committed ({} steps)", runner.steps),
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
                    "rule constraints rejected fact retraction".to_string()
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

    /// Runs all embedded declarative `Name:TEST(...)` cases on isolated clones of `self`
    /// without mutating the live network (`Dir 22`).
    pub fn run_tests(&self) -> TestSuiteReport {
        let mut results = Vec::with_capacity(self.tests.len());
        let mut passed = 0usize;
        let mut failed = 0usize;

        for tc in self.tests.values() {
            let case_res = run_single_test_case(self, tc);
            if case_res.passed {
                passed += 1;
            } else {
                failed += 1;
            }
            results.push(case_res);
        }

        TestSuiteReport {
            total: results.len(),
            passed,
            failed,
            results,
        }
    }
}

fn sort_activations(activations: &mut [Activation]) {
    activations.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.rule_name.cmp(&b.rule_name))
    });
}

fn stamp_committed_provenance(
    net: &mut Network,
    root_trigger: &str,
    root_fact: Option<FactId>,
    final_guards: &TxGuards,
    runner: &RuleRunner,
) {
    if final_guards.touched_facts.is_empty() && root_fact.is_none() {
        return;
    }
    let rejected: Vec<String> = runner
        .events
        .iter()
        .filter(|e| e.kind == "backtrack" || e.kind == "contract_ensure_fail")
        .map(|e| e.detail.clone())
        .collect();
    let payload = format!(
        "{root_trigger}|{}|{}",
        runner.steps,
        runner.trace.join("\n")
    );
    let tx_hash = sha256_hex(payload.as_bytes());

    if let Some(rfid) = root_fact {
        if net.fact(rfid).is_some_and(|f| !f.is_event) {
            net.set_fact_provenance(
                rfid,
                FactProvenance {
                    fact_id: rfid,
                    root_trigger: root_trigger.to_string(),
                    derived_by_rule: None,
                    steps_summary: runner.trace.clone(),
                    rejected_alternatives: rejected.clone(),
                    tx_hash: tx_hash.clone(),
                },
            );
        }
    }

    for (fid, rule_opt) in &final_guards.touched_facts {
        if net.fact(*fid).is_some_and(|f| !f.is_event) {
            net.set_fact_provenance(
                *fid,
                FactProvenance {
                    fact_id: *fid,
                    root_trigger: root_trigger.to_string(),
                    derived_by_rule: rule_opt.clone(),
                    steps_summary: runner.trace.clone(),
                    rejected_alternatives: rejected.clone(),
                    tx_hash: tx_hash.clone(),
                },
            );
        }
    }
}

fn run_single_test_case(net: &Network, tc: &crate::ddl::ast::TestCaseAst) -> TestCaseReport {
    // Pilot Stage 0: declarative tests are deterministic and never see the caller's identity,
    // so `ACTOR(X)` fails inside a TEST no matter who runs `POST /tests/run`.
    let _no_actor = crate::actor_context::enter_actor_scope(None);
    let mut clone = net.clone();
    let mut smap = HashMap::new();
    let mut total_steps = 0usize;
    let expects_rollback = tc
        .expects
        .iter()
        .any(|e| matches!(e, TestExpectAst::Rollback));
    let mut saw_rollback: Option<String> = None;

    for action in &tc.actions {
        let step_res = match action {
            TestActionAst::Assert(f) => resolve_fact_args(&mut clone, f, &mut smap)
                .and_then(|(lid, args)| clone.assert_fact_tx(lid, args)),
            TestActionAst::Event(f) => resolve_fact_args(&mut clone, f, &mut smap)
                .and_then(|(lid, args)| clone.assert_event_tx(lid, args)),
            TestActionAst::Retract(f) => match resolve_fact_args(&mut clone, f, &mut smap) {
                Ok((lid, args)) => {
                    if let Some(fid) = clone.find_matching_fact(lid, &args) {
                        clone.retract_fact_tx(fid)
                    } else {
                        Err(AbrialError::Query(format!(
                            "RETRACT target fact '{}' not found in test '{}'",
                            f.rel_name, tc.name
                        )))
                    }
                }
                Err(e) => Err(e),
            },
        };

        match step_res {
            Ok(rep) => total_steps += rep.steps,
            Err(AbrialError::TransactionRollback { reason, .. }) => {
                saw_rollback = Some(reason);
                break;
            }
            Err(e) => {
                return TestCaseReport {
                    name: tc.name.clone(),
                    passed: false,
                    message: format!("test action error: {e}"),
                    steps: total_steps,
                };
            }
        }
    }

    if expects_rollback {
        if let Some(reason) = saw_rollback {
            return TestCaseReport {
                name: tc.name.clone(),
                passed: true,
                message: format!("rolled back as expected: {reason}"),
                steps: total_steps,
            };
        }
        return TestCaseReport {
            name: tc.name.clone(),
            passed: false,
            message: "expected TransactionRollback, but all actions committed".to_string(),
            steps: total_steps,
        };
    }

    if let Some(reason) = saw_rollback {
        return TestCaseReport {
            name: tc.name.clone(),
            passed: false,
            message: format!("unexpected TransactionRollback: {reason}"),
            steps: total_steps,
        };
    }

    for expect in &tc.expects {
        match expect {
            TestExpectAst::Rollback => {}
            TestExpectAst::QueryNonEmpty(atom) => {
                let expr = format_test_expect_atom(atom);
                match clone.query_str(
                    &expr,
                    QueryOptions {
                        allow_open_scan: true,
                        ..QueryOptions::default()
                    },
                ) {
                    Ok(qr) if qr.is_true() => {}
                    Ok(_) => {
                        return TestCaseReport {
                            name: tc.name.clone(),
                            passed: false,
                            message: format!("EXPECT({expr}) returned 0 rows"),
                            steps: total_steps,
                        };
                    }
                    Err(e) => {
                        return TestCaseReport {
                            name: tc.name.clone(),
                            passed: false,
                            message: format!("EXPECT({expr}) query error: {e}"),
                            steps: total_steps,
                        };
                    }
                }
            }
            TestExpectAst::QueryEmpty(atom) => {
                let expr = format_test_expect_atom(atom);
                match clone.query_str(
                    &expr,
                    QueryOptions {
                        allow_open_scan: true,
                        ..QueryOptions::default()
                    },
                ) {
                    Ok(qr) if !qr.is_true() => {}
                    Ok(qr) => {
                        return TestCaseReport {
                            name: tc.name.clone(),
                            passed: false,
                            message: format!(
                                "EXPECT_EMPTY({expr}) unexpectedly returned {} row(s)",
                                qr.rows.len()
                            ),
                            steps: total_steps,
                        };
                    }
                    Err(e) => {
                        return TestCaseReport {
                            name: tc.name.clone(),
                            passed: false,
                            message: format!("EXPECT_EMPTY({expr}) query error: {e}"),
                            steps: total_steps,
                        };
                    }
                }
            }
        }
    }

    TestCaseReport {
        name: tc.name.clone(),
        passed: true,
        message: format!("all {} expectation(s) passed", tc.expects.len()),
        steps: total_steps,
    }
}

fn format_test_expect_atom(atom: &CondAtomAst) -> String {
    let args: Vec<String> = atom
        .args
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let ts = match t {
                TermAst::Int(v) => v.to_string(),
                TermAst::Num(n) => {
                    let s = format!("{n}");
                    if s.contains('.') {
                        s
                    } else {
                        format!("{s}.0")
                    }
                }
                TermAst::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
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
            };
            match atom.arg_roles.get(i).and_then(|r| r.as_deref()) {
                Some(role) => format!("{role}={ts}"),
                None => ts,
            }
        })
        .collect();
    format!("{}({})", atom.rel_name, args.join(", "))
}

fn resolve_term_value_in_env(net: &Network, term: &TermAst, env: &RuleEnv) -> Option<Value> {
    match term {
        TermAst::Int(i) => Some(Value::Int(*i)),
        TermAst::Num(n) => Some(Value::num(*n)),
        TermAst::Str(s) => Some(Value::Str(s.clone())),
        TermAst::StructId { id, .. } => {
            ObjectId::new(*id).and_then(|oid| net.object(oid)).map(|o| {
                o.value
                    .clone()
                    .unwrap_or_else(|| Value::Str(net.display_object(o.id)))
            })
        }
        TermAst::Ident {
            path,
            class_qualifier,
        } => {
            if let Some(q) = class_qualifier {
                let oid = resolve_qualified_ident_readonly(net, path, q)?;
                return Some(
                    net.object(oid)
                        .and_then(|o| o.value.clone())
                        .unwrap_or_else(|| Value::Str(net.display_object(oid))),
                );
            }
            if path.len() == 1 {
                let name = &path[0];
                if name == "_" {
                    return None;
                }
                let &oid = env.get(name)?;
                return Some(
                    net.object(oid)
                        .and_then(|o| o.value.clone())
                        .unwrap_or_else(|| Value::Str(net.display_object(oid))),
                );
            }
            let oid = net.resolve_local_path_in_class(path, net.nucleo().tobj)?;
            Some(
                net.object(oid)
                    .and_then(|o| o.value.clone())
                    .unwrap_or_else(|| Value::Str(net.display_object(oid))),
            )
        }
    }
}
