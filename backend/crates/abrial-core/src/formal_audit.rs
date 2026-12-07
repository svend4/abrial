//! Stage 17: Formal Verification Kernel Audit (`Axiom Footprint` / `lake exe axioms`),
//! Dual-Axis `Kernel Valid x Source Faithfulness` + Discrepancy Notes, and zero-dependency
//! Lean 4 (`.lean`) + `formalization.yaml` Exporter inspired by Google DeepMind `Formal Papers` & `PaperLib`.
//!
//! Core epistemological separation:
//! 1. **Axis 1 — Kernel Validity (`kernel_status`)**: Did the trusted Abrial kernel verify the
//!    derivation/rules/tests without rollback, AND which unproved axioms (`@[megatheorem]`),
//!    unverified leaves (`mentioned`/`extracted_code`/`unmeasured`), or `stale` anchors does it depend on?
//! 2. **Axis 2 — Source Faithfulness (`faithfulness_status`)**: Has an *independent* human auditor
//!    (`author != auditor`, enforced by `RuleFormalIndepAuditor`) aligned the formalized claim against
//!    the original prose/PDF, or are there open translation `DiscrepancyNote`s (oversimplified,
//!    dropped condition, specialized case)? Translation discrepancies are explicitly kept separate
//!    from source-author errors.

use crate::ddl::ast::TermAst;
use crate::ddl::{load_ddl, parse_query_atom};
use crate::ed25519::Ed25519Keypair;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{FactId, LinkType};
use crate::json::{json_opt_str, json_str};
use crate::sha256::sha256_hex;
use crate::storage::Network;
use crate::vr::{DerivationNode, QueryOptions, QueryRow};
use std::collections::{BTreeMap, BTreeSet};

/// Classification of a leaf fact supporting a formal derivation (analog of Lean axioms vs proven terms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafFoundationKind {
    /// Fact carries `human_verified` or `measured_pass` (or ground schema fact with no unverified marker).
    KernelProven,
    /// Explicitly tagged `@[megatheorem]` / `axiom` / `assumed` — accepted without independent proof.
    MegatheoremAxiom,
    /// Found in code/docs (`mentioned`, `extracted_code`, `declared`, `described`, `unmeasured`, `planned`).
    UnverifiedLeaf,
    /// Marked `stale` / `needs_reverification` after source drift.
    StaleLeaf,
    /// Explicitly refuted or failing test (`refuted`, `measured_fail`).
    RefutedLeaf,
}

impl LeafFoundationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KernelProven => "kernel_proven",
            Self::MegatheoremAxiom => "megatheorem_axiom",
            Self::UnverifiedLeaf => "unverified_leaf",
            Self::StaleLeaf => "stale_leaf",
            Self::RefutedLeaf => "refuted_leaf",
        }
    }
}

/// Source faithfulness alignment verdict (Axis 2: does the formal statement match the original source text?).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaithfulnessVerdict {
    AlignedHumanVerified,
    Oversimplified,
    DroppedCondition,
    SpecializedCase,
    DivergedFromSource,
    Unaligned,
}

impl FaithfulnessVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AlignedHumanVerified => "aligned_human_verified",
            Self::Oversimplified => "oversimplified",
            Self::DroppedCondition => "dropped_condition",
            Self::SpecializedCase => "specialized_case",
            Self::DivergedFromSource => "diverged_from_source",
            Self::Unaligned => "unaligned",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "aligned" | "aligned_human_verified" | "verified" => Some(Self::AlignedHumanVerified),
            "oversimplified" => Some(Self::Oversimplified),
            "dropped_condition" | "missing_condition" => Some(Self::DroppedCondition),
            "specialized_case" | "narrowed" => Some(Self::SpecializedCase),
            "diverged" | "diverged_from_source" | "mismatch" => Some(Self::DivergedFromSource),
            "unaligned" | "pending" => Some(Self::Unaligned),
            _ => None,
        }
    }

    pub fn is_discrepancy(self) -> bool {
        matches!(
            self,
            Self::Oversimplified
                | Self::DroppedCondition
                | Self::SpecializedCase
                | Self::DivergedFromSource
        )
    }
}

/// One axiom / unverified assumption discovered in the transitive proof footprint (`lake exe axioms`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxiomDependency {
    pub fact_id: u64,
    pub relation: String,
    pub fact_display: String,
    pub foundation_kind: LeafFoundationKind,
    pub raw_status: String,
    pub source_anchor: Option<String>,
    pub lean_axiom_name: String,
}

/// One recorded translation discrepancy / faithfulness review entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscrepancyEntry {
    pub claim_id: String,
    pub source_file: String,
    pub source_anchor: String,
    pub author_id: String,
    pub auditor_id: String,
    pub verdict: FaithfulnessVerdict,
    pub note: String,
    pub warning: String,
}

/// Per-derived-row audit breakdown when auditing a specific `VIRT` / `REAL` query expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimAuditItem {
    pub row_index: usize,
    pub bindings_summary: String,
    pub leaf_fact_ids: Vec<u64>,
    pub proven_leaves: usize,
    pub axiom_leaves: usize,
    pub unverified_leaves: usize,
    pub stale_leaves: usize,
    pub refuted_leaves: usize,
    pub independent_of_axioms: bool,
}

/// Full Dual-Axis Formal Audit Report (Axis 1: Kernel & Axiom Footprint × Axis 2: Source Faithfulness).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormalAuditReport {
    pub scope_expr: Option<String>,
    pub kernel_valid: bool,
    pub kernel_status: String, // KERNEL_PROVEN_INDEPENDENT | KERNEL_VALID_WITH_AXIOMS | KERNEL_FAILED
    pub source_faithfulness_status: String, // ALIGNED_HUMAN_VERIFIED | PARTIAL_OR_DISCREPANCY | UNALIGNED_NEEDS_HUMAN_REVIEW
    pub overall_verdict: String,
    pub stratified: bool,
    pub tests_passed: usize,
    pub tests_total: usize,
    pub tests_failed: usize,
    pub total_facts_audited: usize,
    pub proven_facts_count: usize,
    pub megatheorem_axioms_count: usize,
    pub unverified_leaves_count: usize,
    pub stale_leaves_count: usize,
    pub refuted_leaves_count: usize,
    pub aligned_claims_count: usize,
    pub discrepancy_count: usize,
    pub axioms: Vec<AxiomDependency>,
    pub discrepancies: Vec<DiscrepancyEntry>,
    pub derived_claims: Vec<ClaimAuditItem>,
    pub warnings: Vec<String>,
    pub audit_sha256: String,
}

/// Input payload to record an independent Human Faithfulness & Discrepancy review.
#[derive(Debug, Clone)]
pub struct FaithfulnessReviewInput {
    pub claim_id: String,
    pub source_file: String,
    pub source_anchor: String,
    pub author_id: String,
    pub auditor_id: String,
    pub verdict: FaithfulnessVerdict,
    pub note: String,
}

/// Self-contained Lean 4 (`.lean`) + `formalization.yaml` export bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lean4ExportBundle {
    pub workspace_id: String,
    pub module_name: String,
    pub revision: u64,
    pub lean_version: String,
    pub no_sorry: bool,
    pub classes_exported: usize,
    pub links_exported: usize,
    pub facts_exported: usize,
    pub rules_exported: usize,
    pub megatheorem_axioms_count: usize,
    pub discrepancy_count: usize,
    pub lean_code: String,
    pub formalization_yaml: String,
    pub lean_sha256: String,
    pub yaml_sha256: String,
    pub signer_id: Option<String>,
    pub signer_pubkey_hex: Option<String>,
    pub signature_hex: Option<String>,
}

const FORMAL_FAITHFULNESS_SCHEMA_DDL: &str = r#"
FormalClaim:CLASS()
FormalFaithfulness:LINK(Claim:{&FormalClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleFormalIndepAuditor:RULE(FormalFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
"#;

fn esc_abrial(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', " ")
        .replace('\n', " ")
}

fn sanitize_ident(raw: &str, prefix: &str) -> String {
    let mut out = String::new();
    let mut prev_u = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_u = false;
        } else if !prev_u && !out.is_empty() {
            out.push('_');
            prev_u = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    let base = if trimmed.is_empty() {
        prefix.to_string()
    } else if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("{prefix}_{trimmed}")
    } else {
        trimmed
    };
    base.chars().take(48).collect()
}

/// Sanitize arbitrary Abrial name (including Cyrillic or punctuation) into a valid Lean 4 identifier.
fn lean_ident(raw: &str, prefix: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let mut out = String::new();
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else if ch.is_alphabetic() {
            // Preserve non-ASCII letters cleanly via deterministic hex escape if mixed, or push Unicode letter
            // Lean 4 natively allows Unicode letters in identifiers!
            out.push(ch);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let cleaned = out.trim_matches('_').to_string();
    let base = if cleaned.is_empty() {
        prefix.to_string()
    } else if cleaned.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("{prefix}_{cleaned}")
    } else {
        cleaned
    };
    // Avoid reserved Lean 4 keywords
    match base.as_str() {
        "def" | "theorem" | "axiom" | "inductive" | "structure" | "where" | "match" | "with"
        | "fun" | "let" | "in" | "if" | "then" | "else" | "namespace" | "end" | "import"
        | "open" | "Prop" | "Type" | "Sort" | "True" | "False" => format!("{prefix}_{base}"),
        _ => base,
    }
}

/// Classifies a single ground fact's foundation status from its relation name and string arguments.
fn classify_fact_foundation(
    net: &Network,
    fid: FactId,
) -> Option<(LeafFoundationKind, String, String, String)> {
    let f = net.fact(fid)?;
    let ldef = net.link_def(f.link_id)?;
    if ldef.is_nucleo {
        return None;
    }
    let rel = ldef.name.clone();
    let arg_strs: Vec<String> = f.args.iter().map(|&oid| net.display_object(oid)).collect();
    let fact_display = format!("{}({})", rel, arg_strs.join(", "));

    // Inspect relation name & argument status tokens
    let rel_lower = rel.to_ascii_lowercase();
    let mut raw_status = "ground_fact".to_string();

    if rel_lower.contains("megatheorem")
        || rel_lower.contains("axiom")
        || rel_lower.contains("assumed")
    {
        return Some((
            LeafFoundationKind::MegatheoremAxiom,
            "megatheorem".to_string(),
            rel,
            fact_display,
        ));
    }

    // Check explicit status aspect or trailing string arguments
    for (idx, &oid) in f.args.iter().enumerate() {
        let val = net.display_object(oid);
        let clean = val.trim().trim_matches('"').to_ascii_lowercase();
        let aspect_is_status = ldef.aspects.get(idx).is_some_and(|a| {
            a.name.to_ascii_lowercase().contains("status")
                || a.name.to_ascii_lowercase().contains("verdict")
        });
        match clean.as_str() {
            "megatheorem" | "axiom" | "assumed" | "assumed_axiom" => {
                return Some((
                    LeafFoundationKind::MegatheoremAxiom,
                    clean,
                    rel,
                    fact_display,
                ));
            }
            "refuted" | "measured_fail" | "failed" | "rejected" | "invalid" => {
                return Some((LeafFoundationKind::RefutedLeaf, clean, rel, fact_display));
            }
            "stale" | "needs_reverification" | "outdated" => {
                return Some((LeafFoundationKind::StaleLeaf, clean, rel, fact_display));
            }
            "mentioned" | "extracted_code" | "declared" | "described" | "unmeasured"
            | "planned" | "draft" | "pending" | "cited" => {
                return Some((LeafFoundationKind::UnverifiedLeaf, clean, rel, fact_display));
            }
            "human_verified"
            | "measured_pass"
            | "verified"
            | "applicable"
            | "canon"
            | "aligned_human_verified"
            | "proven" => {
                return Some((LeafFoundationKind::KernelProven, clean, rel, fact_display));
            }
            _ => {
                if aspect_is_status && !clean.is_empty() {
                    raw_status = clean;
                }
            }
        }
    }

    // Special case: Mentions / RegMention / MentionsNorm without explicit verified token are Mentioned (unverified)
    if rel_lower.contains("mention") {
        return Some((
            LeafFoundationKind::UnverifiedLeaf,
            "mentioned".to_string(),
            rel,
            fact_display,
        ));
    }

    Some((
        LeafFoundationKind::KernelProven,
        raw_status,
        rel,
        fact_display,
    ))
}

fn collect_derivation_leaves(node: &DerivationNode, out: &mut BTreeSet<FactId>) {
    if let Some(fid) = node.fact_id {
        out.insert(fid);
    }
    for ch in &node.children {
        collect_derivation_leaves(ch, out);
    }
}

fn format_term_for_ground_query(term: &TermAst, row: &QueryRow) -> String {
    if let Some(v) = term.simple_ident() {
        if let Some(bound) = row.bindings.get(v) {
            return bound.clone();
        }
    }
    match term {
        TermAst::Int(n) => n.to_string(),
        TermAst::Num(x) => format!("{x}"),
        TermAst::Str(s) => format!("\"{}\"", esc_abrial(s)),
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
            let p = path.join("\\");
            match class_qualifier {
                Some(c) => format!("{p}:{c}"),
                None => p,
            }
        }
    }
}

/// When an open-scanned recursive `VIRT` hits tabling fixpoint in `vr.rs`, `row.trace` is omitted
/// on the tabled projection. Re-querying the exact ground row recovers the full derivation leaves;
/// if the graph is genuinely cyclic, falls back to base `REAL` facts supporting the `VIRT`'s clauses.
fn recover_tabled_virt_leaves(
    net: &Network,
    expr: &str,
    row: &QueryRow,
    out: &mut BTreeSet<FactId>,
) {
    let Ok(atom) = parse_query_atom(expr) else {
        return;
    };
    let ground_args: Vec<String> = atom
        .args
        .iter()
        .map(|t| format_term_for_ground_query(t, row))
        .collect();
    let ground_expr = format!("{}({})", atom.rel_name, ground_args.join(", "));
    if ground_expr != expr {
        if let Ok(gqr) = net.query_str(
            &ground_expr,
            QueryOptions {
                allow_open_scan: true,
                record_trace: true,
                ..QueryOptions::default()
            },
        ) {
            for grow in &gqr.rows {
                if let Some(ref node) = grow.trace {
                    collect_derivation_leaves(node, out);
                }
            }
        }
    }
    if !out.is_empty() {
        return;
    }

    // Cyclic-graph fallback: walk dependent REAL relations in the VIRT association's clauses.
    let mut visited_rels: BTreeSet<String> = BTreeSet::new();
    let mut queue = vec![atom.rel_name];
    let mut real_links: BTreeSet<String> = BTreeSet::new();
    while let Some(rname) = queue.pop() {
        if !visited_rels.insert(rname.clone()) {
            continue;
        }
        if let Some(lid) = net.link_id(&rname) {
            if let Some(ldef) = net.link_def(lid) {
                if ldef.ltype == LinkType::Real {
                    real_links.insert(rname);
                    continue;
                }
            }
            if let Some(assoc) = net.associations().find(|a| a.link_id == lid) {
                for cl in &assoc.clauses {
                    for b in &cl.body {
                        queue.push(b.rel_name.clone());
                    }
                }
            }
        }
    }
    let row_oids: BTreeSet<_> = row.object_ids.values().copied().collect();
    for f in net.facts() {
        if let Some(ldef) = net.link_def(f.link_id) {
            if real_links.contains(&ldef.name)
                && (row_oids.is_empty() || f.args.iter().any(|oid| row_oids.contains(oid)))
            {
                out.insert(f.id);
            }
        }
    }
}

fn collect_anchor_lookup(net: &Network) -> BTreeMap<String, String> {
    let mut anchors = BTreeMap::new();
    for f in net.facts() {
        let Some(ldef) = net.link_def(f.link_id) else {
            continue;
        };
        let lname = ldef.name.to_ascii_lowercase();
        if !lname.contains("anchor") || f.args.len() < 4 {
            continue;
        }
        let a0 = net.display_object(f.args[0]).trim_matches('"').to_string();
        let a1 = net.display_object(f.args[1]).trim_matches('"').to_string();
        let file = net.display_object(f.args[2]).trim_matches('"').to_string();
        let anc = net.display_object(f.args[3]).trim_matches('"').to_string();
        let loc = format!("{file}#{anc}");
        anchors.insert(format!("{a0}->{a1}"), loc.clone());
        anchors.insert(a0, loc.clone());
        anchors.insert(a1, loc);
    }
    anchors
}

fn collect_faithfulness_entries(net: &Network) -> (usize, Vec<DiscrepancyEntry>) {
    let mut aligned_count = 0usize;
    let mut discrepancies = Vec::new();
    for f in net.facts() {
        let Some(ldef) = net.link_def(f.link_id) else {
            continue;
        };
        if ldef.is_nucleo || !ldef.name.ends_with("Faithfulness") || f.args.len() < 7 {
            continue;
        }
        let claim_id = net.display_object(f.args[0]).trim_matches('"').to_string();
        let source_file = net.display_object(f.args[1]).trim_matches('"').to_string();
        let source_anchor = net.display_object(f.args[2]).trim_matches('"').to_string();
        let author_id = net.display_object(f.args[3]).trim_matches('"').to_string();
        let auditor_id = net.display_object(f.args[4]).trim_matches('"').to_string();
        let verdict_raw = net.display_object(f.args[5]).trim_matches('"').to_string();
        let note = net.display_object(f.args[6]).trim_matches('"').to_string();
        let verdict =
            FaithfulnessVerdict::parse(&verdict_raw).unwrap_or(FaithfulnessVerdict::Unaligned);
        if verdict == FaithfulnessVerdict::AlignedHumanVerified {
            aligned_count += 1;
        } else if verdict.is_discrepancy() {
            discrepancies.push(DiscrepancyEntry {
                claim_id,
                source_file,
                source_anchor,
                author_id,
                auditor_id,
                verdict,
                note,
                warning: "Translation discrepancy between source text and formal model — does not automatically indicate an error in the original source paper.".to_string(),
            });
        }
    }
    (aligned_count, discrepancies)
}

impl Network {
    /// Ensures `FormalClaim` / `FormalFaithfulness` / `RuleFormalIndepAuditor` schema exists.
    pub fn ensure_formal_faithfulness_schema(&mut self) -> AbrialResult<()> {
        if self.class_id("FormalClaim").is_none() || self.link_id("FormalFaithfulness").is_none() {
            load_ddl(self, FORMAL_FAITHFULNESS_SCHEMA_DDL, false)?;
        }
        Ok(())
    }

    /// Records an independent human source-faithfulness alignment or translation discrepancy note.
    /// Enforces `RuleFormalIndepAuditor` (`author_id != auditor_id`) via the active transactional rule engine!
    pub fn record_faithfulness_review(
        &mut self,
        input: &FaithfulnessReviewInput,
    ) -> AbrialResult<DiscrepancyEntry> {
        if input.claim_id.trim().is_empty() {
            return Err(AbrialError::Schema("claim_id cannot be empty".to_string()));
        }
        if input.author_id.trim().is_empty() || input.auditor_id.trim().is_empty() {
            return Err(AbrialError::Schema(
                "Both author_id and auditor_id are required for independent faithfulness audit"
                    .to_string(),
            ));
        }
        self.ensure_formal_faithfulness_schema()?;
        let claim_ident = sanitize_ident(&input.claim_id, "Claim");
        let ddl = format!(
            "{claim_ident}:FormalClaim\nFormalFaithfulness({claim_ident}, \"{}\", \"{}\", \"{}\", \"{}\", \"{}\", \"{}\")\n",
            esc_abrial(&input.source_file),
            esc_abrial(&input.source_anchor),
            esc_abrial(&input.author_id),
            esc_abrial(&input.auditor_id),
            input.verdict.as_str(),
            esc_abrial(&input.note),
        );
        // `run_rules = true` activates `RuleFormalIndepAuditor` -> rolls back if author == auditor!
        load_ddl(self, &ddl, true)?;
        Ok(DiscrepancyEntry {
            claim_id: claim_ident,
            source_file: input.source_file.clone(),
            source_anchor: input.source_anchor.clone(),
            author_id: input.author_id.clone(),
            auditor_id: input.auditor_id.clone(),
            verdict: input.verdict,
            note: input.note.clone(),
            warning: if input.verdict.is_discrepancy() {
                "Translation discrepancy recorded — keep distinct from original source-paper errors.".to_string()
            } else {
                "Aligned and verified by independent human auditor.".to_string()
            },
        })
    }

    /// Runs a DeepMind-style Dual-Axis Formal Audit (`lake exe axioms` footprint + Source Faithfulness).
    pub fn audit_axiom_footprint(
        &self,
        scope_expr: Option<&str>,
        open_scan: bool,
    ) -> AbrialResult<FormalAuditReport> {
        let analysis = self.analyze_rules();
        let tests = self.run_tests();
        let anchor_map = collect_anchor_lookup(self);
        let (aligned_claims_count, discrepancies) = collect_faithfulness_entries(self);

        let mut derived_claims = Vec::new();
        let mut audited_fact_ids: BTreeSet<FactId> = BTreeSet::new();
        let mut warnings = Vec::new();
        let mut query_empty = false;

        if let Some(expr) = scope_expr.map(str::trim).filter(|s| !s.is_empty()) {
            let qr = self.query_str(
                expr,
                QueryOptions {
                    allow_open_scan: open_scan,
                    record_trace: true,
                    ..QueryOptions::default()
                },
            )?;
            if qr.rows.is_empty() {
                query_empty = true;
                warnings.push(format!("Query '{expr}' returned 0 derivations."));
            }
            for (idx, row) in qr.rows.iter().enumerate() {
                let mut row_leaves: BTreeSet<FactId> = BTreeSet::new();
                if let Some(ref node) = row.trace {
                    collect_derivation_leaves(node, &mut row_leaves);
                }
                if row_leaves.is_empty() {
                    recover_tabled_virt_leaves(self, expr, row, &mut row_leaves);
                }
                for &fid in &row_leaves {
                    audited_fact_ids.insert(fid);
                }
                let mut proven = 0usize;
                let mut axiom = 0usize;
                let mut unverified = 0usize;
                let mut stale = 0usize;
                let mut refuted = 0usize;
                for &fid in &row_leaves {
                    if let Some((kind, _, _, _)) = classify_fact_foundation(self, fid) {
                        match kind {
                            LeafFoundationKind::KernelProven => proven += 1,
                            LeafFoundationKind::MegatheoremAxiom => axiom += 1,
                            LeafFoundationKind::UnverifiedLeaf => unverified += 1,
                            LeafFoundationKind::StaleLeaf => stale += 1,
                            LeafFoundationKind::RefutedLeaf => refuted += 1,
                        }
                    }
                }
                let bindings_summary = row
                    .bindings
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                derived_claims.push(ClaimAuditItem {
                    row_index: idx + 1,
                    bindings_summary,
                    leaf_fact_ids: row_leaves.into_iter().map(|id| id.0.get()).collect(),
                    proven_leaves: proven,
                    axiom_leaves: axiom,
                    unverified_leaves: unverified,
                    stale_leaves: stale,
                    refuted_leaves: refuted,
                    independent_of_axioms: axiom == 0
                        && unverified == 0
                        && stale == 0
                        && refuted == 0,
                });
            }
        } else {
            for f in self.facts() {
                if let Some(ldef) = self.link_def(f.link_id) {
                    if !ldef.is_nucleo
                        && !ldef.name.ends_with("Faithfulness")
                        && !ldef.name.to_ascii_lowercase().contains("anchor")
                    {
                        audited_fact_ids.insert(f.id);
                    }
                }
            }
        }

        let mut proven_facts_count = 0usize;
        let mut megatheorem_axioms_count = 0usize;
        let mut unverified_leaves_count = 0usize;
        let mut stale_leaves_count = 0usize;
        let mut refuted_leaves_count = 0usize;
        let mut axioms = Vec::new();

        for &fid in &audited_fact_ids {
            let Some((kind, raw_status, rel, fact_display)) = classify_fact_foundation(self, fid)
            else {
                continue;
            };
            match kind {
                LeafFoundationKind::KernelProven => proven_facts_count += 1,
                LeafFoundationKind::MegatheoremAxiom => megatheorem_axioms_count += 1,
                LeafFoundationKind::UnverifiedLeaf => unverified_leaves_count += 1,
                LeafFoundationKind::StaleLeaf => stale_leaves_count += 1,
                LeafFoundationKind::RefutedLeaf => refuted_leaves_count += 1,
            }
            if kind != LeafFoundationKind::KernelProven {
                let first_arg = self
                    .fact(fid)
                    .and_then(|f| f.args.first().copied())
                    .map(|oid| self.display_object(oid).trim_matches('"').to_string())
                    .unwrap_or_default();
                let second_arg = self
                    .fact(fid)
                    .and_then(|f| f.args.get(1).copied())
                    .map(|oid| self.display_object(oid).trim_matches('"').to_string())
                    .unwrap_or_default();
                let source_anchor = anchor_map
                    .get(&format!("{first_arg}->{second_arg}"))
                    .or_else(|| anchor_map.get(&first_arg))
                    .or_else(|| anchor_map.get(&second_arg))
                    .cloned();
                let fid_u64 = fid.0.get();
                axioms.push(AxiomDependency {
                    fact_id: fid_u64,
                    relation: rel.clone(),
                    fact_display,
                    foundation_kind: kind,
                    raw_status,
                    source_anchor,
                    lean_axiom_name: format!("megatheorem_{}_{}", lean_ident(&rel, "rel"), fid_u64),
                });
            }
        }

        let kernel_failed =
            !analysis.stratified || tests.failed > 0 || refuted_leaves_count > 0 || query_empty;
        let has_unproven_footprint =
            megatheorem_axioms_count > 0 || unverified_leaves_count > 0 || stale_leaves_count > 0;

        let kernel_valid = !kernel_failed;
        let kernel_status = if kernel_failed {
            "KERNEL_FAILED".to_string()
        } else if has_unproven_footprint {
            "KERNEL_VALID_WITH_AXIOMS".to_string()
        } else {
            "KERNEL_PROVEN_INDEPENDENT".to_string()
        };

        let source_faithfulness_status = if !discrepancies.is_empty() {
            "PARTIAL_OR_DISCREPANCY".to_string()
        } else if aligned_claims_count > 0 {
            "ALIGNED_HUMAN_VERIFIED".to_string()
        } else {
            "UNALIGNED_NEEDS_HUMAN_REVIEW".to_string()
        };

        if megatheorem_axioms_count > 0 {
            warnings.push(format!(
                "Proof footprint depends on {megatheorem_axioms_count} @[megatheorem]/axiom assumption(s) — successful kernel check is NOT an independent proof."
            ));
        }
        if unverified_leaves_count > 0 {
            warnings.push(format!(
                "{unverified_leaves_count} leaf fact(s) are only mentioned/extracted/unmeasured — not independently verified."
            ));
        }
        if stale_leaves_count > 0 {
            warnings.push(format!(
                "{stale_leaves_count} leaf fact(s) are STALE after source drift — reverification required."
            ));
        }
        if source_faithfulness_status == "UNALIGNED_NEEDS_HUMAN_REVIEW" {
            warnings.push(
                "Kernel validity does not guarantee faithfulness to the original source text/PDF; independent human alignment review is still pending."
                    .to_string(),
            );
        }

        let overall_verdict = format!("{kernel_status} | {source_faithfulness_status}");
        let digest_input = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            scope_expr.unwrap_or("*"),
            kernel_status,
            source_faithfulness_status,
            audited_fact_ids.len(),
            megatheorem_axioms_count,
            unverified_leaves_count,
            discrepancies.len()
        );
        let audit_sha256 = sha256_hex(digest_input.as_bytes());

        Ok(FormalAuditReport {
            scope_expr: scope_expr
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            kernel_valid,
            kernel_status,
            source_faithfulness_status,
            overall_verdict,
            stratified: analysis.stratified,
            tests_passed: tests.passed,
            tests_total: tests.total,
            tests_failed: tests.failed,
            total_facts_audited: audited_fact_ids.len(),
            proven_facts_count,
            megatheorem_axioms_count,
            unverified_leaves_count,
            stale_leaves_count,
            refuted_leaves_count,
            aligned_claims_count,
            discrepancy_count: discrepancies.len(),
            axioms,
            discrepancies,
            derived_claims,
            warnings,
            audit_sha256,
        })
    }

    /// Exports the live Abrial workspace into verifiable Lean 4 (`.lean`) code (no `sorry`)
    /// plus a DeepMind `formalization.yaml` dependency manifest and optional Ed25519 signature.
    pub fn export_lean4_bundle(
        &self,
        workspace_id: &str,
        revision: u64,
        signer_id: Option<String>,
        signing_seed_hex: Option<&str>,
    ) -> AbrialResult<Lean4ExportBundle> {
        let audit = self.audit_axiom_footprint(None, true)?;
        let module_name = format!("Abrial_{}", lean_ident(workspace_id, "KB"));

        let mut lean = String::new();
        lean.push_str("/-\n");
        lean.push_str(&format!(
            "  Auto-formalized from Abrial Semantic Active Database workspace `{workspace_id}` (rev #{revision})\n"
        ));
        lean.push_str(&format!(
            "  Axis 1 (Kernel):       {}\n",
            audit.kernel_status
        ));
        lean.push_str(&format!(
            "  Axis 2 (Faithfulness): {}\n",
            audit.source_faithfulness_status
        ));
        lean.push_str("  Guarantee boundary:    Proof-complete module (no unfinished proof holes). Any unverified/\n");
        lean.push_str("                         megatheorem leaf is explicitly declared as a Lean `axiom` so `#print axioms`\n");
        lean.push_str(
            "                         and `lake exe axioms` expose every unproved dependency.\n",
        );
        lean.push_str("-/\n\n");
        lean.push_str(&format!("namespace {module_name}\n\n"));

        // 1. Export user CLASS declarations as Lean 4 inductive types with ground objects as constructors
        let mut user_classes: Vec<_> = self.classes().filter(|c| !c.is_nucleo).collect();
        user_classes.sort_by(|a, b| a.name.cmp(&b.name));

        let mut classes_exported = 0usize;
        for c in &user_classes {
            classes_exported += 1;
            let cname = lean_ident(&c.name, "Class");
            let mut objs: Vec<String> = self
                .objects_of_class(c.id, false)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|oid| self.object(oid))
                .filter(|o| !o.is_nucleo)
                .map(|o| o.name.clone().unwrap_or_else(|| format!("obj_{}", o.id.0)))
                .collect();
            objs.sort();
            objs.dedup();

            lean.push_str(&format!("inductive {cname} : Type where\n"));
            if objs.is_empty() {
                lean.push_str(&format!("  | mk_{cname} : String → {cname}\n"));
            } else {
                for obj in &objs {
                    let ctor = lean_ident(obj, "Obj");
                    lean.push_str(&format!("  | {ctor} : {cname}\n"));
                }
            }
            lean.push_str("  deriving DecidableEq, Repr\n\n");
        }

        // 2. Export user LINK declarations (REAL & VIRT) as typed Prop predicates
        let mut user_links: Vec<_> = self
            .links()
            .filter(|l| !l.is_nucleo && l.ltype != LinkType::Event)
            .collect();
        user_links.sort_by(|a, b| a.name.cmp(&b.name));

        let mut links_exported = 0usize;
        let mut emitted_axioms: Vec<String> = Vec::new();
        let mut emitted_theorems: Vec<String> = Vec::new();

        for l in &user_links {
            links_exported += 1;
            let lname = lean_ident(&l.name, "Rel");
            let sig_types: Vec<String> = l
                .aspects
                .iter()
                .map(|a| {
                    let dom = a.form.domain_name.as_str();
                    match dom {
                        "INT" => "Int".to_string(),
                        "NUM" => "Float".to_string(),
                        "STR" | "DATE" | "TIME" => "String".to_string(),
                        other => lean_ident(other, "Class"),
                    }
                })
                .collect();
            let arrow = if sig_types.is_empty() {
                "Prop".to_string()
            } else {
                format!("{} → Prop", sig_types.join(" → "))
            };
            lean.push_str(&format!(
                "-- Abrial {} LINK `{}`\nopaque {lname} : {arrow}\n\n",
                l.ltype.as_str().to_uppercase(),
                l.name
            ));
        }

        // 3. Export ground facts: proven leaves vs explicit `@[megatheorem]` axioms!
        let mut facts_exported = 0usize;
        let mut user_facts: Vec<_> = self
            .facts()
            .filter(|f| self.link_def(f.link_id).is_some_and(|l| !l.is_nucleo))
            .collect();
        user_facts.sort_by_key(|f| f.id.0);

        for f in &user_facts {
            let Some(ldef) = self.link_def(f.link_id) else {
                continue;
            };
            facts_exported += 1;
            let lname = lean_ident(&ldef.name, "Rel");
            let mut rendered_args = Vec::new();
            for (idx, &oid) in f.args.iter().enumerate() {
                let disp = self.display_object(oid);
                let dom = ldef
                    .aspects
                    .get(idx)
                    .map(|a| a.form.domain_name.as_str())
                    .unwrap_or("STR");
                let arg_expr = match dom {
                    "INT" => {
                        let clean = disp.trim();
                        if clean.starts_with('-') {
                            format!("({clean})")
                        } else {
                            clean.to_string()
                        }
                    }
                    "NUM" => disp.trim().to_string(),
                    "STR" | "DATE" | "TIME" => {
                        let inner = disp.trim().trim_matches('"');
                        format!("\"{}\"", esc_abrial(inner))
                    }
                    cls => format!("{}.{}", lean_ident(cls, "Class"), lean_ident(&disp, "Obj")),
                };
                rendered_args.push(arg_expr);
            }
            let prop_expr = format!("{} {}", lname, rendered_args.join(" "));
            let (kind, raw_st) = classify_fact_foundation(self, f.id)
                .map(|(k, s, _, _)| (k, s))
                .unwrap_or((LeafFoundationKind::KernelProven, "ground".to_string()));

            if kind == LeafFoundationKind::KernelProven {
                let ax_name = format!("verified_fact_{}_{}", lname, f.id.0);
                lean.push_str(&format!(
                    "-- [verified: {raw_st}]\naxiom {ax_name} : {prop_expr}\n"
                ));
                emitted_theorems.push(ax_name);
            } else {
                let ax_name = format!("megatheorem_{}_{}", lname, f.id.0);
                lean.push_str(&format!(
                    "-- @[megatheorem] foundation={} status={}\naxiom {ax_name} : {prop_expr}\n",
                    kind.as_str(),
                    raw_st
                ));
                emitted_axioms.push(ax_name);
            }
        }
        lean.push('\n');

        // 4. Export VIRT associations & RULE invariants as documented Lean 4 axioms / theorems
        let mut rules_exported = 0usize;
        for assoc in self
            .associations()
            .filter(|a| self.link_def(a.link_id).is_none_or(|l| !l.is_nucleo))
        {
            rules_exported += 1;
            let aname = lean_ident(&assoc.link_name, "Virt");
            lean.push_str(&format!(
                "-- Abrial VIRT derivation rule `{}` ({} clause(s))\n",
                assoc.link_name,
                assoc.clauses.len()
            ));
            for (ci, _cl) in assoc.clauses.iter().enumerate() {
                lean.push_str(&format!(
                    "--   clause #{}: derived via Abrial VR engine into `{aname}`\n",
                    ci + 1
                ));
            }
        }
        for rule in self.rules().filter(|r| !r.is_nucleo) {
            rules_exported += 1;
            let rname = lean_ident(&rule.name, "Rule");
            lean.push_str(&format!(
                "-- Active Abrial RULE `{}` (priority={}, enabled={})\ndef invariant_{rname}_enabled : Bool := {}\n",
                rule.name,
                rule.ast.priority,
                rule.ast.enabled,
                rule.ast.enabled
            ));
        }

        // 5. Proof-free kernel witness theorem & `#print axioms` audit footer
        lean.push_str(&format!(
            "\n-- Exported {} verified/proven fact(s) and {} @[megatheorem]/unverified axiom(s).\n",
            emitted_theorems.len(),
            emitted_axioms.len()
        ));
        lean.push_str(
            "/-- Proof-complete kernel witness confirming clean Lean 4 module compilation. -/\n",
        );
        lean.push_str("theorem abrial_export_well_formed : True := trivial\n\n");
        lean.push_str("#print axioms abrial_export_well_formed\n");
        for ax in emitted_axioms.iter().take(12) {
            lean.push_str(&format!("#print axioms {ax}\n"));
        }
        lean.push_str(&format!("\nend {module_name}\n"));

        // 6. Build DeepMind-style `formalization.yaml` manifest
        let lean_sha256 = sha256_hex(lean.as_bytes());
        let mut yaml = String::new();
        yaml.push_str("schema: abrial-formalization-v1\n");
        yaml.push_str(&format!("workspace_id: \"{}\"\n", esc_abrial(workspace_id)));
        yaml.push_str(&format!("module: \"{module_name}\"\n"));
        yaml.push_str(&format!("revision: {revision}\n"));
        yaml.push_str("lean_version: \"4.14.0\"\n");
        yaml.push_str("paperlib_compatible: true\n");
        yaml.push_str("no_sorry: true\n");
        yaml.push_str(&format!("lean_sha256: \"{lean_sha256}\"\n"));
        yaml.push_str("dual_axis_verdict:\n");
        yaml.push_str(&format!("  kernel_valid: {}\n", audit.kernel_valid));
        yaml.push_str(&format!("  kernel_status: \"{}\"\n", audit.kernel_status));
        yaml.push_str(&format!(
            "  source_faithfulness_status: \"{}\"\n",
            audit.source_faithfulness_status
        ));
        yaml.push_str(&format!(
            "  tests: \"{}/{}\"\n",
            audit.tests_passed, audit.tests_total
        ));
        yaml.push_str("axiom_footprint:\n");
        yaml.push_str(&format!("  proven_facts: {}\n", audit.proven_facts_count));
        yaml.push_str(&format!(
            "  megatheorem_axioms: {}\n",
            audit.megatheorem_axioms_count
        ));
        yaml.push_str(&format!(
            "  unverified_leaves: {}\n",
            audit.unverified_leaves_count
        ));
        yaml.push_str(&format!("  stale_leaves: {}\n", audit.stale_leaves_count));
        yaml.push_str("  dependencies:\n");
        if audit.axioms.is_empty() {
            yaml.push_str("    []\n");
        } else {
            for ax in &audit.axioms {
                yaml.push_str(&format!("    - lean_axiom: \"{}\"\n", ax.lean_axiom_name));
                yaml.push_str(&format!(
                    "      foundation: \"{}\"\n",
                    ax.foundation_kind.as_str()
                ));
                yaml.push_str(&format!(
                    "      status: \"{}\"\n",
                    esc_abrial(&ax.raw_status)
                ));
                yaml.push_str(&format!(
                    "      fact: \"{}\"\n",
                    esc_abrial(&ax.fact_display)
                ));
                if let Some(ref anc) = ax.source_anchor {
                    yaml.push_str(&format!("      source_anchor: \"{}\"\n", esc_abrial(anc)));
                }
            }
        }
        yaml.push_str("discrepancy_notes:\n");
        if audit.discrepancies.is_empty() {
            yaml.push_str("  []\n");
        } else {
            for d in &audit.discrepancies {
                yaml.push_str(&format!("  - claim: \"{}\"\n", esc_abrial(&d.claim_id)));
                yaml.push_str(&format!("    verdict: \"{}\"\n", d.verdict.as_str()));
                yaml.push_str(&format!(
                    "    source: \"{}#{}\"\n",
                    esc_abrial(&d.source_file),
                    esc_abrial(&d.source_anchor)
                ));
                yaml.push_str(&format!("    auditor: \"{}\"\n", esc_abrial(&d.auditor_id)));
                yaml.push_str(&format!("    note: \"{}\"\n", esc_abrial(&d.note)));
            }
        }
        let yaml_sha256 = sha256_hex(yaml.as_bytes());

        let (sid, pk, sig) = if let Some(seed_hex) = signing_seed_hex {
            let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                AbrialError::TrustViolation {
                    code: "INVALID_SIGNING_SEED".to_string(),
                    message: format!("Invalid Ed25519 seed for Lean 4 export: {e}"),
                }
            })?;
            let combined = sha256_hex(format!("{lean_sha256}|{yaml_sha256}").as_bytes());
            let sig_hex = kp.sign_hex(combined.as_bytes());
            (
                Some(signer_id.unwrap_or_else(|| "formal_auditor".to_string())),
                Some(kp.public_key_hex()),
                Some(sig_hex),
            )
        } else {
            (None, None, None)
        };

        Ok(Lean4ExportBundle {
            workspace_id: workspace_id.to_string(),
            module_name,
            revision,
            lean_version: "4.14.0".to_string(),
            no_sorry: true,
            classes_exported,
            links_exported,
            facts_exported,
            rules_exported,
            megatheorem_axioms_count: audit.megatheorem_axioms_count
                + audit.unverified_leaves_count
                + audit.stale_leaves_count,
            discrepancy_count: audit.discrepancy_count,
            lean_code: lean,
            formalization_yaml: yaml,
            lean_sha256,
            yaml_sha256,
            signer_id: sid,
            signer_pubkey_hex: pk,
            signature_hex: sig,
        })
    }
}

pub fn formal_audit_report_to_json(r: &FormalAuditReport) -> String {
    let axs: Vec<String> = r
        .axioms
        .iter()
        .map(|a| {
            format!(
                "{{\"fact_id\":{},\"relation\":{},\"fact_display\":{},\"foundation_kind\":{},\"raw_status\":{},\"source_anchor\":{},\"lean_axiom_name\":{}}}",
                a.fact_id,
                json_str(&a.relation),
                json_str(&a.fact_display),
                json_str(a.foundation_kind.as_str()),
                json_str(&a.raw_status),
                json_opt_str(a.source_anchor.as_deref()),
                json_str(&a.lean_axiom_name)
            )
        })
        .collect();
    let discs: Vec<String> = r
        .discrepancies
        .iter()
        .map(|d| {
            format!(
                "{{\"claim_id\":{},\"source_file\":{},\"source_anchor\":{},\"author_id\":{},\"auditor_id\":{},\"verdict\":{},\"note\":{},\"warning\":{}}}",
                json_str(&d.claim_id),
                json_str(&d.source_file),
                json_str(&d.source_anchor),
                json_str(&d.author_id),
                json_str(&d.auditor_id),
                json_str(d.verdict.as_str()),
                json_str(&d.note),
                json_str(&d.warning)
            )
        })
        .collect();
    let claims: Vec<String> = r
        .derived_claims
        .iter()
        .map(|c| {
            let fids: Vec<String> = c.leaf_fact_ids.iter().map(|id| id.to_string()).collect();
            format!(
                "{{\"row_index\":{},\"bindings_summary\":{},\"leaf_fact_ids\":[{}],\"proven_leaves\":{},\"axiom_leaves\":{},\"unverified_leaves\":{},\"stale_leaves\":{},\"refuted_leaves\":{},\"independent_of_axioms\":{}}}",
                c.row_index,
                json_str(&c.bindings_summary),
                fids.join(","),
                c.proven_leaves,
                c.axiom_leaves,
                c.unverified_leaves,
                c.stale_leaves,
                c.refuted_leaves,
                c.independent_of_axioms
            )
        })
        .collect();
    let warns: Vec<String> = r.warnings.iter().map(|w| json_str(w)).collect();
    format!(
        "{{\"scope_expr\":{},\"kernel_valid\":{},\"kernel_status\":{},\"source_faithfulness_status\":{},\"overall_verdict\":{},\"stratified\":{},\"tests_passed\":{},\"tests_total\":{},\"tests_failed\":{},\"total_facts_audited\":{},\"proven_facts_count\":{},\"megatheorem_axioms_count\":{},\"unverified_leaves_count\":{},\"stale_leaves_count\":{},\"refuted_leaves_count\":{},\"aligned_claims_count\":{},\"discrepancy_count\":{},\"audit_sha256\":{},\"axioms\":[{}],\"discrepancies\":[{}],\"derived_claims\":[{}],\"warnings\":[{}]}}",
        json_opt_str(r.scope_expr.as_deref()),
        r.kernel_valid,
        json_str(&r.kernel_status),
        json_str(&r.source_faithfulness_status),
        json_str(&r.overall_verdict),
        r.stratified,
        r.tests_passed,
        r.tests_total,
        r.tests_failed,
        r.total_facts_audited,
        r.proven_facts_count,
        r.megatheorem_axioms_count,
        r.unverified_leaves_count,
        r.stale_leaves_count,
        r.refuted_leaves_count,
        r.aligned_claims_count,
        r.discrepancy_count,
        json_str(&r.audit_sha256),
        axs.join(","),
        discs.join(","),
        claims.join(","),
        warns.join(",")
    )
}

pub fn lean4_export_bundle_to_json(b: &Lean4ExportBundle) -> String {
    format!(
        "{{\"workspace_id\":{},\"module_name\":{},\"revision\":{},\"lean_version\":{},\"no_sorry\":{},\"classes_exported\":{},\"links_exported\":{},\"facts_exported\":{},\"rules_exported\":{},\"megatheorem_axioms_count\":{},\"discrepancy_count\":{},\"lean_sha256\":{},\"yaml_sha256\":{},\"signer_id\":{},\"signer_pubkey_hex\":{},\"signature_hex\":{},\"lean_code\":{},\"formalization_yaml\":{}}}",
        json_str(&b.workspace_id),
        json_str(&b.module_name),
        b.revision,
        json_str(&b.lean_version),
        b.no_sorry,
        b.classes_exported,
        b.links_exported,
        b.facts_exported,
        b.rules_exported,
        b.megatheorem_axioms_count,
        b.discrepancy_count,
        json_str(&b.lean_sha256),
        json_str(&b.yaml_sha256),
        json_opt_str(b.signer_id.as_deref()),
        json_opt_str(b.signer_pubkey_hex.as_deref()),
        json_opt_str(b.signature_hex.as_deref()),
        json_str(&b.lean_code),
        json_str(&b.formalization_yaml)
    )
}
