//! Stage 17 REST handlers: Formal Verification Kernel Audit (`Axiom Footprint` / `lake exe axioms`),
//! Independent Human Source Faithfulness & Discrepancy Notes, and Lean 4 (`.lean`) + `formalization.yaml` Export.
//!
//! Routes:
//! - `POST /api/v1/kb/{id}/formal/audit`        (Viewer — Dual-Axis Axiom Footprint & Source Faithfulness report)
//! - `POST /api/v1/kb/{id}/formal/faithfulness` (Editor — Record independent human alignment or discrepancy note; rolls back if author == auditor)
//! - `GET  /api/v1/kb/{id}/formal/export-lean4` (Viewer — Zero-sorry Lean 4 `.lean` + `formalization.yaml` export with optional Ed25519 signature)

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::json_str;
use abrial_core::{
    formal_audit_report_to_json, lean4_export_bundle_to_json, Ed25519Keypair,
    FaithfulnessReviewInput, FaithfulnessVerdict, JsonValue,
};
use std::sync::{Arc, RwLock};

/// `POST /api/v1/kb/{id}/formal/audit`
pub(crate) fn handle_formal_audit(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let (expr, open_scan) = if req.body.is_empty() {
        (None, true)
    } else {
        let body = match parse_json_body(req) {
            Ok(b) => b,
            Err(resp) => return resp,
        };
        let expr = body
            .get("expr")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let open_scan = body
            .get("open_scan")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true);
        (expr, open_scan)
    };

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws.network.audit_axiom_footprint(expr.as_deref(), open_scan) {
        Ok(report) => HttpResponse::ok_json(formal_audit_report_to_json(&report))
            .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/formal/faithfulness`
pub(crate) fn handle_record_faithfulness(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let claim_id = body
        .get("claim_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let source_file = body
        .get("source_file")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or("source.pdf")
        .to_string();
    let source_anchor = body
        .get("source_anchor")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or("sec-1")
        .to_string();
    let author_id = body
        .get("author_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let auditor_id = body
        .get("auditor_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let verdict_raw = body
        .get("verdict")
        .and_then(JsonValue::as_str)
        .unwrap_or("aligned_human_verified");
    let Some(verdict) = FaithfulnessVerdict::parse(verdict_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_VERDICT",
            &format!(
                "Invalid verdict '{verdict_raw}' (expected: aligned_human_verified, oversimplified, dropped_condition, specialized_case, diverged_from_source, unaligned)"
            ),
        );
    };
    let note = body
        .get("note")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();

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

    let input = FaithfulnessReviewInput {
        claim_id,
        source_file,
        source_anchor,
        author_id,
        auditor_id,
        verdict,
        note,
    };
    let entry = match staged.record_faithfulness_review(&input) {
        Ok(e) => e,
        Err(e) => return map_abrial_error(e),
    };
    let audit = match staged.audit_axiom_footprint(None, true) {
        Ok(a) => a,
        Err(e) => return map_abrial_error(e),
    };

    let summary = format!(
        "Recorded formal faithfulness review for '{}' ({}) by auditor '{}'",
        entry.claim_id,
        entry.verdict.as_str(),
        entry.auditor_id
    );
    let rev = match mgr.commit_staged_mutation(id, staged, "formal_faithfulness", summary, 1, 0) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    let entry_json = format!(
        "{{\"claim_id\":{},\"source_file\":{},\"source_anchor\":{},\"author_id\":{},\"auditor_id\":{},\"verdict\":{},\"note\":{},\"warning\":{}}}",
        json_str(&entry.claim_id),
        json_str(&entry.source_file),
        json_str(&entry.source_anchor),
        json_str(&entry.author_id),
        json_str(&entry.auditor_id),
        json_str(entry.verdict.as_str()),
        json_str(&entry.note),
        json_str(&entry.warning),
    );
    HttpResponse::created_json(format!(
        "{{\"revision\":{rev},\"entry\":{entry_json},\"audit\":{}}}",
        formal_audit_report_to_json(&audit)
    ))
    .with_revision_etag(rev)
}

/// `GET /api/v1/kb/{id}/formal/export-lean4?format=json|lean|yaml&signer_id=...&signing_passphrase=...`
pub(crate) fn handle_export_lean4(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let format = req
        .query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "json".to_string());
    let signer_id = req
        .query
        .get("signer_id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let seed_hex = if let Some(s) = req
        .query
        .get("signing_seed_hex")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        Some(s)
    } else if let Some(pass) = req
        .query
        .get("signing_passphrase")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        let sid = signer_id.as_deref().unwrap_or("formal_auditor");
        Some(Ed25519Keypair::from_passphrase(sid, &pass).seed_hex())
    } else {
        None
    };

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    let bundle =
        match ws
            .network
            .export_lean4_bundle(id, ws.revision, signer_id, seed_hex.as_deref())
        {
            Ok(b) => b,
            Err(e) => return map_abrial_error(e),
        };

    match format.as_str() {
        "lean" | "lean4" => HttpResponse::text(200, "OK", bundle.lean_code)
            .with_header(
                "Content-Disposition",
                &format!("attachment; filename=\"{}.lean\"", bundle.module_name),
            )
            .with_revision_etag(ws.revision),
        "yaml" | "yml" => HttpResponse::text(200, "OK", bundle.formalization_yaml)
            .with_header(
                "Content-Disposition",
                "attachment; filename=\"formalization.yaml\"",
            )
            .with_revision_etag(ws.revision),
        "json" => HttpResponse::ok_json(lean4_export_bundle_to_json(&bundle))
            .with_revision_etag(ws.revision),
        other => HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_FORMAT",
            &format!("Unsupported export format '{other}' (expected: json, lean, yaml)"),
        ),
    }
}
