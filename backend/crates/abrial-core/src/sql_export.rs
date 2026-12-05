//! Stage 14B: Zero-dependency deterministic SQLite WAL & PostgreSQL relational exporter.
//!
//! Projects a live Abrial `Network` (classes, n-ary links, objects, facts with temporal/confidence
//! metadata, rules, VR associations, Stage 11 Ed25519 TrustLedger, and Stage 12 Dialog4 L2 cells)
//! into a single idempotent, SQL-injection-safe transactional `.sql` script for either:
//! - **SQLite 3 (WAL mode)** (`PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;`)
//! - **PostgreSQL 14+** (`BEGIN; ... COMMIT;`)

use crate::ddl::export_ddl;
use crate::ids::LinkType;
use crate::json::json_str;
use crate::sha256::sha256_hex;
use crate::storage::Network;

/// Target SQL dialect for relational projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlDialect {
    Sqlite,
    Postgres,
}

impl SqlDialect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sqlite" | "sqlite3" | "sqlite-wal" => Some(Self::Sqlite),
            "postgres" | "postgresql" | "pg" => Some(Self::Postgres),
            _ => None,
        }
    }
}

/// Summary report returned alongside the generated SQL dump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlExportReport {
    pub dialect: SqlDialect,
    pub workspace_id: String,
    pub revision: u64,
    pub classes_rows: usize,
    pub links_rows: usize,
    pub objects_rows: usize,
    pub facts_rows: usize,
    pub rules_rows: usize,
    pub trust_events_rows: usize,
    pub dialog4_cells_rows: usize,
    pub sql_sha256: String,
    pub sql: String,
}

/// Escapes a string literal safely for standard SQL (`'` -> `''`, strips NUL bytes).
pub fn sql_quote(raw: &str) -> String {
    let cleaned = raw.replace('\0', "");
    format!("'{}'", cleaned.replace('\'', "''"))
}

fn sql_opt_quote(opt: Option<&str>) -> String {
    match opt {
        Some(s) => sql_quote(s),
        None => "NULL".to_string(),
    }
}

fn sql_opt_i64(opt: Option<i64>) -> String {
    match opt {
        Some(v) => v.to_string(),
        None => "NULL".to_string(),
    }
}

fn sql_opt_f64(opt: Option<f64>) -> String {
    match opt {
        Some(v) if v.is_finite() => format!("{v:.6}"),
        _ => "NULL".to_string(),
    }
}

/// Exports the live Abrial `Network` into a self-contained transactional SQL script
/// compatible with SQLite 3 (WAL mode) or PostgreSQL.
pub fn export_network_sql(
    net: &Network,
    workspace_id: &str,
    workspace_name: &str,
    revision: u64,
    dialect: SqlDialect,
) -> SqlExportReport {
    let canonical_ddl = export_ddl(net);
    let snapshot_sha256 = sha256_hex(canonical_ddl.as_bytes());
    let mut sql = String::with_capacity(8192);

    sql.push_str(&format!(
        "-- Abrial Semantic Active Database Relational Export (Stage 14B)\n\
         -- Dialect: {} | Workspace: {} | Revision: {} | Snapshot SHA-256: {}\n\n",
        dialect.as_str(),
        workspace_id,
        revision,
        snapshot_sha256
    ));

    match dialect {
        SqlDialect::Sqlite => {
            sql.push_str("PRAGMA journal_mode = WAL;\n");
            sql.push_str("PRAGMA synchronous = NORMAL;\n");
            sql.push_str("PRAGMA foreign_keys = ON;\n\n");
            sql.push_str("BEGIN TRANSACTION;\n\n");
        }
        SqlDialect::Postgres => {
            sql.push_str("BEGIN;\n\n");
        }
    }

    let bool_type = match dialect {
        SqlDialect::Sqlite => "INTEGER",
        SqlDialect::Postgres => "BOOLEAN",
    };
    let bool_val = |b: bool| -> &'static str {
        match dialect {
            SqlDialect::Sqlite => {
                if b {
                    "1"
                } else {
                    "0"
                }
            }
            SqlDialect::Postgres => {
                if b {
                    "TRUE"
                } else {
                    "FALSE"
                }
            }
        }
    };
    let json_type = match dialect {
        SqlDialect::Sqlite => "TEXT",
        SqlDialect::Postgres => "JSONB",
    };
    let json_cast = |raw_json: &str| -> String {
        match dialect {
            SqlDialect::Sqlite => sql_quote(raw_json),
            SqlDialect::Postgres => format!("{}::jsonb", sql_quote(raw_json)),
        }
    };

    // DDL schema (idempotent CREATE TABLE IF NOT EXISTS)
    sql.push_str(&format!(
        "CREATE TABLE IF NOT EXISTS abrial_workspaces (\n\
         \x20 id TEXT PRIMARY KEY,\n\
         \x20 name TEXT NOT NULL,\n\
         \x20 revision BIGINT NOT NULL,\n\
         \x20 strict_v16 {bool_type} NOT NULL,\n\
         \x20 snapshot_sha256 TEXT NOT NULL,\n\
         \x20 canonical_ddl TEXT NOT NULL\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_classes (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 name TEXT NOT NULL,\n\
         \x20 categ TEXT NOT NULL,\n\
         \x20 parents_json {json_type} NOT NULL,\n\
         \x20 genlk TEXT,\n\
         \x20 PRIMARY KEY (kb_id, name)\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_links (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 name TEXT NOT NULL,\n\
         \x20 ltype TEXT NOT NULL,\n\
         \x20 arity INTEGER NOT NULL,\n\
         \x20 aspects_json {json_type} NOT NULL,\n\
         \x20 PRIMARY KEY (kb_id, name)\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_objects (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 object_id BIGINT NOT NULL,\n\
         \x20 class_name TEXT NOT NULL,\n\
         \x20 name TEXT,\n\
         \x20 value_text TEXT,\n\
         \x20 PRIMARY KEY (kb_id, object_id)\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_facts (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 fact_id BIGINT NOT NULL,\n\
         \x20 link_name TEXT NOT NULL,\n\
         \x20 args_json {json_type} NOT NULL,\n\
         \x20 valid_from BIGINT,\n\
         \x20 valid_to BIGINT,\n\
         \x20 confidence DOUBLE PRECISION,\n\
         \x20 PRIMARY KEY (kb_id, fact_id)\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_rules (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 kind TEXT NOT NULL,\n\
         \x20 name TEXT NOT NULL,\n\
         \x20 priority INTEGER NOT NULL,\n\
         \x20 enabled {bool_type} NOT NULL,\n\
         \x20 canonical_ddl TEXT NOT NULL,\n\
         \x20 PRIMARY KEY (kb_id, kind, name)\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_trust_events (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 seq BIGINT NOT NULL,\n\
         \x20 timestamp BIGINT NOT NULL,\n\
         \x20 action TEXT NOT NULL,\n\
         \x20 actor_id TEXT NOT NULL,\n\
         \x20 actor_kind TEXT NOT NULL,\n\
         \x20 proposal_id TEXT,\n\
         \x20 summary TEXT NOT NULL,\n\
         \x20 prev_hash TEXT NOT NULL,\n\
         \x20 event_hash TEXT NOT NULL,\n\
         \x20 public_key_hex TEXT NOT NULL,\n\
         \x20 signature_hex TEXT NOT NULL,\n\
         \x20 PRIMARY KEY (kb_id, seq)\n\
         );\n\n\
         CREATE TABLE IF NOT EXISTS abrial_dialog4_cells (\n\
         \x20 kb_id TEXT NOT NULL REFERENCES abrial_workspaces(id) ON DELETE CASCADE,\n\
         \x20 cell_id TEXT NOT NULL,\n\
         \x20 row_label TEXT NOT NULL,\n\
         \x20 col_label TEXT NOT NULL,\n\
         \x20 title TEXT NOT NULL,\n\
         \x20 candidate_ddl TEXT NOT NULL,\n\
         \x20 author_id TEXT NOT NULL,\n\
         \x20 author_kind TEXT NOT NULL,\n\
         \x20 status TEXT NOT NULL,\n\
         \x20 score_10 DOUBLE PRECISION NOT NULL,\n\
         \x20 dry_run_ok {bool_type} NOT NULL,\n\
         \x20 PRIMARY KEY (kb_id, cell_id)\n\
         );\n\n\
         CREATE INDEX IF NOT EXISTS idx_abrial_facts_link ON abrial_facts(kb_id, link_name);\n\
         CREATE INDEX IF NOT EXISTS idx_abrial_objects_class ON abrial_objects(kb_id, class_name);\n\
         CREATE INDEX IF NOT EXISTS idx_abrial_trust_actor ON abrial_trust_events(kb_id, actor_id);\n\n"
    ));

    let ws_id_q = sql_quote(workspace_id);
    // Cleanly replace this workspace's rows in one atomic transaction.
    sql.push_str(&format!(
        "DELETE FROM abrial_workspaces WHERE id = {ws_id_q};\n\
         INSERT INTO abrial_workspaces (id, name, revision, strict_v16, snapshot_sha256, canonical_ddl)\n\
         VALUES ({ws_id_q}, {}, {revision}, {}, {}, {});\n\n",
        sql_quote(workspace_name),
        bool_val(net.config().strict_v16),
        sql_quote(&snapshot_sha256),
        sql_quote(&canonical_ddl)
    ));

    // 1. User classes
    let mut classes: Vec<_> = net.classes().filter(|c| !c.is_nucleo).collect();
    classes.sort_by(|a, b| a.name.cmp(&b.name));
    for c in &classes {
        let parents: Vec<String> = c
            .parents
            .iter()
            .filter_map(|pid| net.class_def(*pid).map(|p| json_str(&p.name)))
            .collect();
        let parents_json = format!("[{}]", parents.join(","));
        sql.push_str(&format!(
            "INSERT INTO abrial_classes (kb_id, name, categ, parents_json, genlk) VALUES ({ws_id_q}, {}, {}, {}, {});\n",
            sql_quote(&c.name),
            sql_quote(c.categ.as_str()),
            json_cast(&parents_json),
            sql_opt_quote(c.genlk_name.as_deref())
        ));
    }
    if !classes.is_empty() {
        sql.push('\n');
    }

    // 2. User links
    let mut links: Vec<_> = net
        .links()
        .filter(|l| !l.is_nucleo && l.ltype != LinkType::Event)
        .collect();
    links.sort_by(|a, b| a.name.cmp(&b.name));
    for l in &links {
        let asps: Vec<String> = l
            .aspects
            .iter()
            .map(|a| {
                format!(
                    "{{\"name\":{},\"form\":{}}}",
                    json_str(&a.name),
                    json_str(&a.form.format_ddl())
                )
            })
            .collect();
        let asps_json = format!("[{}]", asps.join(","));
        sql.push_str(&format!(
            "INSERT INTO abrial_links (kb_id, name, ltype, arity, aspects_json) VALUES ({ws_id_q}, {}, {}, {}, {});\n",
            sql_quote(&l.name),
            sql_quote(l.ltype.as_str()),
            l.arity(),
            json_cast(&asps_json)
        ));
    }
    if !links.is_empty() {
        sql.push('\n');
    }

    // 3. User objects
    let mut objects: Vec<_> = net
        .objects()
        .filter(|o| !net.is_meta_object(o.id))
        .collect();
    objects.sort_by_key(|o| o.id.get());
    for o in &objects {
        let cls_name = net
            .class_def(o.class_id)
            .map(|c| c.name.as_str())
            .unwrap_or("TOBJ");
        let val_str = o.value.as_ref().map(|v| format!("{v}"));
        sql.push_str(&format!(
            "INSERT INTO abrial_objects (kb_id, object_id, class_name, name, value_text) VALUES ({ws_id_q}, {}, {}, {}, {});\n",
            o.id.get(),
            sql_quote(cls_name),
            sql_opt_quote(o.name.as_deref()),
            sql_opt_quote(val_str.as_deref())
        ));
    }
    if !objects.is_empty() {
        sql.push('\n');
    }

    // 4. User facts
    let mut facts: Vec<_> = net
        .facts()
        .filter(|f| !f.is_nucleo && !f.is_event)
        .collect();
    facts.sort_by_key(|f| f.id.get());
    for f in &facts {
        let lname = net
            .link_def(f.link_id)
            .map(|l| l.name.as_str())
            .unwrap_or("UNKNOWN");
        let args_arr: Vec<String> = f
            .args
            .iter()
            .map(|oid| json_str(&net.display_object(*oid)))
            .collect();
        let args_json = format!("[{}]", args_arr.join(","));
        let tmeta = net.fact_temporal(f.id);
        let conf = net
            .fact_confidence(f.id)
            .map(|c| c.factors.composite_score());
        sql.push_str(&format!(
            "INSERT INTO abrial_facts (kb_id, fact_id, link_name, args_json, valid_from, valid_to, confidence) VALUES ({ws_id_q}, {}, {}, {}, {}, {}, {});\n",
            f.id.get(),
            sql_quote(lname),
            json_cast(&args_json),
            sql_opt_i64(tmeta.and_then(|t| t.valid_from)),
            sql_opt_i64(tmeta.and_then(|t| t.valid_to)),
            sql_opt_f64(conf)
        ));
    }
    if !facts.is_empty() {
        sql.push('\n');
    }

    // 5. Rules & VR clauses
    let dataflows = net.list_dataflow_graphs();
    for df in &dataflows {
        sql.push_str(&format!(
            "INSERT INTO abrial_rules (kb_id, kind, name, priority, enabled, canonical_ddl) VALUES ({ws_id_q}, {}, {}, {}, {}, {});\n",
            sql_quote(df.kind.as_str()),
            sql_quote(&df.name),
            df.priority,
            bool_val(df.enabled),
            sql_quote(&df.canonical_ddl)
        ));
    }
    if !dataflows.is_empty() {
        sql.push('\n');
    }

    // 6. Stage 11 Ed25519 TrustLedger events
    let trust_events = &net.trust().ledger;
    for ev in trust_events {
        sql.push_str(&format!(
            "INSERT INTO abrial_trust_events (kb_id, seq, timestamp, action, actor_id, actor_kind, proposal_id, summary, prev_hash, event_hash, public_key_hex, signature_hex) VALUES ({ws_id_q}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {});\n",
            ev.seq,
            ev.timestamp,
            sql_quote(&ev.action),
            sql_quote(&ev.actor_id),
            sql_quote(ev.actor_kind.as_str()),
            sql_opt_quote(ev.proposal_id.as_deref()),
            sql_quote(&ev.summary),
            sql_quote(&ev.prev_hash),
            sql_quote(&ev.event_hash),
            sql_quote(&ev.public_key_hex),
            sql_quote(&ev.signature_hex)
        ));
    }
    if !trust_events.is_empty() {
        sql.push('\n');
    }

    // 7. Stage 12 Dialog4 L2 Draft cells
    let d4_cells: Vec<_> = net.dialog4().cells.values().collect();
    for c in &d4_cells {
        sql.push_str(&format!(
            "INSERT INTO abrial_dialog4_cells (kb_id, cell_id, row_label, col_label, title, candidate_ddl, author_id, author_kind, status, score_10, dry_run_ok) VALUES ({ws_id_q}, {}, {}, {}, {}, {}, {}, {}, {}, {:.2}, {});\n",
            sql_quote(&c.cell_id),
            sql_quote(&c.row_label),
            sql_quote(&c.col_label),
            sql_quote(&c.title),
            sql_quote(&c.candidate_ddl),
            sql_quote(&c.author_id),
            sql_quote(c.author_kind.as_str()),
            sql_quote(c.status.as_str()),
            c.score_10,
            bool_val(c.dry_run_ok)
        ));
    }
    if !d4_cells.is_empty() {
        sql.push('\n');
    }

    sql.push_str("COMMIT;\n");
    let sql_sha256 = sha256_hex(sql.as_bytes());

    SqlExportReport {
        dialect,
        workspace_id: workspace_id.to_string(),
        revision,
        classes_rows: classes.len(),
        links_rows: links.len(),
        objects_rows: objects.len(),
        facts_rows: facts.len(),
        rules_rows: dataflows.len(),
        trust_events_rows: trust_events.len(),
        dialog4_cells_rows: d4_cells.len(),
        sql_sha256,
        sql,
    }
}

pub fn sql_export_report_to_json(r: &SqlExportReport) -> String {
    format!(
        "{{\"dialect\":{},\"workspace_id\":{},\"revision\":{},\"classes_rows\":{},\"links_rows\":{},\"objects_rows\":{},\"facts_rows\":{},\"rules_rows\":{},\"trust_events_rows\":{},\"dialog4_cells_rows\":{},\"sql_sha256\":{},\"sql\":{}}}",
        json_str(r.dialect.as_str()),
        json_str(&r.workspace_id),
        r.revision,
        r.classes_rows,
        r.links_rows,
        r.objects_rows,
        r.facts_rows,
        r.rules_rows,
        r.trust_events_rows,
        r.dialog4_cells_rows,
        json_str(&r.sql_sha256),
        json_str(&r.sql)
    )
}
