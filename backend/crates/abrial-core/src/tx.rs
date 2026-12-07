use crate::ids::{FactId, ObjectId, Value};
use crate::prob_causal::FactConfidence;
use crate::provenance::FactProvenance;
use crate::schema::{FactRecord, ObjectRecord};
use crate::temporal::TemporalMeta;
use std::collections::BTreeMap;

/// Structured step recorded during transactional production rule execution & backtracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxTraceEvent {
    pub step: usize,
    pub depth: usize,
    pub kind: String,
    pub rule_name: Option<String>,
    pub alt_index: Option<usize>,
    pub alt_total: Option<usize>,
    pub bindings: BTreeMap<String, String>,
    pub detail: String,
}

/// Transaction savepoint pointing to a position in the undo log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Savepoint(pub usize);

/// Inverse mutation record allowing exact O(delta) rollback of network changes.
#[derive(Debug, Clone)]
pub enum UndoEntry {
    /// Undo `CreateObject` by removing the object and its dictionary entries.
    RemoveObject { id: ObjectId },
    /// Undo `DeleteObject` by restoring the full object record and dictionary entries.
    RestoreObject { record: ObjectRecord },
    /// Undo `RenameObject` by restoring the previous name and dictionary key.
    RenameObject { id: ObjectId, old_name: String },
    /// Undo in-place mutation of a `Value` object (`INT`, `NUM`, `STR`).
    RestoreObjectValue {
        id: ObjectId,
        old_value: Option<Value>,
        old_class_id: ObjectId,
    },
    /// Undo `AssertFact` by removing the fact and all symmetric index entries.
    RemoveFact { id: FactId },
    /// Undo `RetractFact` by restoring the fact at its original aspect list positions.
    RestoreFact {
        record: FactRecord,
        aspect_positions: Vec<usize>,
    },
    /// Undo reordering inside a `LIST` aspect (`MOVE`).
    RestoreListOrder {
        link_id: ObjectId,
        aspect_idx: usize,
        obj_id: ObjectId,
        old_order: Vec<FactId>,
    },
    /// Undo removal or replacement of a `FactProvenance` record.
    RestoreFactProvenance {
        id: FactId,
        prev: Option<FactProvenance>,
    },
    /// Undo removal or replacement of a `TemporalMeta` record (Stage 9D).
    RestoreFactTemporal {
        id: FactId,
        prev: Option<TemporalMeta>,
    },
    /// Undo removal or replacement of a `FactConfidence` record (Stage 9D).
    RestoreFactConfidence {
        id: FactId,
        prev: Option<FactConfidence>,
    },
}

/// Append-only transaction undo journal supporting nested savepoints and rollback.
#[derive(Debug, Default, Clone)]
pub struct UndoLog {
    entries: Vec<UndoEntry>,
}

impl UndoLog {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn savepoint(&self) -> Savepoint {
        Savepoint(self.entries.len())
    }

    pub fn push(&mut self, entry: UndoEntry) {
        self.entries.push(entry);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn pop_since(&mut self, sp: Savepoint) -> Vec<UndoEntry> {
        if sp.0 >= self.entries.len() {
            return Vec::new();
        }
        let mut drained: Vec<UndoEntry> = self.entries.drain(sp.0..).collect();
        drained.reverse();
        drained
    }

    pub fn slice_since(&self, sp: Savepoint) -> &[UndoEntry] {
        if sp.0 >= self.entries.len() {
            &[]
        } else {
            &self.entries[sp.0..]
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
