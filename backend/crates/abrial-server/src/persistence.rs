use abrial_core::json::{
    dialog4_state_to_json, json_opt_str, json_str, parse_dialog4_state_json,
    parse_trust_store_json, trust_store_to_json,
};
use abrial_core::{
    parse_json, sha256_hex, AbrialError, AbrialResult, Dialog4State, JsonValue, TrustStore,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of immutable revision `.ab` snapshots retained per workspace.
pub const MAX_SAVED_REVISIONS: usize = 100;
/// Number of recent journal entries retained after compaction.
pub const MAX_JOURNAL_ENTRIES: usize = 500;
/// Threshold above which `journal.jsonl` is atomically compacted down to `MAX_JOURNAL_ENTRIES`.
pub const JOURNAL_COMPACT_THRESHOLD: usize = 1000;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Current UTC Unix timestamp in seconds.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Persisted workspace metadata stored inside `<data_dir>/workspaces.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceMeta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub preset: String,
    pub strict_v16: bool,
    pub revision: u64,
    pub updated_at: u64,
    /// Pilot Stage 0: rules-enforced policy (missing in older manifests = `false`).
    pub rules_enforced: bool,
}

/// Single append-only cryptographic audit entry stored in `<data_dir>/<kb_id>/journal.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub seq: u64,
    pub revision: u64,
    pub timestamp: u64,
    pub op: String,
    pub summary: String,
    pub steps: usize,
    pub events_count: usize,
    pub ddl_hash: String,
    pub prev_hash: String,
    pub entry_hash: String,
    pub actor_id: Option<String>,
    pub actor_kind: Option<String>,
    pub public_key_hex: Option<String>,
    pub signature_hex: Option<String>,
    /// Pilot Stage 0: actor name of the authenticated API key behind this entry (hash-covered when present).
    pub auth_actor: Option<String>,
    /// Pilot Stage 0: RBAC role of that API key (hash-covered when present).
    pub auth_role: Option<String>,
}

impl JournalEntry {
    #[allow(clippy::too_many_arguments)]
    pub fn signed(
        seq: u64,
        revision: u64,
        timestamp: u64,
        op: impl Into<String>,
        summary: impl Into<String>,
        steps: usize,
        events_count: usize,
        ddl: &str,
        prev_hash: &str,
    ) -> Self {
        let mut entry = Self {
            seq,
            revision,
            timestamp,
            op: op.into(),
            summary: summary.into(),
            steps,
            events_count,
            ddl_hash: sha256_hex(ddl.as_bytes()),
            prev_hash: prev_hash.to_string(),
            entry_hash: String::new(),
            actor_id: None,
            actor_kind: None,
            public_key_hex: None,
            signature_hex: None,
            auth_actor: None,
            auth_role: None,
        };
        entry.entry_hash = entry.compute_entry_hash();
        entry
    }

    /// Pilot Stage 0: records the authenticated caller (API key actor + role) and re-computes
    /// `entry_hash`, so the attribution is covered by the hash chain. Entries without it hash
    /// exactly as before. `actor_id` / `actor_kind` are filled for display when still empty
    /// (trust mutations later overwrite them with the signing actor).
    pub fn with_auth_actor(mut self, actor: &str, role: &str) -> Self {
        self.auth_actor = Some(actor.to_string());
        self.auth_role = Some(role.to_string());
        if self.actor_id.is_none() {
            self.actor_id = Some(actor.to_string());
        }
        if self.actor_kind.is_none() {
            self.actor_kind = Some(format!("api_key:{role}"));
        }
        self.entry_hash = self.compute_entry_hash();
        self
    }

    pub fn with_actor(
        mut self,
        actor_id: Option<String>,
        actor_kind: Option<String>,
        public_key_hex: Option<String>,
        signature_hex: Option<String>,
    ) -> Self {
        self.actor_id = actor_id;
        self.actor_kind = actor_kind;
        self.public_key_hex = public_key_hex;
        self.signature_hex = signature_hex;
        self
    }

    pub fn compute_entry_hash(&self) -> String {
        let mut payload = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            self.seq,
            self.revision,
            self.timestamp,
            self.op,
            self.summary,
            self.ddl_hash,
            self.prev_hash
        );
        // Pilot Stage 0: authenticated attribution joins the hash only when present, so all
        // earlier entries (and trust entries whose `actor_id` is set after hashing) verify as before.
        if self.auth_actor.is_some() || self.auth_role.is_some() {
            payload.push_str(&format!(
                "|auth_actor={}|auth_role={}",
                self.auth_actor.as_deref().unwrap_or(""),
                self.auth_role.as_deref().unwrap_or("")
            ));
        }
        sha256_hex(payload.as_bytes())
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"seq\":{},\"revision\":{},\"timestamp\":{},\"op\":{},\"summary\":{},\"steps\":{},\"events_count\":{},\"ddl_hash\":{},\"prev_hash\":{},\"entry_hash\":{},\"actor_id\":{},\"actor_kind\":{},\"public_key_hex\":{},\"signature_hex\":{},\"auth_actor\":{},\"auth_role\":{}}}",
            self.seq,
            self.revision,
            self.timestamp,
            json_str(&self.op),
            json_str(&self.summary),
            self.steps,
            self.events_count,
            json_str(&self.ddl_hash),
            json_str(&self.prev_hash),
            json_str(&self.entry_hash),
            json_opt_str(self.actor_id.as_deref()),
            json_opt_str(self.actor_kind.as_deref()),
            json_opt_str(self.public_key_hex.as_deref()),
            json_opt_str(self.signature_hex.as_deref()),
            json_opt_str(self.auth_actor.as_deref()),
            json_opt_str(self.auth_role.as_deref())
        )
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        Some(Self {
            seq: v.get("seq")?.as_f64()? as u64,
            revision: v.get("revision")?.as_f64()? as u64,
            timestamp: v.get("timestamp")?.as_f64()? as u64,
            op: v.get("op")?.as_str()?.to_string(),
            summary: v.get("summary")?.as_str()?.to_string(),
            steps: v.get("steps").and_then(|x| x.as_f64()).unwrap_or(0.0) as usize,
            events_count: v
                .get("events_count")
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0) as usize,
            ddl_hash: v
                .get("ddl_hash")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            prev_hash: v
                .get("prev_hash")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            entry_hash: v
                .get("entry_hash")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            actor_id: v.get("actor_id").and_then(|x| x.as_str()).map(String::from),
            actor_kind: v
                .get("actor_kind")
                .and_then(|x| x.as_str())
                .map(String::from),
            public_key_hex: v
                .get("public_key_hex")
                .and_then(|x| x.as_str())
                .map(String::from),
            signature_hex: v
                .get("signature_hex")
                .and_then(|x| x.as_str())
                .map(String::from),
            auth_actor: v
                .get("auth_actor")
                .and_then(|x| x.as_str())
                .map(String::from),
            auth_role: v
                .get("auth_role")
                .and_then(|x| x.as_str())
                .map(String::from),
        })
    }
}

/// Result of cryptographic SHA-256 hash-chain verification over a workspace journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainVerification {
    pub valid: bool,
    pub checked_entries: usize,
    pub legacy_entries: usize,
    pub head_hash: Option<String>,
    pub broken_at_seq: Option<u64>,
    pub reason: Option<String>,
}

impl ChainVerification {
    pub fn to_json(&self) -> String {
        let broken = self
            .broken_at_seq
            .map(|s| s.to_string())
            .unwrap_or_else(|| "null".to_string());
        format!(
            "{{\"valid\":{},\"checked_entries\":{},\"legacy_entries\":{},\"head_hash\":{},\"broken_at_seq\":{},\"reason\":{}}}",
            self.valid,
            self.checked_entries,
            self.legacy_entries,
            json_opt_str(self.head_hash.as_deref()),
            broken,
            json_opt_str(self.reason.as_deref())
        )
    }
}

/// Verifies integrity and hash-chain linkage of `entries` (backward-compatible with pre-9B legacy entries).
pub fn verify_journal_chain(entries: &[JournalEntry]) -> ChainVerification {
    let mut checked = 0usize;
    let mut legacy = 0usize;
    let mut prev_seen: Option<String> = None;

    for e in entries {
        if e.entry_hash.is_empty() {
            if prev_seen.is_some() {
                return ChainVerification {
                    valid: false,
                    checked_entries: checked,
                    legacy_entries: legacy,
                    head_hash: prev_seen,
                    broken_at_seq: Some(e.seq),
                    reason: Some(format!(
                        "unsigned legacy entry seq={} appeared after signed entries",
                        e.seq
                    )),
                };
            }
            legacy += 1;
            continue;
        }
        let expected = e.compute_entry_hash();
        if e.entry_hash != expected {
            return ChainVerification {
                valid: false,
                checked_entries: checked,
                legacy_entries: legacy,
                head_hash: prev_seen,
                broken_at_seq: Some(e.seq),
                reason: Some(format!("entry_hash mismatch at seq={}", e.seq)),
            };
        }
        if let Some(ref prev) = prev_seen {
            if &e.prev_hash != prev {
                return ChainVerification {
                    valid: false,
                    checked_entries: checked,
                    legacy_entries: legacy,
                    head_hash: prev_seen,
                    broken_at_seq: Some(e.seq),
                    reason: Some(format!("prev_hash linkage broken at seq={}", e.seq)),
                };
            }
        }
        prev_seen = Some(e.entry_hash.clone());
        checked += 1;
    }

    ChainVerification {
        valid: true,
        checked_entries: checked,
        legacy_entries: legacy,
        head_hash: prev_seen,
        broken_at_seq: None,
        reason: None,
    }
}

/// Persisted metadata for one branch stored inside `<data_dir>/<kb_id>/branches.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedBranchMeta {
    pub name: String,
    pub parent_branch: Option<String>,
    pub base_revision: u64,
    pub head_revision: u64,
    pub updated_at: u64,
}

/// Persisted branch table for one workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedBranchesFile {
    pub active_branch: String,
    pub branches: Vec<PersistedBranchMeta>,
}

/// Validates a branch name against path traversal and unsafe characters.
pub fn validate_branch_name(name: &str) -> AbrialResult<()> {
    if name.is_empty() || name.len() > 64 {
        return Err(AbrialError::Schema(
            "branch name must be 1..=64 characters".to_string(),
        ));
    }
    if name == "." || name == ".." || name.contains("..") {
        return Err(AbrialError::Schema(format!("invalid branch name '{name}'")));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(AbrialError::Schema(format!(
            "invalid branch name '{name}' (allowed: ASCII letters, digits, '-', '_', '.')"
        )));
    }
    Ok(())
}

/// Zero-dependency atomic file-system persistence store for Abrial workspaces.
///
/// Layout under `root`:
/// - `workspaces.json`          (atomically replaced registry of all workspaces)
/// - `<kb_id>/snapshot.ab`      (atomically replaced canonical `.AB` DDL snapshot)
/// - `<kb_id>/journal.jsonl`    (append-only committed mutation audit log)
#[derive(Debug, Clone)]
pub struct DiskStore {
    root: PathBuf,
}

impl DiskStore {
    pub fn open(root: PathBuf) -> AbrialResult<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn has_manifest(&self) -> bool {
        self.manifest_path().is_file()
    }

    fn manifest_path(&self) -> PathBuf {
        self.root.join("workspaces.json")
    }

    fn safe_workspace_dir(&self, kb_id: &str) -> AbrialResult<PathBuf> {
        if kb_id.is_empty()
            || kb_id.contains('/')
            || kb_id.contains('\\')
            || kb_id.contains("..")
            || kb_id == "."
        {
            return Err(AbrialError::Schema(format!(
                "invalid workspace id '{kb_id}' for disk storage"
            )));
        }
        Ok(self.root.join(kb_id))
    }

    pub(crate) fn workspace_dir_checked(&self, kb_id: &str) -> AbrialResult<PathBuf> {
        self.safe_workspace_dir(kb_id)
    }

    pub(crate) fn atomic_write_workspace_file(
        &self,
        kb_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        atomic_write(&dir.join(filename), bytes)
    }

    pub fn load_manifest(&self) -> AbrialResult<Vec<WorkspaceMeta>> {
        let path = self.manifest_path();
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path)?;
        let parsed = parse_json(&raw)
            .map_err(|e| AbrialError::Schema(format!("corrupted workspaces.json: {e}")))?;
        let arr = parsed
            .get("workspaces")
            .and_then(|v| v.as_array())
            .ok_or_else(|| {
                AbrialError::Schema("workspaces.json missing 'workspaces' array".to_string())
            })?;

        let mut metas = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(id)
                .to_string();
            let description = item
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let preset = item
                .get("preset")
                .and_then(|v| v.as_str())
                .unwrap_or("empty")
                .to_string();
            let strict_v16 = item
                .get("strict_v16")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let revision = item.get("revision").and_then(|v| v.as_f64()).unwrap_or(1.0) as u64;
            let updated_at = item
                .get("updated_at")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as u64;
            let rules_enforced = item
                .get("rules_enforced")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            metas.push(WorkspaceMeta {
                id: id.to_string(),
                name,
                description,
                preset,
                strict_v16,
                revision,
                updated_at,
                rules_enforced,
            });
        }
        Ok(metas)
    }

    pub fn save_manifest(&self, metas: &[WorkspaceMeta]) -> AbrialResult<()> {
        let items: Vec<String> = metas
            .iter()
            .map(|m| {
                format!(
                    "    {{\"id\":{},\"name\":{},\"description\":{},\"preset\":{},\"strict_v16\":{},\"revision\":{},\"updated_at\":{},\"rules_enforced\":{}}}",
                    json_str(&m.id),
                    json_str(&m.name),
                    json_str(&m.description),
                    json_str(&m.preset),
                    m.strict_v16,
                    m.revision,
                    m.updated_at,
                    m.rules_enforced
                )
            })
            .collect();
        let json = format!(
            "{{\n  \"version\": 1,\n  \"workspaces\": [\n{}\n  ]\n}}\n",
            items.join(",\n")
        );
        atomic_write(&self.manifest_path(), json.as_bytes())
    }

    pub fn save_snapshot(&self, kb_id: &str, ddl: &str) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        atomic_write(&dir.join("snapshot.ab"), ddl.as_bytes())
    }

    pub fn load_snapshot(&self, kb_id: &str) -> AbrialResult<String> {
        let dir = self.safe_workspace_dir(kb_id)?;
        let path = dir.join("snapshot.ab");
        if !path.is_file() {
            return Ok(String::new());
        }
        Ok(fs::read_to_string(path)?)
    }

    pub fn save_revision_snapshot(&self, kb_id: &str, rev: u64, ddl: &str) -> AbrialResult<()> {
        let rev_dir = self.safe_workspace_dir(kb_id)?.join("revisions");
        fs::create_dir_all(&rev_dir)?;
        let path = rev_dir.join(format!("rev-{rev}.ab"));
        atomic_write(&path, ddl.as_bytes())?;

        // Prune oldest revision files if over MAX_SAVED_REVISIONS.
        let revs = self.list_revisions(kb_id)?;
        if revs.len() > MAX_SAVED_REVISIONS {
            for old_rev in &revs[..revs.len() - MAX_SAVED_REVISIONS] {
                let _ = fs::remove_file(rev_dir.join(format!("rev-{old_rev}.ab")));
            }
        }
        Ok(())
    }

    pub fn load_revision_snapshot(&self, kb_id: &str, rev: u64) -> AbrialResult<Option<String>> {
        let path = self
            .safe_workspace_dir(kb_id)?
            .join("revisions")
            .join(format!("rev-{rev}.ab"));
        if !path.is_file() {
            return Ok(None);
        }
        Ok(Some(fs::read_to_string(path)?))
    }

    pub fn list_revisions(&self, kb_id: &str) -> AbrialResult<Vec<u64>> {
        let rev_dir = self.safe_workspace_dir(kb_id)?.join("revisions");
        if !rev_dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut revs = Vec::new();
        for entry in fs::read_dir(rev_dir)? {
            let Ok(entry) = entry else { continue };
            let fname = entry.file_name();
            let Some(name) = fname.to_str() else { continue };
            if let Some(num_str) = name
                .strip_prefix("rev-")
                .and_then(|s| s.strip_suffix(".ab"))
            {
                if let Ok(r) = num_str.parse::<u64>() {
                    revs.push(r);
                }
            }
        }
        revs.sort_unstable();
        Ok(revs)
    }

    pub fn append_journal(&self, kb_id: &str, entry: &JournalEntry) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        let path = dir.join("journal.jsonl");
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(file, "{}", entry.to_json())?;
        file.sync_data()?;
        Ok(())
    }

    /// Atomically rewrites `journal.jsonl` to retain only the most recent `MAX_JOURNAL_ENTRIES`.
    pub fn compact_journal(&self, kb_id: &str, entries: &[JournalEntry]) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        let start = entries.len().saturating_sub(MAX_JOURNAL_ENTRIES);
        let mut buf = String::new();
        for e in &entries[start..] {
            buf.push_str(&e.to_json());
            buf.push('\n');
        }
        atomic_write(&dir.join("journal.jsonl"), buf.as_bytes())
    }

    pub fn read_journal(&self, kb_id: &str) -> AbrialResult<Vec<JournalEntry>> {
        let dir = self.safe_workspace_dir(kb_id)?;
        let path = dir.join("journal.jsonl");
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(path)?;
        let mut entries = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = parse_json(trimmed) {
                if let Some(entry) = JournalEntry::from_json(&val) {
                    entries.push(entry);
                }
            }
        }
        Ok(entries)
    }

    pub fn save_branches_meta(
        &self,
        kb_id: &str,
        meta: &PersistedBranchesFile,
    ) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        let items: Vec<String> = meta
            .branches
            .iter()
            .map(|b| {
                format!(
                    "    {{\"name\":{},\"parent_branch\":{},\"base_revision\":{},\"head_revision\":{},\"updated_at\":{}}}",
                    json_str(&b.name),
                    json_opt_str(b.parent_branch.as_deref()),
                    b.base_revision,
                    b.head_revision,
                    b.updated_at
                )
            })
            .collect();
        let json = format!(
            "{{\n  \"version\": 1,\n  \"active_branch\": {},\n  \"branches\": [\n{}\n  ]\n}}\n",
            json_str(&meta.active_branch),
            items.join(",\n")
        );
        atomic_write(&dir.join("branches.json"), json.as_bytes())
    }

    pub fn load_branches_meta(&self, kb_id: &str) -> AbrialResult<Option<PersistedBranchesFile>> {
        let path = self.safe_workspace_dir(kb_id)?.join("branches.json");
        if !path.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)?;
        let parsed = parse_json(&raw)
            .map_err(|e| AbrialError::Schema(format!("corrupted branches.json: {e}")))?;
        let active_branch = parsed
            .get("active_branch")
            .and_then(|v| v.as_str())
            .unwrap_or("main")
            .to_string();
        let mut branches = Vec::new();
        if let Some(arr) = parsed.get("branches").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                if validate_branch_name(name).is_err() {
                    continue;
                }
                let parent_branch = item
                    .get("parent_branch")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let base_revision = item
                    .get("base_revision")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0) as u64;
                let head_revision = item
                    .get("head_revision")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(base_revision as f64) as u64;
                let updated_at = item
                    .get("updated_at")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as u64;
                branches.push(PersistedBranchMeta {
                    name: name.to_string(),
                    parent_branch,
                    base_revision,
                    head_revision,
                    updated_at,
                });
            }
        }
        Ok(Some(PersistedBranchesFile {
            active_branch,
            branches,
        }))
    }

    pub fn save_branch_snapshot(&self, kb_id: &str, branch: &str, ddl: &str) -> AbrialResult<()> {
        validate_branch_name(branch)?;
        let dir = self.safe_workspace_dir(kb_id)?.join("branches");
        fs::create_dir_all(&dir)?;
        atomic_write(&dir.join(format!("{branch}.ab")), ddl.as_bytes())
    }

    pub fn save_branch_base(&self, kb_id: &str, branch: &str, ddl: &str) -> AbrialResult<()> {
        validate_branch_name(branch)?;
        let dir = self.safe_workspace_dir(kb_id)?.join("branches");
        fs::create_dir_all(&dir)?;
        atomic_write(&dir.join(format!("{branch}.base.ab")), ddl.as_bytes())
    }

    pub fn load_branch_snapshot(&self, kb_id: &str, branch: &str) -> AbrialResult<Option<String>> {
        validate_branch_name(branch)?;
        let path = self
            .safe_workspace_dir(kb_id)?
            .join("branches")
            .join(format!("{branch}.ab"));
        if !path.is_file() {
            return Ok(None);
        }
        Ok(Some(fs::read_to_string(path)?))
    }

    pub fn load_branch_base(&self, kb_id: &str, branch: &str) -> AbrialResult<Option<String>> {
        validate_branch_name(branch)?;
        let path = self
            .safe_workspace_dir(kb_id)?
            .join("branches")
            .join(format!("{branch}.base.ab"));
        if !path.is_file() {
            return Ok(None);
        }
        Ok(Some(fs::read_to_string(path)?))
    }

    pub fn delete_branch_files(&self, kb_id: &str, branch: &str) -> AbrialResult<()> {
        validate_branch_name(branch)?;
        let dir = self.safe_workspace_dir(kb_id)?.join("branches");
        let _ = fs::remove_file(dir.join(format!("{branch}.ab")));
        let _ = fs::remove_file(dir.join(format!("{branch}.base.ab")));
        Ok(())
    }

    pub fn save_trust(&self, kb_id: &str, trust: &TrustStore) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        let json = trust_store_to_json(trust);
        atomic_write(&dir.join("trust.json"), json.as_bytes())
    }

    pub fn load_trust(&self, kb_id: &str) -> AbrialResult<Option<TrustStore>> {
        let path = self.safe_workspace_dir(kb_id)?.join("trust.json");
        if !path.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)?;
        let parsed = parse_json(&raw)
            .map_err(|e| AbrialError::Schema(format!("corrupted trust.json: {e}")))?;
        let store = parse_trust_store_json(&parsed)
            .map_err(|e| AbrialError::Schema(format!("invalid trust.json schema: {e}")))?;
        Ok(Some(store))
    }

    pub fn save_dialog4(&self, kb_id: &str, state: &Dialog4State) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        fs::create_dir_all(&dir)?;
        let json = dialog4_state_to_json(state);
        atomic_write(&dir.join("dialog4.json"), json.as_bytes())
    }

    pub fn load_dialog4(&self, kb_id: &str) -> AbrialResult<Option<Dialog4State>> {
        let path = self.safe_workspace_dir(kb_id)?.join("dialog4.json");
        if !path.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)?;
        let parsed = parse_json(&raw)
            .map_err(|e| AbrialError::Schema(format!("corrupted dialog4.json: {e}")))?;
        let st = parse_dialog4_state_json(&parsed)
            .map_err(|e| AbrialError::Schema(format!("invalid dialog4.json schema: {e}")))?;
        Ok(Some(st))
    }

    pub fn delete_workspace(&self, kb_id: &str) -> AbrialResult<()> {
        let dir = self.safe_workspace_dir(kb_id)?;
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}

fn atomic_write(target: &Path, bytes: &[u8]) -> AbrialResult<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.tmp.{pid}.{seq}",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("abrial")
    );
    let tmp_path = target.with_file_name(tmp_name);
    let write_res: std::io::Result<()> = (|| {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}
