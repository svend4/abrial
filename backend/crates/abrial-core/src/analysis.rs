//! Static analysis of virtual associations (`VR`) and production rules (`RULE`):
//! dependency graph, negation stratification, conflict detection, rule cycles, and impact analysis.

use crate::ddl::ast::Quantifier;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, LinkType};
use crate::primitives::PrimitiveOp;
use crate::storage::Network;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Directed dependency edge between a VR/RULE and a relation it reads or writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyEdge {
    pub from: String,
    pub from_kind: String,
    pub to: String,
    pub edge_kind: String,
    pub negative: bool,
}

/// Pair of enabled production rules that can conflict on the same `UNIQ` slot or retract/assert collision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleConflict {
    pub rule_a: String,
    pub rule_b: String,
    pub trigger_relation: String,
    pub target_relation: String,
    pub reason: String,
}

/// Full static analysis report for a `Network`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisReport {
    pub stratified: bool,
    pub strata: BTreeMap<String, usize>,
    pub negative_cycles: Vec<Vec<String>>,
    pub rule_cycles: Vec<Vec<String>>,
    pub conflicts: Vec<RuleConflict>,
    pub edges: Vec<DependencyEdge>,
    pub warnings: Vec<String>,
}

/// Direct and transitive downstream impact of changing a relation (`Dir 49`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactReport {
    pub relation: String,
    pub direct_vrs: Vec<String>,
    pub transitive_vrs: Vec<String>,
    pub direct_rules: Vec<String>,
    pub transitive_rules: Vec<String>,
    pub affected_relations: Vec<String>,
}

impl Network {
    /// Performs static analysis across all `VR` clauses and `RULE` definitions:
    /// dependency graph construction, negation stratification, rule conflict detection,
    /// and mutual rule-triggering cycle detection.
    pub fn analyze_rules(&self) -> AnalysisReport {
        let strict = self.config().strict_v16;
        let mut edges = Vec::new();
        let mut warnings = Vec::new();

        // Predicate dependency graph for negation stratification:
        // `head -> (body, is_negative)`
        let mut pred_nodes: BTreeSet<String> = BTreeSet::new();
        let mut pred_adj: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();

        for assoc in self.associations() {
            pred_nodes.insert(assoc.link_name.clone());
            for clause in &assoc.clauses {
                for atom in &clause.body {
                    if PrimitiveOp::resolve_for_call_with_config(
                        &atom.rel_name,
                        atom.args.len(),
                        strict,
                    )
                    .is_some()
                    {
                        continue;
                    }
                    let neg = atom.quantifier == Quantifier::Neg;
                    pred_nodes.insert(atom.rel_name.clone());
                    edges.push(DependencyEdge {
                        from: assoc.link_name.clone(),
                        from_kind: "VR".to_string(),
                        to: atom.rel_name.clone(),
                        edge_kind: if neg { "neg_read" } else { "read" }.to_string(),
                        negative: neg,
                    });
                    pred_adj
                        .entry(assoc.link_name.clone())
                        .or_default()
                        .push((atom.rel_name.clone(), neg));
                }
            }
        }

        // Collect rule read/write sets for conflict detection, rule cycles, and stratification.
        let mut user_rules: Vec<_> = self.rules().filter(|r| !r.is_nucleo).collect();
        user_rules.sort_by(|a, b| a.name.cmp(&b.name));

        struct RuleIO {
            name: String,
            priority: i32,
            enabled: bool,
            triggers: BTreeSet<String>,
            neg_triggers: BTreeSet<String>,
            writes: BTreeSet<String>,
            retracts: BTreeSet<String>,
        }
        let mut rule_ios: Vec<RuleIO> = Vec::new();

        for rdef in &user_rules {
            let mut io = RuleIO {
                name: rdef.name.clone(),
                priority: rdef.ast.priority,
                enabled: rdef.ast.enabled,
                triggers: BTreeSet::new(),
                neg_triggers: BTreeSet::new(),
                writes: BTreeSet::new(),
                retracts: BTreeSet::new(),
            };

            let mut lhs_reads: Vec<(String, bool)> = Vec::new();
            for atom in rdef
                .ast
                .lhs
                .iter()
                .chain(rdef.ast.require.iter())
                .chain(rdef.ast.ensure.iter())
            {
                if PrimitiveOp::resolve_for_call_with_config(
                    &atom.rel_name,
                    atom.args.len(),
                    strict,
                )
                .is_some()
                {
                    continue;
                }
                let neg = atom.quantifier == Quantifier::Neg;
                pred_nodes.insert(atom.rel_name.clone());
                edges.push(DependencyEdge {
                    from: rdef.name.clone(),
                    from_kind: "RULE".to_string(),
                    to: atom.rel_name.clone(),
                    edge_kind: if neg { "neg_read" } else { "read" }.to_string(),
                    negative: neg,
                });
                lhs_reads.push((atom.rel_name.clone(), neg));
            }
            for atom in &rdef.ast.lhs {
                if PrimitiveOp::resolve_for_call_with_config(
                    &atom.rel_name,
                    atom.args.len(),
                    strict,
                )
                .is_some()
                {
                    continue;
                }
                if atom.quantifier == Quantifier::Neg {
                    io.neg_triggers.insert(atom.rel_name.clone());
                } else {
                    io.triggers.insert(atom.rel_name.clone());
                }
            }

            for alt in &rdef.ast.alternatives {
                for act in alt {
                    if PrimitiveOp::resolve_for_call_with_config(
                        &act.rel_name,
                        act.args.len(),
                        strict,
                    )
                    .is_some()
                    {
                        continue;
                    }
                    let neg = act.quantifier == Quantifier::Neg;
                    pred_nodes.insert(act.rel_name.clone());
                    edges.push(DependencyEdge {
                        from: rdef.name.clone(),
                        from_kind: "RULE".to_string(),
                        to: act.rel_name.clone(),
                        edge_kind: if neg { "retract" } else { "write" }.to_string(),
                        negative: neg,
                    });
                    if neg {
                        io.retracts.insert(act.rel_name.clone());
                    } else {
                        io.writes.insert(act.rel_name.clone());
                    }
                }
            }

            // Include rule-level predicate dependencies for stratification checks as well.
            if rdef.ast.enabled {
                for target in io.writes.iter().chain(io.retracts.iter()) {
                    for (src, is_neg) in &lhs_reads {
                        pred_adj
                            .entry(target.clone())
                            .or_default()
                            .push((src.clone(), *is_neg));
                    }
                }
            }

            rule_ios.push(io);
        }

        // 1. Stratification check via Tarjan SCC on `pred_adj`.
        let pred_list: Vec<String> = pred_nodes.iter().cloned().collect();
        let sccs = tarjan_scc(&pred_list, &pred_adj);
        let mut negative_cycles: Vec<Vec<String>> = Vec::new();
        for scc in &sccs {
            let scc_set: HashSet<&str> = scc.iter().map(String::as_str).collect();
            let has_neg_edge = scc.iter().any(|u| {
                pred_adj.get(u).is_some_and(|list| {
                    list.iter()
                        .any(|(v, neg)| *neg && scc_set.contains(v.as_str()))
                })
            });
            if has_neg_edge {
                let mut cycle = scc.clone();
                cycle.sort();
                warnings.push(format!(
                    "Unstratifiable negative cycle detected involving: {}",
                    cycle.join(" -> ")
                ));
                negative_cycles.push(cycle);
            }
        }
        let stratified = negative_cycles.is_empty();

        let mut strata: BTreeMap<String, usize> =
            pred_list.iter().map(|p| (p.clone(), 0usize)).collect();
        if stratified && !pred_list.is_empty() {
            let max_iters = pred_list.len() + 1;
            for _ in 0..max_iters {
                let mut changed = false;
                for (u, outs) in &pred_adj {
                    let cur_u = strata.get(u).copied().unwrap_or(0);
                    let mut best = cur_u;
                    for (v, is_neg) in outs {
                        let sv = strata.get(v).copied().unwrap_or(0);
                        let req = sv + usize::from(*is_neg);
                        if req > best {
                            best = req;
                        }
                    }
                    if best > cur_u {
                        strata.insert(u.clone(), best);
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
        }

        // 2. Rule conflict detector (competing writes to a UNIQ/KEY relation or assert vs retract on same trigger).
        let mut conflicts = Vec::new();
        for i in 0..rule_ios.len() {
            if !rule_ios[i].enabled {
                continue;
            }
            for j in (i + 1)..rule_ios.len() {
                if !rule_ios[j].enabled {
                    continue;
                }
                let a = &rule_ios[i];
                let b = &rule_ios[j];
                let shared_triggers: Vec<&String> = a
                    .triggers
                    .intersection(&b.triggers)
                    .chain(a.neg_triggers.intersection(&b.neg_triggers))
                    .collect();
                if shared_triggers.is_empty() {
                    continue;
                }

                // Competing positive writes to a relation that enforces UNIQ or KEY.
                for target in a.writes.intersection(&b.writes) {
                    let is_uniq_or_key = self
                        .link_id(target)
                        .and_then(|lid| self.link_def(lid))
                        .is_some_and(|ldef| {
                            ldef.ltype == LinkType::Real
                                && (!ldef.keys.is_empty()
                                    || ldef
                                        .aspects
                                        .iter()
                                        .any(|asp| asp.form.aspect_type == AspectType::Uniq))
                        });
                    if is_uniq_or_key {
                        let prio_note = if a.priority == b.priority {
                            format!(
                                "equal PRIORITY={} (tie-broken alphabetically); consider setting explicit PRIORITY",
                                a.priority
                            )
                        } else {
                            format!(
                                "ordered by PRIORITY ({}={} vs {}={})",
                                a.name, a.priority, b.name, b.priority
                            )
                        };
                        conflicts.push(RuleConflict {
                            rule_a: a.name.clone(),
                            rule_b: b.name.clone(),
                            trigger_relation: shared_triggers[0].clone(),
                            target_relation: target.clone(),
                            reason: format!(
                                "Both rules write UNIQ/KEY relation '{}' on trigger '{}'; {}",
                                target, shared_triggers[0], prio_note
                            ),
                        });
                    }
                }

                // Direct assert vs retract opposition on the same trigger.
                for target in a
                    .writes
                    .intersection(&b.retracts)
                    .chain(a.retracts.intersection(&b.writes))
                {
                    conflicts.push(RuleConflict {
                        rule_a: a.name.clone(),
                        rule_b: b.name.clone(),
                        trigger_relation: shared_triggers[0].clone(),
                        target_relation: target.clone(),
                        reason: format!(
                            "Opposing assert/retract on relation '{}' for shared trigger '{}'",
                            target, shared_triggers[0]
                        ),
                    });
                }
            }
        }

        // 3. Mutual rule-triggering cycle detector.
        let rule_names: Vec<String> = rule_ios
            .iter()
            .filter(|r| r.enabled)
            .map(|r| r.name.clone())
            .collect();
        let mut rule_adj: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
        for a in rule_ios.iter().filter(|r| r.enabled) {
            for b in rule_ios.iter().filter(|r| r.enabled) {
                let triggers_b = a.writes.iter().any(|w| b.triggers.contains(w))
                    || a.retracts.iter().any(|r| b.neg_triggers.contains(r));
                if triggers_b {
                    rule_adj
                        .entry(a.name.clone())
                        .or_default()
                        .push((b.name.clone(), false));
                }
            }
        }
        let rule_sccs = tarjan_scc(&rule_names, &rule_adj);
        let mut rule_cycles = Vec::new();
        for mut scc in rule_sccs {
            let is_cycle = if scc.len() > 1 {
                true
            } else if scc.len() == 1 {
                rule_adj
                    .get(&scc[0])
                    .is_some_and(|outs| outs.iter().any(|(v, _)| v == &scc[0]))
            } else {
                false
            };
            if is_cycle {
                scc.sort();
                warnings.push(format!(
                    "Rule activation cycle detected: {} (protected at runtime by TxGuards/max_steps)",
                    scc.join(" <-> ")
                ));
                rule_cycles.push(scc);
            }
        }

        AnalysisReport {
            stratified,
            strata,
            negative_cycles,
            rule_cycles,
            conflicts,
            edges,
            warnings,
        }
    }

    /// Computes all virtual associations (`VR`), production rules (`RULE`), and downstream
    /// relations directly or transitively affected by changes to `relation`.
    pub fn impact_analysis(&self, relation: &str) -> AbrialResult<ImpactReport> {
        if self.link_id(relation).is_none() {
            return Err(AbrialError::Schema(format!(
                "unknown relation '{relation}' for impact analysis"
            )));
        }

        let report = self.analyze_rules();
        // Reverse index: relation -> VRs that read it, and relation -> RULEs that read it.
        let mut vr_readers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        let mut rule_readers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        let mut rule_writers: HashMap<&str, BTreeSet<&str>> = HashMap::new();

        for edge in &report.edges {
            match (edge.from_kind.as_str(), edge.edge_kind.as_str()) {
                ("VR", "read" | "neg_read") => {
                    vr_readers
                        .entry(edge.to.as_str())
                        .or_default()
                        .insert(edge.from.as_str());
                }
                ("RULE", "read" | "neg_read") => {
                    rule_readers
                        .entry(edge.to.as_str())
                        .or_default()
                        .insert(edge.from.as_str());
                }
                ("RULE", "write" | "retract") => {
                    rule_writers
                        .entry(edge.from.as_str())
                        .or_default()
                        .insert(edge.to.as_str());
                }
                _ => {}
            }
        }

        let direct_vrs: BTreeSet<String> = vr_readers
            .get(relation)
            .map(|s| s.iter().map(|&x| x.to_string()).collect())
            .unwrap_or_default();
        let direct_rules: BTreeSet<String> = rule_readers
            .get(relation)
            .map(|s| s.iter().map(|&x| x.to_string()).collect())
            .unwrap_or_default();

        let mut affected_rels: BTreeSet<String> = BTreeSet::new();
        let mut all_vrs: BTreeSet<String> = BTreeSet::new();
        let mut all_rules: BTreeSet<String> = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        let mut visited_rels: HashSet<String> = HashSet::new();
        visited_rels.insert(relation.to_string());
        queue.push_back(relation.to_string());

        while let Some(curr) = queue.pop_front() {
            if let Some(vrs) = vr_readers.get(curr.as_str()) {
                for &vr in vrs {
                    all_vrs.insert(vr.to_string());
                    affected_rels.insert(vr.to_string());
                    if visited_rels.insert(vr.to_string()) {
                        queue.push_back(vr.to_string());
                    }
                }
            }
            if let Some(rules) = rule_readers.get(curr.as_str()) {
                for &rule in rules {
                    all_rules.insert(rule.to_string());
                    if let Some(written) = rule_writers.get(rule) {
                        for &wrel in written {
                            affected_rels.insert(wrel.to_string());
                            if visited_rels.insert(wrel.to_string()) {
                                queue.push_back(wrel.to_string());
                            }
                        }
                    }
                }
            }
        }

        Ok(ImpactReport {
            relation: relation.to_string(),
            direct_vrs: direct_vrs.into_iter().collect(),
            transitive_vrs: all_vrs.into_iter().collect(),
            direct_rules: direct_rules.into_iter().collect(),
            transitive_rules: all_rules.into_iter().collect(),
            affected_relations: affected_rels.into_iter().collect(),
        })
    }
}

/// Iterative-safe Tarjan strongly connected components over a string-keyed directed graph.
fn tarjan_scc(nodes: &[String], adj: &BTreeMap<String, Vec<(String, bool)>>) -> Vec<Vec<String>> {
    struct State<'a> {
        adj: &'a BTreeMap<String, Vec<(String, bool)>>,
        index: usize,
        indices: HashMap<String, usize>,
        lowlink: HashMap<String, usize>,
        on_stack: HashSet<String>,
        stack: Vec<String>,
        sccs: Vec<Vec<String>>,
    }

    fn strongconnect(v: &str, st: &mut State<'_>) {
        let v_idx = st.index;
        st.index += 1;
        st.indices.insert(v.to_string(), v_idx);
        st.lowlink.insert(v.to_string(), v_idx);
        st.stack.push(v.to_string());
        st.on_stack.insert(v.to_string());

        if let Some(neighbors) = st.adj.get(v) {
            for (w, _) in neighbors {
                if !st.indices.contains_key(w) {
                    strongconnect(w, st);
                    let lw = st.lowlink[w];
                    let lv = st.lowlink[v];
                    if lw < lv {
                        st.lowlink.insert(v.to_string(), lw);
                    }
                } else if st.on_stack.contains(w) {
                    let iw = st.indices[w];
                    let lv = st.lowlink[v];
                    if iw < lv {
                        st.lowlink.insert(v.to_string(), iw);
                    }
                }
            }
        }

        if st.lowlink[v] == st.indices[v] {
            let mut comp = Vec::new();
            while let Some(w) = st.stack.pop() {
                st.on_stack.remove(&w);
                let done = w == v;
                comp.push(w);
                if done {
                    break;
                }
            }
            st.sccs.push(comp);
        }
    }

    let mut state = State {
        adj,
        index: 0,
        indices: HashMap::new(),
        lowlink: HashMap::new(),
        on_stack: HashSet::new(),
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    for n in nodes {
        if !state.indices.contains_key(n) {
            strongconnect(n, &mut state);
        }
    }
    state.sccs
}
