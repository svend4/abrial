//! Stage 15 REST handlers: Two-Stage Code Reverse-Engineering
//! (`Scope-Grep [grep-ast]` -> `Structural Capture [ast-grep]` -> `Abrial Active KB`).
//!
//! Routes:
//! - `POST /api/v1/code/grep-scope`        (Viewer — stateless Stage 1)
//! - `POST /api/v1/code/structural-match`  (Viewer — stateless Stage 2)
//! - `POST /api/v1/kb/{id}/ingest/code`    (Editor — Stage 3 KB ingestion + WAL)

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{check_if_match, kb_not_found, map_abrial_error, parse_json_body, write_state};
use crate::state::WorkspaceManager;
use abrial_core::json::dialog4_state_to_json;
use abrial_core::{
    code_grep_scope, code_grep_scope_report_to_json, code_scan_ingest_report_to_json,
    code_structural_match, parse_code_files_json, structural_scan_report_to_json,
    CodeScanIngestRequest, IngestMode, JsonValue, StructuralMatchOptions,
};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `POST /api/v1/code/grep-scope`
pub(crate) fn handle_code_grep_scope(req: &HttpRequest) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(pattern) = body
        .get("pattern")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.trim().is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_PATTERN",
            "Field 'pattern' is required and cannot be empty",
        );
    };
    let Some(files_val) = body.get("files") else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FILES",
            "Field 'files' (array of {path, content, language?}) is required",
        );
    };
    let files = match parse_code_files_json(files_val) {
        Ok(f) => f,
        Err(msg) => {
            return HttpResponse::error_json(400, "Bad Request", "INVALID_FILES", &msg);
        }
    };
    let ignore_case = body
        .get("ignore_case")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let exclude_comments = body
        .get("exclude_comments")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    match code_grep_scope(&files, pattern, ignore_case, exclude_comments) {
        Ok(rep) => HttpResponse::ok_json(code_grep_scope_report_to_json(&rep)),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/code/structural-match`
pub(crate) fn handle_code_structural_match(req: &HttpRequest) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(files_val) = body.get("files") else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FILES",
            "Field 'files' (array of {path, content, language?}) is required",
        );
    };
    let files = match parse_code_files_json(files_val) {
        Ok(f) => f,
        Err(msg) => {
            return HttpResponse::error_json(400, "Bad Request", "INVALID_FILES", &msg);
        }
    };
    let opts = StructuralMatchOptions {
        custom_pattern: body
            .get("custom_pattern")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        inside_scope: body
            .get("inside_scope")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        service_name: body
            .get("service_name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
    };
    match code_structural_match(&files, &opts) {
        Ok(rep) => HttpResponse::ok_json(structural_scan_report_to_json(&rep)),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/ingest/code`
pub(crate) fn handle_ingest_code(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(files_val) = body.get("files") else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FILES",
            "Field 'files' (array of {path, content, language?}) is required",
        );
    };
    let files = match parse_code_files_json(files_val) {
        Ok(f) => f,
        Err(msg) => {
            return HttpResponse::error_json(400, "Bad Request", "INVALID_FILES", &msg);
        }
    };
    let mode_raw = body
        .get("mode")
        .and_then(JsonValue::as_str)
        .unwrap_or("draft_l2");
    let Some(mode) = IngestMode::parse(mode_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_INGEST_MODE",
            &format!("Unsupported ingest mode '{mode_raw}' (expected draft_l2|assert_direct)"),
        );
    };
    let version = body
        .get("version")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("v1")
        .to_string();
    let actor_id = body
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("code_scanner")
        .to_string();
    let check_anchor_impact = body
        .get("check_anchor_impact")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let service_name = body
        .get("service_name")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let custom_pattern = body
        .get("custom_pattern")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let inside_scope = body
        .get("inside_scope")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let ingest_req = CodeScanIngestRequest {
        files,
        service_name,
        version,
        mode,
        actor_id,
        check_anchor_impact,
        custom_pattern,
        inside_scope,
        timestamp: now_unix_secs(),
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (current_rev, mut staged) = match mgr.workspaces.get(id) {
        Some(ws) => (ws.revision, ws.network.clone()),
        None => return kb_not_found(id),
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let report = match staged.ingest_code_scan(&ingest_req) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let dialog4_json = dialog4_state_to_json(staged.dialog4());
    let summary = format!(
        "CodeScan ({}, {} files): confirmed {} matches (rejected {} FPs), {} drifted anchor(s)",
        report.mode.as_str(),
        report.scan.files_scanned,
        report.scan.stage2_confirmed_matches,
        report.scan.rejected_false_positives,
        report.changed_anchors.len()
    );
    let added = report.asserted_facts_count + report.planted_l2_cell_ids.len();
    let rev = match mgr.commit_staged_mutation(id, staged, "ingest_code", summary, added, 0) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"report\":{},\"dialog4\":{}}}",
        rev,
        code_scan_ingest_report_to_json(&report),
        dialog4_json
    ))
    .with_revision_etag(rev)
}
