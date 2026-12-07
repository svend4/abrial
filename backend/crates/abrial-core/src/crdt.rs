//! Zero-dependency Lamport-Clock Semantic CRDT for Local-First & Multi-Peer Sync (`C4`, `B-2`).
//! Operations are totally ordered by `(lamport_clock, peer_id, op_id)`, applied idempotently,
//! and validated through Abrial's active production rule engine on conflict.

use crate::ddl::ast::FactAst;
use crate::ddl::{load_ddl, parse_query_atom, resolve_fact_args};
use crate::error::AbrialResult;
use crate::ids::AspectType;
use crate::storage::Network;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Semantic CRDT operation kinds exchanged between peers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrdtOpKind {
    AssertFact { expr: String },
    RetractFact { expr: String },
    UpsertObject { name: String, class_name: String },
    LoadDdl { ddl: String },
}

impl CrdtOpKind {
    pub fn kind_str(&self) -> &'static str {
        match self {
            CrdtOpKind::AssertFact { .. } => "assert_fact",
            CrdtOpKind::RetractFact { .. } => "retract_fact",
            CrdtOpKind::UpsertObject { .. } => "upsert_object",
            CrdtOpKind::LoadDdl { .. } => "load_ddl",
        }
    }
}

/// Causally timestamped CRDT operation (`(lamport_clock, peer_id, op_id)` forms a strict total order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrdtOp {
    pub op_id: String,
    pub peer_id: String,
    pub lamport_clock: u64,
    pub kind: CrdtOpKind,
}

/// Recorded conflict when a concurrent CRDT op violates an Abrial schema or rule invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrdtConflict {
    pub op_id: String,
    pub peer_id: String,
    pub lamport_clock: u64,
    pub reason: String,
}

/// Result of synchronizing remote peer operations into a local replica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrdtSyncReport {
    pub local_peer: String,
    pub server_clock: u64,
    pub applied_count: usize,
    pub skipped_duplicates: usize,
    pub conflicts: Vec<CrdtConflict>,
    /// Operations known locally with `lamport_clock > since_clock` that the remote peer needs.
    pub delta_for_peer: Vec<CrdtOp>,
}

/// In-memory CRDT operation log and Lamport clock for one replica / workspace.
#[derive(Debug, Clone)]
pub struct CrdtReplica {
    pub peer_id: String,
    pub clock: u64,
    ops: BTreeMap<(u64, String, String), CrdtOp>,
    seen_ids: HashSet<String>,
}

impl CrdtReplica {
    pub fn new(peer_id: impl Into<String>) -> Self {
        Self {
            peer_id: peer_id.into(),
            clock: 0,
            ops: BTreeMap::new(),
            seen_ids: HashSet::new(),
        }
    }

    /// Creates and records a new local CRDT operation, advancing the Lamport clock.
    pub fn record_local(&mut self, kind: CrdtOpKind) -> CrdtOp {
        self.clock += 1;
        let op_id = format!("{}#{}", self.peer_id, self.clock);
        let op = CrdtOp {
            op_id: op_id.clone(),
            peer_id: self.peer_id.clone(),
            lamport_clock: self.clock,
            kind,
        };
        self.seen_ids.insert(op_id.clone());
        self.ops
            .insert((op.lamport_clock, op.peer_id.clone(), op_id), op.clone());
        op
    }

    /// Lists all operations recorded on this replica in canonical Lamport total order.
    pub fn all_ops(&self) -> Vec<CrdtOp> {
        self.ops.values().cloned().collect()
    }

    /// Merges `remote_ops` into `net` and this replica log in canonical `(clock, peer_id, op_id)`
    /// order, enforcing LWW semantics on `UNIQ` binary slots and validating every op against active
    /// Abrial production rules.
    pub fn sync_remote(
        &mut self,
        net: &mut Network,
        remote_ops: &[CrdtOp],
        since_clock: u64,
        run_rules: bool,
    ) -> AbrialResult<CrdtSyncReport> {
        let mut applied_count = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut conflicts = Vec::new();
        let mut newly_accepted_ids = HashSet::new();

        // Sort incoming ops by deterministic total order `(lamport_clock, peer_id, op_id)`.
        let mut ordered = remote_ops.to_vec();
        ordered.sort_by(|a, b| {
            a.lamport_clock
                .cmp(&b.lamport_clock)
                .then_with(|| a.peer_id.cmp(&b.peer_id))
                .then_with(|| a.op_id.cmp(&b.op_id))
        });

        for op in ordered {
            if self.seen_ids.contains(&op.op_id) {
                skipped_duplicates += 1;
                continue;
            }
            // Advance Lamport clock: max(local, remote) + 1
            self.clock = self.clock.max(op.lamport_clock) + 1;

            match apply_crdt_op(net, &op.kind, run_rules) {
                Ok(()) => {
                    self.seen_ids.insert(op.op_id.clone());
                    newly_accepted_ids.insert(op.op_id.clone());
                    self.ops
                        .insert((op.lamport_clock, op.peer_id.clone(), op.op_id.clone()), op);
                    applied_count += 1;
                }
                Err(reason) => {
                    conflicts.push(CrdtConflict {
                        op_id: op.op_id,
                        peer_id: op.peer_id,
                        lamport_clock: op.lamport_clock,
                        reason,
                    });
                }
            }
        }

        // Compute delta ops missing on the remote peer (`clock > since_clock` and not just sent by them).
        let delta_for_peer: Vec<CrdtOp> = self
            .ops
            .values()
            .filter(|op| op.lamport_clock > since_clock && !newly_accepted_ids.contains(&op.op_id))
            .cloned()
            .collect();

        Ok(CrdtSyncReport {
            local_peer: self.peer_id.clone(),
            server_clock: self.clock,
            applied_count,
            skipped_duplicates,
            conflicts,
            delta_for_peer,
        })
    }
}

fn apply_crdt_op(net: &mut Network, kind: &CrdtOpKind, run_rules: bool) -> Result<(), String> {
    match kind {
        CrdtOpKind::UpsertObject { name, class_name } => {
            let cid = net.ensure_class(class_name).map_err(|e| e.to_string())?;
            net.get_or_create_item(cid, name)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        CrdtOpKind::LoadDdl { ddl } => {
            let mut staged = net.clone();
            load_ddl(&mut staged, ddl, run_rules).map_err(|e| e.to_string())?;
            *net = staged;
            Ok(())
        }
        CrdtOpKind::AssertFact { expr } => {
            let atom = parse_query_atom(expr).map_err(|e| e.to_string())?;
            let fact_ast = FactAst {
                rel_name: atom.rel_name,
                args: atom.args,
                arg_roles: atom.arg_roles,
                meta: None,
                span: atom.span,
            };
            let mut staged = net.clone();
            let mut smap = HashMap::new();
            let (lid, args) =
                resolve_fact_args(&mut staged, &fact_ast, &mut smap).map_err(|e| e.to_string())?;

            // LWW resolution on binary UNIQ slots: replace prior value atomically before rule validation!
            if let Some(ldef) = staged.link_def(lid).cloned() {
                if ldef.arity() == 2 && ldef.aspects[0].form.aspect_type == AspectType::Uniq {
                    for old_fid in staged.facts_for_slot_arg(lid, 0, args[0]) {
                        let _ = staged.retract_fact(old_fid);
                    }
                }
            }

            if run_rules && !staged.rules.is_empty() {
                staged
                    .assert_fact_tx(lid, args)
                    .map_err(|e| e.to_string())?;
            } else {
                staged.assert_fact(lid, args).map_err(|e| e.to_string())?;
            }
            *net = staged;
            Ok(())
        }
        CrdtOpKind::RetractFact { expr } => {
            let atom = parse_query_atom(expr).map_err(|e| e.to_string())?;
            let fact_ast = FactAst {
                rel_name: atom.rel_name,
                args: atom.args,
                arg_roles: atom.arg_roles,
                meta: None,
                span: atom.span,
            };
            let mut staged = net.clone();
            let mut smap = HashMap::new();
            let (lid, args) =
                resolve_fact_args(&mut staged, &fact_ast, &mut smap).map_err(|e| e.to_string())?;
            let matching: Vec<_> = staged
                .facts_of_link(lid)
                .into_iter()
                .filter(|&fid| {
                    staged.fact(fid).is_some_and(|f| {
                        f.args.len() == args.len()
                            && f.args
                                .iter()
                                .zip(args.iter())
                                .all(|(&a, &b)| staged.objects_equal(a, b))
                    })
                })
                .collect();
            for fid in matching {
                if run_rules && !staged.rules.is_empty() {
                    staged.retract_fact_tx(fid).map_err(|e| e.to_string())?;
                } else {
                    staged.retract_fact(fid).map_err(|e| e.to_string())?;
                }
            }
            *net = staged;
            Ok(())
        }
    }
}
