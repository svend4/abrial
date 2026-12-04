use crate::persistence::{
    now_unix_secs, DiskStore, JournalEntry, WorkspaceMeta, JOURNAL_COMPACT_THRESHOLD,
    MAX_JOURNAL_ENTRIES, MAX_SAVED_REVISIONS,
};
use abrial_core::{export_ddl, load_ddl, AbrialError, AbrialResult, Network, NucleoConfig};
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

/// Session undo/redo entry storing the network state and human-readable label.
#[derive(Debug, Clone)]
pub struct HistorySnapshot {
    pub label: String,
    pub network: Network,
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
                        Ok(v) => Some(v),
                        Err(primary_err) => {
                            eprintln!(
                                "warning: failed to load primary snapshot for workspace '{}': {primary_err}; attempting revision fallback",
                                meta.id
                            );
                            let mut recovered = None;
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
                            if recovered.is_none() {
                                eprintln!(
                                    "warning: skipping corrupted workspace '{}' (no readable snapshots)",
                                    meta.id
                                );
                            }
                            recovered
                        }
                    };

                    let Some((net, ddl, effective_rev)) = loaded else {
                        continue;
                    };

                    let mut journal = disk.read_journal(&meta.id).unwrap_or_default();
                    if journal.len() > JOURNAL_COMPACT_THRESHOLD {
                        let drain_n = journal.len() - MAX_JOURNAL_ENTRIES;
                        journal.drain(..drain_n);
                    }
                    revision_snapshots
                        .entry(effective_rev)
                        .or_insert_with(|| ddl.clone());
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
        let entry = JournalEntry {
            seq: 1,
            revision: 1,
            timestamp: now,
            op: "create".to_string(),
            summary: format!("Created workspace '{name}' (preset: {normalized_preset})"),
            steps: 0,
            events_count: 0,
        };
        let initial_snap = export_ddl(&net);
        let new_meta = WorkspaceMeta {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            preset: normalized_preset.clone(),
            strict_v16: net.config().strict_v16,
            revision: 1,
            updated_at: now,
        };
        let mut metas: Vec<WorkspaceMeta> = self.workspaces.values().map(Workspace::meta).collect();
        metas.push(new_meta);
        metas.sort_by(|a, b| a.id.cmp(&b.id));
        self.persist_workspace_snapshot(id, 1, &initial_snap, Some(&entry), None, &metas)?;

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
        let summary_str = summary.into();
        let now = now_unix_secs();
        let (new_rev, entry, snap, compact_entries, metas) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let entry = JournalEntry {
                seq: next_seq,
                revision: new_rev,
                timestamp: now,
                op: op.to_string(),
                summary: summary_str.clone(),
                steps,
                events_count,
            };
            let snap = export_ddl(&staged_network);
            let compact_entries = if ws.journal.len() + 1 > JOURNAL_COMPACT_THRESHOLD {
                let mut combined = ws.journal.clone();
                combined.push(entry.clone());
                let keep_from = combined.len().saturating_sub(MAX_JOURNAL_ENTRIES);
                Some(combined.split_off(keep_from))
            } else {
                None
            };
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (new_rev, entry, snap, compact_entries, metas)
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
        if let Some(compacted) = compact_entries {
            ws.journal = compacted;
        } else {
            ws.journal.push(entry);
        }
        ws.record_revision_snapshot(new_rev, snap);
        Ok(new_rev)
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
        let now = now_unix_secs();
        let (new_rev, entry, snap, compact_entries, metas) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let Some(prev) = ws.undo_stack.last() else {
                return Err(AbrialError::Schema("nothing to undo".to_string()));
            };
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let entry = JournalEntry {
                seq: next_seq,
                revision: new_rev,
                timestamp: now,
                op: "undo".to_string(),
                summary: format!("Undo: {}", prev.label),
                steps: 0,
                events_count: 0,
            };
            let snap = export_ddl(&prev.network);
            let compact_entries = if ws.journal.len() + 1 > JOURNAL_COMPACT_THRESHOLD {
                let mut combined = ws.journal.clone();
                combined.push(entry.clone());
                let keep_from = combined.len().saturating_sub(MAX_JOURNAL_ENTRIES);
                Some(combined.split_off(keep_from))
            } else {
                None
            };
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (new_rev, entry, snap, compact_entries, metas)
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
        if let Some(compacted) = compact_entries {
            ws.journal = compacted;
        } else {
            ws.journal.push(entry);
        }
        ws.record_revision_snapshot(new_rev, snap);
        Ok(self.workspaces.get(id).unwrap())
    }

    /// Re-applies the most recently undone mutation on workspace `id`.
    pub fn redo(&mut self, id: &str) -> AbrialResult<&Workspace> {
        let now = now_unix_secs();
        let (new_rev, entry, snap, compact_entries, metas) = {
            let ws = self
                .workspaces
                .get(id)
                .ok_or_else(|| AbrialError::Schema(format!("workspace '{id}' not found")))?;
            let Some(next) = ws.redo_stack.last() else {
                return Err(AbrialError::Schema("nothing to redo".to_string()));
            };
            let new_rev = ws.revision + 1;
            let next_seq = ws.journal.last().map(|e| e.seq + 1).unwrap_or(1);
            let entry = JournalEntry {
                seq: next_seq,
                revision: new_rev,
                timestamp: now,
                op: "redo".to_string(),
                summary: format!("Redo: {}", next.label),
                steps: 0,
                events_count: 0,
            };
            let snap = export_ddl(&next.network);
            let compact_entries = if ws.journal.len() + 1 > JOURNAL_COMPACT_THRESHOLD {
                let mut combined = ws.journal.clone();
                combined.push(entry.clone());
                let keep_from = combined.len().saturating_sub(MAX_JOURNAL_ENTRIES);
                Some(combined.split_off(keep_from))
            } else {
                None
            };
            let metas = self.proposed_metas_with_update(id, new_rev, now);
            (new_rev, entry, snap, compact_entries, metas)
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
        if let Some(compacted) = compact_entries {
            ws.journal = compacted;
        } else {
            ws.journal.push(entry);
        }
        ws.record_revision_snapshot(new_rev, snap);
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

    pub fn delete(&mut self, id: &str) -> AbrialResult<bool> {
        if !self.workspaces.contains_key(id) {
            return Ok(false);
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
            other => {
                return Err(AbrialError::Schema(format!(
                    "unknown preset '{other}' (expected empty, calendar, family, banking, or roget)"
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
