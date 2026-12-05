//! Stage 14B: Scalable Crash-Safe SHA-256 Write-Ahead Log (WAL), `StorageBackend` trait,
//! automated Checkpointing, Crash Recovery, and Tamper-Evident `abrial-backup-v1` archives.
//!
//! Layout per workspace under `<data_dir>/<kb_id>/`:
//! - `wal.jsonl`        — append-only fsync'd SHA-256 hash-chained WAL frames (`LSN`, `revision`, `ddl`, `frame_sha256`)
//! - `checkpoint.json`  — atomic checkpoint header (`last_checkpoint_lsn`, `last_checkpoint_rev`, `snapshot_sha256`)
//! - `snapshot.ab`      — canonical `.AB` DDL materialized at checkpoint / commit

use crate::persistence::{now_unix_secs, DiskStore, JournalEntry, WorkspaceMeta};
use abrial_core::json::{
    dialog4_state_to_json, json_opt_str, json_str, parse_dialog4_state_json,
    parse_trust_store_json, trust_store_to_json,
};
use abrial_core::{
    parse_json, sha256_hex, verify_signature_hex, AbrialError, AbrialResult, Dialog4State,
    Ed25519Keypair, JsonValue, TrustStore,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// Genesis anchor for the SHA-256 WAL frame hash chain.
pub const WAL_GENESIS_HASH: &str = "WAL_GENESIS_V1";
/// Automatically trigger a clean WAL checkpoint after this many uncompacted WAL frames.
pub const WAL_AUTO_CHECKPOINT_FRAMES: usize = 25;

/// Single crash-safe Write-Ahead Log frame with full SHA-256 hash-chain protection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalFrame {
    pub lsn: u64,
    pub revision: u64,
    pub timestamp: u64,
    pub op: String,
    pub summary: String,
    pub ddl: String,
    pub prev_frame_hash: String,
    pub frame_sha256: String,
}

impl WalFrame {
    pub fn build(
        lsn: u64,
        revision: u64,
        timestamp: u64,
        op: impl Into<String>,
        summary: impl Into<String>,
        ddl: impl Into<String>,
        prev_frame_hash: impl Into<String>,
    ) -> Self {
        let mut frame = Self {
            lsn,
            revision,
            timestamp,
            op: op.into(),
            summary: summary.into(),
            ddl: ddl.into(),
            prev_frame_hash: prev_frame_hash.into(),
            frame_sha256: String::new(),
        };
        frame.frame_sha256 = frame.compute_hash();
        frame
    }

    pub fn compute_hash(&self) -> String {
        let ddl_hash = sha256_hex(self.ddl.as_bytes());
        let payload = format!(
            "wal_v1|{}|{}|{}|{}|{}|{}|{}",
            self.lsn,
            self.revision,
            self.timestamp,
            self.op,
            self.summary,
            ddl_hash,
            self.prev_frame_hash
        );
        sha256_hex(payload.as_bytes())
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"lsn\":{},\"revision\":{},\"timestamp\":{},\"op\":{},\"summary\":{},\"ddl\":{},\"prev_frame_hash\":{},\"frame_sha256\":{}}}",
            self.lsn,
            self.revision,
            self.timestamp,
            json_str(&self.op),
            json_str(&self.summary),
            json_str(&self.ddl),
            json_str(&self.prev_frame_hash),
            json_str(&self.frame_sha256)
        )
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        Some(Self {
            lsn: v.get("lsn")?.as_u64()?,
            revision: v.get("revision")?.as_u64()?,
            timestamp: v.get("timestamp")?.as_u64()?,
            op: v.get("op")?.as_str()?.to_string(),
            summary: v.get("summary")?.as_str()?.to_string(),
            ddl: v.get("ddl")?.as_str()?.to_string(),
            prev_frame_hash: v.get("prev_frame_hash")?.as_str()?.to_string(),
            frame_sha256: v.get("frame_sha256")?.as_str()?.to_string(),
        })
    }
}

/// Persisted checkpoint metadata stored atomically in `<kb_id>/checkpoint.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointMeta {
    pub last_checkpoint_lsn: u64,
    pub last_checkpoint_rev: u64,
    pub last_checkpoint_ts: u64,
    pub head_frame_hash: String,
    pub snapshot_sha256: String,
}

impl CheckpointMeta {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"version\":1,\"last_checkpoint_lsn\":{},\"last_checkpoint_rev\":{},\"last_checkpoint_ts\":{},\"head_frame_hash\":{},\"snapshot_sha256\":{}}}",
            self.last_checkpoint_lsn,
            self.last_checkpoint_rev,
            self.last_checkpoint_ts,
            json_str(&self.head_frame_hash),
            json_str(&self.snapshot_sha256)
        )
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        Some(Self {
            last_checkpoint_lsn: v.get("last_checkpoint_lsn")?.as_u64()?,
            last_checkpoint_rev: v.get("last_checkpoint_rev")?.as_u64()?,
            last_checkpoint_ts: v.get("last_checkpoint_ts")?.as_u64()?,
            head_frame_hash: v
                .get("head_frame_hash")
                .and_then(JsonValue::as_str)
                .unwrap_or(WAL_GENESIS_HASH)
                .to_string(),
            snapshot_sha256: v
                .get("snapshot_sha256")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
        })
    }
}

/// Outcome of scanning and cryptographically verifying a workspace's WAL file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalScanResult {
    pub valid_frames: Vec<WalFrame>,
    pub chain_valid: bool,
    pub corrupt_frames: usize,
    pub torn_tail_bytes: usize,
    pub head_hash: String,
}

/// Live storage & WAL health telemetry exposed via `GET /api/v1/kb/{id}/storage/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageStatusReport {
    pub workspace_id: String,
    pub backend: String,
    pub persistent: bool,
    pub revision: u64,
    pub wal_frames: usize,
    pub wal_bytes: u64,
    pub last_lsn: u64,
    pub last_checkpoint_lsn: u64,
    pub last_checkpoint_rev: u64,
    pub last_checkpoint_ts: u64,
    pub chain_valid: bool,
    pub corrupt_frames: usize,
    pub torn_tail_bytes: usize,
    pub total_revisions_saved: usize,
    pub snapshot_sha256: String,
    pub storage_bytes: u64,
}

impl StorageStatusReport {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"workspace_id\":{},\"backend\":{},\"persistent\":{},\"revision\":{},\"wal_frames\":{},\"wal_bytes\":{},\"last_lsn\":{},\"last_checkpoint_lsn\":{},\"last_checkpoint_rev\":{},\"last_checkpoint_ts\":{},\"chain_valid\":{},\"corrupt_frames\":{},\"torn_tail_bytes\":{},\"total_revisions_saved\":{},\"snapshot_sha256\":{},\"storage_bytes\":{}}}",
            json_str(&self.workspace_id),
            json_str(&self.backend),
            self.persistent,
            self.revision,
            self.wal_frames,
            self.wal_bytes,
            self.last_lsn,
            self.last_checkpoint_lsn,
            self.last_checkpoint_rev,
            self.last_checkpoint_ts,
            self.chain_valid,
            self.corrupt_frames,
            self.torn_tail_bytes,
            self.total_revisions_saved,
            json_str(&self.snapshot_sha256),
            self.storage_bytes
        )
    }
}

/// Abstract storage backend trait so WAL disk store, SQLite, or PostgreSQL adapters share one contract.
pub trait StorageBackend: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn append_wal(
        &self,
        kb_id: &str,
        revision: u64,
        op: &str,
        summary: &str,
        ddl: &str,
    ) -> AbrialResult<WalFrame>;
    fn scan_wal(&self, kb_id: &str) -> AbrialResult<WalScanResult>;
    fn checkpoint(&self, kb_id: &str, revision: u64, ddl: &str) -> AbrialResult<CheckpointMeta>;
    fn load_checkpoint(&self, kb_id: &str) -> AbrialResult<Option<CheckpointMeta>>;
}

fn dir_size_bytes(path: &PathBuf) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

impl StorageBackend for DiskStore {
    fn backend_name(&self) -> &'static str {
        "wal_disk"
    }

    fn append_wal(
        &self,
        kb_id: &str,
        revision: u64,
        op: &str,
        summary: &str,
        ddl: &str,
    ) -> AbrialResult<WalFrame> {
        let dir = self.workspace_dir_checked(kb_id)?;
        fs::create_dir_all(&dir)?;
        let scan = self.scan_wal(kb_id)?;
        let ckpt = self.load_checkpoint(kb_id)?;
        let next_lsn = scan
            .valid_frames
            .last()
            .map(|f| f.lsn + 1)
            .or_else(|| ckpt.as_ref().map(|c| c.last_checkpoint_lsn + 1))
            .unwrap_or(1);
        let prev_hash = scan
            .valid_frames
            .last()
            .map(|f| f.frame_sha256.clone())
            .or_else(|| ckpt.as_ref().map(|c| c.head_frame_hash.clone()))
            .unwrap_or_else(|| WAL_GENESIS_HASH.to_string());

        let frame = WalFrame::build(
            next_lsn,
            revision,
            now_unix_secs(),
            op,
            summary,
            ddl,
            prev_hash,
        );
        let wal_path = dir.join("wal.jsonl");
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&wal_path)?;
        writeln!(file, "{}", frame.to_json())?;
        file.sync_data()?;

        // Auto-checkpoint when WAL grows beyond WAL_AUTO_CHECKPOINT_FRAMES.
        if scan.valid_frames.len() + 1 >= WAL_AUTO_CHECKPOINT_FRAMES {
            let _ = self.checkpoint(kb_id, revision, ddl);
        }
        Ok(frame)
    }

    fn scan_wal(&self, kb_id: &str) -> AbrialResult<WalScanResult> {
        let dir = self.workspace_dir_checked(kb_id)?;
        let ckpt = self.load_checkpoint(kb_id)?;
        let anchor_hash = ckpt
            .as_ref()
            .map(|c| c.head_frame_hash.clone())
            .unwrap_or_else(|| WAL_GENESIS_HASH.to_string());
        let wal_path = dir.join("wal.jsonl");
        if !wal_path.is_file() {
            return Ok(WalScanResult {
                valid_frames: Vec::new(),
                chain_valid: true,
                corrupt_frames: 0,
                torn_tail_bytes: 0,
                head_hash: anchor_hash,
            });
        }
        let raw = fs::read_to_string(&wal_path)?;
        let lines: Vec<&str> = raw.lines().collect();
        let mut valid_frames = Vec::new();
        let mut expected_prev = anchor_hash.clone();
        let mut chain_valid = true;
        let mut corrupt_frames = 0usize;
        let mut torn_tail_bytes = 0usize;

        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let is_last = idx + 1 == lines.len();
            let parsed = match parse_json(trimmed)
                .ok()
                .and_then(|v| WalFrame::from_json(&v))
            {
                Some(f) => f,
                None => {
                    // A truncated final line represents an incomplete write during power loss (torn tail).
                    if is_last {
                        torn_tail_bytes += line.len();
                    } else {
                        corrupt_frames += 1;
                        chain_valid = false;
                    }
                    continue;
                }
            };
            let recomputed = parsed.compute_hash();
            if parsed.frame_sha256 != recomputed {
                corrupt_frames += 1;
                chain_valid = false;
                continue;
            }
            // Allow genesis or checkpoint anchor match on first frame, and strict linkage thereafter.
            if valid_frames.is_empty() {
                if parsed.prev_frame_hash != expected_prev
                    && parsed.prev_frame_hash != WAL_GENESIS_HASH
                {
                    corrupt_frames += 1;
                    chain_valid = false;
                    continue;
                }
            } else if parsed.prev_frame_hash != expected_prev {
                corrupt_frames += 1;
                chain_valid = false;
                continue;
            }
            expected_prev = parsed.frame_sha256.clone();
            valid_frames.push(parsed);
        }

        let head_hash = valid_frames
            .last()
            .map(|f| f.frame_sha256.clone())
            .unwrap_or(anchor_hash);
        Ok(WalScanResult {
            valid_frames,
            chain_valid,
            corrupt_frames,
            torn_tail_bytes,
            head_hash,
        })
    }

    fn checkpoint(&self, kb_id: &str, revision: u64, ddl: &str) -> AbrialResult<CheckpointMeta> {
        let dir = self.workspace_dir_checked(kb_id)?;
        fs::create_dir_all(&dir)?;
        let scan = self.scan_wal(kb_id)?;
        let prev_ckpt = self.load_checkpoint(kb_id)?;
        let last_lsn = scan
            .valid_frames
            .last()
            .map(|f| f.lsn)
            .or_else(|| prev_ckpt.as_ref().map(|c| c.last_checkpoint_lsn))
            .unwrap_or(0);
        let head_hash = scan.head_hash;

        // 1. Atomically persist canonical snapshot.ab first.
        self.save_snapshot(kb_id, ddl)?;
        // 2. Atomically persist checkpoint.json header.
        let meta = CheckpointMeta {
            last_checkpoint_lsn: last_lsn,
            last_checkpoint_rev: revision,
            last_checkpoint_ts: now_unix_secs(),
            head_frame_hash: head_hash,
            snapshot_sha256: sha256_hex(ddl.as_bytes()),
        };
        self.atomic_write_workspace_file(kb_id, "checkpoint.json", meta.to_json().as_bytes())?;
        // 3. Compact wal.jsonl to empty (all prior frames are now durably checkpointed).
        self.atomic_write_workspace_file(kb_id, "wal.jsonl", b"")?;
        Ok(meta)
    }

    fn load_checkpoint(&self, kb_id: &str) -> AbrialResult<Option<CheckpointMeta>> {
        let path = self.workspace_dir_checked(kb_id)?.join("checkpoint.json");
        if !path.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)?;
        let parsed = parse_json(&raw)
            .map_err(|e| AbrialError::Schema(format!("corrupted checkpoint.json: {e}")))?;
        Ok(CheckpointMeta::from_json(&parsed))
    }
}

impl DiskStore {
    /// Returns full live WAL + checkpoint + disk-usage telemetry for `kb_id`.
    pub fn storage_status(
        &self,
        kb_id: &str,
        revision: u64,
        live_ddl: &str,
    ) -> AbrialResult<StorageStatusReport> {
        let dir = self.workspace_dir_checked(kb_id)?;
        let scan = self.scan_wal(kb_id)?;
        let ckpt = self.load_checkpoint(kb_id)?;
        let wal_bytes = fs::metadata(dir.join("wal.jsonl"))
            .map(|m| m.len())
            .unwrap_or(0);
        let total_revisions_saved = self.list_revisions(kb_id).map(|v| v.len()).unwrap_or(0);
        let last_lsn = scan
            .valid_frames
            .last()
            .map(|f| f.lsn)
            .or_else(|| ckpt.as_ref().map(|c| c.last_checkpoint_lsn))
            .unwrap_or(0);
        Ok(StorageStatusReport {
            workspace_id: kb_id.to_string(),
            backend: self.backend_name().to_string(),
            persistent: true,
            revision,
            wal_frames: scan.valid_frames.len(),
            wal_bytes,
            last_lsn,
            last_checkpoint_lsn: ckpt.as_ref().map(|c| c.last_checkpoint_lsn).unwrap_or(0),
            last_checkpoint_rev: ckpt.as_ref().map(|c| c.last_checkpoint_rev).unwrap_or(0),
            last_checkpoint_ts: ckpt.as_ref().map(|c| c.last_checkpoint_ts).unwrap_or(0),
            chain_valid: scan.chain_valid,
            corrupt_frames: scan.corrupt_frames,
            torn_tail_bytes: scan.torn_tail_bytes,
            total_revisions_saved,
            snapshot_sha256: sha256_hex(live_ddl.as_bytes()),
            storage_bytes: dir_size_bytes(&dir),
        })
    }

    /// Returns the newest valid WAL frame whose revision exceeds `loaded_rev` (for crash recovery).
    pub fn latest_wal_recovery_frame(
        &self,
        kb_id: &str,
        loaded_rev: u64,
    ) -> AbrialResult<Option<WalFrame>> {
        let scan = self.scan_wal(kb_id)?;
        Ok(scan
            .valid_frames
            .into_iter()
            .rev()
            .find(|f| f.revision > loaded_rev))
    }
}

// =============================================================================
// Cryptographically Signed & Tamper-Evident Backup Bundle (`abrial-backup-v1`)
// =============================================================================

/// Complete portable backup bundle of an Abrial workspace with SHA-256 & optional Ed25519 signature.
#[derive(Debug, Clone)]
pub struct WorkspaceBackupBundle {
    pub workspace_id: String,
    pub workspace_name: String,
    pub preset: String,
    pub strict_v16: bool,
    pub revision: u64,
    pub exported_at: u64,
    pub canonical_ddl: String,
    pub trust: TrustStore,
    pub dialog4: Dialog4State,
    pub journal: Vec<JournalEntry>,
    pub bundle_sha256: String,
    pub signer_id: Option<String>,
    pub signer_pubkey_hex: Option<String>,
    pub signature_hex: Option<String>,
}

fn compute_backup_bundle_sha256(
    workspace_id: &str,
    revision: u64,
    canonical_ddl: &str,
    trust: &TrustStore,
    dialog4: &Dialog4State,
    journal: &[JournalEntry],
) -> String {
    let journal_hashes: Vec<&str> = journal.iter().map(|j| j.entry_hash.as_str()).collect();
    let payload = format!(
        "abrial-backup-v1|{}|{}|{}|{}|{}|{}",
        workspace_id,
        revision,
        sha256_hex(canonical_ddl.as_bytes()),
        sha256_hex(trust_store_to_json(trust).as_bytes()),
        sha256_hex(dialog4_state_to_json(dialog4).as_bytes()),
        sha256_hex(journal_hashes.join(",").as_bytes())
    );
    sha256_hex(payload.as_bytes())
}

impl WorkspaceBackupBundle {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        meta: &WorkspaceMeta,
        canonical_ddl: String,
        trust: TrustStore,
        dialog4: Dialog4State,
        journal: Vec<JournalEntry>,
        signer_id: Option<String>,
        signing_seed_hex: Option<&str>,
    ) -> AbrialResult<Self> {
        let bundle_sha256 = compute_backup_bundle_sha256(
            &meta.id,
            meta.revision,
            &canonical_ddl,
            &trust,
            &dialog4,
            &journal,
        );
        let (sid, pk, sig) = if let Some(seed_hex) = signing_seed_hex {
            let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                AbrialError::TrustViolation {
                    code: "INVALID_SIGNING_SEED".to_string(),
                    message: format!("Invalid Ed25519 seed for backup bundle: {e}"),
                }
            })?;
            let sig_hex = kp.sign_hex(bundle_sha256.as_bytes());
            (
                Some(signer_id.unwrap_or_else(|| "backup_operator".to_string())),
                Some(kp.public_key_hex()),
                Some(sig_hex),
            )
        } else {
            (None, None, None)
        };
        Ok(Self {
            workspace_id: meta.id.clone(),
            workspace_name: meta.name.clone(),
            preset: meta.preset.clone(),
            strict_v16: meta.strict_v16,
            revision: meta.revision,
            exported_at: now_unix_secs(),
            canonical_ddl,
            trust,
            dialog4,
            journal,
            bundle_sha256,
            signer_id: sid,
            signer_pubkey_hex: pk,
            signature_hex: sig,
        })
    }

    pub fn to_json(&self) -> String {
        let j_items: Vec<String> = self.journal.iter().map(JournalEntry::to_json).collect();
        format!(
            "{{\"format\":\"abrial-backup-v1\",\"workspace_id\":{},\"workspace_name\":{},\"preset\":{},\"strict_v16\":{},\"revision\":{},\"exported_at\":{},\"bundle_sha256\":{},\"signer_id\":{},\"signer_pubkey_hex\":{},\"signature_hex\":{},\"canonical_ddl\":{},\"trust\":{},\"dialog4\":{},\"journal\":[{}]}}",
            json_str(&self.workspace_id),
            json_str(&self.workspace_name),
            json_str(&self.preset),
            self.strict_v16,
            self.revision,
            self.exported_at,
            json_str(&self.bundle_sha256),
            json_opt_str(self.signer_id.as_deref()),
            json_opt_str(self.signer_pubkey_hex.as_deref()),
            json_opt_str(self.signature_hex.as_deref()),
            json_str(&self.canonical_ddl),
            trust_store_to_json(&self.trust),
            dialog4_state_to_json(&self.dialog4),
            j_items.join(",")
        )
    }

    /// Parses and cryptographically verifies SHA-256 integrity + optional Ed25519 signature.
    pub fn parse_and_verify(v: &JsonValue) -> Result<Self, String> {
        let fmt = v
            .get("format")
            .and_then(JsonValue::as_str)
            .ok_or("Backup missing 'format'")?;
        if fmt != "abrial-backup-v1" {
            return Err(format!(
                "Unsupported backup format '{fmt}' (expected 'abrial-backup-v1')"
            ));
        }
        let workspace_id = v
            .get("workspace_id")
            .and_then(JsonValue::as_str)
            .ok_or("Backup missing 'workspace_id'")?
            .to_string();
        let workspace_name = v
            .get("workspace_name")
            .and_then(JsonValue::as_str)
            .unwrap_or(&workspace_id)
            .to_string();
        let preset = v
            .get("preset")
            .and_then(JsonValue::as_str)
            .unwrap_or("empty")
            .to_string();
        let strict_v16 = v
            .get("strict_v16")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let revision = v.get("revision").and_then(JsonValue::as_u64).unwrap_or(1);
        let exported_at = v
            .get("exported_at")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let canonical_ddl = v
            .get("canonical_ddl")
            .and_then(JsonValue::as_str)
            .ok_or("Backup missing 'canonical_ddl'")?
            .to_string();
        let trust = match v.get("trust") {
            Some(tv) => parse_trust_store_json(tv)?,
            None => TrustStore::default(),
        };
        let dialog4 = match v.get("dialog4") {
            Some(dv) => parse_dialog4_state_json(dv)?,
            None => Dialog4State::default(),
        };
        let mut journal = Vec::new();
        if let Some(arr) = v.get("journal").and_then(JsonValue::as_array) {
            for item in arr {
                if let Some(entry) = JournalEntry::from_json(item) {
                    journal.push(entry);
                }
            }
        }
        let claimed_sha = v
            .get("bundle_sha256")
            .and_then(JsonValue::as_str)
            .ok_or("Backup missing 'bundle_sha256'")?;
        let computed_sha = compute_backup_bundle_sha256(
            &workspace_id,
            revision,
            &canonical_ddl,
            &trust,
            &dialog4,
            &journal,
        );
        if claimed_sha != computed_sha {
            return Err(format!(
                "Backup SHA-256 integrity mismatch (tampered payload): expected {computed_sha}, got {claimed_sha}"
            ));
        }

        let signer_id = v
            .get("signer_id")
            .and_then(JsonValue::as_str)
            .map(String::from);
        let signer_pubkey_hex = v
            .get("signer_pubkey_hex")
            .and_then(JsonValue::as_str)
            .map(String::from);
        let signature_hex = v
            .get("signature_hex")
            .and_then(JsonValue::as_str)
            .map(String::from);

        if let Some(ref sig) = signature_hex {
            let pk = signer_pubkey_hex
                .as_deref()
                .ok_or("Backup has signature_hex but missing signer_pubkey_hex")?;
            verify_signature_hex(pk, computed_sha.as_bytes(), sig)
                .map_err(|e| format!("Backup Ed25519 signature verification failed: {e}"))?;
        }

        Ok(Self {
            workspace_id,
            workspace_name,
            preset,
            strict_v16,
            revision,
            exported_at,
            canonical_ddl,
            trust,
            dialog4,
            journal,
            bundle_sha256: computed_sha,
            signer_id,
            signer_pubkey_hex,
            signature_hex,
        })
    }
}
