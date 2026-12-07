//! Stage 18 REST handlers: Google A2UI 1.0 (`application/a2ui+json`) Multi-Catalog Surface Generator,
//! Security Guard (`allowedCallers` / `requiresUserActivation` / `INVALID_FUNCTION_CALL`), and Bidirectional RPC.
//!
//! Routes:
//! - `GET  /api/v1/a2ui/catalogs`       (Viewer — list registered A2UI 1.0 catalogs: `a2ui.basic` + `abrial.semantic`)
//! - `POST /api/v1/a2ui/validate`       (Viewer — validate any A2UI 1.0 message stream under caller guard)
//! - `POST /api/v1/kb/{id}/a2ui/surface` (Viewer — compile live KB into signed multi-catalog A2UI 1.0 surface)
//! - `POST /api/v1/kb/{id}/a2ui/rpc`     (Editor — execute bidirectional `callAgentFunction` / `callRendererFunction`)

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::{
    a2ui_catalogs_to_json, a2ui_surface_bundle_to_json, a2ui_validation_report_to_json,
    builtin_a2ui_catalogs, validate_a2ui_stream, A2uiCallerKind, Ed25519Keypair, JsonValue,
    A2UI_MIME_TYPE, A2UI_PROTOCOL_VERSION,
};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `GET /api/v1/a2ui/catalogs`
pub(crate) fn handle_a2ui_catalogs() -> HttpResponse {
    let catalogs = builtin_a2ui_catalogs();
    HttpResponse::ok_json(a2ui_catalogs_to_json(&catalogs))
        .with_header("X-A2UI-Protocol-Version", A2UI_PROTOCOL_VERSION)
}

/// `POST /api/v1/a2ui/validate`
pub(crate) fn handle_a2ui_validate(req: &HttpRequest) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let caller_raw = body
        .get("caller")
        .and_then(JsonValue::as_str)
        .unwrap_or("agent");
    let Some(caller) = A2uiCallerKind::parse(caller_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_CALLER",
            &format!("Invalid caller '{caller_raw}' (expected: agent, renderer)"),
        );
    };
    let target = body.get("messages").unwrap_or(&body);
    let report = validate_a2ui_stream(target, caller);
    HttpResponse::ok_json(a2ui_validation_report_to_json(&report))
        .with_header("X-A2UI-Protocol-Version", A2UI_PROTOCOL_VERSION)
}

/// `POST /api/v1/kb/{id}/a2ui/surface`
pub(crate) fn handle_a2ui_surface(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let (preset, class_name, signer_id, seed_hex) = if req.body.is_empty() {
        ("overview".to_string(), None, None, None)
    } else {
        let body = match parse_json_body(req) {
            Ok(b) => b,
            Err(resp) => return resp,
        };
        let preset = body
            .get("preset")
            .and_then(JsonValue::as_str)
            .unwrap_or("overview")
            .to_string();
        let class_name = body
            .get("class_name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let signer_id = body
            .get("signer_id")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let seed_hex = if let Some(s) = body
            .get("signing_seed_hex")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(s.to_string())
        } else if let Some(pass) = body
            .get("signing_passphrase")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let sid = signer_id.as_deref().unwrap_or("abrial_kernel");
            Some(Ed25519Keypair::from_passphrase(sid, pass).seed_hex())
        } else {
            None
        };
        (preset, class_name, signer_id, seed_hex)
    };

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    let bundle = match ws.network.generate_a2ui_surface(
        &preset,
        id,
        class_name.as_deref(),
        signer_id,
        seed_hex.as_deref(),
    ) {
        Ok(b) => b,
        Err(e) => return map_abrial_error(e),
    };

    let wants_a2ui_mime = req.query.get("mime").map(String::as_str) == Some("a2ui")
        || req
            .headers
            .get("accept")
            .is_some_and(|a| a.contains(A2UI_MIME_TYPE));

    let mut resp = if wants_a2ui_mime {
        let mut r = HttpResponse::ok_json(bundle.messages_json);
        r.content_type = "application/a2ui+json; charset=utf-8";
        r
    } else {
        HttpResponse::ok_json(a2ui_surface_bundle_to_json(&bundle))
    };
    resp = resp
        .with_header("X-A2UI-Protocol-Version", A2UI_PROTOCOL_VERSION)
        .with_header("X-A2UI-Mime-Type", A2UI_MIME_TYPE)
        .with_revision_etag(ws.revision);
    resp
}

/// `POST /api/v1/kb/{id}/a2ui/rpc`
pub(crate) fn handle_a2ui_rpc(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let caller_raw = body
        .get("caller")
        .and_then(JsonValue::as_str)
        .unwrap_or_else(|| {
            if body.get("callRendererFunction").is_some() {
                "agent"
            } else {
                "renderer"
            }
        });
    let Some(caller) = A2uiCallerKind::parse(caller_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_CALLER",
            &format!("Invalid caller '{caller_raw}' (expected: renderer, agent)"),
        );
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (current_rev, mut staged) = match mgr.workspaces.get(id) {
        Some(ws) => (ws.revision, ws.network.clone()),
        None => return kb_not_found(id),
    };

    let rpc_res = staged.dispatch_a2ui_rpc(id, current_rev, caller, &body, now_unix_secs());

    if !rpc_res.ok && rpc_res.error_code.as_deref() == Some("INVALID_FUNCTION_CALL") {
        return HttpResponse::json(
            403,
            "Forbidden",
            format!(
                "{{\"revision\":{current_rev},\"ok\":false,\"error_code\":\"INVALID_FUNCTION_CALL\",\"envelope\":{}}}",
                rpc_res.response_envelope_json
            ),
        )
        .with_header("X-A2UI-Protocol-Version", A2UI_PROTOCOL_VERSION)
        .with_revision_etag(current_rev);
    }

    if !rpc_res.mutated {
        return HttpResponse::ok_json(format!(
            "{{\"revision\":{current_rev},\"ok\":{},\"mutated\":false,\"envelope\":{}}}",
            rpc_res.ok, rpc_res.response_envelope_json
        ))
        .with_header("X-A2UI-Protocol-Version", A2UI_PROTOCOL_VERSION)
        .with_revision_etag(current_rev);
    }

    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let summary = rpc_res
        .audit_summary
        .unwrap_or_else(|| "A2UI 1.0 bidirectional RPC mutation".to_string());
    let rev = match mgr.commit_staged_mutation(id, staged, "a2ui_rpc", summary, 1, 0) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{rev},\"ok\":true,\"mutated\":true,\"envelope\":{}}}",
        rpc_res.response_envelope_json
    ))
    .with_header("X-A2UI-Protocol-Version", A2UI_PROTOCOL_VERSION)
    .with_revision_etag(rev)
}
