use crate::persistence::{
    now_unix_secs, validate_branch_name, DiskStore, JournalEntry, PersistedBranchMeta,
    PersistedBranchesFile, WorkspaceMeta, JOURNAL_COMPACT_THRESHOLD, MAX_JOURNAL_ENTRIES,
    MAX_SAVED_REVISIONS,
};
use crate::wal_storage::{
    CheckpointMeta, StorageBackend, StorageStatusReport, WorkspaceBackupBundle,
};
use abrial_core::{
    export_ddl, load_ddl, three_way_merge, AbrialError, AbrialResult, CrdtReplica, MergeReport,
    MergeStrategy, Network, NucleoConfig,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum number of session Undo/Redo snapshots retained per workspace in memory.
pub const MAX_HISTORY_DEPTH: usize = 50;

/// Canonical calendar scheduling preset directly from `ddl.htm:715-737`.
pub const PRESET_CALENDAR_DDL: &str = r#"
Work:CLASS(Beg\Beg,Len\Len,End\End)
Beg:LINK(Beg:&Work,B_of:[INT])
End:LINK(End:&Work,End-of:[INT])
Len:LINK(Len:&Work,Len-of:[INT])
After:LINK(Before:{&Work},After:{&Work})

Rule0:RULE(Beg(W,B)=>GT(B,0))
Rule0l:RULE(Len(W,L)=>GT(L,0))
Rule1:RULE(Beg(W,B),Len(W,L)=>
  INT(E,-1),ADD(E,L),ADD(E,B),End(W,E).
Rule2:RULE(End(W,E),Len(W,L)=>
  INT(B,1),ADD(B,E),SUB(B,L),Beg(W,B).
Rule3:RULE(Beg(W,B),Len(W,L),End(W,E),INT(bx,1),ADD(bx,E),SUB(bx,L),NE(B,bx)=>
  Beg(W,bx)|
  INT(ex,-1),ADD(ex,L),ADD(ex,B),End(W,ex).
Rule4:RULE(End(W1,E),Beg(W2,B),After(W1,W2),GE(E,B)=>
  INT(x,-1),ADD(x,B),LET(E,x)|
  INT(y,1),ADD(y,E),LET(B,y).

W1:Work
W2:Work
W3:Work
Beg(W1, 1)
Len(W1, 5)
Beg(W2, 6)
Len(W2, 3)
Beg(W3, 9)
Len(W3, 2)
After(W1, W2)
After(W2, W3)
"#;

/// Canonical bidirectional virtual association preset from `vr.htm:513-671`.
pub const PRESET_FAMILY_DDL: &str = r#"
Личность:CLASS()
ПолКласс:CLASS()
Муж:ПолКласс
Жен:ПолКласс
Иван:Личность
Пётр:Личность
Анна:Личность
Ольга:Личность
Папа:Личность

Родитель:LINK(Ребёнок:{&Личность}, Родитель:{&Личность})
Пол:LINK(Кто:&Личность, Значение:{&ПолКласс})
Брат:LINK(Брат(X):{&Личность}, Брат_для(Y):{&Личность})

Родитель(Иван, Папа)
Родитель(Пётр, Папа)
Родитель(Анна, Папа)
Пол(Иван, Муж)
Пол(Пётр, Муж)
Пол(Анна, Жен)
Пол(Ольга, Жен)

Брат(X, Y) :- Родитель(X, Z), Родитель(Y, Z), Пол(Y, Муж:ПолКласс), NE(X, Y).
"#;

/// Transient event & invariant rollback preset (banking transfer with non-negative balance invariant).
pub const PRESET_BANKING_DDL: &str = r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RuleNonNeg:RULE(Balance(A, V) => GE(V, 0))
RuleTransfer:RULE(Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
  INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
  INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt))

Alice:Account
Bob:Account
Charlie:Account
Balance(Alice, 100)
Balance(Bob, 50)
Balance(Charlie, 25)
"#;

/// Stage 10 Pilot Cartridge 1: Technical Software Specification (`matrix-graph-method.ru.md`).
/// Models the end-to-end save route (UI -> Proxy -> HTTP -> SaveOp -> DB) with parallel test edges,
/// recursive `ReachesVia` VIRT path derivation, source anchors, independent reviewer rule, and `:TEST`.
pub const PRESET_SPEC_MATRIX_DDL: &str = r#"
Component:CLASS()
UI_SaveBtn:Component
A_Proxy:Component
B_HttpService:Component
C_SaveOp:Component
D_DbRecord:Component
E_AuditLog:Component

StepFlow:LINK(From:{&Component}, To:{&Component}, Action:[STR], Role:[STR], Version:[STR], Status:[STR])
TestCheck:LINK(From:{&Component}, To:{&Component}, Action:[STR], Version:[STR], Status:[STR])
SourceAnchor:LINK(From:{&Component}, To:{&Component}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
EdgeReview:LINK(From:{&Component}, To:{&Component}, Author:[STR], Reviewer:[STR])
ReachesVia:LINK(From(X):{&Component}, To(Y):{&Component})

RuleIndepReview:RULE(EdgeReview(F, T, A, R) => NE(A, R))

StepFlow(UI_SaveBtn, A_Proxy, "submit_save_form", "R1", "v2", "measured_pass")
StepFlow(A_Proxy, B_HttpService, "forward_post_local", "R1", "v2", "measured_pass")
StepFlow(B_HttpService, C_SaveOp, "dispatch_deadline_save", "R1", "v2", "measured_pass")
StepFlow(C_SaveOp, D_DbRecord, "insert_deadline_row", "R1", "v2", "human_verified")
StepFlow(B_HttpService, A_Proxy, "return_http_200", "R1", "v2", "measured_pass")
StepFlow(C_SaveOp, E_AuditLog, "append_audit_entry", "R1", "v2", "unmeasured")
TestCheck(A_Proxy, B_HttpService, "assert_transport_header", "v2", "measured_pass")
TestCheck(C_SaveOp, D_DbRecord, "assert_idempotent_retry", "v2", "measured_pass")

SourceAnchor(UI_SaveBtn, A_Proxy, "web/form.js", "onSaveDeadlineClick()", "v2", "sha_ui_1")
SourceAnchor(A_Proxy, B_HttpService, "api.php", "forward_to_local_service()", "v2", "sha_php_1")
SourceAnchor(B_HttpService, C_SaveOp, "web/app.py", "handle_action('deadline_save')", "v2", "sha_app_1")
SourceAnchor(C_SaveOp, D_DbRecord, "pflege_core/cases_db.py", "add_deadline(case_id, date)", "v2", "sha_db_1")
EdgeReview(C_SaveOp, D_DbRecord, "engineer_a", "qa_reviewer_b")

ReachesVia(X, Y) :- StepFlow(X, Y, A, R, V, S).
ReachesVia(X, Z) :- StepFlow(X, Y, A, R, V, S), ReachesVia(Y, Z).

TestRouteReachesDb:TEST(
  EXPECT(ReachesVia(UI_SaveBtn, D_DbRecord))
)
"#;

/// Stage 10 Pilot Cartridge 2: Document & Statutory Norm Evidence Matrix (`Material × Norm`).
/// Enforces strict epistemic separation: `MentionsNorm` (citation) != `NormApplicable` (verified applicability).
pub const PRESET_DOC_CARTRIDGE_DDL: &str = r#"
Material:CLASS()
Norm:CLASS()
ServiceOption:CLASS()

Doc_NightSupport:Material
Doc_BudgetGuide:Material
Doc_AppealGuide:Material
SGB9_Sec78:Norm
SGB9_Sec29:Norm
SGG_Sec84:Norm
Svc_NightAwake:ServiceOption
Svc_PersonalBudget:ServiceOption

MentionsNorm:LINK(Mat:{&Material}, Norm:{&Norm}, Observation:[STR], Version:[STR], Status:[STR])
NormApplicable:LINK(Mat:{&Material}, Norm:{&Norm}, Condition:[STR], Author:[STR], Reviewer:[STR], Status:[STR])
SourceAnchor:LINK(Mat:{&Material}, Norm:{&Norm}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
ServiceDescribedIn:LINK(Svc:{&ServiceOption}, Mat:{&Material}, Status:[STR])
ServiceNormChain:LINK(Svc(S):{&ServiceOption}, Norm(N):{&Norm})

RuleIndepReviewer:RULE(NormApplicable(M, N, C, A, R, S) => NE(A, R))
RuleApplicableNeedsMention:RULE(NormApplicable(M, N, C, A, R, S) => MentionsNorm(M, N, Obs, Ver, Ms))

MentionsNorm(Doc_NightSupport, SGB9_Sec78, "Quote: phone availability vs awake night watch", "2026-01", "mentioned")
MentionsNorm(Doc_BudgetGuide, SGB9_Sec29, "Quote: Personal Budget employer model", "2026-01", "mentioned")
MentionsNorm(Doc_AppealGuide, SGG_Sec84, "Quote: 1-month Widerspruch statutory deadline", "2026-01", "mentioned")

SourceAnchor(Doc_NightSupport, SGB9_Sec78, "docs/night_support.md", "phone availability vs awake night watch", "2026-01", "sha_n1")
SourceAnchor(Doc_BudgetGuide, SGB9_Sec29, "docs/budget_guide.md", "Personal Budget employer model", "2026-01", "sha_b1")
SourceAnchor(Doc_AppealGuide, SGG_Sec84, "docs/appeal_guide.md", "1-month Widerspruch statutory deadline", "2026-01", "sha_a1")

NormApplicable(Doc_BudgetGuide, SGB9_Sec29, "Verified for 24/7 employer model criteria", "analyst_a", "legal_reviewer_b", "human_verified")
ServiceDescribedIn(Svc_NightAwake, Doc_NightSupport, "described")
ServiceDescribedIn(Svc_PersonalBudget, Doc_BudgetGuide, "human_verified")

ServiceNormChain(S, N) :- ServiceDescribedIn(S, M, St), MentionsNorm(M, N, Obs, V, Ms).
"#;

/// Pilot Stage 0: attributes a journal entry to the authenticated caller of the current HTTP
/// request (API key actor name + role, covered by the entry hash). Unchanged outside requests
/// and when auth is disabled.
fn attribute_to_caller(entry: JournalEntry) -> JournalEntry {
    match crate::security::current_auth() {
        Some(auth) => entry.with_auth_actor(&auth.actor, auth.role.as_str()),
        None => entry,
    }
}

/// Pilot Stage 0: operations an Editor may still perform in a rules-enforced workspace. Each of
/// them runs through the rule engine (assert / retract / DDL loads with rules forced on) or only
/// downgrades evidence to `needs_reverification` (anchor impact and drift without hash
/// replacement). Every other operation — including UKIF import (it can replace the whole network
/// and carries provenance/trust metadata), hash re-baselining (`matrix_anchor_rebaseline`) and any
/// future operation — needs an Admin there (fail-closed).
pub const RULE_CHECKED_OPS: &[&str] = &[
    "assert_fact",
    "assert_event",
    "retract_fact",
    "load_ddl",
    "matrix_anchor_impact",
    "matrix_anchor_drift",
];

/// Pilot Stage 0: true when rules (body, `ENABLED`, `PRIORITY`), VR associations or custom
/// primitives differ between two networks.
pub fn rule_set_changed(current: &Network, staged: &Network) -> bool {
    let rules = |n: &Network| {
        n.rules()
            .map(|r| (r.name.clone(), r.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let assocs = |n: &Network| {
        n.associations()
            .map(|a| (a.link_name.clone(), a.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let prims = |n: &Network| {
        n.custom_primitives()
            .map(|p| (p.name.clone(), p.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    rules(current) != rules(staged)
        || assocs(current) != assocs(staged)
        || prims(current) != prims(staged)
}

/// Pilot Stage 0: policy of a rules-enforced workspace for one mutation `op`:
/// an authenticated actor is required; an Admin may do anything; an Editor only
/// [`RULE_CHECKED_OPS`] that leave the rule set unchanged.
pub fn enforce_rules_policy(current: &Network, staged: &Network, op: &str) -> AbrialResult<()> {
    let Some(auth) = crate::security::current_auth() else {
        return Err(AbrialError::TrustViolation {
            code: "ACTOR_REQUIRED".to_string(),
            message: format!(
                "workspace enforces rules: operation '{op}' needs an authenticated API key"
            ),
        });
    };
    if auth.role >= crate::security::Role::Admin {
        return Ok(());
    }
    if !RULE_CHECKED_OPS.contains(&op) {
        return Err(AbrialError::TrustViolation {
            code: "OP_REQUIRES_ADMIN".to_string(),
            message: format!(
                "workspace enforces rules: operation '{op}' can bypass the rule engine and needs the admin role (caller '{}' is {})",
                auth.actor,
                auth.role.as_str()
            ),
        });
    }
    if rule_set_changed(current, staged) {
        return Err(AbrialError::TrustViolation {
            code: "RULE_CHANGE_REQUIRES_ADMIN".to_string(),
            message: format!(
                "workspace enforces rules: changing rules, VR associations or custom primitives needs the admin role (caller '{}' is {})",
                auth.actor,
                auth.role.as_str()
            ),
        });
    }
    Ok(())
}

/// Session undo/redo entry storing the network state and human-readable label.
#[derive(Debug, Clone)]
pub struct HistorySnapshot {
    pub label: String,
    pub network: Network,
}

/// One named logical branch inside a workspace (`B4`).
#[derive(Debug, Clone)]
pub struct BranchRecord {
    pub name: String,
    pub parent_branch: Option<String>,
    pub base_revision: u64,
    pub head_revision: u64,
    pub base_ddl: String,
    pub head_ddl: String,
    pub updated_at: u64,
}

/// One named semantic knowledge base hosted by `abrial-server`.
#[derive(Debug)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub description: String,
    pub preset: String,
    pub revision: u64,
    pub updated_at: u64,
    pub network: Network,
    pub undo_stack: Vec<HistorySnapshot>,
    pub redo_stack: Vec<HistorySnapshot>,
    pub journal: Vec<JournalEntry>,
    pub revision_snapshots: BTreeMap<u64, String>,
    pub active_branch: String,
    pub branches: BTreeMap<String, BranchRecord>,
    pub crdt: CrdtReplica,
    /// Pilot Stage 0: when `true`, writes need an authenticated actor, `run_rules=false` is refused,
    /// and only an Admin may change the rule set or use operations that bypass the rule engine.
    pub rules_enforced: bool,
}

impl Workspace {
    pub fn meta(&self) -> WorkspaceMeta {
        WorkspaceMeta {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            preset: self.preset.clone(),
            strict_v16: self.network.config().strict_v16,
            revision: self.revision,
            updated_at: self.updated_at,
            rules_enforced: self.rules_enforced,
        }
    }

    pub fn persisted_branches_file(&self) -> PersistedBranchesFile {
        PersistedBranchesFile {
            active_branch: self.active_branch.clone(),
            branches: self
                .branches
                .values()
                .map(|b| PersistedBranchMeta {
                    name: b.name.clone(),
                    parent_branch: b.parent_branch.clone(),
                    base_revision: b.base_revision,
                    head_revision: b.head_revision,
                    updated_at: b.updated_at,
                })
                .collect(),
        }
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|s| s.label.as_str())
    }

    pub fn record_revision_snapshot(&mut self, rev: u64, ddl: String) {
        self.revision_snapshots.insert(rev, ddl);
        while self.revision_snapshots.len() > MAX_SAVED_REVISIONS {
            if let Some(&oldest) = self.revision_snapshots.keys().next() {
                self.revision_snapshots.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn saved_revisions(&self) -> Vec<u64> {
        self.revision_snapshots.keys().copied().collect()
    }

    pub fn snapshot_for_revision(&self, rev: u64) -> Option<String> {
        if let Some(s) = self.revision_snapshots.get(&rev) {
            return Some(s.clone());
        }
        if rev == self.revision {
            return Some(export_ddl(&self.network));
        }
        None
    }
}

/// Thread-safe registry of Abrial workspaces with optional atomic disk persistence.
#[derive(Debug, Default)]
pub struct WorkspaceManager {
    pub workspaces: BTreeMap<String, Workspace>,
    next_id: u64,
    roget_path: Option<PathBuf>,
    store: Option<DiskStore>,
}

impl WorkspaceManager {
    pub fn new(load_demos: bool, roget_path: Option<PathBuf>) -> AbrialResult<Self> {
        Self::with_persistence(load_demos, roget_path, None)
    }

    pub fn with_persistence(
        load_demos: bool,
        roget_path: Option<PathBuf>,
        data_dir: Option<PathBuf>,
    ) -> AbrialResult<Self> {
        let store = match data_dir {
            Some(dir) => Some(DiskStore::open(dir)?),
            None => None,
        };

        let mut mgr = Self {
            workspaces: BTreeMap::new(),
            next_id: 1,
            roget_path,
            store,
        };

        if let Some(ref disk) = mgr.store.clone() {
            if disk.has_manifest() {
                let metas = disk.load_manifest()?;
                for meta in metas {
                    let config = NucleoConfig {
                        strict_v16: meta.strict_v16,
                    };
                    let mut revision_snapshots = BTreeMap::new();
                    if let Ok(revs) = disk.list_revisions(&meta.id) {
                        for rev in revs {
                            if let Ok(Some(snap)) = disk.load_revision_snapshot(&meta.id, rev) {
                                revision_snapshots.insert(rev, snap);
                            }
                        }
                    }

                    // Try primary `snapshot.ab`, falling back to the newest readable revision on corruption.
                    let primary_load = disk.load_snapshot(&meta.id).and_then(|ddl| {
                        let mut net = Network::with_config(config)?;
                        if !ddl.trim().is_empty() {
                            load_ddl(&mut net, &ddl, false)?;
                        }
                        Ok((net, ddl, meta.revision))
                    });

                    let loaded = match primary_load {
                        Ok((mut net, mut ddl, mut effective_rev)) => {
                            // Stage 14B WAL crash recovery: replay any valid fsync'd WAL frame newer than snapshot.ab.
                            if let Ok(Some(wal_frame)) =
                                disk.latest_wal_recovery_frame(&meta.id, effective_rev)
                            {
                                let replay_attempt = (|| -> AbrialResult<Network> {
                                    let mut n = Network::with_config(config)?;
                                    if !wal_frame.ddl.trim().is_empty() {
                                        load_ddl(&mut n, &wal_frame.ddl, false)?;
                                    }
                                    Ok(n)
                                })();
                                if let Ok(replayed) = replay_attempt {
                                    eprintln!(
                                        "info: recovered workspace '{}' forward via WAL LSN={} (rev #{} -> #{})",
                                        meta.id, wal_frame.lsn, effective_rev, wal_frame.revision
                                    );
                                    net = replayed;
                                    ddl = wal_frame.ddl;
                                    effective_rev = wal_frame.revision;
                                    let _ = disk.save_snapshot(&meta.id, &ddl);
                                }
                            }
                            Some((net, ddl, effective_rev))
                        }
                        Err(primary_err) => {
                            eprintln!(
                                "warning: failed to load primary snapshot for workspace '{}': {primary_err}; attempting WAL & revision fallback",
                                meta.id
                            );
                            let mut recovered = None;
                            // 1. Prefer newest valid SHA-256 verified WAL frame first.
                            if let Ok(wal_scan) = disk.scan_wal(&meta.id) {
                                for wal_frame in wal_scan.valid_frames.into_iter().rev() {
                                    let attempt = (|| -> AbrialResult<Network> {
                                        let mut net = Network::with_config(config)?;
                                        if !wal_frame.ddl.trim().is_empty() {
                                            load_ddl(&mut net, &wal_frame.ddl, false)?;
                                        }
                                        Ok(net)
                                    })();
                                    if let Ok(net) = attempt {
                                        eprintln!(
                                            "warning: recovered workspace '{}' from WAL LSN={} (rev #{})",
                                            meta.id, wal_frame.lsn, wal_frame.revision
                                        );
                                        let _ = disk.save_snapshot(&meta.id, &wal_frame.ddl);
                                        recovered = Some((net, wal_frame.ddl, wal_frame.revision));
                                        break;
                                    }
                                }
                            }
                            // 2. Fall back to revision snapshots if WAL had no newer frame.
                            if recovered.is_none() {
                                for (&rev, snap_ddl) in revision_snapshots.iter().rev() {
                                    let attempt = (|| -> AbrialResult<Network> {
                                        let mut net = Network::with_config(config)?;
                                        if !snap_ddl.trim().is_empty() {
                                            load_ddl(&mut net, snap_ddl, false)?;
                                        }
                                        Ok(net)
                                    })();
                                    if let Ok(net) = attempt {
                                        eprintln!(
                                            "warning: recovered workspace '{}' from revision #{rev}",
                                            meta.id
                                        );
                                        recovered = Some((net, snap_ddl.clone(), rev));
                                        break;
                                    }
                                }
                            }
                            if recovered.is_none() {
                                eprintln!(
                                    "warning: skipping corrupted workspace '{}' (no readable WAL or snapshots)",
                                    meta.id
                                );
                            }
                            recovered
                        }
                    };

                    let Some((mut net, ddl, effective_rev)) = loaded else {
                        continue;
                    };
                    if let Ok(Some(trust_store)) = disk.load_trust(&meta.id) {
                        net.set_trust_store(trust_store);
                    }
                    if let Ok(Some(d4)) = disk.load_dialog4(&meta.id) {
                        net.set_dialog4_state(d4);
                    }

                    let mut journal = disk.read_journal(&meta.id).unwrap_or_default();
                    if journal.len() > JOURNAL_COMPACT_THRESHOLD {
                        let drain_n = journal.len() - MAX_JOURNAL_ENTRIES;
                        journal.drain(..drain_n);
                    }
                    revision_snapshots
                        .entry(effective_rev)
                        .or_insert_with(|| ddl.clone());

                    let mut active_branch = "main".to_string();
                    let mut branches: BTreeMap<String, BranchRecord> = BTreeMap::new();
                    if let Ok(Some(bf)) = disk.load_branches_meta(&meta.id) {
                        if !bf.active_branch.is_empty() {
                            active_branch = bf.active_branch;
                        }
                        for bmeta in bf.branches {
                            let head_ddl = disk
                                .load_branch_snapshot(&meta.id, &bmeta.name)
                                .ok()
                                .flatten()
                                .unwrap_or_else(|| ddl.clone());
                            let base_ddl = disk
                                .load_branch_base(&meta.id, &bmeta.name)
                                .ok()
                                .flatten()
                                .unwrap_or_else(|| head_ddl.clone());
                            branches.insert(
                                bmeta.name.clone(),
                                BranchRecord {
                                    name: bmeta.name,
                                    parent_branch: bmeta.parent_branch,
                                    base_revision: bmeta.base_revision,
                                    head_revision: bmeta.head_revision,
                                    base_ddl,
                                    head_ddl,
                                    updated_at: bmeta.updated_at,
                                },
                            );
                        }
                    }
                    if !branches.contains_key("main") {
                        branches.insert(
                            "main".to_string(),
                            BranchRecord {
                                name: "main".to_string(),
                                parent_branch: None,
                                base_revision: effective_rev,
                                head_revision: effective_rev,
                                base_ddl: ddl.clone(),
                                head_ddl: ddl.clone(),
                                updated_at: meta.updated_at,
                            },
                        );
                    }
                    if !branches.contains_key(&active_branch) {
                        active_branch = "main".to_string();
                    }

                    let peer_id = format!("server-{}", meta.id);
                    mgr.workspaces.insert(
                        meta.id.clone(),
                        Workspace {
                            id: meta.id,
                            name: meta.name,
                            description: meta.description,
                            preset: meta.preset,
                            revision: effective_rev,
                            updated_at: meta.updated_at,
                            network: net,
                            undo_stack: Vec::new(),
                            redo_stack: Vec::new(),
                            journal,
                            revision_snapshots,
                            active_branch,
                            branches,
                            crdt: CrdtReplica::new(peer_id),
                            rules_enforced: meta.rules_enforced,
                        },
                    );
                }
                return Ok(mgr);
            }
        }

        if load_demos {
            mgr.create_with_id(
                "calendar",
                "Calendar Scheduling (rules.htm / ddl.htm)",
                "Active work schedule with Rule0..Rule4, cascading shifts, and backtracking on GT(B,0).",
                "calendar",
                NucleoConfig::default(),
                None,
            )?;
            mgr.create_with_id(
                "family",
                "Family Bidirectional VR (vr.htm)",
                "Bidirectional virtual association Брат(X,Y) with provenance derivation trees.",
                "family",
                NucleoConfig::default(),
                None,
            )?;
            mgr.create_with_id(
                "banking",
                "Banking Transient Events",
                "Transient Transfer(From,To,Amt) events with GE(V,0) invariant and automatic rollback.",
                "banking",
                NucleoConfig::default(),
                None,
            )?;
            if let Some(ref rp) = mgr.roget_path.clone() {
                if rp.exists() {
                    let _ = mgr.create_with_id(
                        "roget",
                        "Roget Thesaurus Schema (class1.AB)",
                        "Original 299-line class1.AB DDL: 279 classes, 16 n-ary LINKs, 270 ISA, 3 GENLK.",
                        "roget",
                        NucleoConfig::default(),
                        None,
                    );
                }
            }
        }
        Ok(mgr)
    }

    pub fn is_persistent(&self) -> bool {
        self.store.is_some()
    }

    pub fn create(
        &mut self,
        name: &str,
        description: &str,
        preset: &str,
        config: NucleoConfig,
        initial_ddl: Option<&str>,
    ) -> AbrialResult<&Workspace> {
        let id = self.make_slug_id(name);
        self.create_with_id(&id, name, description, preset, config, initial_ddl)
    }

    pub fn create_with_id(
        &mut self,
        id: &str,
        name: &str,
        description: &str,
        preset: &str,
        config: NucleoConfig,
        initial_ddl: Option<&str>,
    ) -> AbrialResult<&Workspace> {
        if self.workspaces.contains_key(id) {
            return Err(AbrialError::Schema(format!(
                "workspace '{id}' already exists"
            )));
        }
        let mut net = self.build_preset_network(preset, config)?;
        if let Some(ddl) = initial_ddl {
            if !ddl.trim().is_empty() {
                load_ddl(&mut net, ddl, true)?;
            }
        }
        let normalized_preset = if preset.is_empty() {
            "empty".to_string()
        } else {
            preset.to_string()
        };
        let now = now_unix_secs();
        let initial_snap = export_ddl(&net);
        let entry = JournalEntry::signed(
            1,
            1,
            now,
            "create",
            format!("Created workspace '{name}' (preset: {normalized_preset})"),
            0,
            0,
            &initial_snap,
            "",
        );
        let entry = attribute_to_caller(entry);
        let new_meta = WorkspaceMeta {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            preset: normalized_preset.clone(),
            strict_v16: net.config().strict_v16,
            revision: 1,
            updated_at: now,
            rules_enforced: false,
        };
        let mut metas: Vec<WorkspaceMeta> = self.workspaces.values().map(Workspace::meta).collect();
        metas.push(new_meta);
        metas.sort_by(|a, b| a.id.cmp(&b.id));
        self.persist_workspace_snapshot(id, 1, &initial_snap, Some(&entry), None, &metas)?;

        let mut branches = BTreeMap::new();
        branches.insert(
            "main".to_string(),
            BranchRecord {
                name: "main".to_string(),
                parent_branch: None,
                base_revision: 1,
                head_revision: 1,
                base_ddl: initial_snap.clone(),
                head_ddl: initial_snap.clone(),
                updated_at: now,
            },
        );
        if let Some(ref disk) = self.store {
            let _ = disk.save_branch_snapshot(id, "main", &initial_snap);
            let _ = disk.save_branch_base(id, "main", &initial_snap);
            let _ = disk.save_branches_meta(
                id,
                &PersistedBranchesFile {
                    active_branch: "main".to_string(),
                    branches: vec![PersistedBranchMeta {
                        name: "main".to_string(),
                        parent_branch: None,
                        base_revision: 1,
                        head_revision: 1,
                        updated_at: now,
                    }],
                },
            );
        }

        let mut revision_snapshots = BTreeMap::new();
        revision_snapshots.insert(1, initial_snap);
        let ws = Workspace {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            preset: normalized_preset,
            revision: 1,
            updated_at: now,
            network: net,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            journal: vec![entry],
            revision_snapshots,
            active_branch: "main".to_string(),
            branches,
            crdt: CrdtReplica::new(format!("server-{id}")),
            rules_enforced: false,
        };
        self.workspaces.insert(id.to_string(), ws);
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Atomically persists a staged replacement `Network` to disk FIRST (with a single `export_ddl`
    /// call), and only then commits the new revision, undo snapshot, and journal entry into RAM.
    pub fn commit_staged_mutation(
        &mut self,
        id: &str,
        staged_network: Network,
        op: &str,
        summary: impl Into<String>,
        steps: usize,
        events_count: usize,
    ) -> AbrialResult<u64> {
        // Pilot Stage 0: one choke point for every regular mutation path of a rules-enforced workspace.
        if let Some(ws) = self.workspaces.get(id) {
            if ws.rules_enforced {
                enforce_rules_policy(&ws.network, &staged_network, op)?;
            }
        }
        let summary_str = summary.into();
        let now = now_unix_secs();
        let (new_rev, entry, snap, compact_entries, metas, active_branch) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let prev_hash = ws
                .journal
                .last()
                .map(|e| e.entry_hash.as_str())
                .unwrap_or("");
            let snap = export_ddl(&staged_network);
            let entry = JournalEntry::signed(
                next_seq,
                new_rev,
                now,
                op,
                summary_str.clone(),
                steps,
                events_count,
                &snap,
                prev_hash,
            );
            let entry = attribute_to_caller(entry);
            let compact_entries = if ws.journal.len() + 1 > JOURNAL_COMPACT_THRESHOLD {
                let mut combined = ws.journal.clone();
                combined.push(entry.clone());
                let keep_from = combined.len().saturating_sub(MAX_JOURNAL_ENTRIES);
                Some(combined.split_off(keep_from))
            } else {
                None
            };
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (
                new_rev,
                entry,
                snap,
                compact_entries,
                metas,
                ws.active_branch.clone(),
            )
        };

        // Persist to disk BEFORE mutating RAM so I/O failures never leave RAM ahead of disk.
        self.persist_workspace_snapshot(
            id,
            new_rev,
            &snap,
            if compact_entries.is_none() {
                Some(&entry)
            } else {
                None
            },
            compact_entries.as_deref(),
            &metas,
        )?;
        if let Some(ref disk) = self.store {
            disk.save_branch_snapshot(id, &active_branch, &snap)?;
            disk.save_trust(id, staged_network.trust())?;
            disk.save_dialog4(id, staged_network.dialog4())?;
        }

        let ws = self.workspaces.get_mut(id).unwrap();
        let before_network = std::mem::replace(&mut ws.network, staged_network);
        ws.undo_stack.push(HistorySnapshot {
            label: summary_str,
            network: before_network,
        });
        if ws.undo_stack.len() > MAX_HISTORY_DEPTH {
            ws.undo_stack.remove(0);
        }
        ws.redo_stack.clear();
        ws.revision = new_rev;
        ws.updated_at = now;
        if let Some(b) = ws.branches.get_mut(&ws.active_branch) {
            b.head_revision = new_rev;
            b.head_ddl = snap.clone();
            b.updated_at = now;
        }
        if let Some(compacted) = compact_entries {
            ws.journal = compacted;
        } else {
            ws.journal.push(entry);
        }
        ws.record_revision_snapshot(new_rev, snap);
        let bf = ws.persisted_branches_file();
        if let Some(ref disk) = self.store {
            let _ = disk.save_branches_meta(id, &bf);
        }
        Ok(new_rev)
    }

    /// Commits a Stage 11 trust/governance mutation with explicit cryptographic actor attribution
    /// on the workspace `JournalEntry` and atomic `trust.json` persistence.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_trust_mutation(
        &mut self,
        id: &str,
        staged_network: Network,
        op: &str,
        summary: impl Into<String>,
        actor_id: Option<String>,
        actor_kind: Option<String>,
        public_key_hex: Option<String>,
        signature_hex: Option<String>,
    ) -> AbrialResult<u64> {
        let rev = self.commit_staged_mutation(id, staged_network, op, summary, 1, 0)?;
        if let Some(ws) = self.workspaces.get_mut(id) {
            if let Some(last) = ws.journal.last_mut() {
                last.actor_id = actor_id;
                last.actor_kind = actor_kind;
                last.public_key_hex = public_key_hex;
                last.signature_hex = signature_hex;
            }
            if let Some(ref disk) = self.store {
                let _ = disk.compact_journal(id, &ws.journal);
            }
        }
        Ok(rev)
    }

    /// Pilot Stage 0: switches the rules-enforced policy of workspace `id` and journals the change as
    /// a new revision with an unchanged network (op `policy_update`, attributed to the caller).
    /// The HTTP layer lets only an authenticated Admin call this. Note: undoing that revision does
    /// not flip the flag back — the flag lives in the workspace manifest, not in the network.
    pub fn set_rules_enforced(&mut self, id: &str, enforced: bool) -> AbrialResult<u64> {
        let (previous, staged) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            (ws.rules_enforced, ws.network.clone())
        };
        if let Some(ws) = self.workspaces.get_mut(id) {
            ws.rules_enforced = enforced;
        }
        let res = self.commit_staged_mutation(
            id,
            staged,
            "policy_update",
            format!("Policy: rules_enforced={enforced}"),
            0,
            0,
        );
        if res.is_err() {
            if let Some(ws) = self.workspaces.get_mut(id) {
                ws.rules_enforced = previous;
            }
        }
        res
    }

    /// Records an already-applied mutation into session undo history, audit journal, and disk snapshot.
    /// If disk persistence fails, restores `before_network` in RAM so memory and disk never diverge.
    pub fn record_mutation(
        &mut self,
        id: &str,
        before_network: Network,
        op: &str,
        summary: impl Into<String>,
        steps: usize,
        events_count: usize,
    ) -> AbrialResult<u64> {
        let staged = {
            let ws = self
                .workspaces
                .get_mut(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            std::mem::replace(&mut ws.network, before_network)
        };
        self.commit_staged_mutation(id, staged, op, summary, steps, events_count)
    }

    /// Undoes the most recent committed mutation on workspace `id`.
    pub fn undo(&mut self, id: &str) -> AbrialResult<&Workspace> {
        // Pilot Stage 0: undo restores an older network (possibly an older rule set) without rules.
        if let Some(ws) = self.workspaces.get(id) {
            if ws.rules_enforced {
                enforce_rules_policy(&ws.network, &ws.network, "undo")?;
            }
        }
        let now = now_unix_secs();
        let (new_rev, entry, snap, compact_entries, metas, active_branch) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let Some(prev) = ws.undo_stack.last() else {
                return Err(AbrialError::Schema("nothing to undo".to_string()));
            };
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let prev_hash = ws
                .journal
                .last()
                .map(|e| e.entry_hash.as_str())
                .unwrap_or("");
            let snap = export_ddl(&prev.network);
            let entry = JournalEntry::signed(
                next_seq,
                new_rev,
                now,
                "undo",
                format!("Undo: {}", prev.label),
                0,
                0,
                &snap,
                prev_hash,
            );
            let entry = attribute_to_caller(entry);
            let compact_entries = if ws.journal.len() + 1 > JOURNAL_COMPACT_THRESHOLD {
                let mut combined = ws.journal.clone();
                combined.push(entry.clone());
                let keep_from = combined.len().saturating_sub(MAX_JOURNAL_ENTRIES);
                Some(combined.split_off(keep_from))
            } else {
                None
            };
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (
                new_rev,
                entry,
                snap,
                compact_entries,
                metas,
                ws.active_branch.clone(),
            )
        };

        self.persist_workspace_snapshot(
            id,
            new_rev,
            &snap,
            if compact_entries.is_none() {
                Some(&entry)
            } else {
                None
            },
            compact_entries.as_deref(),
            &metas,
        )?;
        if let Some(ref disk) = self.store {
            disk.save_branch_snapshot(id, &active_branch, &snap)?;
        }

        let ws = self.workspaces.get_mut(id).unwrap();
        let prev = ws.undo_stack.pop().unwrap();
        let current_net = std::mem::replace(&mut ws.network, prev.network);
        ws.redo_stack.push(HistorySnapshot {
            label: prev.label,
            network: current_net,
        });
        if ws.redo_stack.len() > MAX_HISTORY_DEPTH {
            ws.redo_stack.remove(0);
        }
        ws.revision = new_rev;
        ws.updated_at = now;
        if let Some(b) = ws.branches.get_mut(&ws.active_branch) {
            b.head_revision = new_rev;
            b.head_ddl = snap.clone();
            b.updated_at = now;
        }
        if let Some(compacted) = compact_entries {
            ws.journal = compacted;
        } else {
            ws.journal.push(entry);
        }
        ws.record_revision_snapshot(new_rev, snap);
        let bf = ws.persisted_branches_file();
        if let Some(ref disk) = self.store {
            let _ = disk.save_branches_meta(id, &bf);
        }
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Re-applies the most recently undone mutation on workspace `id`.
    pub fn redo(&mut self, id: &str) -> AbrialResult<&Workspace> {
        // Pilot Stage 0: redo re-applies a network snapshot without rules.
        if let Some(ws) = self.workspaces.get(id) {
            if ws.rules_enforced {
                enforce_rules_policy(&ws.network, &ws.network, "redo")?;
            }
        }
        let now = now_unix_secs();
        let (new_rev, entry, snap, compact_entries, metas, active_branch) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let Some(next) = ws.redo_stack.last() else {
                return Err(AbrialError::Schema("nothing to redo".to_string()));
            };
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let prev_hash = ws
                .journal
                .last()
                .map(|e| e.entry_hash.as_str())
                .unwrap_or("");
            let snap = export_ddl(&next.network);
            let entry = JournalEntry::signed(
                next_seq,
                new_rev,
                now,
                "redo",
                format!("Redo: {}", next.label),
                0,
                0,
                &snap,
                prev_hash,
            );
            let entry = attribute_to_caller(entry);
            let compact_entries = if ws.journal.len() + 1 > JOURNAL_COMPACT_THRESHOLD {
                let mut combined = ws.journal.clone();
                combined.push(entry.clone());
                let keep_from = combined.len().saturating_sub(MAX_JOURNAL_ENTRIES);
                Some(combined.split_off(keep_from))
            } else {
                None
            };
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (
                new_rev,
                entry,
                snap,
                compact_entries,
                metas,
                ws.active_branch.clone(),
            )
        };

        self.persist_workspace_snapshot(
            id,
            new_rev,
            &snap,
            if compact_entries.is_none() {
                Some(&entry)
            } else {
                None
            },
            compact_entries.as_deref(),
            &metas,
        )?;
        if let Some(ref disk) = self.store {
            disk.save_branch_snapshot(id, &active_branch, &snap)?;
        }

        let ws = self.workspaces.get_mut(id).unwrap();
        let next = ws.redo_stack.pop().unwrap();
        let current_net = std::mem::replace(&mut ws.network, next.network);
        ws.undo_stack.push(HistorySnapshot {
            label: next.label,
            network: current_net,
        });
        if ws.undo_stack.len() > MAX_HISTORY_DEPTH {
            ws.undo_stack.remove(0);
        }
        ws.revision = new_rev;
        ws.updated_at = now;
        if let Some(b) = ws.branches.get_mut(&ws.active_branch) {
            b.head_revision = new_rev;
            b.head_ddl = snap.clone();
            b.updated_at = now;
        }
        if let Some(compacted) = compact_entries {
            ws.journal = compacted;
        } else {
            ws.journal.push(entry);
        }
        ws.record_revision_snapshot(new_rev, snap);
        let bf = ws.persisted_branches_file();
        if let Some(ref disk) = self.store {
            let _ = disk.save_branches_meta(id, &bf);
        }
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Restores workspace `id` to a previously saved revision snapshot (undoable via `undo`).
    pub fn restore_revision(&mut self, id: &str, target_rev: u64) -> AbrialResult<&Workspace> {
        let (ddl, config) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let ddl = ws.snapshot_for_revision(target_rev).ok_or_else(|| {
                AbrialError::Schema(format!(
                    "revision #{target_rev} is not available for workspace '{id}'"
                ))
            })?;
            (ddl, ws.network.config())
        };
        let mut restored_net = Network::with_config(config)?;
        if !ddl.trim().is_empty() {
            load_ddl(&mut restored_net, &ddl, false)?;
        }
        self.commit_staged_mutation(
            id,
            restored_net,
            "restore_rev",
            format!("Restore revision #{target_rev}"),
            0,
            0,
        )?;
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Resets workspace `id` back to its clean preset state (undoable via `undo`).
    pub fn reset(&mut self, id: &str) -> AbrialResult<&Workspace> {
        let (preset, config) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            (ws.preset.clone(), ws.network.config())
        };
        let fresh_net = self.build_preset_network(&preset, config)?;
        self.commit_staged_mutation(
            id,
            fresh_net,
            "reset",
            format!("Reset workspace to preset '{preset}'"),
            0,
            0,
        )?;
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Creates a new logical branch forked from `from_branch` (defaults to current `active_branch`).
    pub fn create_branch(
        &mut self,
        id: &str,
        name: &str,
        from_branch: Option<&str>,
    ) -> AbrialResult<BranchRecord> {
        validate_branch_name(name)?;
        let now = now_unix_secs();
        let (record, branches_file) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            if ws.branches.contains_key(name) {
                return Err(AbrialError::Schema(format!(
                    "branch '{name}' already exists in workspace '{id}'"
                )));
            }
            let parent_name = from_branch.unwrap_or(&ws.active_branch);
            let source_ddl = if parent_name == ws.active_branch {
                export_ddl(&ws.network)
            } else {
                ws.branches
                    .get(parent_name)
                    .map(|b| b.head_ddl.clone())
                    .ok_or_else(|| {
                        AbrialError::Schema(format!(
                            "source branch '{parent_name}' not found in workspace '{id}'"
                        ))
                    })?
            };
            let base_rev = ws
                .branches
                .get(parent_name)
                .map(|b| b.head_revision)
                .unwrap_or(ws.revision);
            let rec = BranchRecord {
                name: name.to_string(),
                parent_branch: Some(parent_name.to_string()),
                base_revision: base_rev,
                head_revision: base_rev,
                base_ddl: source_ddl.clone(),
                head_ddl: source_ddl,
                updated_at: now,
            };
            let mut bf = ws.persisted_branches_file();
            bf.branches.push(PersistedBranchMeta {
                name: rec.name.clone(),
                parent_branch: rec.parent_branch.clone(),
                base_revision: rec.base_revision,
                head_revision: rec.head_revision,
                updated_at: rec.updated_at,
            });
            (rec, bf)
        };

        if let Some(ref disk) = self.store {
            disk.save_branch_base(id, name, &record.base_ddl)?;
            disk.save_branch_snapshot(id, name, &record.head_ddl)?;
            disk.save_branches_meta(id, &branches_file)?;
        }

        let ws = self.workspaces.get_mut(id).unwrap();
        ws.branches.insert(name.to_string(), record.clone());
        Ok(record)
    }

    /// Switches the workspace's active branch to `name`, loading its semantic network snapshot.
    pub fn checkout_branch(&mut self, id: &str, name: &str) -> AbrialResult<&Workspace> {
        validate_branch_name(name)?;
        // Pilot Stage 0: switching branches swaps the whole network without running rules, so a
        // rules-enforced workspace allows it to an authenticated Admin only.
        if let Some(ws) = self.workspaces.get(id) {
            if ws.rules_enforced {
                enforce_rules_policy(&ws.network, &ws.network, "branch_checkout")?;
            }
        }
        let now = now_unix_secs();
        let (target_net, target_ddl, new_rev, entry, metas, old_active_name, old_active_ddl, bf) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            if ws.active_branch == name {
                return Ok(self.workspaces.get(id).unwrap());
            }
            let target = ws.branches.get(name).ok_or_else(|| {
                AbrialError::Schema(format!("branch '{name}' not found in workspace '{id}'"))
            })?;
            let mut net = Network::with_config(ws.network.config())?;
            if !target.head_ddl.trim().is_empty() {
                load_ddl(&mut net, &target.head_ddl, false)?;
            }
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let prev_hash = ws
                .journal
                .last()
                .map(|e| e.entry_hash.as_str())
                .unwrap_or("");
            let entry = JournalEntry::signed(
                next_seq,
                new_rev,
                now,
                "branch_checkout",
                format!("Checkout branch '{name}' (from '{}')", ws.active_branch),
                0,
                0,
                &target.head_ddl,
                prev_hash,
            );
            let entry = attribute_to_caller(entry);
            let old_ddl = export_ddl(&ws.network);
            let mut bf = ws.persisted_branches_file();
            bf.active_branch = name.to_string();
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (
                net,
                target.head_ddl.clone(),
                new_rev,
                entry,
                metas,
                ws.active_branch.clone(),
                old_ddl,
                bf,
            )
        };

        self.persist_workspace_snapshot(id, new_rev, &target_ddl, Some(&entry), None, &metas)?;
        if let Some(ref disk) = self.store {
            disk.save_branch_snapshot(id, &old_active_name, &old_active_ddl)?;
            disk.save_branches_meta(id, &bf)?;
        }

        let ws = self.workspaces.get_mut(id).unwrap();
        if let Some(old_b) = ws.branches.get_mut(&old_active_name) {
            old_b.head_ddl = old_active_ddl;
            old_b.updated_at = now;
        }
        ws.active_branch = name.to_string();
        ws.network = target_net;
        ws.undo_stack.clear();
        ws.redo_stack.clear();
        ws.revision = new_rev;
        ws.updated_at = now;
        ws.journal.push(entry);
        ws.record_revision_snapshot(new_rev, target_ddl);
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Semantically 3-way merges `source_branch` into the workspace's active branch (`B4`).
    pub fn merge_branch(
        &mut self,
        id: &str,
        source_branch: &str,
        strategy: MergeStrategy,
        dry_run: bool,
    ) -> AbrialResult<MergeReport> {
        validate_branch_name(source_branch)?;
        let (base_ddl, theirs_ddl, active_name, config) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            if ws.active_branch == source_branch {
                return Err(AbrialError::Schema(format!(
                    "cannot merge branch '{source_branch}' into itself"
                )));
            }
            let src = ws.branches.get(source_branch).ok_or_else(|| {
                AbrialError::Schema(format!(
                    "source branch '{source_branch}' not found in workspace '{id}'"
                ))
            })?;
            let active_rec = ws.branches.get(&ws.active_branch);
            let base_ddl = if src.parent_branch.as_deref() == Some(ws.active_branch.as_str()) {
                src.base_ddl.clone()
            } else if active_rec.and_then(|a| a.parent_branch.as_deref()) == Some(source_branch) {
                active_rec.unwrap().base_ddl.clone()
            } else {
                src.base_ddl.clone()
            };
            (
                base_ddl,
                src.head_ddl.clone(),
                ws.active_branch.clone(),
                ws.network.config(),
            )
        };

        let mut base_net = Network::with_config(config)?;
        if !base_ddl.trim().is_empty() {
            load_ddl(&mut base_net, &base_ddl, false)?;
        }
        let mut theirs_net = Network::with_config(config)?;
        if !theirs_ddl.trim().is_empty() {
            load_ddl(&mut theirs_net, &theirs_ddl, false)?;
        }

        let mut report = {
            let ws = self.workspaces.get(id).unwrap();
            three_way_merge(&base_net, &ws.network, &theirs_net, strategy, dry_run)?
        };

        if report.ok && !dry_run {
            if let Some(merged_net) = report.merged_network.take() {
                let merged_snap = report
                    .merged_ddl
                    .clone()
                    .unwrap_or_else(|| export_ddl(&merged_net));
                self.commit_staged_mutation(
                    id,
                    merged_net,
                    "branch_merge",
                    format!(
                        "Merge branch '{source_branch}' into '{active_name}' (strategy={})",
                        strategy.as_str()
                    ),
                    0,
                    0,
                )?;
                // Advance common base snapshot on the merged source branch so repeated merges stay clean.
                if let Some(ws) = self.workspaces.get_mut(id) {
                    if let Some(sb) = ws.branches.get_mut(source_branch) {
                        sb.base_ddl = merged_snap.clone();
                        sb.base_revision = ws.revision;
                    }
                    let bf = ws.persisted_branches_file();
                    if let Some(ref disk) = self.store {
                        let _ = disk.save_branch_base(id, source_branch, &merged_snap);
                        let _ = disk.save_branches_meta(id, &bf);
                    }
                }
            }
        }

        Ok(report)
    }

    /// Deletes a non-active, non-`main` branch from workspace `id`.
    pub fn delete_branch(&mut self, id: &str, name: &str) -> AbrialResult<bool> {
        validate_branch_name(name)?;
        if name == "main" {
            return Err(AbrialError::Schema(
                "cannot delete default branch 'main'".to_string(),
            ));
        }
        // Pilot Stage 0: deleting a branch removes its files and is not journaled, so a
        // rules-enforced workspace leaves it to an authenticated Admin.
        if let Some(ws) = self.workspaces.get(id) {
            if ws.rules_enforced {
                enforce_rules_policy(&ws.network, &ws.network, "branch_delete")?;
            }
        }
        let bf = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            if ws.active_branch == name {
                return Err(AbrialError::Schema(format!(
                    "cannot delete active branch '{name}' (checkout another branch first)"
                )));
            }
            if !ws.branches.contains_key(name) {
                return Ok(false);
            }
            let mut bf = ws.persisted_branches_file();
            bf.branches.retain(|b| b.name != name);
            bf
        };

        if let Some(ref disk) = self.store {
            disk.save_branches_meta(id, &bf)?;
            disk.delete_branch_files(id, name)?;
        }
        if let Some(ws) = self.workspaces.get_mut(id) {
            ws.branches.remove(name);
        }
        Ok(true)
    }

    pub fn delete(&mut self, id: &str) -> AbrialResult<bool> {
        if !self.workspaces.contains_key(id) {
            return Ok(false);
        }
        // Pilot Stage 0: a rules-enforced workspace is deleted by an authenticated Admin only
        // (without keys the server would otherwise let anyone remove it).
        if let Some(ws) = self.workspaces.get(id) {
            if ws.rules_enforced {
                enforce_rules_policy(&ws.network, &ws.network, "delete_workspace")?;
            }
        }
        if let Some(ref disk) = self.store {
            let metas: Vec<WorkspaceMeta> = self
                .workspaces
                .values()
                .filter(|w| w.id != id)
                .map(Workspace::meta)
                .collect();
            disk.save_manifest(&metas)?;
            disk.delete_workspace(id)?;
        }
        self.workspaces.remove(id);
        Ok(true)
    }

    fn proposed_metas_with_update(&self, id: &str, new_rev: u64, now: u64) -> Vec<WorkspaceMeta> {
        self.workspaces
            .values()
            .map(|w| {
                let mut m = w.meta();
                if w.id == id {
                    m.revision = new_rev;
                    m.updated_at = now;
                }
                m
            })
            .collect()
    }

    fn build_preset_network(&self, preset: &str, config: NucleoConfig) -> AbrialResult<Network> {
        let mut net = Network::with_config(config)?;
        match preset {
            "" | "empty" => {}
            "calendar" => {
                load_ddl(&mut net, PRESET_CALENDAR_DDL, true)?;
            }
            "family" => {
                load_ddl(&mut net, PRESET_FAMILY_DDL, false)?;
            }
            "banking" => {
                load_ddl(&mut net, PRESET_BANKING_DDL, true)?;
            }
            "roget" => {
                let path = self.roget_path.as_ref().ok_or_else(|| {
                    AbrialError::Schema("class1.AB path is not configured on server".to_string())
                })?;
                let src = fs::read_to_string(path)?;
                load_ddl(&mut net, &src, false)?;
            }
            "spec-matrix" => {
                load_ddl(&mut net, PRESET_SPEC_MATRIX_DDL, true)?;
            }
            "doc-cartridge" => {
                load_ddl(&mut net, PRESET_DOC_CARTRIDGE_DDL, true)?;
            }
            other => {
                return Err(AbrialError::Schema(format!(
                    "unknown preset '{other}' (expected empty, calendar, family, banking, roget, spec-matrix, or doc-cartridge)"
                )));
            }
        }
        Ok(net)
    }

    fn persist_workspace_snapshot(
        &self,
        id: &str,
        rev: u64,
        ddl: &str,
        append_entry: Option<&JournalEntry>,
        compacted_journal: Option<&[JournalEntry]>,
        metas: &[WorkspaceMeta],
    ) -> AbrialResult<()> {
        let Some(ref disk) = self.store else {
            return Ok(());
        };
        // Stage 14B Write-Ahead Log: durably fsync SHA-256 WAL frame BEFORE updating snapshot.ab!
        let wal_op = append_entry
            .map(|j| j.op.as_str())
            .or_else(|| compacted_journal.and_then(|c| c.last().map(|j| j.op.as_str())))
            .unwrap_or("mutation");
        let wal_summary = append_entry
            .map(|j| j.summary.as_str())
            .or_else(|| compacted_journal.and_then(|c| c.last().map(|j| j.summary.as_str())))
            .unwrap_or("workspace update");
        disk.append_wal(id, rev, wal_op, wal_summary, ddl)?;

        disk.save_snapshot(id, ddl)?;
        disk.save_revision_snapshot(id, rev, ddl)?;
        if let Some(entries) = compacted_journal {
            disk.compact_journal(id, entries)?;
        } else if let Some(j) = append_entry {
            disk.append_journal(id, j)?;
        }
        disk.save_manifest(metas)?;
        Ok(())
    }

    /// Stage 14B: Returns live WAL, checkpoint, and disk telemetry for workspace `id`.
    pub fn storage_status(&self, id: &str) -> AbrialResult<StorageStatusReport> {
        let ws = self
            .workspaces
            .get(id)
            .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
        let live_ddl = export_ddl(&ws.network);
        if let Some(ref disk) = self.store {
            disk.storage_status(id, ws.revision, &live_ddl)
        } else {
            Ok(StorageStatusReport {
                workspace_id: id.to_string(),
                backend: "in_memory".to_string(),
                persistent: false,
                revision: ws.revision,
                wal_frames: 0,
                wal_bytes: 0,
                last_lsn: 0,
                last_checkpoint_lsn: 0,
                last_checkpoint_rev: 0,
                last_checkpoint_ts: 0,
                chain_valid: true,
                corrupt_frames: 0,
                torn_tail_bytes: 0,
                total_revisions_saved: ws.revision_snapshots.len(),
                snapshot_sha256: abrial_core::sha256_hex(live_ddl.as_bytes()),
                storage_bytes: live_ddl.len() as u64,
            })
        }
    }

    /// Stage 14B: Forces an immediate atomic WAL checkpoint + snapshot compaction for workspace `id`.
    pub fn checkpoint_workspace(&self, id: &str) -> AbrialResult<CheckpointMeta> {
        let ws = self
            .workspaces
            .get(id)
            .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
        let ddl = export_ddl(&ws.network);
        if let Some(ref disk) = self.store {
            disk.checkpoint(id, ws.revision, &ddl)
        } else {
            Ok(CheckpointMeta {
                last_checkpoint_lsn: 0,
                last_checkpoint_rev: ws.revision,
                last_checkpoint_ts: now_unix_secs(),
                head_frame_hash: crate::wal_storage::WAL_GENESIS_HASH.to_string(),
                snapshot_sha256: abrial_core::sha256_hex(ddl.as_bytes()),
            })
        }
    }

    /// Stage 14B: Atomically restores workspace `id` from a cryptographically verified `WorkspaceBackupBundle`.
    pub fn restore_backup_bundle(
        &mut self,
        id: &str,
        bundle: WorkspaceBackupBundle,
    ) -> AbrialResult<u64> {
        let config = NucleoConfig {
            strict_v16: bundle.strict_v16,
        };
        let mut staged = Network::with_config(config)?;
        if !bundle.canonical_ddl.trim().is_empty() {
            load_ddl(&mut staged, &bundle.canonical_ddl, false)?;
        }
        staged.set_trust_store(bundle.trust);
        staged.set_dialog4_state(bundle.dialog4);
        let rev = self.commit_staged_mutation(
            id,
            staged,
            "restore_backup",
            format!(
                "Restored verified backup '{}' (rev #{}, sha256={}...)",
                bundle.workspace_id,
                bundle.revision,
                &bundle.bundle_sha256[..12.min(bundle.bundle_sha256.len())]
            ),
            1,
            0,
        )?;
        let _ = self.checkpoint_workspace(id);
        Ok(rev)
    }

    fn make_slug_id(&mut self, name: &str) -> String {
        let base: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let candidate = if base.is_empty() {
            let n = self.next_id;
            self.next_id += 1;
            format!("kb-{n}")
        } else {
            base
        };
        if !self.workspaces.contains_key(&candidate) {
            return candidate;
        }
        loop {
            let n = self.next_id;
            self.next_id += 1;
            let with_num = format!("{candidate}-{n}");
            if !self.workspaces.contains_key(&with_num) {
                return with_num;
            }
        }
    }
}

/// Attempts to locate `class1.AB` relative to the current working directory or repository root.
pub fn discover_roget_path() -> Option<PathBuf> {
    let candidates = [
        Path::new("class1.AB").to_path_buf(),
        Path::new("../class1.AB").to_path_buf(),
        Path::new("../../class1.AB").to_path_buf(),
        Path::new("../../../class1.AB").to_path_buf(),
    ];
    candidates.into_iter().find(|p| p.exists())
}
