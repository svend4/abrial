//! Stage 11: Cryptographic Trust Layer & Human-vs-Machine Governance (`INFO90` streamlined).
//!
//! Enforces three core invariants at the semantic engine level:
//! 1. **Cryptographic identity (RFC 8032 Ed25519):** every actor has a validated 32-byte Ed25519
//!    public key, and every governance transition is signed and appended to a SHA-256 + Ed25519
//!    hash-chained `TrustLedger`.
//! 2. **Strict `Human` vs `Machine` (AI) boundary:** a `Machine` actor may ONLY submit `Draft`
//!    proposals. It cannot hold `Guardian`/`Steward` roles, cannot approve `Draft -> Canon`,
//!    cannot file appeals, and cannot resolve appeals.
//! 3. **Independent human review + atomic rule verification:** `Draft -> Canon` requires an
//!    independent non-revoked `Human` `Guardian`/`Steward` (`reviewer_id != author_id`) AND
//!    atomic execution of the proposal DDL against active `:RULE` / `REQUIRE` / `ENSURE` contracts.

use crate::ddl::load_ddl;
use crate::ed25519::{validate_public_key_hex, verify_signature_hex, Ed25519Keypair};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::FactId;
use crate::matrix_graph::SourceAnchor;
use crate::sha256::sha256_hex;
use crate::storage::Network;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Genesis sentinel hash for the first entry in `TrustStore::ledger`.
pub const TRUST_GENESIS_HASH: &str = "GENESIS";

/// Distinguishes human accountability from automated/AI agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActorKind {
    Human,
    Machine,
}

impl ActorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Machine => "machine",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "human" | "person" | "user" => Some(Self::Human),
            "machine" | "ai" | "bot" | "agent" | "llm" => Some(Self::Machine),
            _ => None,
        }
    }
}

/// Governance role assigned to a registered actor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustRole {
    Reader = 1,
    Author = 2,
    Guardian = 3,
    Steward = 4,
}

impl TrustRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reader => "reader",
            Self::Author => "author",
            Self::Guardian => "guardian",
            Self::Steward => "steward",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "reader" | "viewer" | "observer" => Some(Self::Reader),
            "author" | "contributor" | "editor" => Some(Self::Author),
            "guardian" | "reviewer" | "verifier" => Some(Self::Guardian),
            "steward" | "admin" | "owner" => Some(Self::Steward),
            _ => None,
        }
    }
}

/// Registered actor identity bound to an Ed25519 public key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorRecord {
    pub actor_id: String,
    pub display_name: String,
    pub kind: ActorKind,
    pub role: TrustRole,
    pub public_key_hex: String,
    pub registered_at: u64,
    pub revoked: bool,
    pub revoked_at: Option<u64>,
    pub revoked_reason: Option<String>,
}

/// Lifecycle state of a governance proposal (`Draft -> Canon / Rejected -> Appealed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProposalStatus {
    Draft,
    Canon,
    Rejected,
    Appealed,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Canon => "canon",
            Self::Rejected => "rejected",
            Self::Appealed => "appealed",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "draft" => Some(Self::Draft),
            "canon" | "approved" => Some(Self::Canon),
            "rejected" => Some(Self::Rejected),
            "appealed" | "contested" => Some(Self::Appealed),
            _ => None,
        }
    }
}

/// Resolution status of a formal appeal on a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppealOutcome {
    Pending,
    Upheld,
    Dismissed,
}

impl AppealOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Upheld => "upheld",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pending" => Some(Self::Pending),
            "upheld" | "accepted" => Some(Self::Upheld),
            "dismissed" | "denied" | "rejected" => Some(Self::Dismissed),
            _ => None,
        }
    }
}

/// One formal human appeal against a `Canon` or `Rejected` governance decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppealRecord {
    pub appeal_id: String,
    pub appellant_id: String,
    pub rationale: String,
    pub filed_at: u64,
    pub appellant_signature_hex: String,
    pub outcome: AppealOutcome,
    pub resolver_id: Option<String>,
    pub resolution_note: Option<String>,
    pub resolved_at: Option<u64>,
    pub resolver_signature_hex: Option<String>,
}

/// A cryptographically attested knowledge proposal awaiting or having passed review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GovernanceProposal {
    pub id: String,
    pub title: String,
    pub ddl: String,
    pub rationale: String,
    pub source_anchors: Vec<SourceAnchor>,
    pub author_id: String,
    pub author_kind: ActorKind,
    pub status: ProposalStatus,
    pub prior_status_before_appeal: Option<ProposalStatus>,
    pub created_at: u64,
    pub author_signature_hex: String,
    pub reviewer_id: Option<String>,
    pub review_note: Option<String>,
    pub reviewed_at: Option<u64>,
    pub review_signature_hex: Option<String>,
    pub applied_fact_ids: Vec<FactId>,
    pub applied_tx_hash: Option<String>,
    pub appeals: Vec<AppealRecord>,
}

/// One append-only, SHA-256 hash-chained and Ed25519-signed event in the `TrustLedger`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedTrustEvent {
    pub seq: u64,
    pub timestamp: u64,
    pub action: String,
    pub actor_id: String,
    pub actor_kind: ActorKind,
    pub proposal_id: Option<String>,
    pub summary: String,
    pub payload_hash: String,
    pub prev_hash: String,
    pub event_hash: String,
    pub public_key_hex: String,
    pub signature_hex: String,
}

/// How the caller supplies cryptographic proof for a trust action.
#[derive(Debug, Clone)]
pub enum SigningProof {
    /// Non-custodial: caller signs `canonical_trust_message(...)` externally and sends hex signature.
    ExternalSignatureHex(String),
    /// Direct/local signing: caller supplies their 64-char hex Ed25519 seed; engine verifies
    /// derived pubkey matches the actor's registered public key and computes a real RFC 8032 signature.
    SeedHex(String),
}

/// Filter parameters for querying the compliance trust audit ledger.
#[derive(Debug, Clone, Default)]
pub struct AuditLedgerFilter {
    pub performed_by: Option<String>,
    pub actor_kind: Option<ActorKind>,
    pub action: Option<String>,
    pub proposal_id: Option<String>,
    pub since: Option<u64>,
    pub until: Option<u64>,
}

/// Diagnostic detailing a tampered or invalid event discovered during ledger verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTrustEvent {
    pub seq: u64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
}

/// Result of full cryptographic verification of `TrustStore::ledger` (SHA-256 chain + Ed25519).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustVerificationReport {
    pub valid: bool,
    pub checked_events: usize,
    pub valid_signatures: usize,
    pub invalid_events: Vec<InvalidTrustEvent>,
    pub head_hash: String,
    pub actors_count: usize,
    pub proposals_count: usize,
}

/// Persistent trust state embedded inside `Network` and persisted to `trust.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustStore {
    pub actors: BTreeMap<String, ActorRecord>,
    pub proposals: BTreeMap<String, GovernanceProposal>,
    pub ledger: Vec<SignedTrustEvent>,
    pub next_proposal_seq: u64,
    pub next_appeal_seq: u64,
    /// Maps each fact created by an approved `Canon` proposal back to its `proposal.id`.
    pub fact_proposal_index: HashMap<FactId, String>,
    /// Facts whose governing proposal was later upheld on appeal (marked contested/suspended).
    pub contested_facts: HashSet<FactId>,
}

impl TrustStore {
    pub fn head_hash(&self) -> String {
        self.ledger
            .last()
            .map(|e| e.event_hash.clone())
            .unwrap_or_else(|| TRUST_GENESIS_HASH.to_string())
    }

    pub fn next_event_seq(&self) -> u64 {
        self.ledger.last().map(|e| e.seq + 1).unwrap_or(1)
    }

    /// Rebuilds secondary indexes (`fact_proposal_index`, `contested_facts`, sequence counters)
    /// after deserializing `TrustStore` from disk.
    pub fn rebuild_indexes(&mut self) {
        self.fact_proposal_index.clear();
        self.contested_facts.clear();
        let mut max_prop = self.next_proposal_seq;
        let mut max_app = self.next_appeal_seq;
        for prop in self.proposals.values() {
            if let Some(num) = prop
                .id
                .strip_prefix("prop-")
                .and_then(|s| s.parse::<u64>().ok())
            {
                max_prop = max_prop.max(num);
            }
            let has_upheld_canon_appeal = prop.applied_tx_hash.is_some()
                && prop
                    .appeals
                    .iter()
                    .any(|a| a.outcome == AppealOutcome::Upheld);
            for &fid in &prop.applied_fact_ids {
                self.fact_proposal_index.insert(fid, prop.id.clone());
                if has_upheld_canon_appeal {
                    self.contested_facts.insert(fid);
                }
            }
            for app in &prop.appeals {
                if let Some(num) = app
                    .appeal_id
                    .strip_prefix("app-")
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    max_app = max_app.max(num);
                }
            }
        }
        self.next_proposal_seq = max_prop;
        self.next_appeal_seq = max_app;
    }
}

/// Canonical deterministic signing payload shared across Core, Server, CLI, and WASM clients.
pub fn canonical_trust_message(
    action: &str,
    proposal_id: &str,
    actor_id: &str,
    timestamp: u64,
    payload_hash: &str,
    prev_hash: &str,
) -> String {
    format!(
        "abrial-trust-v1|{action}|{proposal_id}|{actor_id}|{timestamp}|{payload_hash}|{prev_hash}"
    )
}

/// Computes the deterministic SHA-256 event hash chaining `SignedTrustEvent` entries.
pub fn compute_trust_event_hash(
    seq: u64,
    timestamp: u64,
    action: &str,
    actor_id: &str,
    proposal_id: Option<&str>,
    payload_hash: &str,
    prev_hash: &str,
    signature_hex: &str,
) -> String {
    let pid = proposal_id.unwrap_or("-");
    let raw = format!(
        "{seq}|{timestamp}|{action}|{actor_id}|{pid}|{payload_hash}|{prev_hash}|{signature_hex}"
    );
    sha256_hex(raw.as_bytes())
}

fn trust_err(code: &str, msg: impl Into<String>) -> AbrialError {
    AbrialError::TrustViolation {
        code: code.to_string(),
        message: msg.into(),
    }
}

fn verify_or_sign(
    actor: &ActorRecord,
    canonical_msg: &str,
    proof: &SigningProof,
) -> AbrialResult<String> {
    if actor.revoked {
        return Err(trust_err(
            "ACTOR_REVOKED",
            format!(
                "Actor '{}' key has been revoked and cannot sign actions",
                actor.actor_id
            ),
        ));
    }
    match proof {
        SigningProof::ExternalSignatureHex(sig_hex) => {
            let trimmed = sig_hex.trim().to_ascii_lowercase();
            verify_signature_hex(&actor.public_key_hex, canonical_msg.as_bytes(), &trimmed)
                .map_err(|e| {
                    trust_err(
                        "INVALID_SIGNATURE",
                        format!(
                            "Ed25519 signature verification failed for actor '{}': {e}",
                            actor.actor_id
                        ),
                    )
                })?;
            Ok(trimmed)
        }
        SigningProof::SeedHex(seed_hex) => {
            let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                trust_err("INVALID_SIGNING_SEED", format!("Invalid Ed25519 seed: {e}"))
            })?;
            if kp.public_key_hex() != actor.public_key_hex {
                return Err(trust_err(
                    "KEY_MISMATCH",
                    format!(
                        "Supplied signing seed does not match registered Ed25519 public key for actor '{}'",
                        actor.actor_id
                    ),
                ));
            }
            let sig_hex = kp.sign_hex(canonical_msg.as_bytes());
            // Always verify our own signature end-to-end as a runtime self-check.
            verify_signature_hex(&actor.public_key_hex, canonical_msg.as_bytes(), &sig_hex)
                .map_err(|e| {
                    trust_err(
                        "SIGNATURE_SELF_CHECK_FAILED",
                        format!("Ed25519 self-check failed: {e}"),
                    )
                })?;
            Ok(sig_hex)
        }
    }
}

fn validate_actor_id(actor_id: &str) -> AbrialResult<String> {
    let trimmed = actor_id.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        return Err(trust_err(
            "INVALID_ACTOR_ID",
            "actor_id must be 1..=96 characters",
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '@' | ':'))
    {
        return Err(trust_err(
            "INVALID_ACTOR_ID",
            "actor_id may contain only ASCII letters, digits, '_', '-', '.', '@', ':'",
        ));
    }
    Ok(trimmed.to_string())
}

impl Network {
    /// Returns a read-only reference to the embedded cryptographic `TrustStore`.
    pub fn trust(&self) -> &TrustStore {
        &self.trust
    }

    /// Replaces the embedded `TrustStore` (used by `DiskStore` when loading `trust.json`).
    pub fn set_trust_store(&mut self, mut store: TrustStore) {
        store.rebuild_indexes();
        self.trust = store;
    }

    /// Registers an actor (`Human` or `Machine`) with a validated Ed25519 public key.
    ///
    /// Enforces the hard invariant that `ActorKind::Machine` can NEVER hold `Guardian` or `Steward`.
    #[allow(clippy::too_many_arguments)]
    pub fn trust_register_actor(
        &mut self,
        actor_id: &str,
        display_name: &str,
        kind: ActorKind,
        role: TrustRole,
        public_key_hex: &str,
        timestamp: u64,
        self_sign_proof: Option<&SigningProof>,
    ) -> AbrialResult<ActorRecord> {
        let id = validate_actor_id(actor_id)?;
        if kind == ActorKind::Machine && role >= TrustRole::Guardian {
            return Err(trust_err(
                "MACHINE_CANNOT_HOLD_GUARDIAN_ROLE",
                format!(
                    "Machine actor '{id}' cannot be assigned role '{}' (only Human actors may be Guardian or Steward)",
                    role.as_str()
                ),
            ));
        }
        let pk_norm = public_key_hex.trim().to_ascii_lowercase();
        validate_public_key_hex(&pk_norm).map_err(|e| {
            trust_err(
                "INVALID_PUBLIC_KEY",
                format!("Invalid Ed25519 public key for actor '{id}': {e}"),
            )
        })?;
        if self.trust.actors.contains_key(&id) {
            return Err(trust_err(
                "ACTOR_ALREADY_EXISTS",
                format!("Actor '{id}' is already registered"),
            ));
        }

        let record = ActorRecord {
            actor_id: id.clone(),
            display_name: if display_name.trim().is_empty() {
                id.clone()
            } else {
                display_name.trim().to_string()
            },
            kind,
            role,
            public_key_hex: pk_norm.clone(),
            registered_at: timestamp,
            revoked: false,
            revoked_at: None,
            revoked_reason: None,
        };

        // If a self-attestation signing proof is provided, verify and append a signed ledger event.
        if let Some(proof) = self_sign_proof {
            let prev_hash = self.trust.head_hash();
            let payload_hash = sha256_hex(
                format!(
                    "register|{}|{}|{}|{}",
                    record.actor_id,
                    record.kind.as_str(),
                    record.role.as_str(),
                    record.public_key_hex
                )
                .as_bytes(),
            );
            let msg = canonical_trust_message(
                "register_actor",
                "-",
                &record.actor_id,
                timestamp,
                &payload_hash,
                &prev_hash,
            );
            let sig_hex = verify_or_sign(&record, &msg, proof)?;
            let seq = self.trust.next_event_seq();
            let event_hash = compute_trust_event_hash(
                seq,
                timestamp,
                "register_actor",
                &record.actor_id,
                None,
                &payload_hash,
                &prev_hash,
                &sig_hex,
            );
            self.trust.ledger.push(SignedTrustEvent {
                seq,
                timestamp,
                action: "register_actor".to_string(),
                actor_id: record.actor_id.clone(),
                actor_kind: record.kind,
                proposal_id: None,
                summary: format!(
                    "Registered {} actor '{}' with role '{}'",
                    record.kind.as_str(),
                    record.actor_id,
                    record.role.as_str()
                ),
                payload_hash,
                prev_hash,
                event_hash,
                public_key_hex: record.public_key_hex.clone(),
                signature_hex: sig_hex,
            });
        }

        self.trust.actors.insert(id, record.clone());
        Ok(record)
    }

    /// Revokes an actor's Ed25519 key so it can no longer sign new drafts, reviews, or appeals.
    pub fn trust_revoke_actor(
        &mut self,
        target_actor_id: &str,
        revoked_by: &str,
        reason: &str,
        timestamp: u64,
        proof: &SigningProof,
    ) -> AbrialResult<ActorRecord> {
        let revoker = self.trust.actors.get(revoked_by).cloned().ok_or_else(|| {
            trust_err("ACTOR_NOT_FOUND", format!("Actor '{revoked_by}' not found"))
        })?;
        if revoker.kind != ActorKind::Human || revoker.role < TrustRole::Guardian {
            return Err(trust_err(
                "INSUFFICIENT_TRUST_ROLE",
                "Only a non-revoked Human Guardian or Steward may revoke an actor key",
            ));
        }
        if !self.trust.actors.contains_key(target_actor_id) {
            return Err(trust_err(
                "ACTOR_NOT_FOUND",
                format!("Target actor '{target_actor_id}' not found"),
            ));
        }

        let prev_hash = self.trust.head_hash();
        let payload_hash = sha256_hex(format!("revoke|{target_actor_id}|{reason}").as_bytes());
        let msg = canonical_trust_message(
            "revoke_actor",
            "-",
            &revoker.actor_id,
            timestamp,
            &payload_hash,
            &prev_hash,
        );
        let sig_hex = verify_or_sign(&revoker, &msg, proof)?;

        let target = self.trust.actors.get_mut(target_actor_id).unwrap();
        target.revoked = true;
        target.revoked_at = Some(timestamp);
        target.revoked_reason = Some(reason.trim().to_string());
        let updated = target.clone();

        let seq = self.trust.next_event_seq();
        let event_hash = compute_trust_event_hash(
            seq,
            timestamp,
            "revoke_actor",
            &revoker.actor_id,
            None,
            &payload_hash,
            &prev_hash,
            &sig_hex,
        );
        self.trust.ledger.push(SignedTrustEvent {
            seq,
            timestamp,
            action: "revoke_actor".to_string(),
            actor_id: revoker.actor_id.clone(),
            actor_kind: revoker.kind,
            proposal_id: None,
            summary: format!("Revoked actor '{target_actor_id}': {}", reason.trim()),
            payload_hash,
            prev_hash,
            event_hash,
            public_key_hex: revoker.public_key_hex,
            signature_hex: sig_hex,
        });

        Ok(updated)
    }

    /// Submits a cryptographically signed `Draft` proposal (allowed for both `Human` and `Machine`
    /// actors with role `>= Author`). Never mutates the live `Network` canon!
    #[allow(clippy::too_many_arguments)]
    pub fn trust_submit_draft(
        &mut self,
        author_id: &str,
        title: &str,
        ddl: &str,
        rationale: &str,
        source_anchors: Vec<SourceAnchor>,
        timestamp: u64,
        proof: &SigningProof,
    ) -> AbrialResult<GovernanceProposal> {
        let author = self.trust.actors.get(author_id).cloned().ok_or_else(|| {
            trust_err("ACTOR_NOT_FOUND", format!("Actor '{author_id}' not found"))
        })?;
        if author.role < TrustRole::Author {
            return Err(trust_err(
                "INSUFFICIENT_TRUST_ROLE",
                format!(
                    "Actor '{}' has role '{}' and cannot submit drafts (requires Author or higher)",
                    author.actor_id,
                    author.role.as_str()
                ),
            ));
        }
        if ddl.trim().is_empty() {
            return Err(trust_err(
                "EMPTY_PROPOSAL_DDL",
                "Proposal DDL cannot be empty",
            ));
        }

        let next_num = self.trust.next_proposal_seq + 1;
        let prop_id = format!("prop-{next_num:04}");
        let prev_hash = self.trust.head_hash();
        let payload_hash = sha256_hex(
            format!(
                "draft|{prop_id}|{}|{}|{}",
                title.trim(),
                ddl.trim(),
                rationale.trim()
            )
            .as_bytes(),
        );
        let msg = canonical_trust_message(
            "submit_draft",
            &prop_id,
            &author.actor_id,
            timestamp,
            &payload_hash,
            &prev_hash,
        );
        let sig_hex = verify_or_sign(&author, &msg, proof)?;

        self.trust.next_proposal_seq = next_num;
        let proposal = GovernanceProposal {
            id: prop_id.clone(),
            title: if title.trim().is_empty() {
                format!("Proposal {prop_id}")
            } else {
                title.trim().to_string()
            },
            ddl: ddl.trim().to_string(),
            rationale: rationale.trim().to_string(),
            source_anchors,
            author_id: author.actor_id.clone(),
            author_kind: author.kind,
            status: ProposalStatus::Draft,
            prior_status_before_appeal: None,
            created_at: timestamp,
            author_signature_hex: sig_hex.clone(),
            reviewer_id: None,
            review_note: None,
            reviewed_at: None,
            review_signature_hex: None,
            applied_fact_ids: Vec::new(),
            applied_tx_hash: None,
            appeals: Vec::new(),
        };

        let seq = self.trust.next_event_seq();
        let event_hash = compute_trust_event_hash(
            seq,
            timestamp,
            "submit_draft",
            &author.actor_id,
            Some(&prop_id),
            &payload_hash,
            &prev_hash,
            &sig_hex,
        );
        self.trust.ledger.push(SignedTrustEvent {
            seq,
            timestamp,
            action: "submit_draft".to_string(),
            actor_id: author.actor_id.clone(),
            actor_kind: author.kind,
            proposal_id: Some(prop_id.clone()),
            summary: format!(
                "{} '{}' submitted Draft '{}': {}",
                author.kind.as_str(),
                author.actor_id,
                prop_id,
                proposal.title
            ),
            payload_hash,
            prev_hash,
            event_hash,
            public_key_hex: author.public_key_hex,
            signature_hex: sig_hex,
        });

        self.trust.proposals.insert(prop_id, proposal.clone());
        Ok(proposal)
    }

    /// Independent Human Guardian review (`approve == true` promotes `Draft -> Canon` atomically
    /// with active `:RULE` validation; `approve == false` transitions `Draft -> Rejected`).
    pub fn trust_review_proposal(
        &mut self,
        proposal_id: &str,
        reviewer_id: &str,
        approve: bool,
        note: &str,
        timestamp: u64,
        proof: &SigningProof,
    ) -> AbrialResult<GovernanceProposal> {
        let reviewer = self.trust.actors.get(reviewer_id).cloned().ok_or_else(|| {
            trust_err(
                "ACTOR_NOT_FOUND",
                format!("Reviewer '{reviewer_id}' not found"),
            )
        })?;

        // Invariant 1: Machine actors can NEVER review or promote to Canon!
        if reviewer.kind != ActorKind::Human {
            return Err(trust_err(
                "MACHINE_CANNOT_APPROVE_CANON",
                format!(
                    "Machine actor '{}' is forbidden from reviewing or promoting proposals to Canon (Human Guardian required)",
                    reviewer.actor_id
                ),
            ));
        }
        // Invariant 2: Must hold Guardian or Steward role.
        if reviewer.role < TrustRole::Guardian {
            return Err(trust_err(
                "INSUFFICIENT_TRUST_ROLE",
                format!(
                    "Actor '{}' has role '{}' (requires Guardian or Steward to review proposals)",
                    reviewer.actor_id,
                    reviewer.role.as_str()
                ),
            ));
        }

        let prop_snapshot = self
            .trust
            .proposals
            .get(proposal_id)
            .cloned()
            .ok_or_else(|| {
                trust_err(
                    "PROPOSAL_NOT_FOUND",
                    format!("Proposal '{proposal_id}' not found"),
                )
            })?;

        if prop_snapshot.status != ProposalStatus::Draft {
            return Err(trust_err(
                "INVALID_PROPOSAL_STATE",
                format!(
                    "Proposal '{}' is in state '{}' (expected 'draft')",
                    prop_snapshot.id,
                    prop_snapshot.status.as_str()
                ),
            ));
        }

        // Invariant 3: Reviewer must be independent of the author.
        if reviewer.actor_id == prop_snapshot.author_id {
            return Err(trust_err(
                "SELF_REVIEW_FORBIDDEN",
                format!(
                    "Actor '{}' cannot review their own proposal '{}' (independent Human Guardian required)",
                    reviewer.actor_id, prop_snapshot.id
                ),
            ));
        }

        let action = if approve {
            "review_approve"
        } else {
            "review_reject"
        };
        let prev_hash = self.trust.head_hash();
        let payload_hash = sha256_hex(
            format!(
                "{action}|{}|{}|{}",
                prop_snapshot.id,
                prop_snapshot.ddl,
                note.trim()
            )
            .as_bytes(),
        );
        let msg = canonical_trust_message(
            action,
            &prop_snapshot.id,
            &reviewer.actor_id,
            timestamp,
            &payload_hash,
            &prev_hash,
        );
        let sig_hex = verify_or_sign(&reviewer, &msg, proof)?;

        let mut applied_fact_ids = Vec::new();
        let mut applied_tx_hash = None;

        if approve {
            // Atomically execute proposal DDL on a clone so rule rollbacks leave canon untouched.
            let before_ids: HashSet<FactId> = self.facts.keys().copied().collect();
            let mut probe = self.clone();
            let load_rep = load_ddl(&mut probe, &prop_snapshot.ddl, true)?;
            for (&fid, rec) in &probe.facts {
                if !before_ids.contains(&fid) && !rec.is_nucleo && !rec.is_event {
                    applied_fact_ids.push(fid);
                }
            }
            applied_fact_ids.sort();
            let tx_hash = sha256_hex(
                format!(
                    "canon|{}|{}|facts={}|loaded_facts={}|loaded_rules={}",
                    prop_snapshot.id,
                    reviewer.actor_id,
                    applied_fact_ids.len(),
                    load_rep.facts_loaded,
                    load_rep.rules_loaded
                )
                .as_bytes(),
            );
            applied_tx_hash = Some(tx_hash);
            // Commit probed network state back into `self` (preserving existing `self.trust`).
            let saved_trust = std::mem::take(&mut self.trust);
            *self = probe;
            self.trust = saved_trust;
        }

        let prop = self.trust.proposals.get_mut(proposal_id).unwrap();
        prop.status = if approve {
            ProposalStatus::Canon
        } else {
            ProposalStatus::Rejected
        };
        prop.reviewer_id = Some(reviewer.actor_id.clone());
        prop.review_note = Some(note.trim().to_string());
        prop.reviewed_at = Some(timestamp);
        prop.review_signature_hex = Some(sig_hex.clone());
        if approve {
            prop.applied_fact_ids = applied_fact_ids.clone();
            prop.applied_tx_hash = applied_tx_hash;
        }
        let updated = prop.clone();

        if approve {
            for fid in applied_fact_ids {
                self.trust
                    .fact_proposal_index
                    .insert(fid, updated.id.clone());
            }
        }

        let seq = self.trust.next_event_seq();
        let event_hash = compute_trust_event_hash(
            seq,
            timestamp,
            action,
            &reviewer.actor_id,
            Some(&updated.id),
            &payload_hash,
            &prev_hash,
            &sig_hex,
        );
        self.trust.ledger.push(SignedTrustEvent {
            seq,
            timestamp,
            action: action.to_string(),
            actor_id: reviewer.actor_id.clone(),
            actor_kind: reviewer.kind,
            proposal_id: Some(updated.id.clone()),
            summary: if approve {
                format!(
                    "Human Guardian '{}' approved '{}' into Canon ({} facts applied)",
                    reviewer.actor_id,
                    updated.id,
                    updated.applied_fact_ids.len()
                )
            } else {
                format!(
                    "Human Guardian '{}' rejected '{}': {}",
                    reviewer.actor_id,
                    updated.id,
                    note.trim()
                )
            },
            payload_hash,
            prev_hash,
            event_hash,
            public_key_hex: reviewer.public_key_hex,
            signature_hex: sig_hex,
        });

        Ok(updated)
    }

    /// Files a signed human appeal against a `Canon` or `Rejected` proposal.
    pub fn trust_file_appeal(
        &mut self,
        proposal_id: &str,
        appellant_id: &str,
        rationale: &str,
        timestamp: u64,
        proof: &SigningProof,
    ) -> AbrialResult<GovernanceProposal> {
        let appellant = self
            .trust
            .actors
            .get(appellant_id)
            .cloned()
            .ok_or_else(|| {
                trust_err(
                    "ACTOR_NOT_FOUND",
                    format!("Appellant '{appellant_id}' not found"),
                )
            })?;
        if appellant.kind != ActorKind::Human {
            return Err(trust_err(
                "MACHINE_CANNOT_APPEAL",
                format!(
                    "Machine actor '{}' cannot file formal governance appeals",
                    appellant.actor_id
                ),
            ));
        }
        if appellant.role < TrustRole::Author {
            return Err(trust_err(
                "INSUFFICIENT_TRUST_ROLE",
                "Filing an appeal requires role Author or higher",
            ));
        }
        if rationale.trim().is_empty() {
            return Err(trust_err(
                "EMPTY_APPEAL_RATIONALE",
                "Appeal rationale cannot be empty",
            ));
        }

        let prop_snapshot = self
            .trust
            .proposals
            .get(proposal_id)
            .cloned()
            .ok_or_else(|| {
                trust_err(
                    "PROPOSAL_NOT_FOUND",
                    format!("Proposal '{proposal_id}' not found"),
                )
            })?;
        if !matches!(
            prop_snapshot.status,
            ProposalStatus::Canon | ProposalStatus::Rejected
        ) {
            return Err(trust_err(
                "INVALID_PROPOSAL_STATE",
                format!(
                    "Proposal '{}' is '{}' — only 'canon' or 'rejected' proposals may be appealed",
                    prop_snapshot.id,
                    prop_snapshot.status.as_str()
                ),
            ));
        }

        let next_app = self.trust.next_appeal_seq + 1;
        let appeal_id = format!("app-{next_app:04}");
        let prev_hash = self.trust.head_hash();
        let payload_hash = sha256_hex(
            format!(
                "appeal|{}|{appeal_id}|{}",
                prop_snapshot.id,
                rationale.trim()
            )
            .as_bytes(),
        );
        let msg = canonical_trust_message(
            "file_appeal",
            &prop_snapshot.id,
            &appellant.actor_id,
            timestamp,
            &payload_hash,
            &prev_hash,
        );
        let sig_hex = verify_or_sign(&appellant, &msg, proof)?;

        self.trust.next_appeal_seq = next_app;
        let prop = self.trust.proposals.get_mut(proposal_id).unwrap();
        prop.prior_status_before_appeal = Some(prop.status);
        prop.status = ProposalStatus::Appealed;
        prop.appeals.push(AppealRecord {
            appeal_id: appeal_id.clone(),
            appellant_id: appellant.actor_id.clone(),
            rationale: rationale.trim().to_string(),
            filed_at: timestamp,
            appellant_signature_hex: sig_hex.clone(),
            outcome: AppealOutcome::Pending,
            resolver_id: None,
            resolution_note: None,
            resolved_at: None,
            resolver_signature_hex: None,
        });
        let updated = prop.clone();

        let seq = self.trust.next_event_seq();
        let event_hash = compute_trust_event_hash(
            seq,
            timestamp,
            "file_appeal",
            &appellant.actor_id,
            Some(&updated.id),
            &payload_hash,
            &prev_hash,
            &sig_hex,
        );
        self.trust.ledger.push(SignedTrustEvent {
            seq,
            timestamp,
            action: "file_appeal".to_string(),
            actor_id: appellant.actor_id.clone(),
            actor_kind: appellant.kind,
            proposal_id: Some(updated.id.clone()),
            summary: format!(
                "Human '{}' filed appeal '{}' on '{}': {}",
                appellant.actor_id,
                appeal_id,
                updated.id,
                rationale.trim()
            ),
            payload_hash,
            prev_hash,
            event_hash,
            public_key_hex: appellant.public_key_hex,
            signature_hex: sig_hex,
        });

        Ok(updated)
    }

    /// Resolves a pending appeal by an independent Human Guardian or Steward (`uphold` vs `dismiss`).
    pub fn trust_resolve_appeal(
        &mut self,
        proposal_id: &str,
        resolver_id: &str,
        uphold: bool,
        note: &str,
        timestamp: u64,
        proof: &SigningProof,
    ) -> AbrialResult<GovernanceProposal> {
        let resolver = self.trust.actors.get(resolver_id).cloned().ok_or_else(|| {
            trust_err(
                "ACTOR_NOT_FOUND",
                format!("Resolver '{resolver_id}' not found"),
            )
        })?;
        if resolver.kind != ActorKind::Human {
            return Err(trust_err(
                "MACHINE_CANNOT_RESOLVE_APPEAL",
                format!(
                    "Machine actor '{}' cannot adjudicate governance appeals",
                    resolver.actor_id
                ),
            ));
        }
        if resolver.role < TrustRole::Guardian {
            return Err(trust_err(
                "INSUFFICIENT_TRUST_ROLE",
                "Resolving an appeal requires a Human Guardian or Steward",
            ));
        }

        let prop_snapshot = self
            .trust
            .proposals
            .get(proposal_id)
            .cloned()
            .ok_or_else(|| {
                trust_err(
                    "PROPOSAL_NOT_FOUND",
                    format!("Proposal '{proposal_id}' not found"),
                )
            })?;
        if prop_snapshot.status != ProposalStatus::Appealed {
            return Err(trust_err(
                "INVALID_PROPOSAL_STATE",
                format!(
                    "Proposal '{}' is '{}' (expected 'appealed')",
                    prop_snapshot.id,
                    prop_snapshot.status.as_str()
                ),
            ));
        }
        let Some(pending_app) = prop_snapshot
            .appeals
            .iter()
            .rev()
            .find(|a| a.outcome == AppealOutcome::Pending)
        else {
            return Err(trust_err(
                "NO_PENDING_APPEAL",
                format!("Proposal '{}' has no pending appeal", prop_snapshot.id),
            ));
        };
        if resolver.actor_id == pending_app.appellant_id {
            return Err(trust_err(
                "SELF_APPEAL_RESOLUTION_FORBIDDEN",
                "Appellant cannot adjudicate their own appeal",
            ));
        }
        if prop_snapshot.reviewer_id.as_deref() == Some(resolver.actor_id.as_str())
            && resolver.role != TrustRole::Steward
        {
            return Err(trust_err(
                "CONFLICT_OF_INTEREST_REVIEWER",
                "Original reviewer cannot resolve an appeal against their own decision (another Guardian or a Steward is required)",
            ));
        }

        let prev_hash = self.trust.head_hash();
        let outcome_str = if uphold { "upheld" } else { "dismissed" };
        let payload_hash = sha256_hex(
            format!(
                "resolve_appeal|{}|{}|{outcome_str}|{}",
                prop_snapshot.id,
                pending_app.appeal_id,
                note.trim()
            )
            .as_bytes(),
        );
        let msg = canonical_trust_message(
            "resolve_appeal",
            &prop_snapshot.id,
            &resolver.actor_id,
            timestamp,
            &payload_hash,
            &prev_hash,
        );
        let sig_hex = verify_or_sign(&resolver, &msg, proof)?;

        let prior = prop_snapshot.prior_status_before_appeal.unwrap_or_else(|| {
            if prop_snapshot.applied_tx_hash.is_some() {
                ProposalStatus::Canon
            } else {
                ProposalStatus::Rejected
            }
        });

        let prop = self.trust.proposals.get_mut(proposal_id).unwrap();
        let app_id = {
            let app = prop
                .appeals
                .iter_mut()
                .rev()
                .find(|a| a.outcome == AppealOutcome::Pending)
                .unwrap();
            app.outcome = if uphold {
                AppealOutcome::Upheld
            } else {
                AppealOutcome::Dismissed
            };
            app.resolver_id = Some(resolver.actor_id.clone());
            app.resolution_note = Some(note.trim().to_string());
            app.resolved_at = Some(timestamp);
            app.resolver_signature_hex = Some(sig_hex.clone());
            app.appeal_id.clone()
        };

        let contested_fids: Vec<FactId> = if uphold {
            match prior {
                ProposalStatus::Canon => {
                    prop.status = ProposalStatus::Rejected;
                    prop.applied_fact_ids.clone()
                }
                ProposalStatus::Rejected => {
                    // Reopen rejected draft so an independent Guardian can re-review it.
                    prop.status = ProposalStatus::Draft;
                    prop.reviewer_id = None;
                    prop.review_note = None;
                    prop.reviewed_at = None;
                    prop.review_signature_hex = None;
                    Vec::new()
                }
                other => {
                    prop.status = other;
                    Vec::new()
                }
            }
        } else {
            prop.status = prior;
            Vec::new()
        };
        let updated = prop.clone();

        for fid in contested_fids {
            self.trust.contested_facts.insert(fid);
        }

        let seq = self.trust.next_event_seq();
        let event_hash = compute_trust_event_hash(
            seq,
            timestamp,
            "resolve_appeal",
            &resolver.actor_id,
            Some(&updated.id),
            &payload_hash,
            &prev_hash,
            &sig_hex,
        );
        self.trust.ledger.push(SignedTrustEvent {
            seq,
            timestamp,
            action: "resolve_appeal".to_string(),
            actor_id: resolver.actor_id.clone(),
            actor_kind: resolver.kind,
            proposal_id: Some(updated.id.clone()),
            summary: format!(
                "Human '{}' resolved appeal '{}' on '{}' as {outcome_str} (status -> {})",
                resolver.actor_id,
                app_id,
                updated.id,
                updated.status.as_str()
            ),
            payload_hash,
            prev_hash,
            event_hash,
            public_key_hex: resolver.public_key_hex,
            signature_hex: sig_hex,
        });

        Ok(updated)
    }

    /// Queries the `TrustLedger` by optional actor, actor kind, action, proposal, and time window.
    pub fn trust_query_audit(&self, filter: &AuditLedgerFilter) -> Vec<SignedTrustEvent> {
        self.trust
            .ledger
            .iter()
            .filter(|ev| {
                if let Some(ref who) = filter.performed_by {
                    if !ev.actor_id.eq_ignore_ascii_case(who.trim()) {
                        return false;
                    }
                }
                if let Some(kind) = filter.actor_kind {
                    if ev.actor_kind != kind {
                        return false;
                    }
                }
                if let Some(ref act) = filter.action {
                    if !ev.action.eq_ignore_ascii_case(act.trim()) {
                        return false;
                    }
                }
                if let Some(ref pid) = filter.proposal_id {
                    if ev.proposal_id.as_deref() != Some(pid.trim()) {
                        return false;
                    }
                }
                if let Some(since) = filter.since {
                    if ev.timestamp < since {
                        return false;
                    }
                }
                if let Some(until) = filter.until {
                    if ev.timestamp > until {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect()
    }

    /// Cryptographically verifies every SHA-256 hash-chain link and every RFC 8032 Ed25519 signature
    /// in `self.trust.ledger`.
    pub fn verify_trust_ledger(&self) -> TrustVerificationReport {
        verify_trust_store(&self.trust)
    }
}

/// Standalone cryptographic verifier over any `TrustStore` (usable offline in CLI & WASM).
pub fn verify_trust_store(store: &TrustStore) -> TrustVerificationReport {
    let mut expected_prev = TRUST_GENESIS_HASH.to_string();
    let mut valid_signatures = 0usize;
    let mut invalid_events = Vec::new();

    for (idx, ev) in store.ledger.iter().enumerate() {
        let expected_seq = (idx as u64) + 1;
        if ev.seq != expected_seq {
            invalid_events.push(InvalidTrustEvent {
                seq: ev.seq,
                action: ev.action.clone(),
                actor_id: ev.actor_id.clone(),
                reason: format!("sequence gap: expected seq {expected_seq}, got {}", ev.seq),
            });
            expected_prev = ev.event_hash.clone();
            continue;
        }
        if ev.prev_hash != expected_prev {
            invalid_events.push(InvalidTrustEvent {
                seq: ev.seq,
                action: ev.action.clone(),
                actor_id: ev.actor_id.clone(),
                reason: format!(
                    "broken SHA-256 chain link: expected prev_hash '{expected_prev}', got '{}'",
                    ev.prev_hash
                ),
            });
            expected_prev = ev.event_hash.clone();
            continue;
        }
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
            invalid_events.push(InvalidTrustEvent {
                seq: ev.seq,
                action: ev.action.clone(),
                actor_id: ev.actor_id.clone(),
                reason: "tampered event_hash (SHA-256 mismatch)".to_string(),
            });
            expected_prev = ev.event_hash.clone();
            continue;
        }

        if let Some(actor) = store.actors.get(&ev.actor_id) {
            if actor.public_key_hex != ev.public_key_hex {
                invalid_events.push(InvalidTrustEvent {
                    seq: ev.seq,
                    action: ev.action.clone(),
                    actor_id: ev.actor_id.clone(),
                    reason: "event public_key_hex does not match registered actor key".to_string(),
                });
                expected_prev = ev.event_hash.clone();
                continue;
            }
        }

        let canonical_msg = canonical_trust_message(
            &ev.action,
            ev.proposal_id.as_deref().unwrap_or("-"),
            &ev.actor_id,
            ev.timestamp,
            &ev.payload_hash,
            &ev.prev_hash,
        );
        match verify_signature_hex(
            &ev.public_key_hex,
            canonical_msg.as_bytes(),
            &ev.signature_hex,
        ) {
            Ok(()) => {
                valid_signatures += 1;
            }
            Err(e) => {
                invalid_events.push(InvalidTrustEvent {
                    seq: ev.seq,
                    action: ev.action.clone(),
                    actor_id: ev.actor_id.clone(),
                    reason: format!("invalid Ed25519 signature: {e}"),
                });
            }
        }

        expected_prev = ev.event_hash.clone();
    }

    TrustVerificationReport {
        valid: invalid_events.is_empty(),
        checked_events: store.ledger.len(),
        valid_signatures,
        invalid_events,
        head_hash: store.head_hash(),
        actors_count: store.actors.len(),
        proposals_count: store.proposals.len(),
    }
}
