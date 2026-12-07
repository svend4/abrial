//! Stage 11: 5-Level Audience-Projected Provenance (`Executive -> Manager -> Analyst -> Evidence -> Auditor`).
//!
//! Unifies Abrial's rule provenance (`FactProvenance`), virtual relation derivation trees
//! (`DerivationNode`), counterfactual `Why-Not`, 5-factor confidence calibration (`@CONF`),
//! temporal bounds (`@VALID`/`@TTL`), Graph-Matrix `SourceAnchor`s (`Mentioned != Applicable`),
//! and RFC 8032 `Ed25519` governance attestations into five tailored audience views + a
//! self-contained cryptographically verifiable Auditor compliance bundle.

use crate::ed25519::{verify_signature_hex, Ed25519Keypair};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{FactId, ObjectId, Value};
use crate::json::JsonValue;
use crate::matrix_graph::{EpistemicStatus, SourceAnchor};
use crate::prob_causal::ConfidenceFactors;
use crate::provenance::WhyNotSuggestion;
use crate::sha256::sha256_hex;
use crate::storage::Network;
use crate::temporal::TemporalMeta;
use crate::trust::{
    canonical_trust_message, compute_trust_event_hash, verify_trust_store, AppealOutcome,
    GovernanceProposal, ProposalStatus, SignedTrustEvent,
};
use crate::vr::{DerivationNode, QueryOptions};
use std::collections::HashSet;

/// The five audience-tailored explanation projections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudienceLevel {
    Executive,
    Manager,
    Analyst,
    Evidence,
    Auditor,
}

impl AudienceLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Executive => "executive",
            Self::Manager => "manager",
            Self::Analyst => "analyst",
            Self::Evidence => "evidence",
            Self::Auditor => "auditor",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "executive" | "exec" | "1" | "l1" => Some(Self::Executive),
            "manager" | "mgr" | "2" | "l2" => Some(Self::Manager),
            "analyst" | "technical" | "3" | "l3" => Some(Self::Analyst),
            "evidence" | "sources" | "4" | "l4" => Some(Self::Evidence),
            "auditor" | "compliance" | "5" | "l5" => Some(Self::Auditor),
            _ => None,
        }
    }
}

/// Request specification for 5-Level Audience Provenance.
#[derive(Debug, Clone, Default)]
pub struct ProvenanceLevelsRequest {
    pub fact_id: Option<FactId>,
    pub query: Option<String>,
    pub why_not_expr: Option<String>,
    pub is_event: bool,
    /// When `None`, returns all 5 levels; otherwise populates only the requested level.
    pub level: Option<AudienceLevel>,
    /// Output language: `"ru"` (default) or `"en"`.
    pub locale: String,
    /// Optional timestamp for temporal freshness decay in `@CONF`.
    pub now_ts: Option<i64>,
    /// Optional 64-char hex Ed25519 seed to cryptographically co-sign the Auditor bundle.
    pub bundle_signing_seed_hex: Option<String>,
    /// Optional label for the bundle signer (e.g. `"auditor_node"`).
    pub bundle_signer_id: Option<String>,
}

/// Level 1 (Executive): crisp decision verdict, confidence & risk summary, human-signoff badge.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutiveProjection {
    pub headline: String,
    pub summary: String,
    pub verdict: String,
    pub confidence_score: f64,
    pub escalation_decision: String,
    pub signed_by_human_guardian: bool,
    pub has_active_appeal: bool,
    pub recommendations: Vec<String>,
}

/// Governance lineage summary for Level 2 (Manager) and Level 4 (Evidence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GovernanceLineage {
    pub proposal_id: String,
    pub title: String,
    pub status: String,
    pub author_id: String,
    pub author_kind: String,
    pub reviewer_id: Option<String>,
    pub review_note: Option<String>,
    pub appeals_count: usize,
    pub active_appeal: bool,
    pub contested: bool,
}

/// Level 2 (Manager): business rules, contracts, rejected branches, Why-Not fixes & sign-off flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagerProjection {
    pub root_trigger: Option<String>,
    pub derived_by_rule: Option<String>,
    pub failed_rule: Option<String>,
    pub failed_contract: Option<String>,
    pub rollback_reason: Option<String>,
    pub rejected_alternatives: Vec<String>,
    pub counterfactual_fixes: Vec<WhyNotSuggestion>,
    pub governance: Option<GovernanceLineage>,
    pub operational_summary: String,
}

/// Level 3 (Analyst): formal derivation trees, 5-factor `@CONF`, temporal window, execution trace.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalystProjection {
    pub confidence_score: f64,
    pub ci_low: f64,
    pub ci_high: f64,
    pub confidence_factors: ConfidenceFactors,
    pub confidence_source: Option<String>,
    pub temporal: Option<TemporalMeta>,
    pub derivation_trees: Vec<DerivationNode>,
    pub matched_rows: Vec<String>,
    pub execution_trace: Vec<String>,
}

/// One ground fact cited as supporting evidence (keeping `Mentioned != Applicable` explicit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceFactItem {
    pub fact_id: u64,
    pub relation: String,
    pub fact_text: String,
    pub epistemic_status: String,
    pub is_applicable_claim: bool,
    pub proposal_id: Option<String>,
}

/// Level 4 (Evidence): concrete source anchors, base `REAL` facts, and epistemic distinction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceProjection {
    pub supporting_facts: Vec<EvidenceFactItem>,
    pub source_anchors: Vec<SourceAnchor>,
    pub epistemic_warning: Option<String>,
    pub review_rationales: Vec<String>,
}

/// Level 5 (Auditor): tamper-evident cryptographic compliance bundle (`SHA-256` + `Ed25519`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditorProjection {
    pub bundle_version: String,
    pub target_kind: String,
    pub target_summary: String,
    pub verdict: String,
    pub tx_hash: Option<String>,
    pub trust_ledger_head_hash: String,
    pub trust_ledger_valid: bool,
    pub checked_signatures: usize,
    pub ed25519_all_valid: bool,
    pub supporting_fact_digests: Vec<String>,
    pub related_trust_events: Vec<SignedTrustEvent>,
    pub bundle_sha256: String,
    pub bundle_signer_id: Option<String>,
    pub bundle_signer_pubkey_hex: Option<String>,
    pub bundle_signature_hex: Option<String>,
    pub markdown_report: String,
}

/// Complete 5-Level Audience-Projected Provenance report.
#[derive(Debug, Clone, PartialEq)]
pub struct ProvenanceLevelsReport {
    pub target_kind: String,
    pub target_summary: String,
    pub locale: String,
    pub verdict: String,
    pub executive: Option<ExecutiveProjection>,
    pub manager: Option<ManagerProjection>,
    pub analyst: Option<AnalystProjection>,
    pub evidence: Option<EvidenceProjection>,
    pub auditor: Option<AuditorProjection>,
}

/// Result of offline cryptographic verification of an exported `AuditorProjection` JSON bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditorBundleCheck {
    pub valid: bool,
    pub bundle_sha256_valid: bool,
    pub bundle_signature_present: bool,
    pub bundle_signature_valid: Option<bool>,
    pub checked_events: usize,
    pub valid_event_signatures: usize,
    pub errors: Vec<String>,
}

fn normalize_locale(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("en") {
        "en".to_string()
    } else {
        "ru".to_string()
    }
}

fn format_fact_readable(net: &Network, fid: FactId) -> Option<(String, String, String, bool)> {
    let f = net.fact(fid)?;
    let ldef = net.link_def(f.link_id)?;
    let args: Vec<String> = f
        .args
        .iter()
        .map(|&oid| {
            if let Some(obj) = net.object(oid) {
                if let Some(ref val) = obj.value {
                    match val {
                        Value::Str(s) => format!("\"{s}\""),
                        Value::Int(i) => i.to_string(),
                        Value::Num(n) => format!("{n}"),
                    }
                } else {
                    obj.name.clone().unwrap_or_else(|| format!("#{oid}"))
                }
            } else {
                format!("#{oid}")
            }
        })
        .collect();
    let text = format!("{}({})", ldef.name, args.join(", "));

    // Infer epistemic status from any aspect named `Status` or string matching EpistemicStatus.
    let mut status = EpistemicStatus::Declared;
    for (idx, &oid) in f.args.iter().enumerate() {
        let is_status_slot = ldef
            .aspects
            .get(idx)
            .is_some_and(|a| a.name.eq_ignore_ascii_case("status"));
        if let Some(Value::Str(s)) = net.object(oid).and_then(|o| o.value.as_ref()) {
            if is_status_slot {
                if let Some(st) = EpistemicStatus::parse(s) {
                    status = st;
                    break;
                }
            }
        }
    }
    if ldef.name.eq_ignore_ascii_case("MentionsNorm") && status == EpistemicStatus::Declared {
        status = EpistemicStatus::Mentioned;
    }
    let is_applicable = ldef.name.to_ascii_lowercase().contains("applicable")
        || status == EpistemicStatus::HumanVerified;

    Some((
        ldef.name.clone(),
        text,
        status.as_str().to_string(),
        is_applicable,
    ))
}

fn collect_source_anchors_for_objects(
    net: &Network,
    entity_ids: &HashSet<ObjectId>,
) -> Vec<SourceAnchor> {
    let mut anchors = Vec::new();
    let Some(anchor_link) = net.link_id("SourceAnchor") else {
        return anchors;
    };
    let mut seen = HashSet::new();
    for fid in net.facts_of_link(anchor_link) {
        let Some(f) = net.fact(fid) else {
            continue;
        };
        if !entity_ids.is_empty() && !f.args.iter().any(|oid| entity_ids.contains(oid)) {
            continue;
        }
        // Expected layout: SourceAnchor(From, To, File, Anchor, Version, Hash) or generic string slots.
        let mut strings: Vec<String> = Vec::new();
        for &oid in &f.args {
            if let Some(Value::Str(s)) = net.object(oid).and_then(|o| o.value.as_ref()) {
                strings.push(s.clone());
            }
        }
        if strings.len() >= 2 {
            let file = strings[0].clone();
            let anchor = strings[1].clone();
            let version = strings.get(2).cloned().unwrap_or_default();
            let content_hash = strings.get(3).cloned();
            let key = format!("{file}|{anchor}|{version}");
            if seen.insert(key) {
                anchors.push(SourceAnchor {
                    file,
                    anchor,
                    version,
                    content_hash,
                    note: None,
                });
            }
        }
    }
    anchors
}

fn collect_fact_ids_from_derivation(node: &DerivationNode, out: &mut Vec<FactId>) {
    if let Some(fid) = node.fact_id {
        if !out.contains(&fid) {
            out.push(fid);
        }
    }
    for ch in &node.children {
        collect_fact_ids_from_derivation(ch, out);
    }
}

fn governance_lineage_for(prop: &GovernanceProposal, is_contested: bool) -> GovernanceLineage {
    let active_appeal = prop
        .appeals
        .iter()
        .any(|a| a.outcome == AppealOutcome::Pending);
    GovernanceLineage {
        proposal_id: prop.id.clone(),
        title: prop.title.clone(),
        status: prop.status.as_str().to_string(),
        author_id: prop.author_id.clone(),
        author_kind: prop.author_kind.as_str().to_string(),
        reviewer_id: prop.reviewer_id.clone(),
        review_note: prop.review_note.clone(),
        appeals_count: prop.appeals.len(),
        active_appeal,
        contested: is_contested,
    }
}

/// Computes canonical SHA-256 digest of an Auditor compliance bundle payload.
pub fn compute_auditor_bundle_sha256(
    target_kind: &str,
    target_summary: &str,
    verdict: &str,
    tx_hash: Option<&str>,
    trust_ledger_head_hash: &str,
    supporting_fact_digests: &[String],
    related_trust_events: &[SignedTrustEvent],
) -> String {
    let facts_joined = supporting_fact_digests.join("\n");
    let facts_digest = sha256_hex(facts_joined.as_bytes());
    let events_joined: String = related_trust_events
        .iter()
        .map(|e| format!("{}:{}:{}", e.seq, e.event_hash, e.signature_hex))
        .collect::<Vec<_>>()
        .join("\n");
    let events_digest = sha256_hex(events_joined.as_bytes());
    let canonical = format!(
        "abrial-audit-v1|{}|{}|{}|{}|{}|{}|{}",
        target_kind,
        target_summary,
        verdict,
        tx_hash.unwrap_or("-"),
        trust_ledger_head_hash,
        facts_digest,
        events_digest
    );
    sha256_hex(canonical.as_bytes())
}

impl Network {
    /// Generates a 5-Level Audience-Projected Provenance report (`Executive -> Auditor`)
    /// for a stored `fact_id`, a `REAL`/`VIRT` `query`, or a counterfactual `why_not_expr`.
    pub fn project_provenance_levels(
        &self,
        req: &ProvenanceLevelsRequest,
    ) -> AbrialResult<ProvenanceLevelsReport> {
        let locale = normalize_locale(&req.locale);
        let is_ru = locale == "ru";

        // 1. Gather raw signals depending on target mode.
        let target_kind: String;
        let target_summary: String;
        let mut verdict: String;

        let mut confidence_score = 0.85_f64;
        let mut ci_low = 0.78_f64;
        let mut ci_high = 0.92_f64;
        let mut confidence_factors = ConfidenceFactors::default();
        let mut confidence_source: Option<String> = None;
        let mut escalation = "APPROVE".to_string();
        let mut temporal: Option<TemporalMeta> = None;

        let mut root_trigger: Option<String> = None;
        let mut derived_by_rule: Option<String> = None;
        let mut failed_rule: Option<String> = None;
        let mut failed_contract: Option<String> = None;
        let mut rollback_reason: Option<String> = None;
        let mut rejected_alternatives: Vec<String> = Vec::new();
        let mut counterfactual_fixes: Vec<WhyNotSuggestion> = Vec::new();
        let mut execution_trace: Vec<String> = Vec::new();
        let mut derivation_trees: Vec<DerivationNode> = Vec::new();
        let mut matched_rows: Vec<String> = Vec::new();
        let mut tx_hash: Option<String> = None;

        let mut supporting_fids: Vec<FactId> = Vec::new();
        let mut involved_objects: HashSet<ObjectId> = HashSet::new();
        let mut linked_proposal: Option<GovernanceProposal> = None;
        let mut is_contested = false;

        if let Some(fid) = req.fact_id {
            let Some(fact) = self.fact(fid) else {
                return Err(AbrialError::Query(format!("fact #{fid} not found")));
            };
            target_kind = "fact".to_string();
            let (_, fact_text, _, _) = format_fact_readable(self, fid).unwrap_or_else(|| {
                (
                    "?".to_string(),
                    format!("fact#{fid}"),
                    "declared".to_string(),
                    false,
                )
            });
            target_summary = format!("#{fid}: {fact_text}");
            supporting_fids.push(fid);
            for &oid in &fact.args {
                involved_objects.insert(oid);
            }

            if let Ok(conf) = self.evaluate_fact_confidence(fid, req.now_ts) {
                confidence_score = conf.score;
                ci_low = conf.ci_low;
                ci_high = conf.ci_high;
                confidence_factors = conf.factors;
                confidence_source = conf.source;
                escalation = conf.decision;
            }
            temporal = self.fact_temporal.get(&fid).cloned();

            if let Some(prov) = self.why_fact(fid) {
                root_trigger = Some(prov.root_trigger.clone());
                derived_by_rule = prov.derived_by_rule.clone();
                execution_trace = prov.steps_summary.clone();
                rejected_alternatives = prov.rejected_alternatives.clone();
                tx_hash = Some(prov.tx_hash.clone());
            }

            if let Some(pid) = self.trust.fact_proposal_index.get(&fid) {
                linked_proposal = self.trust.proposals.get(pid).cloned();
            }
            is_contested = self.trust.contested_facts.contains(&fid);

            verdict = if is_contested {
                "CONTESTED_APPEAL_UPHELD".to_string()
            } else if let Some(ref prop) = linked_proposal {
                match prop.status {
                    ProposalStatus::Canon => "VERIFIED_CANON".to_string(),
                    ProposalStatus::Appealed => "APPEALED".to_string(),
                    ProposalStatus::Draft => "UNVERIFIED_DRAFT".to_string(),
                    ProposalStatus::Rejected => "REJECTED".to_string(),
                }
            } else if derived_by_rule.is_some() {
                "DERIVED_BY_RULE".to_string()
            } else {
                "STORED_FACT".to_string()
            };
        } else if let Some(ref expr) = req.query {
            let trimmed = expr.trim();
            if trimmed.is_empty() {
                return Err(AbrialError::Query(
                    "query expression cannot be empty".to_string(),
                ));
            }
            target_kind = "query".to_string();
            target_summary = trimmed.to_string();
            let qres = self.query_str(
                trimmed,
                QueryOptions {
                    allow_open_scan: true,
                    record_trace: true,
                    max_depth: 64,
                    max_steps: 50_000,
                },
            )?;
            for row in &qres.rows {
                let row_str = if row.bindings.is_empty() {
                    trimmed.to_string()
                } else {
                    row.bindings
                        .iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                matched_rows.push(row_str);
                for &oid in row.object_ids.values() {
                    involved_objects.insert(oid);
                }
                if let Some(ref deriv) = row.trace {
                    collect_fact_ids_from_derivation(deriv, &mut supporting_fids);
                    derivation_trees.push(deriv.clone());
                }
            }
            // Also gather referenced objects from the query's supporting facts (or link fallback for recursive VIRT).
            for &fid in &supporting_fids {
                if let Some(f) = self.fact(fid) {
                    for &oid in &f.args {
                        involved_objects.insert(oid);
                    }
                    if linked_proposal.is_none() {
                        if let Some(pid) = self.trust.fact_proposal_index.get(&fid) {
                            linked_proposal = self.trust.proposals.get(pid).cloned();
                        }
                    }
                    if self.trust.contested_facts.contains(&fid) {
                        is_contested = true;
                    }
                }
            }
            // If recursive tabled VIRT returned rows without leaf fact IDs, attach relation-level trace.
            if !qres.rows.is_empty() {
                execution_trace.push(format!(
                    "Query '{}' matched {} row(s) with derivation provenance",
                    trimmed,
                    qres.rows.len()
                ));
                if let Some(first_fid) = supporting_fids.first().copied() {
                    if let Ok(conf) = self.evaluate_fact_confidence(first_fid, req.now_ts) {
                        confidence_score = conf.score;
                        ci_low = conf.ci_low;
                        ci_high = conf.ci_high;
                        confidence_factors = conf.factors;
                        confidence_source = conf.source;
                        escalation = conf.decision;
                    }
                }
                verdict = if is_contested {
                    "CONTESTED_APPEAL_UPHELD".to_string()
                } else if linked_proposal
                    .as_ref()
                    .is_some_and(|p| p.status == ProposalStatus::Canon)
                {
                    "VERIFIED_CANON".to_string()
                } else {
                    "DERIVED_VERIFIED".to_string()
                };
            } else {
                confidence_score = 0.0;
                ci_low = 0.0;
                ci_high = 0.0;
                escalation = "DECLINE".to_string();
                verdict = "NOT_PROVED".to_string();
                execution_trace.push(format!("Query '{}' returned 0 matching rows", trimmed));
            }
        } else if let Some(ref expr) = req.why_not_expr {
            let trimmed = expr.trim();
            if trimmed.is_empty() {
                return Err(AbrialError::Query(
                    "why_not_expr cannot be empty".to_string(),
                ));
            }
            target_kind = "why_not".to_string();
            target_summary = trimmed.to_string();
            let wn = self.explain_why_not(trimmed, req.is_event)?;
            failed_rule = wn.failed_rule.clone();
            failed_contract = wn.failed_contract.clone();
            rollback_reason = wn.rollback_reason.clone();
            execution_trace = wn.trace.clone();
            counterfactual_fixes = wn.suggestions.clone();
            if wn.succeeded {
                verdict = "WOULD_SUCCEED".to_string();
                confidence_score = 0.95;
                ci_low = 0.90;
                ci_high = 1.0;
                escalation = "APPROVE".to_string();
            } else {
                verdict = "REJECTED_ROLLBACK".to_string();
                confidence_score = 0.0;
                ci_low = 0.0;
                ci_high = 0.0;
                escalation = "DECLINE".to_string();
            }
        } else {
            return Err(AbrialError::Query(
                "One of 'fact_id', 'query', or 'why_not_expr' is required".to_string(),
            ));
        }

        // 2. Collect Evidence facts & SourceAnchors.
        let mut supporting_facts: Vec<EvidenceFactItem> = Vec::new();
        for &fid in &supporting_fids {
            if let Some((rel, text, status, is_app)) = format_fact_readable(self, fid) {
                supporting_facts.push(EvidenceFactItem {
                    fact_id: fid.get(),
                    relation: rel,
                    fact_text: text,
                    epistemic_status: status,
                    is_applicable_claim: is_app,
                    proposal_id: self.trust.fact_proposal_index.get(&fid).cloned(),
                });
            }
        }

        let mut source_anchors = collect_source_anchors_for_objects(self, &involved_objects);
        if let Some(ref prop) = linked_proposal {
            for a in &prop.source_anchors {
                if !source_anchors
                    .iter()
                    .any(|x| x.file == a.file && x.anchor == a.anchor)
                {
                    source_anchors.push(a.clone());
                }
            }
        }

        // Epistemic check: warn if facts are only `mentioned` without `applicable`/`human_verified`.
        let has_mentioned_only = !supporting_facts.is_empty()
            && supporting_facts
                .iter()
                .all(|f| f.epistemic_status == "mentioned" || !f.is_applicable_claim);
        let epistemic_warning = if has_mentioned_only
            && supporting_facts
                .iter()
                .any(|f| f.epistemic_status == "mentioned")
        {
            Some(if is_ru {
                "Разделение Mentioned ≠ Applicable: найдено только упоминание нормы/источника без независимого подтверждения применимости.".to_string()
            } else {
                "Mentioned != Applicable boundary: only source citations/mentions were found without an independent applicability verification.".to_string()
            })
        } else {
            None
        };

        // 3. Trust ledger verification & governance lineage.
        let trust_check = verify_trust_store(&self.trust);
        let governance = linked_proposal
            .as_ref()
            .map(|p| governance_lineage_for(p, is_contested));
        let signed_by_human_guardian = linked_proposal.as_ref().is_some_and(|p| {
            p.status == ProposalStatus::Canon
                && p.reviewer_id.is_some()
                && p.review_signature_hex.is_some()
                && !is_contested
        });
        let has_active_appeal = governance.as_ref().is_some_and(|g| g.active_appeal);

        let mut review_rationales = Vec::new();
        let related_trust_events: Vec<SignedTrustEvent> = if let Some(ref prop) = linked_proposal {
            if !prop.rationale.is_empty() {
                review_rationales.push(format!(
                    "[Draft by {} ({})] {}",
                    prop.author_id,
                    prop.author_kind.as_str(),
                    prop.rationale
                ));
            }
            if let (Some(rev), Some(note)) = (&prop.reviewer_id, &prop.review_note) {
                review_rationales.push(format!("[Human Review by {rev}] {note}"));
            }
            for app in &prop.appeals {
                review_rationales.push(format!(
                    "[Appeal {} by {} ({})] {}",
                    app.appeal_id,
                    app.appellant_id,
                    app.outcome.as_str(),
                    app.rationale
                ));
            }
            self.trust
                .ledger
                .iter()
                .filter(|ev| ev.proposal_id.as_deref() == Some(prop.id.as_str()))
                .cloned()
                .collect()
        } else {
            // Include latest workspace ledger events (up to 10) for workspace-wide auditability.
            let start = self.trust.ledger.len().saturating_sub(10);
            self.trust.ledger[start..].to_vec()
        };

        if tx_hash.is_none() {
            tx_hash = linked_proposal
                .as_ref()
                .and_then(|p| p.applied_tx_hash.clone());
        }

        // Downgrade verdict if trust ledger itself is tampered.
        if !trust_check.valid {
            verdict = "TRUST_LEDGER_TAMPERED".to_string();
        }

        // 4. Construct Level 1 (Executive).
        let mut recommendations = Vec::new();
        if !trust_check.valid {
            recommendations.push(if is_ru {
                "КРИТИЧНО: обнаружено нарушение целостности крипто-журнала (SHA-256 / Ed25519) — требуется аудит."
                    .to_string()
            } else {
                "CRITICAL: cryptographic trust ledger integrity failure detected — stop and audit."
                    .to_string()
            });
        }
        if verdict == "REJECTED_ROLLBACK" {
            if let Some(first_fix) = counterfactual_fixes.first() {
                recommendations.push(if is_ru {
                    format!(
                        "Операция отклонена правилом. Проверенный способ исправления: {}",
                        first_fix.description
                    )
                } else {
                    format!(
                        "Operation rolled back by rule. Verified counterfactual fix: {}",
                        first_fix.description
                    )
                });
            }
        } else if !signed_by_human_guardian && target_kind == "fact" {
            recommendations.push(if is_ru {
                "Факт ещё не прошёл независимое утверждение Human Guardian в контуре Draft → Canon."
                    .to_string()
            } else {
                "Fact has not yet been independently signed into Canon by a Human Guardian."
                    .to_string()
            });
        }
        if let Some(ref warn) = epistemic_warning {
            recommendations.push(warn.clone());
        }
        if recommendations.is_empty() {
            recommendations.push(if is_ru {
                "Логический вывод и крипто-целостность подтверждены; дополнительных действий не требуется."
                    .to_string()
            } else {
                "Logical derivation and cryptographic integrity verified; no immediate action required."
                    .to_string()
            });
        }

        let exec_headline = if is_ru {
            format!("Вердикт: {verdict} — {target_summary}")
        } else {
            format!("Verdict: {verdict} — {target_summary}")
        };
        let exec_summary = if is_ru {
            format!(
                "Цель ({target_kind}) получила вердикт {verdict}. Калиброванная уверенность: {:.0}% (решение: {escalation}). Независимая человеческая подпись Canon: {}. Активные апелляции: {}.",
                confidence_score * 100.0,
                if signed_by_human_guardian { "да" } else { "нет" },
                if has_active_appeal { "есть" } else { "нет" }
            )
        } else {
            format!(
                "Target ({target_kind}) evaluated as {verdict}. Calibrated confidence: {:.0}% (policy: {escalation}). Independent Human Guardian Canon sign-off: {}. Active appeals: {}.",
                confidence_score * 100.0,
                if signed_by_human_guardian { "yes" } else { "no" },
                if has_active_appeal { "yes" } else { "no" }
            )
        };

        let executive = ExecutiveProjection {
            headline: exec_headline,
            summary: exec_summary,
            verdict: verdict.clone(),
            confidence_score,
            escalation_decision: escalation,
            signed_by_human_guardian,
            has_active_appeal,
            recommendations,
        };

        // 5. Construct Level 2 (Manager).
        let operational_summary = if is_ru {
            if let Some(ref reason) = rollback_reason {
                format!(
                    "Транзакция откачена правилом {}: {reason}. Найдено {} проверенных контрафактических вариантов.",
                    failed_rule.as_deref().unwrap_or("—"),
                    counterfactual_fixes.len()
                )
            } else if let Some(ref gov) = governance {
                format!(
                    "Контур управления: предложение {} ({}) создано {} ({}), ревьюер: {}, апелляций: {}.",
                    gov.proposal_id,
                    gov.status,
                    gov.author_id,
                    gov.author_kind,
                    gov.reviewer_id.as_deref().unwrap_or("ожидает Human Guardian"),
                    gov.appeals_count
                )
            } else if let Some(ref rule) = derived_by_rule {
                format!(
                    "Факт выведен активным правилом '{rule}' по триггеру '{}'.",
                    root_trigger.as_deref().unwrap_or("—")
                )
            } else {
                format!(
                    "Найдено {} подтверждающих фактов и {} строк вывода без откатов.",
                    supporting_facts.len(),
                    matched_rows.len()
                )
            }
        } else if let Some(ref reason) = rollback_reason {
            format!(
                "Transaction rolled back by rule {}: {reason}. Found {} verified counterfactual adjustment(s).",
                failed_rule.as_deref().unwrap_or("—"),
                counterfactual_fixes.len()
            )
        } else if let Some(ref gov) = governance {
            format!(
                "Governance trail: proposal {} ({}) authored by {} ({}), reviewer: {}, appeals: {}.",
                gov.proposal_id,
                gov.status,
                gov.author_id,
                gov.author_kind,
                gov.reviewer_id.as_deref().unwrap_or("pending Human Guardian"),
                gov.appeals_count
            )
        } else if let Some(ref rule) = derived_by_rule {
            format!(
                "Fact derived by active production rule '{rule}' from trigger '{}'.",
                root_trigger.as_deref().unwrap_or("—")
            )
        } else {
            format!(
                "Resolved with {} supporting fact(s) and {} matched row(s).",
                supporting_facts.len(),
                matched_rows.len()
            )
        };

        let manager = ManagerProjection {
            root_trigger,
            derived_by_rule,
            failed_rule,
            failed_contract,
            rollback_reason,
            rejected_alternatives,
            counterfactual_fixes,
            governance,
            operational_summary,
        };

        // 6. Construct Level 3 (Analyst).
        let analyst = AnalystProjection {
            confidence_score,
            ci_low,
            ci_high,
            confidence_factors,
            confidence_source,
            temporal,
            derivation_trees,
            matched_rows,
            execution_trace,
        };

        // 7. Construct Level 4 (Evidence).
        let evidence = EvidenceProjection {
            supporting_facts: supporting_facts.clone(),
            source_anchors: source_anchors.clone(),
            epistemic_warning,
            review_rationales,
        };

        // 8. Construct Level 5 (Auditor — tamper-evident compliance bundle).
        let supporting_fact_digests: Vec<String> = supporting_facts
            .iter()
            .map(|f| {
                format!(
                    "#{}|{}|{}|{}",
                    f.fact_id, f.relation, f.fact_text, f.epistemic_status
                )
            })
            .collect();

        let bundle_sha256 = compute_auditor_bundle_sha256(
            &target_kind,
            &target_summary,
            &verdict,
            tx_hash.as_deref(),
            &trust_check.head_hash,
            &supporting_fact_digests,
            &related_trust_events,
        );

        let (bundle_signer_id, bundle_signer_pubkey_hex, bundle_signature_hex) =
            if let Some(ref seed_hex) = req.bundle_signing_seed_hex {
                let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                    AbrialError::TrustViolation {
                        code: "INVALID_SIGNING_SEED".to_string(),
                        message: format!("Invalid bundle signing seed: {e}"),
                    }
                })?;
                let sig = kp.sign_hex(bundle_sha256.as_bytes());
                (
                    Some(
                        req.bundle_signer_id
                            .clone()
                            .unwrap_or_else(|| "auditor".to_string()),
                    ),
                    Some(kp.public_key_hex()),
                    Some(sig),
                )
            } else {
                (None, None, None)
            };

        let mut md = String::new();
        md.push_str(&format!(
            "# Abrial Compliance Audit Bundle (`abrial-audit-v1`)\n\n"
        ));
        md.push_str(&format!(
            "- **Target:** `{target_kind}` — `{target_summary}`\n"
        ));
        md.push_str(&format!("- **Verdict:** `{verdict}`\n"));
        md.push_str(&format!(
            "- **Confidence:** `{:.1}%` (`{}`)\n",
            executive.confidence_score * 100.0,
            executive.escalation_decision
        ));
        md.push_str(&format!(
            "- **Human Guardian Canon Sign-Off:** `{}`\n",
            executive.signed_by_human_guardian
        ));
        md.push_str(&format!(
            "- **Trust Ledger Integrity (SHA-256 + Ed25519):** `{}` (`{}` valid signatures)\n",
            trust_check.valid, trust_check.valid_signatures
        ));
        md.push_str(&format!("- **Bundle SHA-256:** `{bundle_sha256}`\n"));
        if let Some(ref pk) = bundle_signer_pubkey_hex {
            md.push_str(&format!("- **Bundle Ed25519 Signer PubKey:** `{pk}`\n"));
        }
        if let Some(ref sig) = bundle_signature_hex {
            md.push_str(&format!("- **Bundle Ed25519 Signature:** `{sig}`\n"));
        }
        md.push_str("\n## Executive Summary\n\n");
        md.push_str(&executive.summary);
        md.push_str("\n\n## Evidence & Source Anchors\n\n");
        if supporting_facts.is_empty() {
            md.push_str("_No base facts attached._\n");
        } else {
            for f in &supporting_facts {
                md.push_str(&format!(
                    "- Fact `#{}` (`{}`): `{}` [status: `{}`]\n",
                    f.fact_id, f.relation, f.fact_text, f.epistemic_status
                ));
            }
        }
        for a in &source_anchors {
            md.push_str(&format!(
                "- Anchor: `{}` :: `{}` (v`{}`, hash `{}`)\n",
                a.file,
                a.anchor,
                a.version,
                a.content_hash.as_deref().unwrap_or("-")
            ));
        }
        md.push_str("\n## Signed Ed25519 Trust Events\n\n");
        if related_trust_events.is_empty() {
            md.push_str("_No signed trust events recorded yet._\n");
        } else {
            for ev in &related_trust_events {
                md.push_str(&format!(
                    "- `#{} {}` by `{}` (`{}`) — hash `{}` · sig `{}...`\n",
                    ev.seq,
                    ev.action,
                    ev.actor_id,
                    ev.actor_kind.as_str(),
                    &ev.event_hash[..16.min(ev.event_hash.len())],
                    &ev.signature_hex[..16.min(ev.signature_hex.len())]
                ));
            }
        }

        let auditor = AuditorProjection {
            bundle_version: "abrial-audit-v1".to_string(),
            target_kind: target_kind.clone(),
            target_summary: target_summary.clone(),
            verdict: verdict.clone(),
            tx_hash,
            trust_ledger_head_hash: trust_check.head_hash,
            trust_ledger_valid: trust_check.valid,
            checked_signatures: trust_check.valid_signatures,
            ed25519_all_valid: trust_check.valid,
            supporting_fact_digests,
            related_trust_events,
            bundle_sha256,
            bundle_signer_id,
            bundle_signer_pubkey_hex,
            bundle_signature_hex,
            markdown_report: md,
        };

        let want = |lvl: AudienceLevel| req.level.is_none() || req.level == Some(lvl);
        Ok(ProvenanceLevelsReport {
            target_kind,
            target_summary,
            locale,
            verdict,
            executive: want(AudienceLevel::Executive).then_some(executive),
            manager: want(AudienceLevel::Manager).then_some(manager),
            analyst: want(AudienceLevel::Analyst).then_some(analyst),
            evidence: want(AudienceLevel::Evidence).then_some(evidence),
            auditor: want(AudienceLevel::Auditor).then_some(auditor),
        })
    }
}

/// Offline cryptographic verification of an exported `AuditorProjection` JSON bundle
/// (accepts either the root `ProvenanceLevelsReport` object containing `"auditor"` or the `"auditor"` object itself).
pub fn verify_auditor_bundle_json(root: &JsonValue) -> AuditorBundleCheck {
    let b = root
        .get("auditor")
        .filter(|v| !matches!(v, JsonValue::Null))
        .unwrap_or(root);
    let mut errors = Vec::new();

    let target_kind = b
        .get("target_kind")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let target_summary = b
        .get("target_summary")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let verdict = b.get("verdict").and_then(JsonValue::as_str).unwrap_or("");
    let tx_hash = b.get("tx_hash").and_then(JsonValue::as_str);
    let head_hash = b
        .get("trust_ledger_head_hash")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let stored_sha = b
        .get("bundle_sha256")
        .and_then(JsonValue::as_str)
        .unwrap_or("");

    let fact_digests: Vec<String> = b
        .get("supporting_fact_digests")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let mut events = Vec::new();
    let mut valid_event_sigs = 0usize;
    if let Some(arr) = b.get("related_trust_events").and_then(JsonValue::as_array) {
        for item in arr {
            match crate::json::parse_signed_trust_event_json(item) {
                Ok(ev) => {
                    let recomputed_hash = compute_trust_event_hash(
                        ev.seq,
                        ev.timestamp,
                        &ev.action,
                        &ev.actor_id,
                        ev.proposal_id.as_deref(),
                        &ev.payload_hash,
                        &ev.prev_hash,
                        &ev.signature_hex,
                    );
                    if recomputed_hash != ev.event_hash {
                        errors.push(format!("event #{} SHA-256 hash mismatch", ev.seq));
                    } else {
                        let msg = canonical_trust_message(
                            &ev.action,
                            ev.proposal_id.as_deref().unwrap_or("-"),
                            &ev.actor_id,
                            ev.timestamp,
                            &ev.payload_hash,
                            &ev.prev_hash,
                        );
                        match verify_signature_hex(
                            &ev.public_key_hex,
                            msg.as_bytes(),
                            &ev.signature_hex,
                        ) {
                            Ok(()) => valid_event_sigs += 1,
                            Err(e) => errors
                                .push(format!("event #{} Ed25519 signature invalid: {e}", ev.seq)),
                        }
                    }
                    events.push(ev);
                }
                Err(e) => errors.push(format!("malformed trust event in bundle: {e}")),
            }
        }
    }

    let recomputed_bundle_sha = compute_auditor_bundle_sha256(
        target_kind,
        target_summary,
        verdict,
        tx_hash,
        head_hash,
        &fact_digests,
        &events,
    );
    let bundle_sha256_valid = !stored_sha.is_empty() && stored_sha == recomputed_bundle_sha;
    if !bundle_sha256_valid {
        errors.push(format!(
            "bundle_sha256 mismatch (stored '{}', recomputed '{}')",
            stored_sha, recomputed_bundle_sha
        ));
    }

    let sig_hex = b.get("bundle_signature_hex").and_then(JsonValue::as_str);
    let pk_hex = b
        .get("bundle_signer_pubkey_hex")
        .and_then(JsonValue::as_str);
    let (bundle_signature_present, bundle_signature_valid) = match (pk_hex, sig_hex) {
        (Some(pk), Some(sig)) if !pk.is_empty() && !sig.is_empty() => {
            match verify_signature_hex(pk, stored_sha.as_bytes(), sig) {
                Ok(()) => (true, Some(true)),
                Err(e) => {
                    errors.push(format!("bundle Ed25519 signature invalid: {e}"));
                    (true, Some(false))
                }
            }
        }
        _ => (false, None),
    };

    AuditorBundleCheck {
        valid: errors.is_empty(),
        bundle_sha256_valid,
        bundle_signature_present,
        bundle_signature_valid,
        checked_events: events.len(),
        valid_event_signatures: valid_event_sigs,
        errors,
    }
}
