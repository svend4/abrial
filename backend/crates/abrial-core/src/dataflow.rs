//! Stage 13: Bidirectional Visual Dataflow Rule & Virtual Association Engine (`AST <-> Visual Blocks`).
//!
//! Converts any Abrial production rule (`Name:RULE(...)`) or virtual association clause
//! (`Rel(X, Y) :- ...`) into a structured visual `DataflowGraph` (lanes, quantifier badges,
//! logical variable-binding wires, auto-layout coordinates, Mermaid flowchart, and RU/EN
//! narrative explanations), and compiles edited visual blocks back into canonical, parser-verified
//! Abrial DDL with live isolated-clone Dry-Run simulation.

use crate::ddl::ast::{
    AssociationClause, CondAtomAst, FactAst, Quantifier, RuleAst, Statement, TermAst,
};
use crate::ddl::{load_ddl, parse_ddl, parse_query_atom, resolve_fact_args};
use crate::error::{AbrialError, AbrialResult};
use crate::storage::Network;
use std::collections::{BTreeMap, HashMap};

/// Distinguishes a production rule (`RULE`) from a Horn-clause virtual relation (`VIRT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataflowKind {
    Rule,
    Virt,
}

impl DataflowKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Virt => "virt",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rule" => Some(Self::Rule),
            "virt" | "association" | "vr" => Some(Self::Virt),
            _ => None,
        }
    }
}

/// Visual swimlane classifying a node inside a `DataflowGraph`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataflowLane {
    Require,
    Lhs,
    Ensure,
    Alternative(usize),
    VirtHead,
    VirtBody,
}

impl DataflowLane {
    pub fn to_lane_string(self) -> String {
        match self {
            Self::Require => "require".to_string(),
            Self::Lhs => "lhs".to_string(),
            Self::Ensure => "ensure".to_string(),
            Self::Alternative(i) => format!("alt:{i}"),
            Self::VirtHead => "virt_head".to_string(),
            Self::VirtBody => "virt_body".to_string(),
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        match s.as_str() {
            "require" => Some(Self::Require),
            "lhs" | "trigger" | "condition" => Some(Self::Lhs),
            "ensure" => Some(Self::Ensure),
            "virt_head" | "head" => Some(Self::VirtHead),
            "virt_body" | "body" => Some(Self::VirtBody),
            other => other
                .strip_prefix("alt:")
                .or_else(|| other.strip_prefix("rhs:"))
                .and_then(|n| n.parse::<usize>().ok())
                .map(Self::Alternative),
        }
    }
}

/// One visual atom block inside a `DataflowGraph`.
#[derive(Debug, Clone, PartialEq)]
pub struct DataflowNode {
    pub id: String,
    pub lane: DataflowLane,
    pub quantifier: Quantifier,
    pub relation: String,
    pub args: Vec<String>,
    pub arg_roles: Vec<Option<String>>,
    pub x: f64,
    pub y: f64,
}

/// Semantic wire kind connecting two `DataflowNode` blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataflowEdgeKind {
    Sequence,
    BranchOr,
    ContractGuard,
    VarBinding,
}

impl DataflowEdgeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sequence => "sequence",
            Self::BranchOr => "branch_or",
            Self::ContractGuard => "contract_guard",
            Self::VarBinding => "var_binding",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sequence" => Some(Self::Sequence),
            "branch_or" => Some(Self::BranchOr),
            "contract_guard" => Some(Self::ContractGuard),
            "var_binding" => Some(Self::VarBinding),
            _ => None,
        }
    }
}

/// One directed edge inside a `DataflowGraph` (either control flow or logical variable flow).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataflowEdge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    pub kind: DataflowEdgeKind,
    pub label: String,
}

/// Complete visual Dataflow representation of one Abrial `RULE` or `VIRT` clause.
#[derive(Debug, Clone, PartialEq)]
pub struct DataflowGraph {
    pub kind: DataflowKind,
    pub name: String,
    pub priority: i32,
    pub enabled: bool,
    pub head_args: Vec<String>,
    pub nodes: Vec<DataflowNode>,
    pub edges: Vec<DataflowEdge>,
    pub canonical_ddl: String,
    pub narrative_ru: String,
    pub narrative_en: String,
    pub mermaid_flowchart: String,
}

/// Result of isolated-clone Dry-Run compilation & simulation of a visual `DataflowGraph`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataflowPreviewReport {
    pub compiled_ddl: String,
    pub valid: bool,
    pub parse_error: Option<String>,
    pub analysis_warnings: Vec<String>,
    pub trigger_expr: Option<String>,
    pub committed: Option<bool>,
    pub steps: usize,
    pub trace: Vec<String>,
    pub trigger_error: Option<String>,
}

pub fn quantifier_to_str(q: Quantifier) -> &'static str {
    match q {
        Quantifier::None => "none",
        Quantifier::Neg => "neg",
        Quantifier::Once => "once",
        Quantifier::Rep => "rep",
    }
}

pub fn parse_quantifier(raw: &str) -> Quantifier {
    match raw.trim().to_ascii_lowercase().as_str() {
        "neg" | "~" | "not" => Quantifier::Neg,
        "once" | "^" => Quantifier::Once,
        "rep" | "@" | "forall" => Quantifier::Rep,
        _ => Quantifier::None,
    }
}

fn quantifier_prefix(q: Quantifier) -> &'static str {
    match q {
        Quantifier::None => "",
        Quantifier::Neg => "~",
        Quantifier::Once => "^",
        Quantifier::Rep => "@",
    }
}

fn format_term_ddl(t: &TermAst) -> String {
    match t {
        TermAst::Int(v) => v.to_string(),
        TermAst::Num(v) => format!("{v}"),
        TermAst::Str(s) => {
            let esc = s.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{esc}\"")
        }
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
        } => {
            let base = path.join("\\");
            match class_qualifier {
                Some(c) => format!("{base}:{c}"),
                None => base,
            }
        }
    }
}

fn format_node_atom_ddl(node: &DataflowNode) -> String {
    let args: Vec<String> = node
        .args
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let trimmed = a.trim();
            match node.arg_roles.get(i).and_then(|r| r.as_deref()) {
                Some(role) if !role.trim().is_empty() => format!("{}={trimmed}", role.trim()),
                _ => trimmed.to_string(),
            }
        })
        .collect();
    format!(
        "{}{}({})",
        quantifier_prefix(node.quantifier),
        node.relation.trim(),
        args.join(", ")
    )
}

fn looks_like_logic_var(arg: &str) -> bool {
    let t = arg.trim();
    if t.is_empty() || t == "_" || t.starts_with('"') || t.starts_with('#') || t.contains(':') {
        return false;
    }
    if t.parse::<i64>().is_ok() || t.parse::<f64>().is_ok() {
        return false;
    }
    t.chars().all(|c| c.is_alphanumeric() || c == '_')
        && t.chars().next().is_some_and(|c| c.is_alphabetic())
}

fn sanitize_mermaid_label(raw: &str) -> String {
    raw.replace('"', "'")
        .replace('\n', " ")
        .replace('\r', " ")
        .trim()
        .to_string()
}

fn build_edges_and_annotations(
    kind: DataflowKind,
    name: &str,
    priority: i32,
    enabled: bool,
    head_args: &[String],
    nodes: &[DataflowNode],
    canonical_ddl: &str,
) -> (Vec<DataflowEdge>, String, String, String) {
    let mut edges = Vec::new();
    let mut edge_seq = 1usize;

    let mut by_lane_order: BTreeMap<String, Vec<&DataflowNode>> = BTreeMap::new();
    for n in nodes {
        by_lane_order
            .entry(n.lane.to_lane_string())
            .or_default()
            .push(n);
    }

    // 1. Control-flow edges inside each lane and across Require -> LHS -> Ensure -> Alternatives.
    for lane_nodes in by_lane_order.values() {
        for win in lane_nodes.windows(2) {
            edges.push(DataflowEdge {
                id: format!("e{edge_seq}"),
                from_node: win[0].id.clone(),
                to_node: win[1].id.clone(),
                kind: DataflowEdgeKind::Sequence,
                label: "AND".to_string(),
            });
            edge_seq += 1;
        }
    }

    if kind == DataflowKind::Rule {
        let req_last = by_lane_order.get("require").and_then(|v| v.last()).copied();
        let lhs_first = by_lane_order.get("lhs").and_then(|v| v.first()).copied();
        let lhs_last = by_lane_order.get("lhs").and_then(|v| v.last()).copied();
        let ens_first = by_lane_order.get("ensure").and_then(|v| v.first()).copied();

        if let (Some(r), Some(l)) = (req_last, lhs_first) {
            edges.push(DataflowEdge {
                id: format!("e{edge_seq}"),
                from_node: r.id.clone(),
                to_node: l.id.clone(),
                kind: DataflowEdgeKind::ContractGuard,
                label: "REQUIRE".to_string(),
            });
            edge_seq += 1;
        }
        if let Some(src) = lhs_last.or(req_last) {
            for (lane_key, lane_nodes) in &by_lane_order {
                if let Some(alt_idx_str) = lane_key.strip_prefix("alt:") {
                    if let Some(first_alt) = lane_nodes.first() {
                        edges.push(DataflowEdge {
                            id: format!("e{edge_seq}"),
                            from_node: src.id.clone(),
                            to_node: first_alt.id.clone(),
                            kind: DataflowEdgeKind::BranchOr,
                            label: if alt_idx_str == "0" {
                                "=>".to_string()
                            } else {
                                format!("OR #{alt_idx_str}")
                            },
                        });
                        edge_seq += 1;
                    }
                    if let (Some(last_alt), Some(ef)) = (lane_nodes.last(), ens_first) {
                        edges.push(DataflowEdge {
                            id: format!("e{edge_seq}"),
                            from_node: last_alt.id.clone(),
                            to_node: ef.id.clone(),
                            kind: DataflowEdgeKind::ContractGuard,
                            label: "ENSURE".to_string(),
                        });
                        edge_seq += 1;
                    }
                }
            }
        }
    } else if let (Some(head), Some(body_first)) = (
        by_lane_order.get("virt_head").and_then(|v| v.first()),
        by_lane_order.get("virt_body").and_then(|v| v.first()),
    ) {
        edges.push(DataflowEdge {
            id: format!("e{edge_seq}"),
            from_node: head.id.clone(),
            to_node: body_first.id.clone(),
            kind: DataflowEdgeKind::BranchOr,
            label: ":-".to_string(),
        });
        edge_seq += 1;
    }

    // 2. Variable-binding dataflow wires (`VarBinding`): track first introducing node per variable.
    let mut first_binder: HashMap<String, String> = HashMap::new();
    for n in nodes {
        for arg in &n.args {
            if !looks_like_logic_var(arg) {
                continue;
            }
            let var = arg.trim().to_string();
            if let Some(src_id) = first_binder.get(&var) {
                if src_id != &n.id {
                    let already = edges.iter().any(|e| {
                        e.from_node == *src_id
                            && e.to_node == n.id
                            && e.kind == DataflowEdgeKind::VarBinding
                            && e.label == var
                    });
                    if !already {
                        edges.push(DataflowEdge {
                            id: format!("e{edge_seq}"),
                            from_node: src_id.clone(),
                            to_node: n.id.clone(),
                            kind: DataflowEdgeKind::VarBinding,
                            label: var,
                        });
                        edge_seq += 1;
                    }
                }
            } else {
                first_binder.insert(var, n.id.clone());
            }
        }
    }

    // 3. RU & EN human-readable narrative explanation.
    let fmt_list = |lane: &str| -> String {
        by_lane_order
            .get(lane)
            .map(|list| {
                list.iter()
                    .map(|n| format_node_atom_ddl(n))
                    .collect::<Vec<_>>()
                    .join(" И ")
            })
            .unwrap_or_default()
    };
    let fmt_list_en = |lane: &str| -> String {
        by_lane_order
            .get(lane)
            .map(|list| {
                list.iter()
                    .map(|n| format_node_atom_ddl(n))
                    .collect::<Vec<_>>()
                    .join(" AND ")
            })
            .unwrap_or_default()
    };

    let (narrative_ru, narrative_en) = if kind == DataflowKind::Rule {
        let req_ru = fmt_list("require");
        let lhs_ru = fmt_list("lhs");
        let ens_ru = fmt_list("ensure");
        let alts_ru: Vec<String> = by_lane_order
            .keys()
            .filter(|k| k.starts_with("alt:"))
            .map(|k| fmt_list(k))
            .filter(|s| !s.is_empty())
            .collect();
        let req_en = fmt_list_en("require");
        let lhs_en = fmt_list_en("lhs");
        let ens_en = fmt_list_en("ensure");
        let alts_en: Vec<String> = by_lane_order
            .keys()
            .filter(|k| k.starts_with("alt:"))
            .map(|k| fmt_list_en(k))
            .filter(|s| !s.is_empty())
            .collect();

        let status_ru = if enabled {
            "активно"
        } else {
            "отключено"
        };
        let status_en = if enabled { "enabled" } else { "disabled" };
        let mut ru = format!("Правило «{name}» ({status_ru}, приоритет {priority}): ");
        if !req_ru.is_empty() {
            ru.push_str(&format!("при предусловии REQUIRE({req_ru}) "));
        }
        ru.push_str(&format!(
            "когда выполняется ({lhs_ru}), система выполняет ({})",
            if alts_ru.is_empty() {
                "—".to_string()
            } else {
                alts_ru.join(") ИЛИ с откатом (")
            }
        ));
        if !ens_ru.is_empty() {
            ru.push_str(&format!(" и гарантирует постусловие ENSURE({ens_ru})"));
        }
        ru.push('.');

        let mut en = format!("Rule '{name}' ({status_en}, priority {priority}): ");
        if !req_en.is_empty() {
            en.push_str(&format!("under precondition REQUIRE({req_en}), "));
        }
        en.push_str(&format!(
            "whenever ({lhs_en}) holds, execute ({})",
            if alts_en.is_empty() {
                "-".to_string()
            } else {
                alts_en.join(") OR backtrack to (")
            }
        ));
        if !ens_en.is_empty() {
            en.push_str(&format!(" while ensuring ENSURE({ens_en})"));
        }
        en.push('.');
        (ru, en)
    } else {
        let head = format!("{}({})", name, head_args.join(", "));
        let body_ru = fmt_list("virt_body");
        let body_en = fmt_list_en("virt_body");
        (
            format!("Виртуальная связь «{head}» выводится тогда и только тогда, когда выполняется ({body_ru})."),
            format!("Virtual relation '{head}' is derived whenever ({body_en}) holds."),
        )
    };

    // 4. Mermaid flowchart LR diagram.
    let mut mmd = String::from("flowchart LR\n");
    for n in nodes {
        let lbl = sanitize_mermaid_label(&format!(
            "[{}] {}",
            n.lane.to_lane_string(),
            format_node_atom_ddl(n)
        ));
        mmd.push_str(&format!("  {}[\"{lbl}\"]\n", n.id));
    }
    for e in &edges {
        let lbl = sanitize_mermaid_label(&e.label);
        match e.kind {
            DataflowEdgeKind::VarBinding => {
                mmd.push_str(&format!(
                    "  {} -. \"{lbl}\" .-> {}\n",
                    e.from_node, e.to_node
                ));
            }
            _ => {
                mmd.push_str(&format!("  {} -->|\"{lbl}\"| {}\n", e.from_node, e.to_node));
            }
        }
    }
    let _ = canonical_ddl;
    (edges, narrative_ru, narrative_en, mmd)
}

fn atom_to_node(
    id: String,
    lane: DataflowLane,
    atom: &CondAtomAst,
    x: f64,
    y: f64,
) -> DataflowNode {
    DataflowNode {
        id,
        lane,
        quantifier: atom.quantifier,
        relation: atom.rel_name.clone(),
        args: atom.args.iter().map(format_term_ddl).collect(),
        arg_roles: atom.arg_roles.clone(),
        x,
        y,
    }
}

/// Converts a parsed `RuleAst` into a visual `DataflowGraph`.
pub fn rule_ast_to_dataflow(ast: &RuleAst) -> DataflowGraph {
    let mut nodes = Vec::new();
    let mut seq = 1usize;

    let mut push_lane = |lane: DataflowLane, atoms: &[CondAtomAst], col_x: f64, y_offset: f64| {
        for (i, atom) in atoms.iter().enumerate() {
            nodes.push(atom_to_node(
                format!("n{seq}"),
                lane,
                atom,
                col_x,
                y_offset + (i as f64) * 76.0,
            ));
            seq += 1;
        }
    };

    push_lane(DataflowLane::Require, &ast.require, 40.0, 40.0);
    push_lane(DataflowLane::Lhs, &ast.lhs, 260.0, 40.0);
    let mut alt_y = 40.0;
    for (alt_idx, alt) in ast.alternatives.iter().enumerate() {
        push_lane(DataflowLane::Alternative(alt_idx), alt, 510.0, alt_y);
        alt_y += (alt.len().max(1) as f64) * 76.0 + 28.0;
    }
    push_lane(DataflowLane::Ensure, &ast.ensure, 760.0, 40.0);

    let mut graph = DataflowGraph {
        kind: DataflowKind::Rule,
        name: ast.name.clone(),
        priority: ast.priority,
        enabled: ast.enabled,
        head_args: Vec::new(),
        nodes,
        edges: Vec::new(),
        canonical_ddl: String::new(),
        narrative_ru: String::new(),
        narrative_en: String::new(),
        mermaid_flowchart: String::new(),
    };
    let ddl = format_dataflow_ddl_raw(&graph);
    let (edges, ru, en, mmd) = build_edges_and_annotations(
        graph.kind,
        &graph.name,
        graph.priority,
        graph.enabled,
        &graph.head_args,
        &graph.nodes,
        &ddl,
    );
    graph.canonical_ddl = ddl;
    graph.edges = edges;
    graph.narrative_ru = ru;
    graph.narrative_en = en;
    graph.mermaid_flowchart = mmd;
    graph
}

/// Converts a parsed virtual association Horn clause (`AssociationClause`) into a `DataflowGraph`.
pub fn association_clause_to_dataflow(
    clause: &AssociationClause,
    clause_idx: usize,
) -> DataflowGraph {
    let head_args: Vec<String> = clause.head_args.iter().map(format_term_ddl).collect();
    let mut nodes = vec![DataflowNode {
        id: "n1".to_string(),
        lane: DataflowLane::VirtHead,
        quantifier: Quantifier::None,
        relation: clause.rel_name.clone(),
        args: head_args.clone(),
        arg_roles: clause.head_roles.clone(),
        x: 40.0,
        y: 60.0,
    }];
    for (i, atom) in clause.body.iter().enumerate() {
        nodes.push(atom_to_node(
            format!("n{}", i + 2),
            DataflowLane::VirtBody,
            atom,
            300.0 + (i as f64) * 230.0,
            60.0,
        ));
    }

    let name = if clause_idx == 0 {
        clause.rel_name.clone()
    } else {
        format!("{}#{}", clause.rel_name, clause_idx + 1)
    };
    let mut graph = DataflowGraph {
        kind: DataflowKind::Virt,
        name,
        priority: 0,
        enabled: true,
        head_args,
        nodes,
        edges: Vec::new(),
        canonical_ddl: String::new(),
        narrative_ru: String::new(),
        narrative_en: String::new(),
        mermaid_flowchart: String::new(),
    };
    let ddl = format_dataflow_ddl_raw(&graph);
    let (edges, ru, en, mmd) = build_edges_and_annotations(
        graph.kind,
        &clause.rel_name,
        0,
        true,
        &graph.head_args,
        &graph.nodes,
        &ddl,
    );
    graph.canonical_ddl = ddl;
    graph.edges = edges;
    graph.narrative_ru = ru;
    graph.narrative_en = en;
    graph.mermaid_flowchart = mmd;
    graph
}

fn format_dataflow_ddl_raw(graph: &DataflowGraph) -> String {
    match graph.kind {
        DataflowKind::Rule => {
            let req: Vec<String> = graph
                .nodes
                .iter()
                .filter(|n| n.lane == DataflowLane::Require)
                .map(format_node_atom_ddl)
                .collect();
            let lhs: Vec<String> = graph
                .nodes
                .iter()
                .filter(|n| n.lane == DataflowLane::Lhs)
                .map(format_node_atom_ddl)
                .collect();
            let ens: Vec<String> = graph
                .nodes
                .iter()
                .filter(|n| n.lane == DataflowLane::Ensure)
                .map(format_node_atom_ddl)
                .collect();

            let mut alt_map: BTreeMap<usize, Vec<String>> = BTreeMap::new();
            for n in &graph.nodes {
                if let DataflowLane::Alternative(idx) = n.lane {
                    alt_map
                        .entry(idx)
                        .or_default()
                        .push(format_node_atom_ddl(n));
                }
            }
            let alts: Vec<String> = alt_map
                .into_values()
                .map(|atoms| atoms.join(", "))
                .filter(|s| !s.is_empty())
                .collect();

            let mut directives = Vec::new();
            if graph.priority != 0 {
                directives.push(format!("PRIORITY={}", graph.priority));
            }
            if !graph.enabled {
                directives.push("ENABLED=false".to_string());
            }
            if !req.is_empty() {
                directives.push(format!("REQUIRE({})", req.join(", ")));
            }
            if !ens.is_empty() {
                directives.push(format!("ENSURE({})", ens.join(", ")));
            }
            let header = if directives.is_empty() {
                String::new()
            } else {
                format!("{}; ", directives.join(", "))
            };
            format!(
                "{}:RULE({}{} => {})",
                graph.name.trim(),
                header,
                lhs.join(", "),
                alts.join(" | ")
            )
        }
        DataflowKind::Virt => {
            let head_node = graph
                .nodes
                .iter()
                .find(|n| n.lane == DataflowLane::VirtHead);
            let rel_name = head_node
                .map(|n| n.relation.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| graph.name.split('#').next().unwrap_or(graph.name.trim()));
            let head_str = if let Some(hn) = head_node {
                format_node_atom_ddl(hn)
            } else {
                format!("{rel_name}({})", graph.head_args.join(", "))
            };
            let body: Vec<String> = graph
                .nodes
                .iter()
                .filter(|n| n.lane == DataflowLane::VirtBody)
                .map(format_node_atom_ddl)
                .collect();
            format!("{head_str} :- {}.", body.join(", "))
        }
    }
}

/// Parses an Abrial DDL snippet containing one or more `RULE` or `VIRT` definitions into `DataflowGraph`s.
pub fn parse_ddl_to_dataflow(ddl: &str) -> AbrialResult<Vec<DataflowGraph>> {
    let stmts = parse_ddl(ddl)?;
    let mut graphs = Vec::new();
    let mut clause_counts: HashMap<String, usize> = HashMap::new();
    for stmt in &stmts {
        match stmt {
            Statement::Rule(r) => graphs.push(rule_ast_to_dataflow(r)),
            Statement::Association(a) => {
                let idx = clause_counts.entry(a.rel_name.clone()).or_insert(0);
                graphs.push(association_clause_to_dataflow(a, *idx));
                *idx += 1;
            }
            _ => {}
        }
    }
    Ok(graphs)
}

/// Compiles a visual `DataflowGraph` back into canonical Abrial DDL and verifies syntax via `parse_ddl`.
pub fn compile_dataflow_to_ddl(graph: &DataflowGraph) -> AbrialResult<String> {
    if graph.name.trim().is_empty() {
        return Err(AbrialError::Schema(
            "DataflowGraph 'name' cannot be empty".to_string(),
        ));
    }
    let ddl = format_dataflow_ddl_raw(graph);
    // Validate strictly with the canonical Abrial DDL parser.
    let stmts = parse_ddl(&ddl)?;
    if stmts.is_empty() {
        return Err(AbrialError::Schema(
            "Compiled DataflowGraph produced no valid RULE or VIRT statement".to_string(),
        ));
    }
    Ok(ddl)
}

/// Rebuilds auto-edges, narratives, and Mermaid diagram for an edited `DataflowGraph`.
pub fn refresh_dataflow_graph(mut graph: DataflowGraph) -> AbrialResult<DataflowGraph> {
    let ddl = compile_dataflow_to_ddl(&graph)?;
    let (edges, ru, en, mmd) = build_edges_and_annotations(
        graph.kind,
        &graph.name,
        graph.priority,
        graph.enabled,
        &graph.head_args,
        &graph.nodes,
        &ddl,
    );
    graph.canonical_ddl = ddl;
    graph.edges = edges;
    graph.narrative_ru = ru;
    graph.narrative_en = en;
    graph.mermaid_flowchart = mmd;
    Ok(graph)
}

impl Network {
    /// Exports all user-defined `RULE` and `VIRT` definitions as visual `DataflowGraph`s.
    pub fn list_dataflow_graphs(&self) -> Vec<DataflowGraph> {
        let mut out = Vec::new();
        let mut user_rules: Vec<_> = self.rules().filter(|r| !r.is_nucleo).collect();
        user_rules.sort_by_key(|r| r.id);
        for r in user_rules {
            out.push(rule_ast_to_dataflow(&r.ast));
        }
        for assoc in self.associations() {
            for (idx, clause) in assoc.clauses.iter().enumerate() {
                out.push(association_clause_to_dataflow(clause, idx));
            }
        }
        out
    }

    /// Compiles `graph` to canonical Abrial DDL and applies it to `self`.
    /// When `replace_existing` is `true`, an existing `RULE` with the same name is atomically replaced,
    /// and an existing `VIRT` clause (addressed by `Rel` or `Rel#N`) replaces only that clause while
    /// preserving sibling clauses of the same virtual relation.
    pub fn apply_dataflow_graph(
        &mut self,
        graph: &DataflowGraph,
        replace_existing: bool,
    ) -> AbrialResult<String> {
        let compiled_ddl = compile_dataflow_to_ddl(graph)?;
        if replace_existing {
            match graph.kind {
                DataflowKind::Rule => {
                    let rname = graph.name.trim();
                    if self.rule_by_name.contains_key(rname) {
                        self.delete_rule(rname)?;
                    }
                    load_ddl(self, &compiled_ddl, false)?;
                }
                DataflowKind::Virt => {
                    let stmts = parse_ddl(&compiled_ddl)?;
                    let new_clause = stmts
                        .into_iter()
                        .find_map(|s| match s {
                            Statement::Association(a) => Some(a),
                            _ => None,
                        })
                        .ok_or_else(|| {
                            AbrialError::Schema(
                                "Compiled VIRT dataflow did not yield an association clause"
                                    .to_string(),
                            )
                        })?;
                    let rel_name = new_clause.rel_name.clone();
                    let clause_idx: usize = graph
                        .name
                        .split_once('#')
                        .and_then(|(_, n)| n.trim().parse::<usize>().ok())
                        .and_then(|n| n.checked_sub(1))
                        .unwrap_or(0);
                    if let Some(lid) = self.link_id(&rel_name) {
                        if let Some(existing) = self.associations.get(&lid).cloned() {
                            let mut clauses = existing.clauses;
                            if clause_idx < clauses.len() {
                                clauses[clause_idx] = new_clause;
                            } else {
                                clauses.push(new_clause);
                            }
                            self.delete_association(&rel_name)?;
                            for c in clauses {
                                self.add_association_clause(c)?;
                            }
                            return Ok(compiled_ddl);
                        }
                    }
                    load_ddl(self, &compiled_ddl, false)?;
                }
            }
        } else {
            load_ddl(self, &compiled_ddl, false)?;
        }
        Ok(compiled_ddl)
    }

    /// Compiles `graph` to DDL, loads it into an isolated clone of `self`, runs static analysis,
    /// and optionally simulates a sample trigger fact or transient event without mutating `self`.
    pub fn preview_dataflow_graph(
        &self,
        graph: &DataflowGraph,
        trigger_expr: Option<&str>,
        is_event: bool,
    ) -> AbrialResult<DataflowPreviewReport> {
        let compiled_ddl = match compile_dataflow_to_ddl(graph) {
            Ok(d) => d,
            Err(e) => {
                return Ok(DataflowPreviewReport {
                    compiled_ddl: format_dataflow_ddl_raw(graph),
                    valid: false,
                    parse_error: Some(e.to_string()),
                    analysis_warnings: Vec::new(),
                    trigger_expr: trigger_expr.map(String::from),
                    committed: None,
                    steps: 0,
                    trace: Vec::new(),
                    trigger_error: None,
                });
            }
        };

        let mut probe = self.clone();
        if let Err(e) = probe.apply_dataflow_graph(graph, true) {
            return Ok(DataflowPreviewReport {
                compiled_ddl,
                valid: false,
                parse_error: Some(e.to_string()),
                analysis_warnings: Vec::new(),
                trigger_expr: trigger_expr.map(String::from),
                committed: None,
                steps: 0,
                trace: Vec::new(),
                trigger_error: None,
            });
        }

        let analysis = probe.analyze_rules();
        let mut warnings = Vec::new();
        if !analysis.stratified {
            warnings.push("Non-stratified negation cycle detected in static analysis".to_string());
        }
        for cyc in &analysis.rule_cycles {
            warnings.push(format!(
                "Potential rule trigger cycle: {}",
                cyc.join(" -> ")
            ));
        }
        for conf in &analysis.conflicts {
            warnings.push(format!(
                "Rule conflict ({} vs {}): {}",
                conf.rule_a, conf.rule_b, conf.reason
            ));
        }

        let Some(trig) = trigger_expr.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(DataflowPreviewReport {
                compiled_ddl,
                valid: true,
                parse_error: None,
                analysis_warnings: warnings,
                trigger_expr: None,
                committed: None,
                steps: 0,
                trace: Vec::new(),
                trigger_error: None,
            });
        };

        let atom = match parse_query_atom(trig) {
            Ok(a) => a,
            Err(e) => {
                return Ok(DataflowPreviewReport {
                    compiled_ddl,
                    valid: true,
                    parse_error: None,
                    analysis_warnings: warnings,
                    trigger_expr: Some(trig.to_string()),
                    committed: Some(false),
                    steps: 0,
                    trace: Vec::new(),
                    trigger_error: Some(e.to_string()),
                });
            }
        };
        let fast = FactAst {
            rel_name: atom.rel_name,
            args: atom.args,
            arg_roles: atom.arg_roles,
            meta: None,
            span: atom.span,
        };
        let mut smap = HashMap::new();
        let (lid, args) = match resolve_fact_args(&mut probe, &fast, &mut smap) {
            Ok(v) => v,
            Err(e) => {
                return Ok(DataflowPreviewReport {
                    compiled_ddl,
                    valid: true,
                    parse_error: None,
                    analysis_warnings: warnings,
                    trigger_expr: Some(trig.to_string()),
                    committed: Some(false),
                    steps: 0,
                    trace: Vec::new(),
                    trigger_error: Some(e.to_string()),
                });
            }
        };

        let outcome = if is_event {
            probe.assert_event_tx(lid, args)
        } else {
            probe.assert_fact_tx(lid, args)
        };
        match outcome {
            Ok(tx) => Ok(DataflowPreviewReport {
                compiled_ddl,
                valid: true,
                parse_error: None,
                analysis_warnings: warnings,
                trigger_expr: Some(trig.to_string()),
                committed: Some(true),
                steps: tx.steps,
                trace: tx.trace,
                trigger_error: None,
            }),
            Err(AbrialError::TransactionRollback { reason, trace, .. }) => {
                Ok(DataflowPreviewReport {
                    compiled_ddl,
                    valid: true,
                    parse_error: None,
                    analysis_warnings: warnings,
                    trigger_expr: Some(trig.to_string()),
                    committed: Some(false),
                    steps: trace.len(),
                    trace,
                    trigger_error: Some(reason),
                })
            }
            Err(e) => Ok(DataflowPreviewReport {
                compiled_ddl,
                valid: true,
                parse_error: None,
                analysis_warnings: warnings,
                trigger_expr: Some(trig.to_string()),
                committed: Some(false),
                steps: 0,
                trace: Vec::new(),
                trigger_error: Some(e.to_string()),
            }),
        }
    }
}
