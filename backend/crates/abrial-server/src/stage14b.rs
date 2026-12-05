//! Stage 14B REST handlers: Crash-Safe WAL Telemetry, Checkpointing, SQLite/PostgreSQL SQL Export,
//! and Tamper-Evident `abrial-backup-v1` Backup / Restore.
//!
//! Routes:
//! - `GET  /api/v1/kb/{id}/storage/status`
//! - `POST /api/v1/kb/{id}/storage/checkpoint`
//! - `GET  /api/v1/kb/{id}/storage/export-sql`
//! - `POST /api/v1/kb/{id}/storage/backup`
//! - `POST /api/v1/kb/{id}/storage/restore-backup`

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use crate::wal_storage::WorkspaceBackupBundle;
use abrial_core::json::json_str;
use abrial_core::{
    export_ddl, export_network_sql, sql_export_report_to_json, Ed25519Keypair, JsonValue,
    SqlDialect,
};
use std::sync::{Arc, RwLock};

/// `GET /api/v1/kb/{id}/storage/status`
pub(crate) fn handle_storage_status(
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    match mgr.storage_status(id) {
        Ok(rep) => HttpResponse::ok_json(rep.to_json()).with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/storage/checkpoint`
pub(crate) fn handle_storage_checkpoint(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, ws.revision) {
        return conflict;
    }
    let ckpt = match mgr.checkpoint_workspace(id) {
        Ok(c) => c,
        Err(e) => return map_abrial_error(e),
    };
    let status = match mgr.storage_status(id) {
        Ok(s) => s,
        Err(e) => return map_abrial_error(e),
    };
    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"checkpoint\":{},\"status\":{}}}",
        ckpt.to_json(),
        status.to_json()
    ))
    .with_revision_etag(ws.revision)
}

/// `GET /api/v1/kb/{id}/storage/export-sql?dialect=sqlite|postgres&format=text|json`
pub(crate) fn handle_export_sql(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let dialect_raw = req
        .query
        .get("dialect")
        .map(String::as_str)
        .unwrap_or("sqlite");
    let Some(dialect) = SqlDialect::parse(dialect_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_SQL_DIALECT",
            &format!("Unsupported SQL dialect '{dialect_raw}' (expected 'sqlite' or 'postgres')"),
        );
    };
    let format = req
        .query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "text".to_string());

    let rep = export_network_sql(&ws.network, &ws.id, &ws.name, ws.revision, dialect);
    if format == "json" {
        HttpResponse::ok_json(sql_export_report_to_json(&rep)).with_revision_etag(ws.revision)
    } else {
        HttpResponse::text(200, "OK", rep.sql)
            .with_header(
                "Content-Disposition",
                format!(
                    "attachment; filename=\"{}-{}.sql\"",
                    ws.id,
                    dialect.as_str()
                ),
            )
            .with_revision_etag(ws.revision)
    }
}

/// `POST /api/v1/kb/{id}/storage/backup`
pub(crate) fn handle_create_backup(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = if req.body.is_empty() {
        JsonValue::Object(Default::default())
    } else {
        match parse_json_body(req) {
            Ok(b) => b,
            Err(resp) => return resp,
        }
    };
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    let signer_id = body
        .get("signer_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let signing_seed_hex = body
        .get("signing_seed_hex")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            body.get("signing_passphrase")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(|pass| {
                    let who = signer_id.as_deref().unwrap_or("backup_operator");
                    Ed25519Keypair::from_passphrase(who, pass).seed_hex()
                })
        });

    let bundle = match WorkspaceBackupBundle::create(
        &ws.meta(),
        export_ddl(&ws.network),
        ws.network.trust().clone(),
        ws.network.dialog4().clone(),
        ws.journal.clone(),
        signer_id,
        signing_seed_hex.as_deref(),
    ) {
        Ok(b) => b,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(bundle.to_json()).with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/storage/restore-backup`
pub(crate) fn handle_restore_backup(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let bundle_val = body.get("bundle").unwrap_or(&body);
    let bundle = match WorkspaceBackupBundle::parse_and_verify(bundle_val) {
        Ok(b) => b,
        Err(msg) => {
            return HttpResponse::error_json(400, "Bad Request", "BACKUP_INTEGRITY_FAILED", &msg);
        }
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(current_rev) = mgr.workspaces.get(id).map(|ws| ws.revision) else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let restored_sha = bundle.bundle_sha256.clone();
    let restored_signed = bundle.signature_hex.is_some();
    let rev = match mgr.restore_backup_bundle(id, bundle) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let status = match mgr.storage_status(id) {
        Ok(s) => s,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"verified_sha256\":{},\"ed25519_verified\":{},\"status\":{}}}",
        rev,
        json_str(&restored_sha),
        restored_signed,
        status.to_json()
    ))
    .with_revision_etag(rev)
}
