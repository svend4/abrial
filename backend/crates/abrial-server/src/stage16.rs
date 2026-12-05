//! Stage 16 REST handlers: Executable 4-Stage Pipeline Macro Engine (`abrial-pipeline-v1`).
//!
//! Routes:
//! - `GET  /api/v1/pipelines/presets`        (Viewer — list 3 built-in demo pipelines)
//! - `POST /api/v1/kb/{id}/pipeline/run`     (Editor — run preset or custom `.pipeline.json`)

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{check_if_match, kb_not_found, map_abrial_error, parse_json_body, write_state};
use crate::state::WorkspaceManager;
use abrial_core::{parse_code_files_json, JsonValue};
use abrial_macro::{
    builtin_pipeline_presets, pipeline_run_report_to_json, run_pipeline, PipelineSpec,
};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `GET /api/v1/pipelines/presets`
pub(crate) fn handle_pipeline_presets() -> HttpResponse {
    let presets = builtin_pipeline_presets();
    let items: Vec<String> = presets.iter().map(PipelineSpec::to_json).collect();
    HttpResponse::ok_json(format!(
        "{{\"count\":{},\"pipelines\":[{}]}}",
        items.len(),
        items.join(",")
    ))
}

/// `POST /api/v1/kb/{id}/pipeline/run`
pub(crate) fn handle_run_pipeline(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let dry_run = body
        .get("dry_run")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let mut spec = if let Some(p_val) = body.get("pipeline") {
        match PipelineSpec::parse_json(p_val) {
            Ok(s) => s,
            Err(msg) => {
                return HttpResponse::error_json(400, "Bad Request", "INVALID_PIPELINE", &msg);
            }
        }
    } else if let Some(pid) = body
        .get("pipeline_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match builtin_pipeline_presets()
            .into_iter()
            .find(|p| p.pipeline_id == pid)
        {
            Some(s) => s,
            None => {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "PIPELINE_NOT_FOUND",
                    &format!("Built-in pipeline preset '{pid}' not found"),
                );
            }
        }
    } else if body.get("steps").is_some() {
        match PipelineSpec::parse_json(&body) {
            Ok(s) => s,
            Err(msg) => {
                return HttpResponse::error_json(400, "Bad Request", "INVALID_PIPELINE", &msg);
            }
        }
    } else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_PIPELINE",
            "Provide either 'pipeline_id' (preset) or a 'pipeline' (abrial-pipeline-v1) object",
        );
    };

    // Optional caller override of input files for running a preset on custom source code/docs
    if let Some(files_val) = body.get("files") {
        if files_val.as_array().is_some_and(|a| !a.is_empty()) {
            match parse_code_files_json(files_val) {
                Ok(override_files) => spec.files = override_files,
                Err(msg) => {
                    return HttpResponse::error_json(400, "Bad Request", "INVALID_FILES", &msg);
                }
            }
        }
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (current_rev, mut staged) = match mgr.workspaces.get(id) {
        Some(ws) => (ws.revision, ws.network.clone()),
        None => return kb_not_found(id),
    };
    if !dry_run {
        if let Some(conflict) = check_if_match(req, current_rev) {
            return conflict;
        }
    }

    let report = run_pipeline(&mut staged, &spec, dry_run, now_unix_secs());

    if dry_run || !report.mutated_kb {
        return HttpResponse::ok_json(format!(
            "{{\"revision\":{},\"dry_run\":{},\"report\":{}}}",
            current_rev,
            dry_run,
            pipeline_run_report_to_json(&report)
        ))
        .with_revision_etag(current_rev);
    }

    let summary = format!(
        "Pipeline '{}' executed ({} steps: {} ok, {} warn, {} err, sha256={}...)",
        report.pipeline_id,
        report.steps_total,
        report.steps_ok,
        report.steps_warn,
        report.steps_error,
        &report.report_sha256[..12.min(report.report_sha256.len())]
    );
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "pipeline_run",
        summary,
        report.steps_ok + report.steps_warn,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"dry_run\":false,\"report\":{}}}",
        rev,
        pipeline_run_report_to_json(&report)
    ))
    .with_revision_etag(rev)
}
