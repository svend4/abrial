//! Stage 10: Reversible Graph-Matrix Specification & Evidence Engine (`matrix-graph-method`).
//!
//! Unifies adjacency/rectangular matrices and directed typed graphs over the SAME set of
//! Abrial `REAL` (`direct`) facts and `VIRT` (`derived`) association paths without information loss:
//! - Lossless bidirectional conversion: `edges_to_cells` <-> `cells_to_edges` (preserving multi-edges,
//!   reverse directions, exact positions, isolated axis nodes, versions, and evidence cards).
//! - Automatic extraction of transitive `via` / `via_edges` paths from Abrial's `DerivationNode` trace
//!   with continuity, role, and version compatibility checks across every hop.
//! - Epistemic status tracking (`Declared`, `Described`, `Mentioned`, `Unmeasured`, `MeasuredPass`,
//!   `MeasuredFail`, `NeedsReverification`, `HumanVerified`, `Refuted`) and honest coverage
//!   denominators (emitting `"нет измерений"` whenever `measured == 0`).
//! - Stable source anchors (`file + anchor + hash + version`) and reactive reverse impact propagation
//!   (`analyze_anchor_impact`, optional transactional stale marking).
//! - Pairwise edition/branch/time comparison (`compare_matrix_graphs`) producing `Match`, `Improved`,
//!   `Regression`, `BothDiverged`, `Unmeasured`, `OnlyLeft`, `OnlyRight`.

use crate::ai2dtab::MatrixAxisItem;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{FactId, LinkType, ObjectId, Value};
use crate::storage::Network;
use crate::vr::{DerivationNode, QueryArg, QueryOptions};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Distinguishes a direct observed/stored link (`REAL`) from a transitive composite path (`VIRT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Direct,
    Derived,
}

impl EdgeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EdgeKind::Direct => "direct",
            EdgeKind::Derived => "derived",
        }
    }
}

/// Epistemic status separating declaration, description, mention, measurement, and human verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EpistemicStatus {
    Declared,
    Described,
    Mentioned,
    Unmeasured,
    MeasuredPass,
    MeasuredFail,
    NeedsReverification,
    HumanVerified,
    Refuted,
}

impl EpistemicStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Declared => "declared",
            Self::Described => "described",
            Self::Mentioned => "mentioned",
            Self::Unmeasured => "unmeasured",
            Self::MeasuredPass => "measured_pass",
            Self::MeasuredFail => "measured_fail",
            Self::NeedsReverification => "needs_reverification",
            Self::HumanVerified => "human_verified",
            Self::Refuted => "refuted",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "declared" | "found" | "discovered" => Some(Self::Declared),
            "described" | "spec" | "specified" | "draft" => Some(Self::Described),
            "mentioned" | "cited" | "citation" => Some(Self::Mentioned),
            "unmeasured" | "pending" | "unknown" => Some(Self::Unmeasured),
            "measured_pass" | "pass" | "passed" | "ok" | "match" | "applicable_draft" => {
                Some(Self::MeasuredPass)
            }
            "measured_fail" | "fail" | "failed" | "regression" | "diverged" => {
                Some(Self::MeasuredFail)
            }
            "needs_reverification" | "stale" | "outdated" | "reverify" => {
                Some(Self::NeedsReverification)
            }
            "human_verified" | "verified" | "applicable" | "canon" | "approved" => {
                Some(Self::HumanVerified)
            }
            "refuted" | "rejected" | "not_applicable" | "invalid" => Some(Self::Refuted),
            _ => None,
        }
    }

    pub fn is_measured(self) -> bool {
        matches!(
            self,
            Self::MeasuredPass | Self::MeasuredFail | Self::HumanVerified | Self::Refuted
        )
    }

    pub fn is_positive_verified(self) -> bool {
        matches!(self, Self::MeasuredPass | Self::HumanVerified)
    }

    pub fn is_negative(self) -> bool {
        matches!(self, Self::MeasuredFail | Self::Refuted)
    }
}

/// Stable source citation or code anchor (`file + anchor` survives line shifts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAnchor {
    pub file: String,
    pub anchor: String,
    pub version: String,
    pub content_hash: Option<String>,
    pub note: Option<String>,
}

/// One typed directed edge card shared losslessly between Graph and Matrix views.
#[derive(Debug, Clone, PartialEq)]
pub struct MatrixGraphEdge {
    pub id: String,
    pub fact_id: Option<u64>,
    pub from_id: u64,
    pub from_label: String,
    pub to_id: u64,
    pub to_label: String,
    pub relation: String,
    pub action: String,
    pub kind: EdgeKind,
    pub status: EpistemicStatus,
    pub scope_edition: Option<String>,
    pub scope_version: Option<String>,
    pub role: Option<String>,
    pub condition: Option<String>,
    pub author: Option<String>,
    pub reviewer: Option<String>,
    /// Intermediate node labels in traversal order for `Derived` paths.
    pub via: Vec<String>,
    /// Ordered direct edge IDs (`fact:<fid>`) composing a `Derived` path.
    pub via_edges: Vec<String>,
    pub sources: Vec<SourceAnchor>,
    pub observation: Option<String>,
    pub confidence: f64,
    /// Stable original index used by `cells_to_edges` for lossless round-trip restoration.
    pub position: usize,
    pub path_warnings: Vec<String>,
}

/// Honest denominator breakdown preventing "found" from being conflated with "tested/verified".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageDenominator {
    pub in_scope: usize,
    pub discovered: usize,
    pub direct_count: usize,
    pub derived_count: usize,
    pub planned: usize,
    pub executed: usize,
    pub measured: usize,
    pub passed: usize,
    pub failed: usize,
    pub unmeasured: usize,
    pub stale: usize,
    pub mentioned: usize,
    pub human_verified: usize,
    /// Explicit human-readable ratio, or `"нет измерений"` when `measured == 0`.
    pub coverage_summary: String,
}

/// Slice filters selecting which axes, relations, roles, versions, and statuses enter the projection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatrixGraphFilter {
    pub title: Option<String>,
    pub row_class: String,
    pub col_class: String,
    /// Optional subset of relation names; empty = auto-select all matching REAL + VIRT links.
    pub relations: Vec<String>,
    pub include_derived: bool,
    pub role: Option<String>,
    pub edition: Option<String>,
    pub version: Option<String>,
    pub status: Option<EpistemicStatus>,
    pub hide_empty_axes: bool,
}

/// Unified synchronized Graph + Matrix projection over one exact set of edges.
#[derive(Debug, Clone, PartialEq)]
pub struct MatrixGraphProjection {
    pub title: String,
    pub row_class: String,
    pub col_class: String,
    pub rows: Vec<MatrixAxisItem>,
    pub cols: Vec<MatrixAxisItem>,
    /// Occupied cells keyed by `"{from_id}:{to_id}"`; each cell preserves all multi-edges and order.
    pub cells: BTreeMap<String, Vec<MatrixGraphEdge>>,
    /// Canonical flat ordered edge sequence (exact dual of `cells`).
    pub edges: Vec<MatrixGraphEdge>,
    /// Explicit open-world semantics of an empty cell `·`.
    pub empty_meaning: String,
    pub denominator: CoverageDenominator,
    pub warnings: Vec<String>,
}

/// Integrity & reversibility gate report (analog of `test_spec_workflow` / `function_catalog --check`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixVerifyReport {
    pub reversible_ok: bool,
    pub unique_ids_ok: bool,
    pub unique_anchors_ok: bool,
    pub paths_compatible_ok: bool,
    pub independent_review_ok: bool,
    pub all_ok: bool,
    pub checked_edges: usize,
    pub checked_anchors: usize,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Reverse impact analysis report when a source code file or document quote anchor changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorImpactReport {
    pub file: String,
    pub anchor: Option<String>,
    pub new_hash: Option<String>,
    pub affected_direct_ids: Vec<String>,
    pub affected_derived_ids: Vec<String>,
    pub affected_fact_ids: Vec<u64>,
    pub affected_nodes: Vec<String>,
    pub marked_stale_count: usize,
}

/// Pilot Stage 0: how a reported `file` / `anchor` pair is matched against stored source anchors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnchorMatch {
    /// Case-insensitive substring match (historic behaviour of `analyze_anchor_impact`).
    #[default]
    Substring,
    /// Exact match after trimming, so `line-1` no longer hits `line-12` or `line-15`.
    Exact,
}

/// Pilot Stage 0: one anchor whose stored hash differs from the hash the client reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorDriftItem {
    pub anchor: String,
    pub stored_hash: String,
    pub current_hash: String,
}

/// Pilot Stage 0: result of comparing client-reported line/section hashes of one file with the
/// hashes stored in `*Anchor` facts. Only hashes travel; the document text never enters the KB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorDriftReport {
    pub file: String,
    pub checked: usize,
    pub unchanged: Vec<String>,
    pub changed: Vec<AnchorDriftItem>,
    /// Anchors the client reported that no stored anchor of this file knows.
    pub unknown_in_kb: Vec<String>,
    /// Stored anchors of this file the client did not report (left unchecked).
    pub missing_in_request: Vec<String>,
    pub affected_direct_ids: Vec<String>,
    pub affected_derived_ids: Vec<String>,
    pub affected_fact_ids: Vec<u64>,
    pub marked_stale_count: usize,
    /// Changed anchors without any dependent edge in the chosen projection (left untouched).
    pub unlinked: Vec<String>,
    /// Changed anchors whose stored hash was replaced by the reported one (`update_hashes`).
    pub rebaselined: Vec<String>,
}

/// Pairwise version/branch verdict for one `(row, col, relation)` cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairwiseVerdict {
    Match,
    Improved,
    Regression,
    BothDiverged,
    Unmeasured,
    OnlyLeft,
    OnlyRight,
}

impl PairwiseVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Improved => "improved",
            Self::Regression => "regression",
            Self::BothDiverged => "both_diverged",
            Self::Unmeasured => "unmeasured",
            Self::OnlyLeft => "only_left",
            Self::OnlyRight => "only_right",
        }
    }
}

/// One cell difference in a pairwise comparison matrix (`Left/Old` vs `Right/New`).
#[derive(Debug, Clone, PartialEq)]
pub struct PairwiseCellDiff {
    pub cell_key: String,
    pub from_label: String,
    pub to_label: String,
    pub relation: String,
    pub left_status: Option<String>,
    pub right_status: Option<String>,
    pub left_observation: Option<String>,
    pub right_observation: Option<String>,
    pub verdict: PairwiseVerdict,
    pub detail: String,
}

/// Full pairwise comparison report between two projections (branches or timestamps).
#[derive(Debug, Clone, PartialEq)]
pub struct PairwiseCompareReport {
    pub left_label: String,
    pub right_label: String,
    pub row_class: String,
    pub col_class: String,
    pub left_denominator: CoverageDenominator,
    pub right_denominator: CoverageDenominator,
    pub match_count: usize,
    pub improved_count: usize,
    pub regression_count: usize,
    pub both_diverged_count: usize,
    pub unmeasured_count: usize,
    pub only_left_count: usize,
    pub only_right_count: usize,
    pub diffs: Vec<PairwiseCellDiff>,
}

// =============================================================================
// Lossless Reversible Projection: edges_to_cells <-> cells_to_edges
// =============================================================================

/// Groups a flat sequence of directed edges into occupied matrix cells keyed by `"{from_id}:{to_id}"`,
/// preserving parallel multi-edges and each edge's exact `position`.
pub fn edges_to_cells(edges: &[MatrixGraphEdge]) -> BTreeMap<String, Vec<MatrixGraphEdge>> {
    let mut cells: BTreeMap<String, Vec<MatrixGraphEdge>> = BTreeMap::new();
    for edge in edges {
        let key = format!("{}:{}", edge.from_id, edge.to_id);
        cells.entry(key).or_default().push(edge.clone());
    }
    cells
}

/// Losslessly reconstructs the exact original ordered sequence of edges from occupied matrix cells,
/// validating cell ownership, duplicate `(id, edition, version)` collisions, and contiguous positions.
pub fn cells_to_edges(
    cells: &BTreeMap<String, Vec<MatrixGraphEdge>>,
) -> AbrialResult<Vec<MatrixGraphEdge>> {
    let mut flat: Vec<MatrixGraphEdge> = Vec::new();
    let mut seen_scoped_ids: HashSet<(String, Option<String>, Option<String>)> = HashSet::new();
    let mut seen_positions: HashSet<usize> = HashSet::new();

    for (cell_key, list) in cells {
        let Some((row_s, col_s)) = cell_key.split_once(':') else {
            return Err(AbrialError::Schema(format!(
                "invalid matrix cell key '{cell_key}' (expected '<from_id>:<to_id>')"
            )));
        };
        let expected_from = row_s
            .parse::<u64>()
            .map_err(|_| AbrialError::Schema(format!("invalid row_id in cell key '{cell_key}'")))?;
        let expected_to = col_s
            .parse::<u64>()
            .map_err(|_| AbrialError::Schema(format!("invalid col_id in cell key '{cell_key}'")))?;

        for edge in list {
            if edge.from_id != expected_from || edge.to_id != expected_to {
                return Err(AbrialError::Schema(format!(
                    "edge '{}' ({}->{}) does not belong in cell '{cell_key}'",
                    edge.id, edge.from_id, edge.to_id
                )));
            }
            let scope_key = (
                edge.id.clone(),
                edge.scope_edition.clone(),
                edge.scope_version.clone(),
            );
            if !seen_scoped_ids.insert(scope_key) {
                return Err(AbrialError::Schema(format!(
                    "duplicate edge id '{}' within scope ({:?}, {:?})",
                    edge.id, edge.scope_edition, edge.scope_version
                )));
            }
            if !seen_positions.insert(edge.position) {
                return Err(AbrialError::Schema(format!(
                    "duplicate edge position {} for edge '{}'",
                    edge.position, edge.id
                )));
            }
            flat.push(edge.clone());
        }
    }

    flat.sort_by_key(|e| e.position);
    for (idx, edge) in flat.iter().enumerate() {
        if edge.position != idx {
            return Err(AbrialError::Schema(format!(
                "non-contiguous edge position: expected {idx}, found {} on edge '{}'",
                edge.position, edge.id
            )));
        }
    }
    Ok(flat)
}

/// Computes an honest `CoverageDenominator` over a set of projected edges.
pub fn compute_denominator(
    edges: &[MatrixGraphEdge],
    total_axis_pairs: usize,
) -> CoverageDenominator {
    let discovered = edges.len();
    let direct_count = edges.iter().filter(|e| e.kind == EdgeKind::Direct).count();
    let derived_count = edges.iter().filter(|e| e.kind == EdgeKind::Derived).count();
    let planned = edges
        .iter()
        .filter(|e| !matches!(e.status, EpistemicStatus::Declared))
        .count();
    let measured = edges.iter().filter(|e| e.status.is_measured()).count();
    let passed = edges
        .iter()
        .filter(|e| e.status.is_positive_verified())
        .count();
    let failed = edges.iter().filter(|e| e.status.is_negative()).count();
    let unmeasured = edges
        .iter()
        .filter(|e| {
            matches!(
                e.status,
                EpistemicStatus::Unmeasured
                    | EpistemicStatus::Declared
                    | EpistemicStatus::Described
            )
        })
        .count();
    let stale = edges
        .iter()
        .filter(|e| e.status == EpistemicStatus::NeedsReverification)
        .count();
    let mentioned = edges
        .iter()
        .filter(|e| e.status == EpistemicStatus::Mentioned)
        .count();
    let human_verified = edges
        .iter()
        .filter(|e| e.status == EpistemicStatus::HumanVerified)
        .count();

    let coverage_summary = if measured == 0 {
        "нет измерений".to_string()
    } else {
        let pct = ((passed as f64) / (measured as f64) * 100.0).round() as usize;
        format!("{passed}/{measured} ({pct}% от измеренных; всего в срезе {discovered})")
    };

    CoverageDenominator {
        in_scope: total_axis_pairs.max(discovered),
        discovered,
        direct_count,
        derived_count,
        planned,
        executed: measured,
        measured,
        passed,
        failed,
        unmeasured,
        stale,
        mentioned,
        human_verified,
        coverage_summary,
    }
}

// =============================================================================
// Network Projection, Verification, Anchor Impact & Pairwise Comparison
// =============================================================================

impl Network {
    /// Projects the semantic network into a synchronized reversible Graph-Matrix view
    /// combining direct `REAL` edges and (when enabled) transitive `VIRT` paths (`DerivationNode`).
    pub fn project_matrix_graph(
        &self,
        filter: &MatrixGraphFilter,
    ) -> AbrialResult<MatrixGraphProjection> {
        let row_cid = self.class_id(&filter.row_class).ok_or_else(|| {
            AbrialError::Schema(format!("unknown row class '{}'", filter.row_class))
        })?;
        let col_cid = self.class_id(&filter.col_class).ok_or_else(|| {
            AbrialError::Schema(format!("unknown column class '{}'", filter.col_class))
        })?;

        // Collect all user objects belonging to row_class and col_class (including subclasses).
        let mut all_rows: Vec<MatrixAxisItem> = self
            .objects()
            .filter(|o| {
                !o.is_nucleo && o.value.is_none() && self.is_subclass_of(o.class_id, row_cid)
            })
            .map(|o| MatrixAxisItem {
                object_id: o.id.get(),
                label: self.display_object(o.id),
                class_name: self
                    .class_def(o.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| filter.row_class.clone()),
            })
            .collect();
        all_rows.sort_by(|a, b| a.label.cmp(&b.label).then(a.object_id.cmp(&b.object_id)));

        let mut all_cols: Vec<MatrixAxisItem> = self
            .objects()
            .filter(|o| {
                !o.is_nucleo && o.value.is_none() && self.is_subclass_of(o.class_id, col_cid)
            })
            .map(|o| MatrixAxisItem {
                object_id: o.id.get(),
                label: self.display_object(o.id),
                class_name: self
                    .class_def(o.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| filter.col_class.clone()),
            })
            .collect();
        all_cols.sort_by(|a, b| a.label.cmp(&b.label).then(a.object_id.cmp(&b.object_id)));

        let row_set: HashSet<u64> = all_rows.iter().map(|r| r.object_id).collect();
        let col_set: HashSet<u64> = all_cols.iter().map(|c| c.object_id).collect();

        // Collect optional SourceAnchor / EdgeAuthor / EdgeReviewer auxiliary records.
        let anchors_by_pair = self.collect_source_anchors_by_pair();
        let anchors_by_node = self.collect_source_anchors_by_node();
        let reviews_by_pair = self.collect_reviews_by_pair();

        let rel_filter: HashSet<String> = filter.relations.iter().cloned().collect();
        let mut raw_edges: Vec<MatrixGraphEdge> = Vec::new();
        let mut direct_index: HashMap<u64, MatrixGraphEdge> = HashMap::new();
        let mut warnings: Vec<String> = Vec::new();

        // 1. Direct REAL links connecting row_cid -> col_cid.
        let mut candidate_real_links: Vec<_> = self
            .links()
            .filter(|l| {
                !l.is_nucleo
                    && l.ltype == LinkType::Real
                    && l.arity() >= 2
                    && !self.nucleo().is_auto_reflexive_link(l.id)
                    && !is_auxiliary_meta_link(&l.name)
                    && (rel_filter.is_empty() || rel_filter.contains(&l.name))
            })
            .collect();
        candidate_real_links.sort_by(|a, b| a.name.cmp(&b.name));

        for ldef in candidate_real_links {
            let Some((r_idx, c_idx)) = find_row_col_slots(self, ldef, row_cid, col_cid) else {
                continue;
            };
            let fids = self.facts_of_link(ldef.id);
            for fid in fids {
                let Some(fact) = self.fact(fid) else {
                    continue;
                };
                if fact.is_nucleo || fact.is_event {
                    continue;
                }
                let from_oid = fact.args[r_idx];
                let to_oid = fact.args[c_idx];
                if !row_set.contains(&from_oid.get()) || !col_set.contains(&to_oid.get()) {
                    continue;
                }

                let meta = extract_aspect_metadata(self, ldef, &fact.args, r_idx, c_idx);
                let mut sources = Vec::new();
                if let Some(pair_anchors) = anchors_by_pair.get(&(from_oid.get(), to_oid.get())) {
                    sources.extend(pair_anchors.iter().cloned());
                }
                if let Some(node_anchors) = anchors_by_node.get(&from_oid.get()) {
                    for a in node_anchors {
                        if !sources.contains(a) {
                            sources.push(a.clone());
                        }
                    }
                }
                let (aux_author, aux_reviewer) = reviews_by_pair
                    .get(&(from_oid.get(), to_oid.get()))
                    .cloned()
                    .unwrap_or((None, None));

                let default_status = infer_default_status(&ldef.name, !sources.is_empty());
                let status = meta.status.unwrap_or(default_status);
                let conf = self
                    .evaluate_fact_confidence(fid, None)
                    .map(|c| c.score)
                    .unwrap_or(1.0);

                let edge = MatrixGraphEdge {
                    id: format!("fact:{}", fid.get()),
                    fact_id: Some(fid.get()),
                    from_id: from_oid.get(),
                    from_label: self.display_object(from_oid),
                    to_id: to_oid.get(),
                    to_label: self.display_object(to_oid),
                    relation: ldef.name.clone(),
                    action: meta.action.unwrap_or_else(|| ldef.name.clone()),
                    kind: EdgeKind::Direct,
                    status,
                    scope_edition: meta.edition,
                    scope_version: meta.version,
                    role: meta.role,
                    condition: meta.condition,
                    author: meta.author.or(aux_author),
                    reviewer: meta.reviewer.or(aux_reviewer),
                    via: Vec::new(),
                    via_edges: Vec::new(),
                    sources,
                    observation: meta.observation,
                    confidence: conf,
                    position: 0,
                    path_warnings: Vec::new(),
                };
                direct_index.insert(fid.get(), edge.clone());
                raw_edges.push(edge);
            }
        }

        // 2. Derived VIRT associations (transitive paths with full DerivationNode trace!).
        if filter.include_derived {
            let mut candidate_virt_links: Vec<_> = self
                .links()
                .filter(|l| {
                    !l.is_nucleo
                        && l.ltype == LinkType::Virt
                        && l.arity() >= 2
                        && (rel_filter.is_empty() || rel_filter.contains(&l.name))
                })
                .collect();
            candidate_virt_links.sort_by(|a, b| a.name.cmp(&b.name));

            for ldef in candidate_virt_links {
                let Some((r_idx, c_idx)) = find_row_col_slots(self, ldef, row_cid, col_cid) else {
                    continue;
                };
                let mut q_args = Vec::with_capacity(ldef.arity());
                for idx in 0..ldef.arity() {
                    if idx == r_idx {
                        q_args.push(QueryArg::Var("__R".to_string()));
                    } else if idx == c_idx {
                        q_args.push(QueryArg::Var("__C".to_string()));
                    } else {
                        q_args.push(QueryArg::Var(format!("__A{idx}")));
                    }
                }
                let qres = match self.query(
                    &ldef.name,
                    &q_args,
                    QueryOptions {
                        allow_open_scan: true,
                        record_trace: true,
                        max_depth: 32,
                        max_steps: 25_000,
                    },
                ) {
                    Ok(r) => r,
                    Err(e) => {
                        warnings.push(format!("VIRT '{}' skipped: {e}", ldef.name));
                        continue;
                    }
                };

                let mut seen_derived: HashSet<(u64, u64, String, Vec<String>)> = HashSet::new();
                let mut derived_seq = 0usize;

                for row in &qres.rows {
                    let Some(&from_oid) = row.object_ids.get("__R") else {
                        continue;
                    };
                    let Some(&to_oid) = row.object_ids.get("__C") else {
                        continue;
                    };
                    if !row_set.contains(&from_oid.get()) || !col_set.contains(&to_oid.get()) {
                        continue;
                    }

                    let mut via_fids: Vec<FactId> = Vec::new();
                    if let Some(ref trace) = row.trace {
                        collect_trace_real_facts(trace, &mut via_fids);
                    }
                    // Recursive VR associations use fixpoint tabling whose trace is flat (`children: []`);
                    // reconstruct the exact shortest direct-fact hop chain across the VR's REAL body predicates!
                    if via_fids.is_empty() {
                        via_fids = reconstruct_via_path_for_tabled_virt(
                            self,
                            ldef.id,
                            from_oid.get(),
                            to_oid.get(),
                        );
                    }
                    let via_edges: Vec<String> = via_fids
                        .iter()
                        .map(|f| format!("fact:{}", f.get()))
                        .collect();

                    let mut via_nodes: Vec<String> = Vec::new();
                    let mut via_node_ids: Vec<u64> = Vec::new();
                    for &vfid in &via_fids {
                        if let Some(frec) = self.fact(vfid) {
                            for &arg_oid in &frec.args {
                                if self.object(arg_oid).is_some_and(|o| o.value.is_none()) {
                                    let aid = arg_oid.get();
                                    if aid != from_oid.get()
                                        && aid != to_oid.get()
                                        && !via_node_ids.contains(&aid)
                                    {
                                        via_node_ids.push(aid);
                                        via_nodes.push(self.display_object(arg_oid));
                                    }
                                }
                            }
                        }
                    }

                    if !seen_derived.insert((
                        from_oid.get(),
                        to_oid.get(),
                        ldef.name.clone(),
                        via_edges.clone(),
                    )) {
                        continue;
                    }
                    derived_seq += 1;

                    // Check continuity, role, version, and epistemic status propagation across `via_fids`!
                    let (
                        derived_status,
                        derived_conf,
                        path_warnings,
                        inherited_role,
                        inherited_ver,
                        inherited_ed,
                    ) = aggregate_derived_path(
                        self,
                        from_oid.get(),
                        to_oid.get(),
                        &via_fids,
                        &direct_index,
                    );

                    let action = if via_nodes.is_empty() {
                        format!("{} (derived)", ldef.name)
                    } else {
                        format!("{} via {}", ldef.name, via_nodes.join(" → "))
                    };

                    raw_edges.push(MatrixGraphEdge {
                        id: format!(
                            "derived:{}:{}:{}:{}",
                            ldef.name,
                            from_oid.get(),
                            to_oid.get(),
                            derived_seq
                        ),
                        fact_id: None,
                        from_id: from_oid.get(),
                        from_label: self.display_object(from_oid),
                        to_id: to_oid.get(),
                        to_label: self.display_object(to_oid),
                        relation: ldef.name.clone(),
                        action,
                        kind: EdgeKind::Derived,
                        status: derived_status,
                        scope_edition: inherited_ed,
                        scope_version: inherited_ver,
                        role: inherited_role,
                        condition: None,
                        author: None,
                        reviewer: None,
                        via: via_nodes,
                        via_edges,
                        sources: Vec::new(),
                        observation: None,
                        confidence: derived_conf,
                        position: 0,
                        path_warnings,
                    });
                }
            }
        }

        // 3. Apply slice filters (role, edition, version, status) and assign deterministic positions.
        let mut filtered: Vec<MatrixGraphEdge> = raw_edges
            .into_iter()
            .filter(|e| {
                if let Some(ref r) = filter.role {
                    if e.role
                        .as_deref()
                        .map(|er| !er.eq_ignore_ascii_case(r))
                        .unwrap_or(true)
                    {
                        return false;
                    }
                }
                if let Some(ref ed) = filter.edition {
                    if e.scope_edition
                        .as_deref()
                        .map(|ee| !ee.eq_ignore_ascii_case(ed))
                        .unwrap_or(true)
                    {
                        return false;
                    }
                }
                if let Some(ref ver) = filter.version {
                    if e.scope_version
                        .as_deref()
                        .map(|ev| !ev.eq_ignore_ascii_case(ver))
                        .unwrap_or(true)
                    {
                        return false;
                    }
                }
                if let Some(st) = filter.status {
                    if e.status != st {
                        return false;
                    }
                }
                true
            })
            .collect();

        filtered.sort_by(|a, b| {
            a.from_label
                .cmp(&b.from_label)
                .then(a.to_label.cmp(&b.to_label))
                .then(a.kind.as_str().cmp(b.kind.as_str()))
                .then(a.relation.cmp(&b.relation))
                .then(a.id.cmp(&b.id))
        });
        for (idx, edge) in filtered.iter_mut().enumerate() {
            edge.position = idx;
        }

        // Optionally hide isolated axes to handle large sparse graphs cleanly.
        let (rows, cols) = if filter.hide_empty_axes {
            let active_rows: HashSet<u64> = filtered.iter().map(|e| e.from_id).collect();
            let active_cols: HashSet<u64> = filtered.iter().map(|e| e.to_id).collect();
            (
                all_rows
                    .into_iter()
                    .filter(|r| active_rows.contains(&r.object_id))
                    .collect(),
                all_cols
                    .into_iter()
                    .filter(|c| active_cols.contains(&c.object_id))
                    .collect(),
            )
        } else {
            (all_rows, all_cols)
        };

        let cells = edges_to_cells(&filtered);
        let denominator = compute_denominator(&filtered, rows.len().saturating_mul(cols.len()));
        let title = filter
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{} × {}", filter.row_class, filter.col_class));

        Ok(MatrixGraphProjection {
            title,
            row_class: filter.row_class.clone(),
            col_class: filter.col_class.clone(),
            rows,
            cols,
            cells,
            edges: filtered,
            empty_meaning: "В выбранном срезе связь не записана (не означает запрет или ошибку)"
                .to_string(),
            denominator,
            warnings,
        })
    }

    /// Runs the 5-point Graph-Matrix verification gate over `proj`:
    /// 1) lossless `edges_to_cells <-> cells_to_edges` round-trip,
    /// 2) scoped ID uniqueness,
    /// 3) unique `(file, anchor, version)` source bindings,
    /// 4) `Derived` path continuity & role/version compatibility,
    /// 5) independent reviewer invariant (`author != reviewer` on `HumanVerified` cards).
    pub fn verify_matrix_graph(&self, proj: &MatrixGraphProjection) -> MatrixVerifyReport {
        let mut errors = Vec::new();
        let mut warnings = proj.warnings.clone();

        // 1 & 2. Reversibility + unique IDs
        let rebuilt = cells_to_edges(&proj.cells);
        let (reversible_ok, unique_ids_ok) = match rebuilt {
            Ok(restored) => {
                let exact = restored == proj.edges;
                if !exact {
                    errors.push(
                        "cells_to_edges(edges_to_cells(edges)) did not reproduce identical edge list"
                            .to_string(),
                    );
                }
                (exact, true)
            }
            Err(e) => {
                let msg = e.to_string();
                let dup = msg.contains("duplicate edge id");
                errors.push(msg);
                (false, !dup)
            }
        };

        // 3. Unique (file, anchor, version) per distinct target edge
        let mut anchor_owners: HashMap<(String, String, String), String> = HashMap::new();
        let mut unique_anchors_ok = true;
        let mut checked_anchors = 0usize;
        for edge in &proj.edges {
            for src in &edge.sources {
                checked_anchors += 1;
                let key = (src.file.clone(), src.anchor.clone(), src.version.clone());
                if let Some(prev_edge) = anchor_owners.get(&key) {
                    if prev_edge != &edge.id {
                        unique_anchors_ok = false;
                        warnings.push(format!(
                            "Anchor '{}:{}' (v{}) is shared by '{}' and '{}' — verify specificity",
                            src.file, src.anchor, src.version, prev_edge, edge.id
                        ));
                    }
                } else {
                    anchor_owners.insert(key, edge.id.clone());
                }
            }
        }

        // 4. Derived path compatibility
        let mut paths_compatible_ok = true;
        for edge in &proj.edges {
            if edge.kind == EdgeKind::Derived {
                if edge.via_edges.is_empty() {
                    warnings.push(format!(
                        "Derived edge '{}' has no traced direct via_edges",
                        edge.id
                    ));
                }
                for pw in &edge.path_warnings {
                    paths_compatible_ok = false;
                    warnings.push(format!("Path '{}': {pw}", edge.id));
                }
            }
        }

        // 5. Independent reviewer rule (author != reviewer for HumanVerified)
        let mut independent_review_ok = true;
        for edge in &proj.edges {
            if edge.status == EpistemicStatus::HumanVerified {
                if let (Some(ref a), Some(ref r)) = (&edge.author, &edge.reviewer) {
                    if a.trim().eq_ignore_ascii_case(r.trim()) {
                        independent_review_ok = false;
                        errors.push(format!(
                            "Independent reviewer violation on '{}': author '{}' == reviewer '{}'",
                            edge.id, a, r
                        ));
                    }
                }
            }
        }

        let all_ok = reversible_ok
            && unique_ids_ok
            && paths_compatible_ok
            && independent_review_ok
            && errors.is_empty();

        MatrixVerifyReport {
            reversible_ok,
            unique_ids_ok,
            unique_anchors_ok,
            paths_compatible_ok,
            independent_review_ok,
            all_ok,
            checked_edges: proj.edges.len(),
            checked_anchors,
            errors,
            warnings,
        }
    }

    /// Computes reverse impact when a source code file or document quote anchor changes,
    /// tracing affected direct edges and transitive `Derived` paths. When `mark_stale == true`,
    /// updates affected `Status` aspect values to `"needs_reverification"` transactionally.
    /// Matches `file` / `anchor` as case-insensitive substrings ([`AnchorMatch::Substring`]).
    pub fn analyze_anchor_impact(
        &mut self,
        filter: &MatrixGraphFilter,
        file: &str,
        anchor: Option<&str>,
        new_hash: Option<&str>,
        mark_stale: bool,
    ) -> AbrialResult<AnchorImpactReport> {
        self.analyze_anchor_impact_with(
            filter,
            file,
            anchor,
            new_hash,
            mark_stale,
            AnchorMatch::Substring,
        )
    }

    /// Pilot Stage 0: [`Network::analyze_anchor_impact`] with an explicit matching mode;
    /// [`AnchorMatch::Exact`] keeps `line-1` from hitting `line-12`.
    pub fn analyze_anchor_impact_with(
        &mut self,
        filter: &MatrixGraphFilter,
        file: &str,
        anchor: Option<&str>,
        new_hash: Option<&str>,
        mark_stale: bool,
        mode: AnchorMatch,
    ) -> AbrialResult<AnchorImpactReport> {
        let proj = self.project_matrix_graph(filter)?;
        let file_needle = file.trim().to_ascii_lowercase();
        let anchor_needle = anchor
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let file_exact = file.trim().to_string();
        let anchor_exact = anchor
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let file_hits = |candidate: &str| match mode {
            AnchorMatch::Substring => candidate.to_ascii_lowercase().contains(&file_needle),
            AnchorMatch::Exact => candidate.trim() == file_exact,
        };
        let anchor_hits = |candidate: &str| match mode {
            AnchorMatch::Substring => anchor_needle
                .as_ref()
                .is_none_or(|an| candidate.to_ascii_lowercase().contains(an)),
            AnchorMatch::Exact => anchor_exact
                .as_ref()
                .is_none_or(|an| candidate.trim() == an),
        };

        let mut affected_direct_set: BTreeSet<String> = BTreeSet::new();
        let mut affected_fact_ids: BTreeSet<u64> = BTreeSet::new();
        let mut affected_nodes: BTreeSet<String> = BTreeSet::new();

        for edge in &proj.edges {
            if edge.kind != EdgeKind::Direct {
                continue;
            }
            let hit = edge
                .sources
                .iter()
                .any(|s| file_hits(&s.file) && anchor_hits(&s.anchor));
            if hit {
                affected_direct_set.insert(edge.id.clone());
                if let Some(fid) = edge.fact_id {
                    affected_fact_ids.insert(fid);
                }
                affected_nodes.insert(edge.from_label.clone());
                affected_nodes.insert(edge.to_label.clone());
            }
        }

        // Propagate impact to any Derived edge whose `via_edges` contains an affected direct edge!
        let mut affected_derived_ids: Vec<String> = Vec::new();
        for edge in &proj.edges {
            if edge.kind == EdgeKind::Derived
                && edge
                    .via_edges
                    .iter()
                    .any(|ve| affected_direct_set.contains(ve))
            {
                affected_derived_ids.push(edge.id.clone());
                affected_nodes.insert(edge.from_label.clone());
                affected_nodes.insert(edge.to_label.clone());
            }
        }

        let mut marked_stale_count = 0usize;
        if mark_stale {
            let fids_to_mark: Vec<u64> = affected_fact_ids.iter().copied().collect();
            for fid_raw in fids_to_mark {
                let Some(fid) = FactId::new(fid_raw) else {
                    continue;
                };
                let Some(fact) = self.fact(fid).cloned() else {
                    continue;
                };
                let Some(ldef) = self.link_def(fact.link_id).cloned() else {
                    continue;
                };
                // Update explicit `Status`/`State`/`Verdict` [STR] aspect value in-place.
                for (idx, asp) in ldef.aspects.iter().enumerate() {
                    let aname = asp.name.to_ascii_lowercase();
                    if matches!(aname.as_str(), "status" | "state" | "verdict") {
                        if let Some(&val_oid) = fact.args.get(idx) {
                            if self
                                .object(val_oid)
                                .and_then(|o| o.value.as_ref())
                                .is_some()
                            {
                                self.set_object_value(
                                    val_oid,
                                    Value::Str("needs_reverification".to_string()),
                                )?;
                                marked_stale_count += 1;
                            }
                        }
                    }
                }
            }

            // Optionally update matching SourceAnchor hash slots if `new_hash` is provided.
            if let Some(nh) = new_hash.filter(|s| !s.trim().is_empty()) {
                let mut hash_oids_to_update: Vec<ObjectId> = Vec::new();
                for ldef in self.links() {
                    // Pilot Stage 0: every `*Anchor` link carries hashes, not only `SourceAnchor`.
                    if ldef.is_nucleo
                        || ldef.ltype != LinkType::Real
                        || !is_anchor_link_name(&ldef.name)
                    {
                        continue;
                    }
                    let file_slot = find_slot_by_names(ldef, &["file", "path", "doc"]);
                    let anc_slot = find_slot_by_names(ldef, &["anchor", "quote", "fragment"]);
                    let hash_slot = find_slot_by_names(ldef, &["hash", "content_hash", "sha256"]);
                    let (Some(fs), Some(hs)) = (file_slot, hash_slot) else {
                        continue;
                    };
                    for fid in self.facts_of_link(ldef.id) {
                        if let Some(f) = self.fact(fid) {
                            let ftxt = self.value_or_display(f.args[fs]);
                            let atxt = anc_slot
                                .map(|i| self.value_or_display(f.args[i]))
                                .unwrap_or_default();
                            let f_ok = file_hits(&ftxt);
                            let a_ok = anchor_hits(&atxt);
                            if f_ok && a_ok {
                                hash_oids_to_update.push(f.args[hs]);
                            }
                        }
                    }
                }
                for hoid in hash_oids_to_update {
                    let _ = self.set_object_value(hoid, Value::Str(nh.to_string()));
                }
            }
        }

        Ok(AnchorImpactReport {
            file: file.to_string(),
            anchor: anchor.map(String::from),
            new_hash: new_hash.map(String::from),
            affected_direct_ids: affected_direct_set.into_iter().collect(),
            affected_derived_ids,
            affected_fact_ids: affected_fact_ids.into_iter().collect(),
            affected_nodes: affected_nodes.into_iter().collect(),
            marked_stale_count,
        })
    }

    /// Pilot Stage 0: drift check for one source file. `current` maps anchor → hash as computed by the
    /// client from the current document (only hashes travel). Stored hashes come from the `Hash` slot of
    /// every `*Anchor` fact whose `File` equals `file` exactly. Each changed anchor runs an exact-match
    /// impact analysis in the given projection:
    /// - no dependent edge found → the anchor is reported in `unlinked` and nothing changes for it;
    /// - `mark_stale == true` → dependent `Status` values become `"needs_reverification"`;
    /// - `update_hashes == true` (with `mark_stale`) → the stored hashes are replaced by the reported
    ///   ones ("re-baseline", meant for a human after re-verification) and listed in `rebaselined`.
    ///
    /// Marking only downgrades evidence; re-baselining makes later checks report "unchanged", which is
    /// why the server treats it as a separate, privileged operation.
    pub fn check_anchor_drift(
        &mut self,
        filter: &MatrixGraphFilter,
        file: &str,
        current: &BTreeMap<String, String>,
        mark_stale: bool,
        update_hashes: bool,
    ) -> AbrialResult<AnchorDriftReport> {
        let file_key = file.trim().to_string();
        if file_key.is_empty() {
            return Err(AbrialError::Schema(
                "drift check needs a non-empty file".to_string(),
            ));
        }
        // An empty anchor would match every anchor of the file in exact mode.
        if current.keys().any(|k| k.trim().is_empty()) {
            return Err(AbrialError::Schema(
                "drift check: anchor names must not be empty".to_string(),
            ));
        }

        // 1. Stored `anchor -> [hash]` for this file across all anchor links.
        let mut stored: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for ldef in self.links() {
            if ldef.is_nucleo || ldef.ltype != LinkType::Real || !is_anchor_link_name(&ldef.name) {
                continue;
            }
            let file_slot = find_slot_by_names(ldef, &["file", "path", "doc"]);
            let anc_slot = find_slot_by_names(ldef, &["anchor", "quote", "fragment"]);
            let hash_slot = find_slot_by_names(ldef, &["hash", "content_hash", "sha256"]);
            let (Some(fs), Some(asl), Some(hs)) = (file_slot, anc_slot, hash_slot) else {
                continue;
            };
            for fid in self.facts_of_link(ldef.id) {
                let Some(f) = self.fact(fid) else { continue };
                if self.value_or_display(f.args[fs]).trim() != file_key {
                    continue;
                }
                stored
                    .entry(self.value_or_display(f.args[asl]).trim().to_string())
                    .or_default()
                    .push(self.value_or_display(f.args[hs]).trim().to_string());
            }
        }

        // 2. Compare with the reported hashes.
        let mut unchanged = Vec::new();
        let mut changed = Vec::new();
        let mut unknown_in_kb = Vec::new();
        for (anchor, current_hash) in current {
            let key = anchor.trim();
            match stored.get(key) {
                None => unknown_in_kb.push(key.to_string()),
                Some(hashes) => {
                    match hashes
                        .iter()
                        .find(|h| !anchor_hashes_equal(h, current_hash))
                    {
                        None => unchanged.push(key.to_string()),
                        Some(old) => changed.push(AnchorDriftItem {
                            anchor: key.to_string(),
                            stored_hash: old.clone(),
                            current_hash: current_hash.trim().to_string(),
                        }),
                    }
                }
            }
        }
        let reported: BTreeSet<&str> = current.keys().map(|k| k.trim()).collect();
        let missing_in_request: Vec<String> = stored
            .keys()
            .filter(|k| !reported.contains(k.as_str()))
            .cloned()
            .collect();

        // 3. Exact-match impact for every changed anchor. A read-only pass first finds the dependent
        // edges; an anchor without dependents in this projection is never marked or re-baselined, so a
        // wrong (or deliberately narrow) projection cannot silently swallow a drift.
        let mut direct: BTreeSet<String> = BTreeSet::new();
        let mut derived: BTreeSet<String> = BTreeSet::new();
        let mut fact_ids: BTreeSet<u64> = BTreeSet::new();
        let mut marked_stale_count = 0usize;
        let mut unlinked = Vec::new();
        let mut rebaselined = Vec::new();
        for item in &changed {
            let probe = self.analyze_anchor_impact_with(
                filter,
                &file_key,
                Some(&item.anchor),
                None,
                false,
                AnchorMatch::Exact,
            )?;
            if probe.affected_direct_ids.is_empty() {
                unlinked.push(item.anchor.clone());
                continue;
            }
            let rep = if mark_stale {
                let new_hash = update_hashes.then_some(item.current_hash.as_str());
                let rep = self.analyze_anchor_impact_with(
                    filter,
                    &file_key,
                    Some(&item.anchor),
                    new_hash,
                    true,
                    AnchorMatch::Exact,
                )?;
                if new_hash.is_some() {
                    rebaselined.push(item.anchor.clone());
                }
                rep
            } else {
                probe
            };
            direct.extend(rep.affected_direct_ids);
            derived.extend(rep.affected_derived_ids);
            fact_ids.extend(rep.affected_fact_ids);
            marked_stale_count += rep.marked_stale_count;
        }

        Ok(AnchorDriftReport {
            file: file_key,
            checked: current.len(),
            unchanged,
            changed,
            unknown_in_kb,
            missing_in_request,
            affected_direct_ids: direct.into_iter().collect(),
            affected_derived_ids: derived.into_iter().collect(),
            affected_fact_ids: fact_ids.into_iter().collect(),
            marked_stale_count,
            unlinked,
            rebaselined,
        })
    }

    fn collect_source_anchors_by_pair(&self) -> HashMap<(u64, u64), Vec<SourceAnchor>> {
        let mut map: HashMap<(u64, u64), Vec<SourceAnchor>> = HashMap::new();
        for ldef in self.links() {
            if ldef.is_nucleo || ldef.ltype != LinkType::Real {
                continue;
            }
            // Pilot Stage 0: any `*Anchor` link (`SourceAnchor`, `SocAnchor`, `LawAnchor`, ...) or
            // `Citation`; the historic names `sourceanchor` / `edgeanchor` / `citation` stay covered.
            if !is_anchor_link_name(&ldef.name) {
                continue;
            }
            // Named `From`/`Mat`/... and `To`/`Norm`/... entity slots, else the first two entity slots
            // (`SocAnchor(Case, Crit, ...)`, `LawAnchor(Matter, Clause, ...)`).
            let pair_slots = anchor_pair_slots(self, ldef);
            let from_slot = pair_slots.map(|(f, _)| f);
            let to_slot = pair_slots.map(|(_, t)| t);
            let file_slot = find_slot_by_names(ldef, &["file", "path", "doc"]);
            let anc_slot = find_slot_by_names(ldef, &["anchor", "quote", "fragment"]);
            let ver_slot = find_slot_by_names(ldef, &["version", "ver"]);
            let hash_slot = find_slot_by_names(ldef, &["hash", "content_hash", "sha256"]);
            let note_slot = find_slot_by_names(ldef, &["note", "obs", "observation"]);

            let (Some(fr), Some(to), Some(fs), Some(aslot)) =
                (from_slot, to_slot, file_slot, anc_slot)
            else {
                continue;
            };
            for fid in self.facts_of_link(ldef.id) {
                let Some(f) = self.fact(fid) else { continue };
                let anchor = SourceAnchor {
                    file: self.value_or_display(f.args[fs]),
                    anchor: self.value_or_display(f.args[aslot]),
                    version: ver_slot
                        .map(|i| self.value_or_display(f.args[i]))
                        .unwrap_or_else(|| "v1".to_string()),
                    content_hash: hash_slot.map(|i| self.value_or_display(f.args[i])),
                    note: note_slot.map(|i| self.value_or_display(f.args[i])),
                };
                map.entry((f.args[fr].get(), f.args[to].get()))
                    .or_default()
                    .push(anchor);
            }
        }
        map
    }

    fn collect_source_anchors_by_node(&self) -> HashMap<u64, Vec<SourceAnchor>> {
        let mut map: HashMap<u64, Vec<SourceAnchor>> = HashMap::new();
        for ldef in self.links() {
            if ldef.is_nucleo || ldef.ltype != LinkType::Real {
                continue;
            }
            // Pilot Stage 0: any `*Anchor` link (historically only `NodeAnchor` / `SourceAnchor`).
            if !ldef.name.to_ascii_lowercase().ends_with("anchor") {
                continue;
            }
            // Only match single-entity anchors (no second entity slot); a string `Target:[STR]`
            // such as in `MsCodeAnchor(Svc, Target, ...)` does not make it a pair anchor.
            if anchor_pair_slots(self, ldef).is_some() {
                continue;
            }
            let node_slot = find_slot_by_names(ldef, &["node", "item", "obj", "mat", "material"])
                .filter(|i| entity_slots(self, ldef).contains(i))
                .or_else(|| match entity_slots(self, ldef).as_slice() {
                    [only] => Some(*only),
                    _ => None,
                });
            let file_slot = find_slot_by_names(ldef, &["file", "path", "doc"]);
            let anc_slot = find_slot_by_names(ldef, &["anchor", "quote", "fragment"]);
            let ver_slot = find_slot_by_names(ldef, &["version", "ver"]);
            let hash_slot = find_slot_by_names(ldef, &["hash", "content_hash", "sha256"]);
            let (Some(ns), Some(fs), Some(aslot)) = (node_slot, file_slot, anc_slot) else {
                continue;
            };
            for fid in self.facts_of_link(ldef.id) {
                let Some(f) = self.fact(fid) else { continue };
                let anchor = SourceAnchor {
                    file: self.value_or_display(f.args[fs]),
                    anchor: self.value_or_display(f.args[aslot]),
                    version: ver_slot
                        .map(|i| self.value_or_display(f.args[i]))
                        .unwrap_or_else(|| "v1".to_string()),
                    content_hash: hash_slot.map(|i| self.value_or_display(f.args[i])),
                    note: None,
                };
                map.entry(f.args[ns].get()).or_default().push(anchor);
            }
        }
        map
    }

    fn collect_reviews_by_pair(&self) -> HashMap<(u64, u64), (Option<String>, Option<String>)> {
        let mut map: HashMap<(u64, u64), (Option<String>, Option<String>)> = HashMap::new();
        for ldef in self.links() {
            if ldef.is_nucleo || ldef.ltype != LinkType::Real {
                continue;
            }
            if !matches!(
                ldef.name.to_ascii_lowercase().as_str(),
                "edgereview" | "specsignoff" | "reviewrecord"
            ) {
                continue;
            }
            let from_slot = find_slot_by_names(ldef, &["from", "src", "mat", "material"]);
            let to_slot = find_slot_by_names(ldef, &["to", "dst", "norm"]);
            let author_slot = find_slot_by_names(ldef, &["author", "creator"]);
            let rev_slot = find_slot_by_names(ldef, &["reviewer", "checker", "guardian"]);
            let (Some(fr), Some(to)) = (from_slot, to_slot) else {
                continue;
            };
            for fid in self.facts_of_link(ldef.id) {
                let Some(f) = self.fact(fid) else { continue };
                let a = author_slot.map(|i| self.value_or_display(f.args[i]));
                let r = rev_slot.map(|i| self.value_or_display(f.args[i]));
                map.insert((f.args[fr].get(), f.args[to].get()), (a, r));
            }
        }
        map
    }

    fn value_or_display(&self, oid: ObjectId) -> String {
        if let Some(obj) = self.object(oid) {
            if let Some(ref val) = obj.value {
                return match val {
                    Value::Str(s) => s.clone(),
                    Value::Int(i) => i.to_string(),
                    Value::Num(n) => format!("{n}"),
                };
            }
        }
        self.display_object(oid)
    }
}

/// Pairwise comparison between two Graph-Matrix projections (e.g. Old vs New branch or Time A vs Time B).
pub fn compare_matrix_graphs(
    left_label: &str,
    left: &MatrixGraphProjection,
    right_label: &str,
    right: &MatrixGraphProjection,
) -> PairwiseCompareReport {
    // Key edges semantically by `(from_label, to_label, relation, kind)` so cross-branch ObjectIds match!
    let index_edges = |proj: &MatrixGraphProjection| {
        let mut m: BTreeMap<(String, String, String, &'static str), MatrixGraphEdge> =
            BTreeMap::new();
        for e in &proj.edges {
            m.insert(
                (
                    e.from_label.clone(),
                    e.to_label.clone(),
                    e.relation.clone(),
                    e.kind.as_str(),
                ),
                e.clone(),
            );
        }
        m
    };

    let left_map = index_edges(left);
    let right_map = index_edges(right);
    let mut keys: BTreeSet<(String, String, String, &'static str)> = BTreeSet::new();
    keys.extend(left_map.keys().cloned());
    keys.extend(right_map.keys().cloned());

    let mut diffs = Vec::new();
    let mut match_count = 0usize;
    let mut improved_count = 0usize;
    let mut regression_count = 0usize;
    let mut both_diverged_count = 0usize;
    let mut unmeasured_count = 0usize;
    let mut only_left_count = 0usize;
    let mut only_right_count = 0usize;

    for key in keys {
        let (from_label, to_label, relation, kind_s) = key.clone();
        let l = left_map.get(&key);
        let r = right_map.get(&key);
        let (verdict, detail) = match (l, r) {
            (Some(le), Some(re)) => {
                if !le.status.is_measured() && !re.status.is_measured() {
                    unmeasured_count += 1;
                    (
                        PairwiseVerdict::Unmeasured,
                        format!(
                            "Both versions unmeasured ({} vs {})",
                            le.status.as_str(),
                            re.status.as_str()
                        ),
                    )
                } else if le.status.is_positive_verified() && re.status.is_positive_verified() {
                    match_count += 1;
                    (
                        PairwiseVerdict::Match,
                        format!(
                            "Both versions satisfy expectation ({} -> {})",
                            le.status.as_str(),
                            re.status.as_str()
                        ),
                    )
                } else if !le.status.is_positive_verified() && re.status.is_positive_verified() {
                    improved_count += 1;
                    (
                        PairwiseVerdict::Improved,
                        format!(
                            "Improved in {right_label}: {} -> {}",
                            le.status.as_str(),
                            re.status.as_str()
                        ),
                    )
                } else if le.status.is_positive_verified() && !re.status.is_positive_verified() {
                    regression_count += 1;
                    (
                        PairwiseVerdict::Regression,
                        format!(
                            "Regression in {right_label}: {} -> {}",
                            le.status.as_str(),
                            re.status.as_str()
                        ),
                    )
                } else {
                    both_diverged_count += 1;
                    (
                        PairwiseVerdict::BothDiverged,
                        format!(
                            "Both versions diverged/failed ({} vs {})",
                            le.status.as_str(),
                            re.status.as_str()
                        ),
                    )
                }
            }
            (Some(le), None) => {
                only_left_count += 1;
                (
                    PairwiseVerdict::OnlyLeft,
                    format!(
                        "Present only in {left_label} (status: {})",
                        le.status.as_str()
                    ),
                )
            }
            (None, Some(re)) => {
                only_right_count += 1;
                (
                    PairwiseVerdict::OnlyRight,
                    format!("New in {right_label} (status: {})", re.status.as_str()),
                )
            }
            (None, None) => continue,
        };

        diffs.push(PairwiseCellDiff {
            cell_key: format!("{from_label}->{to_label}:{relation}:{kind_s}"),
            from_label,
            to_label,
            relation,
            left_status: l.map(|e| e.status.as_str().to_string()),
            right_status: r.map(|e| e.status.as_str().to_string()),
            left_observation: l.and_then(|e| e.observation.clone()),
            right_observation: r.and_then(|e| e.observation.clone()),
            verdict,
            detail,
        });
    }

    PairwiseCompareReport {
        left_label: left_label.to_string(),
        right_label: right_label.to_string(),
        row_class: left.row_class.clone(),
        col_class: left.col_class.clone(),
        left_denominator: left.denominator.clone(),
        right_denominator: right.denominator.clone(),
        match_count,
        improved_count,
        regression_count,
        both_diverged_count,
        unmeasured_count,
        only_left_count,
        only_right_count,
        diffs,
    }
}

// =============================================================================
// Internal helpers
// =============================================================================

fn is_auxiliary_meta_link(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "sourceanchor"
            | "edgeanchor"
            | "nodeanchor"
            | "edgereview"
            | "specsignoff"
            | "reviewrecord"
    )
        // Pilot Stage 0: every `*Anchor` link is evidence metadata, not a matrix edge of its own
        // (before, `SocAnchor` / `LawAnchor` / ... facts were projected as extra edges).
        || name.to_ascii_lowercase().ends_with("anchor")
}

/// Pilot Stage 0: a REAL link is a source-anchor link when its name ends with `Anchor`
/// (`SourceAnchor`, `SocAnchor`, `LawAnchor`, `NormAnchor`, ...) or equals `Citation`.
fn is_anchor_link_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.ends_with("anchor") || low == "citation"
}

/// Pilot Stage 0: positions of entity slots of a link, i.e. slots whose domain is a user class
/// rather than a scalar `STR` / `INT` / `NUM`.
fn entity_slots(net: &Network, ldef: &crate::schema::LinkDef) -> Vec<usize> {
    let n = net.nucleo();
    ldef.aspects
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            let d = a.form.domain_class;
            d != n.str_cls && d != n.int && d != n.num
        })
        .map(|(i, _)| i)
        .collect()
}

/// Pilot Stage 0: `(from, to)` entity slots of a pair anchor — named `From`/`Mat`/... and
/// `To`/`Norm`/... slots when they hold entities, otherwise the first two entity slots in
/// declaration order. `None` for single-entity (node) anchors.
fn anchor_pair_slots(net: &Network, ldef: &crate::schema::LinkDef) -> Option<(usize, usize)> {
    let ents = entity_slots(net, ldef);
    let named_from = find_slot_by_names(ldef, &["from", "src", "source", "mat", "material"])
        .filter(|i| ents.contains(i));
    let named_to =
        find_slot_by_names(ldef, &["to", "dst", "target", "norm"]).filter(|i| ents.contains(i));
    let from = named_from.or_else(|| ents.iter().copied().find(|&i| Some(i) != named_to))?;
    let to = named_to.or_else(|| ents.iter().copied().find(|&i| i != from))?;
    (from != to).then_some((from, to))
}

/// Pilot Stage 0: compares two content hashes ignoring case, whitespace and a `sha256:` prefix.
fn anchor_hashes_equal(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> &str {
        let t = s.trim();
        // `get(..7)` is `None` when byte 7 is not a char boundary, so slicing stays panic-free.
        match t.get(..7) {
            Some(prefix) if prefix.eq_ignore_ascii_case("sha256:") => t[7..].trim(),
            _ => t,
        }
    }
    norm(a).eq_ignore_ascii_case(norm(b))
}

fn find_slot_by_names(ldef: &crate::schema::LinkDef, names: &[&str]) -> Option<usize> {
    ldef.aspects.iter().position(|a| {
        let low = a.name.to_ascii_lowercase();
        names.iter().any(|n| low == *n)
    })
}

fn find_row_col_slots(
    net: &Network,
    ldef: &crate::schema::LinkDef,
    row_cid: ObjectId,
    col_cid: ObjectId,
) -> Option<(usize, usize)> {
    let r_idx = ldef
        .aspects
        .iter()
        .position(|a| net.is_subclass_of(row_cid, a.form.domain_class))?;
    let c_idx = ldef
        .aspects
        .iter()
        .enumerate()
        .position(|(i, a)| i != r_idx && net.is_subclass_of(col_cid, a.form.domain_class))?;
    Some((r_idx, c_idx))
}

#[derive(Default)]
struct ExtractedAspectMeta {
    action: Option<String>,
    status: Option<EpistemicStatus>,
    role: Option<String>,
    edition: Option<String>,
    version: Option<String>,
    condition: Option<String>,
    author: Option<String>,
    reviewer: Option<String>,
    observation: Option<String>,
}

fn extract_aspect_metadata(
    net: &Network,
    ldef: &crate::schema::LinkDef,
    args: &[ObjectId],
    r_idx: usize,
    c_idx: usize,
) -> ExtractedAspectMeta {
    let mut out = ExtractedAspectMeta::default();
    for (idx, asp) in ldef.aspects.iter().enumerate() {
        if idx == r_idx || idx == c_idx {
            continue;
        }
        let Some(&oid) = args.get(idx) else { continue };
        let txt = net.value_or_display(oid);
        if txt.trim().is_empty() {
            continue;
        }
        match asp.name.to_ascii_lowercase().as_str() {
            "action" | "label" | "desc" | "description" | "verb" => out.action = Some(txt),
            "status" | "state" | "verdict" => out.status = EpistemicStatus::parse(&txt),
            "role" => out.role = Some(txt),
            "edition" => out.edition = Some(txt),
            "version" | "ver" => out.version = Some(txt),
            "condition" | "cond" | "when" => out.condition = Some(txt),
            "author" | "creator" => out.author = Some(txt),
            "reviewer" | "checker" | "guardian" => out.reviewer = Some(txt),
            "observation" | "obs" | "note" | "quote" | "evidence" | "result" => {
                out.observation = Some(txt);
            }
            _ => {
                if out.observation.is_none() {
                    out.observation = Some(format!("{}={txt}", asp.name));
                }
            }
        }
    }
    out
}

fn infer_default_status(rel_name: &str, has_anchor: bool) -> EpistemicStatus {
    let low = rel_name.to_ascii_lowercase();
    if low.contains("mention") || low.contains("cite") {
        EpistemicStatus::Mentioned
    } else if low.contains("applicable") || low.contains("verified") {
        EpistemicStatus::HumanVerified
    } else if has_anchor {
        EpistemicStatus::Described
    } else {
        EpistemicStatus::Unmeasured
    }
}

fn collect_trace_real_facts(node: &DerivationNode, out: &mut Vec<FactId>) {
    if node.kind == "REAL" {
        if let Some(fid) = node.fact_id {
            if !out.contains(&fid) {
                out.push(fid);
            }
        }
    }
    for ch in &node.children {
        collect_trace_real_facts(ch, out);
    }
}

/// Reconstructs the shortest ordered sequence of `REAL` `FactId`s connecting `start_oid` to
/// `goal_oid` across all `REAL` body predicates referenced by a recursive/tabled `VIRT` association.
fn reconstruct_via_path_for_tabled_virt(
    net: &Network,
    virt_link_id: ObjectId,
    start_oid: u64,
    goal_oid: u64,
) -> Vec<FactId> {
    let Some(assoc) = net.associations.get(&virt_link_id) else {
        return Vec::new();
    };
    let mut body_real_lids: Vec<ObjectId> = Vec::new();
    for clause in &assoc.clauses {
        for atom in &clause.body {
            if let Some(lid) = net.link_id(&atom.rel_name) {
                if net
                    .link_def(lid)
                    .is_some_and(|l| l.ltype == LinkType::Real && l.arity() >= 2)
                    && !body_real_lids.contains(&lid)
                {
                    body_real_lids.push(lid);
                }
            }
        }
    }
    if body_real_lids.is_empty() {
        return Vec::new();
    }

    // Build directed adjacency over non-value entity args of those REAL facts.
    let mut adj: HashMap<u64, Vec<(u64, FactId)>> = HashMap::new();
    for lid in body_real_lids {
        for fid in net.facts_of_link(lid) {
            let Some(f) = net.fact(fid) else { continue };
            let entity_args: Vec<u64> = f
                .args
                .iter()
                .filter(|&&oid| net.object(oid).is_some_and(|o| o.value.is_none()))
                .map(|o| o.get())
                .collect();
            if entity_args.len() >= 2 {
                adj.entry(entity_args[0])
                    .or_default()
                    .push((entity_args[1], fid));
            }
        }
    }

    let mut queue: VecDeque<(u64, Vec<FactId>)> = VecDeque::new();
    let mut visited: HashSet<u64> = HashSet::new();
    queue.push_back((start_oid, Vec::new()));
    visited.insert(start_oid);

    while let Some((curr, path)) = queue.pop_front() {
        if let Some(neighbors) = adj.get(&curr) {
            for &(next, fid) in neighbors {
                let mut next_path = path.clone();
                next_path.push(fid);
                if next == goal_oid {
                    return next_path;
                }
                if visited.insert(next) {
                    queue.push_back((next, next_path));
                }
            }
        }
    }
    Vec::new()
}

fn aggregate_derived_path(
    _net: &Network,
    from_id: u64,
    to_id: u64,
    via_fids: &[FactId],
    direct_index: &HashMap<u64, MatrixGraphEdge>,
) -> (
    EpistemicStatus,
    f64,
    Vec<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let mut warnings = Vec::new();
    let mut hop_edges: Vec<&MatrixGraphEdge> = via_fids
        .iter()
        .filter_map(|f| direct_index.get(&f.get()))
        .collect();

    if hop_edges.is_empty() {
        return (EpistemicStatus::Unmeasured, 1.0, warnings, None, None, None);
    }

    // Reorder hops along chain from `from_id` -> `to_id` if trace order was right-recursive.
    let mut ordered: Vec<&MatrixGraphEdge> = Vec::with_capacity(hop_edges.len());
    let mut curr = from_id;
    while !hop_edges.is_empty() {
        if let Some(pos) = hop_edges.iter().position(|e| e.from_id == curr) {
            let e = hop_edges.remove(pos);
            curr = e.to_id;
            ordered.push(e);
        } else {
            // Remaining hops don't chain directly from `curr` (e.g. auxiliary predicate / branch)
            ordered.extend(hop_edges.drain(..));
            break;
        }
    }

    // Validate adjacent continuity & role/version consistency across chained hops.
    let mut roles: BTreeSet<String> = BTreeSet::new();
    let mut versions: BTreeSet<String> = BTreeSet::new();
    let mut editions: BTreeSet<String> = BTreeSet::new();
    let mut min_conf = 1.0f64;

    for win in ordered.windows(2) {
        if win[0].to_id != win[1].from_id && win[0].to_id != to_id {
            warnings.push(format!(
                "Non-contiguous hop boundary: '{}' ends at {} while '{}' starts at {}",
                win[0].id, win[0].to_label, win[1].id, win[1].from_label
            ));
        }
    }

    let mut any_stale = false;
    let mut any_failed = false;
    let mut any_unmeasured = false;
    let mut any_mentioned = false;
    let mut all_verified = true;

    for e in &ordered {
        min_conf = min_conf.min(e.confidence);
        if let Some(ref r) = e.role {
            roles.insert(r.clone());
        }
        if let Some(ref v) = e.scope_version {
            versions.insert(v.clone());
        }
        if let Some(ref ed) = e.scope_edition {
            editions.insert(ed.clone());
        }
        match e.status {
            EpistemicStatus::NeedsReverification => {
                any_stale = true;
                all_verified = false;
            }
            EpistemicStatus::MeasuredFail | EpistemicStatus::Refuted => {
                any_failed = true;
                all_verified = false;
            }
            EpistemicStatus::Unmeasured
            | EpistemicStatus::Declared
            | EpistemicStatus::Described => {
                any_unmeasured = true;
                all_verified = false;
            }
            EpistemicStatus::Mentioned => {
                any_mentioned = true;
                all_verified = false;
            }
            EpistemicStatus::MeasuredPass => {
                all_verified = false;
            }
            EpistemicStatus::HumanVerified => {}
        }
    }

    if roles.len() > 1 {
        let list: Vec<_> = roles.iter().cloned().collect();
        warnings.push(format!(
            "Cross-role path handoff required across roles [{}]",
            list.join(", ")
        ));
    }
    if versions.len() > 1 {
        let list: Vec<_> = versions.iter().cloned().collect();
        warnings.push(format!(
            "Mixed scope versions along derived path [{}]",
            list.join(", ")
        ));
    }
    if editions.len() > 1 {
        let list: Vec<_> = editions.iter().cloned().collect();
        warnings.push(format!(
            "Mixed editions along derived path [{}]",
            list.join(", ")
        ));
    }

    let status = if any_stale {
        EpistemicStatus::NeedsReverification
    } else if any_failed {
        EpistemicStatus::MeasuredFail
    } else if any_mentioned {
        EpistemicStatus::Mentioned
    } else if any_unmeasured {
        EpistemicStatus::Unmeasured
    } else if all_verified {
        EpistemicStatus::HumanVerified
    } else {
        EpistemicStatus::MeasuredPass
    };

    let role = if roles.len() == 1 {
        roles.into_iter().next()
    } else {
        None
    };
    let version = if versions.len() == 1 {
        versions.into_iter().next()
    } else {
        None
    };
    let edition = if editions.len() == 1 {
        editions.into_iter().next()
    } else {
        None
    };

    (status, min_conf, warnings, role, version, edition)
}
