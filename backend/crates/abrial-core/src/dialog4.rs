//! Stage 12: 4-Beat AI2DTab Dialog Pipeline (`L1 Stream -> PLANT -> L2 Draft Plane -> ACCEPT -> L3 Abrial Canon -> RUN -> L4 Action`, with `FETCH` back to `L1`).
//!
//! Security & Governance Invariants:
//! 1. **Zero LFI / RCE:** The command language (`SAY`, `PLANT`, `LOOK`, `GRID`, `COUNTIF`,
//!    `ACCEPT`, `RUN`, `FETCH`) operates strictly in memory over workspace entities and `L1`
//!    stream IDs — filesystem flags (`--file`, `--exec`, `--shell`) are explicitly rejected.
//! 2. **Strict Stage 11 `Human vs Machine` boundary:** Automated distillation (`L1 -> L2`)
//!    and `Machine` actors can ONLY plant `L2` drafts or submit Ed25519-signed `Draft`
//!    proposals into `TrustStore`. Promoting `L2 -> L3 Canon` requires an independent
//!    `Human Guardian` Ed25519 signature (`reviewer_id != author_id`) AND atomic validation
//!    through active `:RULE` constraints.

use crate::ddl::ast::FactAst;
use crate::ddl::{load_ddl, parse_ddl, parse_query_atom, resolve_fact_args};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{FactId, LinkType};
use crate::matrix_graph::SourceAnchor;
use crate::storage::Network;
use crate::trust::{ActorKind, ProposalStatus, SigningProof};
use crate::vr::QueryOptions;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// One message or retrieved `FETCH` evidence block inside the `L1` dialog stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamMessage {
    pub id: String,
    pub speaker: ActorKind,
    pub actor_id: String,
    pub text: String,
    pub timestamp: u64,
    pub source_query: Option<String>,
    pub tags: Vec<String>,
}

/// Lifecycle state of a candidate cell on the `L2` 2D draft plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DraftCellStatus {
    Planted,
    SubmittedReview,
    AcceptedCanon,
    Rejected,
}

impl DraftCellStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planted => "planted",
            Self::SubmittedReview => "submitted_review",
            Self::AcceptedCanon => "accepted_canon",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "planted" | "draft" => Some(Self::Planted),
            "submitted_review" | "review" | "in_review" => Some(Self::SubmittedReview),
            "accepted_canon" | "canon" | "accepted" => Some(Self::AcceptedCanon),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

/// One scored candidate cell on the `L2` 2D draft plane (`row_label × col_label`).
#[derive(Debug, Clone, PartialEq)]
pub struct DraftCell {
    pub cell_id: String,
    pub row_label: String,
    pub col_label: String,
    pub title: String,
    pub candidate_ddl: String,
    pub note: String,
    pub source_l1_ids: Vec<String>,
    pub author_id: String,
    pub author_kind: ActorKind,
    pub status: DraftCellStatus,
    pub score_10: f64,
    pub dry_run_ok: bool,
    pub dry_run_error: Option<String>,
    pub linked_proposal_id: Option<String>,
    pub applied_fact_ids: Vec<FactId>,
    pub created_at: u64,
}

/// One executed action on `L3` recorded in the `L4` Action Log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionLogEntry {
    pub action_id: String,
    pub kind: String,
    pub expr: String,
    pub ok: bool,
    pub summary: String,
    pub output_preview: String,
    pub timestamp: u64,
}

/// Complete persistent 4-layer AI2DTab dialog workspace state embedded inside `Network`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dialog4State {
    pub stream: Vec<StreamMessage>,
    pub cells: BTreeMap<String, DraftCell>,
    pub actions: Vec<ActionLogEntry>,
    pub next_msg_seq: u64,
    pub next_cell_seq: u64,
    pub next_action_seq: u64,
}

impl Dialog4State {
    pub fn rows(&self) -> Vec<String> {
        let set: BTreeSet<String> = self.cells.values().map(|c| c.row_label.clone()).collect();
        set.into_iter().collect()
    }

    pub fn cols(&self) -> Vec<String> {
        let set: BTreeSet<String> = self.cells.values().map(|c| c.col_label.clone()).collect();
        set.into_iter().collect()
    }

    pub fn avg_score_10(&self) -> f64 {
        if self.cells.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.cells.values().map(|c| c.score_10).sum();
        ((sum / self.cells.len() as f64) * 10.0).round() / 10.0
    }

    pub fn rebuild_counters(&mut self) {
        for m in &self.stream {
            if let Some(n) = m.id.strip_prefix("m-").and_then(|s| s.parse::<u64>().ok()) {
                self.next_msg_seq = self.next_msg_seq.max(n);
            }
        }
        for c in self.cells.values() {
            if let Some(n) = c
                .cell_id
                .strip_prefix("c-")
                .and_then(|s| s.parse::<u64>().ok())
            {
                self.next_cell_seq = self.next_cell_seq.max(n);
            }
        }
        for a in &self.actions {
            if let Some(n) = a
                .action_id
                .strip_prefix("a-")
                .and_then(|s| s.parse::<u64>().ok())
            {
                self.next_action_seq = self.next_action_seq.max(n);
            }
        }
    }
}

/// Optional governance credentials passed when invoking `ACCEPT` on an `L2` draft cell.
#[derive(Debug, Clone, Default)]
pub struct Dialog4AcceptContext {
    pub author_proof: Option<SigningProof>,
    pub reviewer_id: Option<String>,
    pub reviewer_proof: Option<SigningProof>,
    pub review_note: Option<String>,
}

/// Structured output returned by `Network::dialog4_exec_command`.
#[derive(Debug, Clone, PartialEq)]
pub struct Dialog4CommandResult {
    pub command: String,
    pub verb: String,
    pub ok: bool,
    pub summary: String,
    pub output_lines: Vec<String>,
    pub created_message_id: Option<String>,
    pub affected_cell_id: Option<String>,
    pub linked_proposal_id: Option<String>,
    pub action_id: Option<String>,
    pub count_value: Option<usize>,
}

/// Result of offline deterministic distillation `L1 -> L2`.
#[derive(Debug, Clone, PartialEq)]
pub struct DistillReport {
    pub scanned_messages: usize,
    pub planted_cells: Vec<DraftCell>,
    pub notes: Vec<String>,
}

fn unsafe_cmd_err(msg: &str) -> AbrialError {
    AbrialError::TrustViolation {
        code: "UNSAFE_DIALOG_COMMAND".to_string(),
        message: msg.to_string(),
    }
}

fn check_command_safety(raw: &str) -> AbrialResult<()> {
    let lower = raw.to_ascii_lowercase();
    for forbidden in ["--file", "--exec", "--shell", "$(", "`", "file://"] {
        if lower.contains(forbidden) {
            return Err(unsafe_cmd_err(&format!(
                "Forbidden token '{forbidden}' rejected: AI2DTab commands operate strictly in memory with zero host file/shell access"
            )));
        }
    }
    Ok(())
}

/// Evaluates candidate DDL on an isolated clone of `net`, returning `(dry_run_ok, error, score_10)`.
fn dry_run_and_score_ddl(
    net: &Network,
    ddl: &str,
    has_l1_sources: bool,
    has_note: bool,
) -> (bool, Option<String>, f64) {
    let trimmed = ddl.trim();
    if trimmed.is_empty() {
        return (false, Some("empty candidate DDL".to_string()), 0.5);
    }

    let mut score = 0.0_f64;
    let parsed_stmts = match parse_ddl(trimmed) {
        Ok(s) => {
            score += 2.5;
            s
        }
        Err(e) => {
            return (false, Some(e.to_string()), 1.0);
        }
    };

    // Check schema grounding: does candidate DDL touch at least one known user class or link?
    let mut grounded_in_schema = false;
    for stmt in &parsed_stmts {
        let s_dbg = format!("{stmt:?}");
        for ldef in net.links() {
            if !ldef.is_nucleo && s_dbg.contains(&ldef.name) {
                grounded_in_schema = true;
                break;
            }
        }
        if !grounded_in_schema {
            for cdef in net.classes() {
                if !cdef.is_nucleo && s_dbg.contains(&cdef.name) {
                    grounded_in_schema = true;
                    break;
                }
            }
        }
    }
    if grounded_in_schema {
        score += 1.0;
    }
    if has_l1_sources {
        score += 1.5;
    }
    if has_note {
        score += 1.0;
    }

    let mut probe = net.clone();
    match load_ddl(&mut probe, trimmed, true) {
        Ok(_) => {
            score += 4.0;
            let rounded = (score.clamp(0.0, 10.0) * 10.0).round() / 10.0;
            (true, None, rounded)
        }
        Err(e) => {
            let rounded = (score.clamp(0.0, 10.0) * 10.0).round() / 10.0;
            (false, Some(e.to_string()), rounded)
        }
    }
}

impl Network {
    /// Returns a read-only reference to the embedded 4-beat `Dialog4State`.
    pub fn dialog4(&self) -> &Dialog4State {
        &self.dialog4
    }

    /// Replaces the embedded `Dialog4State` (used by `DiskStore` when loading `dialog4.json`).
    pub fn set_dialog4_state(&mut self, mut state: Dialog4State) {
        state.rebuild_counters();
        self.dialog4 = state;
    }

    /// Appends a message to the `L1` dialog stream.
    pub fn dialog4_say(
        &mut self,
        speaker: ActorKind,
        actor_id: &str,
        text: &str,
        timestamp: u64,
        source_query: Option<String>,
        tags: Vec<String>,
    ) -> AbrialResult<StreamMessage> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(AbrialError::Query(
                "L1 message text cannot be empty".to_string(),
            ));
        }
        self.dialog4.next_msg_seq += 1;
        let id = format!("m-{:04}", self.dialog4.next_msg_seq);
        let msg = StreamMessage {
            id,
            speaker,
            actor_id: if actor_id.trim().is_empty() {
                "anonymous".to_string()
            } else {
                actor_id.trim().to_string()
            },
            text: trimmed.to_string(),
            timestamp,
            source_query,
            tags,
        };
        self.dialog4.stream.push(msg.clone());
        Ok(msg)
    }

    /// Plants a structured candidate cell into the `L2` 2D draft plane, dry-running its DDL
    /// against active rules on a clone and assigning a deterministic `0..10` score.
    #[allow(clippy::too_many_arguments)]
    pub fn dialog4_plant_cell(
        &mut self,
        row_label: &str,
        col_label: &str,
        title: &str,
        candidate_ddl: &str,
        note: &str,
        source_l1_ids: Vec<String>,
        author_id: &str,
        author_kind: ActorKind,
        timestamp: u64,
    ) -> AbrialResult<DraftCell> {
        check_command_safety(candidate_ddl)?;
        let r = row_label.trim();
        let c = col_label.trim();
        if r.is_empty() || c.is_empty() {
            return Err(AbrialError::Query(
                "PLANT requires non-empty row_label and col_label".to_string(),
            ));
        }

        let (dry_run_ok, dry_run_error, score_10) = dry_run_and_score_ddl(
            self,
            candidate_ddl,
            !source_l1_ids.is_empty(),
            !note.trim().is_empty(),
        );

        self.dialog4.next_cell_seq += 1;
        let cell_id = format!("c-{:04}", self.dialog4.next_cell_seq);
        let cell = DraftCell {
            cell_id: cell_id.clone(),
            row_label: r.to_string(),
            col_label: c.to_string(),
            title: if title.trim().is_empty() {
                format!("{r} × {c}")
            } else {
                title.trim().to_string()
            },
            candidate_ddl: candidate_ddl.trim().to_string(),
            note: note.trim().to_string(),
            source_l1_ids,
            author_id: if author_id.trim().is_empty() {
                "ai_extractor".to_string()
            } else {
                author_id.trim().to_string()
            },
            author_kind,
            status: DraftCellStatus::Planted,
            score_10,
            dry_run_ok,
            dry_run_error,
            linked_proposal_id: None,
            applied_fact_ids: Vec::new(),
            created_at: timestamp,
        };
        self.dialog4.cells.insert(cell_id, cell.clone());
        Ok(cell)
    }

    /// Promotes an `L2` cell through the Stage 11 cryptographic Trust Gate:
    /// - Without an independent `Human Guardian` review proof: submits an Ed25519-signed `Draft`
    ///   into `TrustStore` (`status = SubmittedReview`) without mutating `L3` canon.
    /// - With an independent `Human Guardian` review proof (`reviewer != author`, `kind == Human`,
    ///   `role >= Guardian`): submits Draft (if not already submitted) AND atomically approves
    ///   into `L3 Canon` with active `:RULE` validation!
    pub fn dialog4_accept_cell(
        &mut self,
        cell_id: &str,
        timestamp: u64,
        ctx: &Dialog4AcceptContext,
    ) -> AbrialResult<DraftCell> {
        let cell_snap =
            self.dialog4.cells.get(cell_id).cloned().ok_or_else(|| {
                AbrialError::Query(format!("L2 draft cell '{cell_id}' not found"))
            })?;

        if cell_snap.status == DraftCellStatus::AcceptedCanon {
            return Ok(cell_snap);
        }

        // Step A: Ensure a signed TrustStore proposal exists for this L2 cell.
        let prop_id = if let Some(existing_pid) = cell_snap.linked_proposal_id.clone() {
            existing_pid
        } else {
            let Some(ref author_proof) = ctx.author_proof else {
                return Err(AbrialError::TrustViolation {
                    code: "AUTHOR_SIGNATURE_REQUIRED".to_string(),
                    message: format!(
                        "Submitting L2 cell '{}' to Stage 11 Trust Gate requires an Ed25519 signing proof for author '{}'",
                        cell_snap.cell_id, cell_snap.author_id
                    ),
                });
            };
            let anchors: Vec<SourceAnchor> = cell_snap
                .source_l1_ids
                .iter()
                .map(|mid| SourceAnchor {
                    file: "dialog4://L1".to_string(),
                    anchor: mid.clone(),
                    version: "L2".to_string(),
                    content_hash: None,
                    note: Some(format!("{} x {}", cell_snap.row_label, cell_snap.col_label)),
                })
                .collect();
            let prop = self.trust_submit_draft(
                &cell_snap.author_id,
                &format!("[L2 {}] {}", cell_snap.cell_id, cell_snap.title),
                &cell_snap.candidate_ddl,
                if cell_snap.note.is_empty() {
                    "Promoted from AI2DTab L2 Draft Plane"
                } else {
                    &cell_snap.note
                },
                anchors,
                timestamp,
                author_proof,
            )?;
            if let Some(cell_mut) = self.dialog4.cells.get_mut(cell_id) {
                cell_mut.linked_proposal_id = Some(prop.id.clone());
                cell_mut.status = DraftCellStatus::SubmittedReview;
            }
            prop.id
        };

        // Step B: If a reviewer is specified, attempt promotion to L3 Canon via Stage 11 Gate
        // (automatically blocks Machine reviewers, self-reviews, revoked keys, and rule violations!).
        if let Some(ref reviewer_id) = ctx.reviewer_id {
            let Some(ref rev_proof) = ctx.reviewer_proof else {
                return Err(AbrialError::TrustViolation {
                    code: "REVIEWER_SIGNATURE_REQUIRED".to_string(),
                    message: format!(
                        "Promoting proposal '{prop_id}' to L3 Canon requires an Ed25519 signing proof for reviewer '{reviewer_id}'"
                    ),
                });
            };
            let note = ctx
                .review_note
                .as_deref()
                .unwrap_or("Approved from AI2DTab L2 into L3 Canon");
            let reviewed = self.trust_review_proposal(
                &prop_id,
                reviewer_id,
                true,
                note,
                timestamp.saturating_add(1),
                rev_proof,
            )?;
            if reviewed.status == ProposalStatus::Canon {
                if let Some(cell_mut) = self.dialog4.cells.get_mut(cell_id) {
                    cell_mut.status = DraftCellStatus::AcceptedCanon;
                    cell_mut.applied_fact_ids = reviewed.applied_fact_ids.clone();
                    cell_mut.dry_run_ok = true;
                    cell_mut.dry_run_error = None;
                }
            }
        }

        Ok(self.dialog4.cells[cell_id].clone())
    }

    /// Executes an `L4` action (`query`, `event`, or `fetch`) against `L3` canon and logs it.
    /// When `fetch_to_l1 == true` (or `kind == "fetch"`), appends the verified result back into `L1`.
    pub fn dialog4_run_action(
        &mut self,
        kind: &str,
        expr: &str,
        actor_id: &str,
        fetch_to_l1: bool,
        timestamp: u64,
    ) -> AbrialResult<(ActionLogEntry, Option<StreamMessage>)> {
        check_command_safety(expr)?;
        let kind_norm = kind.trim().to_ascii_lowercase();
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return Err(AbrialError::Query(
                "L4 action expression cannot be empty".to_string(),
            ));
        }

        let (ok, summary, output_preview) = match kind_norm.as_str() {
            "query" | "fetch" => {
                match self.query_str(
                    trimmed,
                    QueryOptions {
                        allow_open_scan: true,
                        record_trace: true,
                        max_depth: 64,
                        max_steps: 50_000,
                    },
                ) {
                    Ok(res) => {
                        let rows_preview: Vec<String> = res
                            .rows
                            .iter()
                            .take(8)
                            .map(|r| {
                                if r.bindings.is_empty() {
                                    "TRUE".to_string()
                                } else {
                                    r.bindings
                                        .iter()
                                        .map(|(k, v)| format!("{k}={v}"))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                }
                            })
                            .collect();
                        let sum =
                            format!("L3 query '{}' matched {} row(s)", trimmed, res.rows.len());
                        (true, sum, rows_preview.join(" | "))
                    }
                    Err(e) => (false, format!("Query failed: {e}"), e.to_string()),
                }
            }
            "event" => {
                let atom = parse_query_atom(trimmed)?;
                let fast = FactAst {
                    rel_name: atom.rel_name,
                    args: atom.args,
                    arg_roles: atom.arg_roles,
                    meta: None,
                    span: atom.span,
                };
                let mut smap = HashMap::new();
                let (lid, resolved) = resolve_fact_args(self, &fast, &mut smap)?;
                match self.assert_event_tx(lid, resolved) {
                    Ok(tx) => (
                        true,
                        format!(
                            "L4 transient event '{}' committed ({} rule steps)",
                            trimmed, tx.steps
                        ),
                        tx.trace.into_iter().take(6).collect::<Vec<_>>().join("\n"),
                    ),
                    Err(e) => (false, format!("L4 event rolled back: {e}"), e.to_string()),
                }
            }
            other => {
                return Err(AbrialError::Query(format!(
                    "Unsupported L4 action kind '{other}' (expected 'query', 'event', or 'fetch')"
                )));
            }
        };

        self.dialog4.next_action_seq += 1;
        let action_id = format!("a-{:04}", self.dialog4.next_action_seq);
        let entry = ActionLogEntry {
            action_id,
            kind: kind_norm.clone(),
            expr: trimmed.to_string(),
            ok,
            summary: summary.clone(),
            output_preview: output_preview.clone(),
            timestamp,
        };
        self.dialog4.actions.push(entry.clone());

        let fetched_msg = if fetch_to_l1 || kind_norm == "fetch" {
            let text = if output_preview.is_empty() {
                format!("[FETCH {trimmed}] {summary}")
            } else {
                format!("[FETCH {trimmed}] {summary} => {output_preview}")
            };
            let msg = self.dialog4_say(
                ActorKind::Machine,
                if actor_id.trim().is_empty() {
                    "abrial_engine"
                } else {
                    actor_id
                },
                &text,
                timestamp,
                Some(trimmed.to_string()),
                vec!["fetch".to_string(), "l3_verified".to_string()],
            )?;
            Some(msg)
        } else {
            None
        };

        Ok((entry, fetched_msg))
    }

    /// Offline deterministic schema-aware distiller (`L1 Stream -> L2 Draft Plane`).
    /// Always plants candidate cells as `ActorKind::Machine` (`Draft` only — never mutates `L3`!).
    pub fn dialog4_distill_stream(
        &mut self,
        machine_actor_id: &str,
        message_ids: Option<&[String]>,
        timestamp: u64,
    ) -> AbrialResult<DistillReport> {
        let selected: Vec<StreamMessage> = self
            .dialog4
            .stream
            .iter()
            .filter(|m| {
                // Skip FETCH feedback entries to avoid circular re-distillation.
                if m.source_query.is_some() {
                    return false;
                }
                match message_ids {
                    Some(ids) if !ids.is_empty() => ids.iter().any(|id| id == &m.id),
                    _ => true,
                }
            })
            .cloned()
            .collect();

        let existing_ddls: BTreeSet<String> = self
            .dialog4
            .cells
            .values()
            .map(|c| c.candidate_ddl.clone())
            .collect();
        let user_links: Vec<String> = self
            .links()
            .filter(|l| !l.is_nucleo && l.ltype == LinkType::Real)
            .map(|l| l.name.clone())
            .collect();

        let mut planted_cells = Vec::new();
        let mut notes = Vec::new();
        let mut seen_new_ddls = existing_ddls;

        for msg in &selected {
            let mut candidates: Vec<(String, String, String, String)> = Vec::new();

            // Pattern 1: Explicit `DDL: ...` marker inside L1 text.
            if let Some(pos) = msg.text.find("DDL:") {
                let ddl_part = msg.text[pos + 4..].trim();
                if !ddl_part.is_empty() {
                    candidates.push((
                        msg.actor_id.clone(),
                        "ExplicitDDL".to_string(),
                        format!("Distilled from {}", msg.id),
                        ddl_part.to_string(),
                    ));
                }
            }

            // Pattern 2: Ground atom call matching a known user REAL link (e.g. `StepFlow(...)` or `Balance(...)`).
            if candidates.is_empty() {
                for lname in &user_links {
                    let needle = format!("{lname}(");
                    if let Some(start) = msg.text.find(&needle) {
                        if let Some(rel_end) = msg.text[start..].find(')') {
                            let atom_str = msg.text[start..=start + rel_end].trim().to_string();
                            candidates.push((
                                lname.clone(),
                                msg.id.clone(),
                                format!("Extracted {lname} fact from {}", msg.id),
                                atom_str,
                            ));
                            break;
                        }
                    }
                }
            }

            // Pattern 3: Natural-language RU/EN rule statement -> compile via Stage 9D `compile_nl_to_rule`.
            if candidates.is_empty() {
                let lower = msg.text.to_lowercase();
                if lower.contains("если ")
                    || lower.contains("if ")
                    || lower.contains("правило")
                    || lower.contains("rule")
                {
                    let rule_name = format!("RuleFrom_{}", msg.id.replace('-', "_"));
                    if let Ok(rep) = self.compile_nl_to_rule(&msg.text, Some(&rule_name), None, &[])
                    {
                        if !rep.generated_ddl.trim().is_empty() {
                            candidates.push((
                                "Rules".to_string(),
                                rule_name,
                                format!("NL->DDL compiled from {}", msg.id),
                                rep.generated_ddl,
                            ));
                        }
                    }
                }
            }

            for (row, col, title, ddl) in candidates {
                if !seen_new_ddls.insert(ddl.clone()) {
                    notes.push(format!("Skipped duplicate candidate from {}", msg.id));
                    continue;
                }
                let cell = self.dialog4_plant_cell(
                    &row,
                    &col,
                    &title,
                    &ddl,
                    &format!("Auto-distilled by Machine from L1 {} (Draft only)", msg.id),
                    vec![msg.id.clone()],
                    machine_actor_id,
                    ActorKind::Machine,
                    timestamp,
                )?;
                planted_cells.push(cell);
            }
        }

        if planted_cells.is_empty() {
            notes.push(
                "No new DDL/rule candidates matched in L1 stream (use 'DDL: ...', known relation calls, or RU/EN 'Если ... то ...' rules)."
                    .to_string(),
            );
        }

        Ok(DistillReport {
            scanned_messages: selected.len(),
            planted_cells,
            notes,
        })
    }

    /// Executes a safe AI2DTab command-bar instruction:
    /// - `SAY [human|machine] <actor_id>: <text>`
    /// - `PLANT [@m-0001] <row> | <col> | <ddl> [| <note>]`
    /// - `LOOK [<cell_id> | <row>]`
    /// - `GRID`
    /// - `COUNTIF <predicate>`
    /// - `ACCEPT <cell_id>`
    /// - `RUN <query|event> <expr>`
    /// - `FETCH <query_expr>`
    pub fn dialog4_exec_command(
        &mut self,
        command: &str,
        caller_actor_id: &str,
        caller_kind: ActorKind,
        timestamp: u64,
        accept_ctx: Option<&Dialog4AcceptContext>,
    ) -> AbrialResult<Dialog4CommandResult> {
        check_command_safety(command)?;
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return Err(AbrialError::Query("Command cannot be empty".to_string()));
        }

        let (raw_verb, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((v, r)) => (v.trim(), r.trim()),
            None => (trimmed, ""),
        };
        let verb = raw_verb.to_ascii_uppercase();

        match verb.as_str() {
            "SAY" => {
                if rest.is_empty() {
                    return Err(AbrialError::Query(
                        "usage: SAY [human|machine] <actor_id>: <text>".to_string(),
                    ));
                }
                let mut spk = caller_kind;
                let mut actor = caller_actor_id.to_string();
                let text = if let Some((head, body)) = rest.split_once(':') {
                    let tokens: Vec<&str> = head.split_whitespace().collect();
                    if tokens.len() == 2 {
                        if let Some(k) = ActorKind::parse(tokens[0]) {
                            spk = k;
                            actor = tokens[1].to_string();
                            body.trim()
                        } else {
                            rest
                        }
                    } else if tokens.len() == 1 && !tokens[0].is_empty() {
                        actor = tokens[0].to_string();
                        body.trim()
                    } else {
                        rest
                    }
                } else {
                    rest
                };
                let msg = self.dialog4_say(spk, &actor, text, timestamp, None, vec![])?;
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: true,
                    summary: format!("Appended L1 message {} ({}/{})", msg.id, msg.actor_id, msg.speaker.as_str()),
                    output_lines: vec![format!("[{}] {}: {}", msg.id, msg.actor_id, msg.text)],
                    created_message_id: Some(msg.id),
                    affected_cell_id: None,
                    linked_proposal_id: None,
                    action_id: None,
                    count_value: None,
                })
            }
            "PLANT" => {
                // Syntax: PLANT [@m-0001,@m-0002] <row> | <col> | <ddl> [| <note>]
                let mut body = rest;
                let mut source_ids = Vec::new();
                if body.starts_with('@') {
                    if let Some((refs, after)) = body.split_once(char::is_whitespace) {
                        for r in refs.split(',') {
                            let clean = r.trim().trim_start_matches('@');
                            if !clean.is_empty() {
                                source_ids.push(clean.to_string());
                            }
                        }
                        body = after.trim();
                    }
                }
                let parts: Vec<&str> = body.split('|').map(str::trim).collect();
                if parts.len() < 3 {
                    return Err(AbrialError::Query(
                        "usage: PLANT [@m-0001] <row> | <col> | <ddl> [| <note>]".to_string(),
                    ));
                }
                let row = parts[0];
                let col = parts[1];
                let ddl = parts[2];
                let note = parts.get(3).copied().unwrap_or("");
                let cell = self.dialog4_plant_cell(
                    row,
                    col,
                    &format!("{row} -> {col}"),
                    ddl,
                    note,
                    source_ids,
                    caller_actor_id,
                    caller_kind,
                    timestamp,
                )?;
                let mut lines = vec![format!(
                    "Planted {} at ({} × {}) | score={:.1}/10 | dry_run_ok={}",
                    cell.cell_id, cell.row_label, cell.col_label, cell.score_10, cell.dry_run_ok
                )];
                if let Some(ref err) = cell.dry_run_error {
                    lines.push(format!("Dry-run warning: {err}"));
                }
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: true,
                    summary: lines[0].clone(),
                    output_lines: lines,
                    created_message_id: None,
                    affected_cell_id: Some(cell.cell_id),
                    linked_proposal_id: None,
                    action_id: None,
                    count_value: None,
                })
            }
            "LOOK" => {
                let needle = rest.trim();
                let matched: Vec<&DraftCell> = self
                    .dialog4
                    .cells
                    .values()
                    .filter(|c| {
                        needle.is_empty()
                            || c.cell_id.eq_ignore_ascii_case(needle)
                            || c.row_label.eq_ignore_ascii_case(needle)
                            || c.col_label.eq_ignore_ascii_case(needle)
                    })
                    .collect();
                let lines: Vec<String> = matched
                    .iter()
                    .map(|c| {
                        format!(
                            "{} [{} × {}] status={} score={:.1}/10 dry_run={} author={}({}) ddl=`{}`",
                            c.cell_id,
                            c.row_label,
                            c.col_label,
                            c.status.as_str(),
                            c.score_10,
                            c.dry_run_ok,
                            c.author_id,
                            c.author_kind.as_str(),
                            c.candidate_ddl
                        )
                    })
                    .collect();
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: true,
                    summary: format!("LOOK matched {} L2 cell(s)", matched.len()),
                    output_lines: lines,
                    created_message_id: None,
                    affected_cell_id: matched.first().map(|c| c.cell_id.clone()),
                    linked_proposal_id: None,
                    action_id: None,
                    count_value: Some(matched.len()),
                })
            }
            "GRID" => {
                let rows = self.dialog4.rows();
                let cols = self.dialog4.cols();
                let mut lines = vec![format!(
                    "L2 Grid: {} rows × {} cols | {} cells | avg score {:.1}/10",
                    rows.len(),
                    cols.len(),
                    self.dialog4.cells.len(),
                    self.dialog4.avg_score_10()
                )];
                for c in self.dialog4.cells.values() {
                    lines.push(format!(
                        "  {} | {} × {} | {} | {:.1}/10 | {}",
                        c.cell_id,
                        c.row_label,
                        c.col_label,
                        c.status.as_str(),
                        c.score_10,
                        c.candidate_ddl
                    ));
                }
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: true,
                    summary: lines[0].clone(),
                    output_lines: lines,
                    created_message_id: None,
                    affected_cell_id: None,
                    linked_proposal_id: None,
                    action_id: None,
                    count_value: Some(self.dialog4.cells.len()),
                })
            }
            "COUNTIF" => {
                if rest.is_empty() {
                    return Err(AbrialError::Query(
                        "usage: COUNTIF <status=planted|accepted_canon | score>=7.5 | valid=true | author_kind=machine>"
                            .to_string(),
                    ));
                }
                let pred = rest.trim();
                let count = self
                    .dialog4
                    .cells
                    .values()
                    .filter(|c| match_countif_predicate(c, pred))
                    .count();
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: true,
                    summary: format!("COUNTIF({pred}) = {count}"),
                    output_lines: vec![format!("{count} cell(s) satisfy '{pred}'")],
                    created_message_id: None,
                    affected_cell_id: None,
                    linked_proposal_id: None,
                    action_id: None,
                    count_value: Some(count),
                })
            }
            "ACCEPT" => {
                let cell_id = rest.split_whitespace().next().unwrap_or("");
                if cell_id.is_empty() {
                    return Err(AbrialError::Query("usage: ACCEPT <cell_id>".to_string()));
                }
                let default_ctx = Dialog4AcceptContext::default();
                let cell = self.dialog4_accept_cell(
                    cell_id,
                    timestamp,
                    accept_ctx.unwrap_or(&default_ctx),
                )?;
                let sum = format!(
                    "Cell {} -> status '{}' (proposal: {}, canon facts: {})",
                    cell.cell_id,
                    cell.status.as_str(),
                    cell.linked_proposal_id.as_deref().unwrap_or("-"),
                    cell.applied_fact_ids.len()
                );
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: true,
                    summary: sum.clone(),
                    output_lines: vec![sum],
                    created_message_id: None,
                    affected_cell_id: Some(cell.cell_id),
                    linked_proposal_id: cell.linked_proposal_id,
                    action_id: None,
                    count_value: None,
                })
            }
            "RUN" => {
                let (act_kind, act_expr) = match rest.split_once(char::is_whitespace) {
                    Some((k, e))
                        if matches!(
                            k.to_ascii_lowercase().as_str(),
                            "query" | "event" | "fetch"
                        ) =>
                    {
                        (k.trim(), e.trim())
                    }
                    _ => ("query", rest),
                };
                let (entry, fetched) = self.dialog4_run_action(
                    act_kind,
                    act_expr,
                    caller_actor_id,
                    false,
                    timestamp,
                )?;
                let mut lines = vec![entry.summary.clone()];
                if !entry.output_preview.is_empty() {
                    lines.push(entry.output_preview.clone());
                }
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: entry.ok,
                    summary: entry.summary,
                    output_lines: lines,
                    created_message_id: fetched.map(|m| m.id),
                    affected_cell_id: None,
                    linked_proposal_id: None,
                    action_id: Some(entry.action_id),
                    count_value: None,
                })
            }
            "FETCH" => {
                let (entry, fetched) = self.dialog4_run_action(
                    "fetch",
                    rest,
                    caller_actor_id,
                    true,
                    timestamp,
                )?;
                let msg_id = fetched.as_ref().map(|m| m.id.clone());
                let mut lines = vec![entry.summary.clone()];
                if let Some(m) = fetched {
                    lines.push(format!("Fetched into L1 {}: {}", m.id, m.text));
                }
                Ok(Dialog4CommandResult {
                    command: trimmed.to_string(),
                    verb,
                    ok: entry.ok,
                    summary: entry.summary,
                    output_lines: lines,
                    created_message_id: msg_id,
                    affected_cell_id: None,
                    linked_proposal_id: None,
                    action_id: Some(entry.action_id),
                    count_value: None,
                })
            }
            other => Err(AbrialError::Query(format!(
                "Unknown AI2DTab command '{other}' (supported: SAY, PLANT, LOOK, GRID, COUNTIF, ACCEPT, RUN, FETCH)"
            ))),
        }
    }
}

fn match_countif_predicate(c: &DraftCell, pred: &str) -> bool {
    let p = pred.trim();
    if let Some(val) = p.strip_prefix("score>=") {
        return val
            .trim()
            .parse::<f64>()
            .is_ok_and(|threshold| c.score_10 >= threshold);
    }
    if let Some(val) = p.strip_prefix("score<=") {
        return val
            .trim()
            .parse::<f64>()
            .is_ok_and(|threshold| c.score_10 <= threshold);
    }
    if let Some(val) = p.strip_prefix("score>") {
        return val
            .trim()
            .parse::<f64>()
            .is_ok_and(|threshold| c.score_10 > threshold);
    }
    if let Some((k, v)) = p.split_once('=') {
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        return match key.as_str() {
            "status" => DraftCellStatus::parse(val).is_some_and(|st| c.status == st),
            "valid" | "dry_run_ok" => match val.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => c.dry_run_ok,
                "false" | "0" | "no" => !c.dry_run_ok,
                _ => false,
            },
            "author_kind" | "kind" => ActorKind::parse(val).is_some_and(|ak| c.author_kind == ak),
            "author" | "author_id" => c.author_id.eq_ignore_ascii_case(val),
            "row" => c.row_label.eq_ignore_ascii_case(val),
            "col" => c.col_label.eq_ignore_ascii_case(val),
            _ => false,
        };
    }
    DraftCellStatus::parse(p).is_some_and(|st| c.status == st)
}
