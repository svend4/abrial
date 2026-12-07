//! Stage 14C REST handlers: Real Document Ingestion (`.md`, `.txt`, `.csv`, `.json`)
//! with deterministic `SourceAnchor`s + `Anchor Impact` drift detection, and Portable
//! Ed25519-Signed Domain Cartridge Packs (`abrial-cartridge-v1`).
//!
//! Routes:
//! - `POST /api/v1/kb/{id}/ingest/document`
//! - `GET  /api/v1/cartridges/catalog`
//! - `POST /api/v1/cartridges/verify`
//! - `POST /api/v1/kb/{id}/cartridges/export`
//! - `POST /api/v1/kb/{id}/cartridges/install`

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::{dialog4_state_to_json, json_opt_str, json_str};
use abrial_core::{
    builtin_cartridge_catalog, cartridge_install_report_to_json, document_ingest_report_to_json,
    DocumentFormat, DocumentIngestRequest, DomainCartridgePack, Ed25519Keypair, IngestMode,
    JsonValue,
};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `POST /api/v1/kb/{id}/ingest/document`
pub(crate) fn handle_ingest_document(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(content) = body
        .get("content")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.trim().is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_CONTENT",
            "Field 'content' is required and cannot be empty",
        );
    };
    let filename = body
        .get("filename")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("document.md")
        .to_string();
    let format_raw = body
        .get("format")
        .and_then(JsonValue::as_str)
        .unwrap_or("auto");
    let Some(format) = DocumentFormat::parse(format_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_FORMAT",
            &format!("Unsupported document format '{format_raw}' (expected auto|md|txt|csv|json)"),
        );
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
        .unwrap_or("doc_ingestor")
        .to_string();
    let check_anchor_impact = body
        .get("check_anchor_impact")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let max_candidates = body
        .get("max_candidates")
        .and_then(JsonValue::as_u64)
        .unwrap_or(40)
        .clamp(1, 200) as usize;

    let ingest_req = DocumentIngestRequest {
        filename,
        format,
        content: content.to_string(),
        version,
        mode,
        actor_id,
        check_anchor_impact,
        timestamp: now_unix_secs(),
        max_candidates,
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

    let report = match staged.ingest_document(&ingest_req) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let dialog4_json = dialog4_state_to_json(staged.dialog4());
    let summary = format!(
        "Ingested {} ({}, {}): {} section(s), {} candidate(s), {} drifted anchor(s)",
        report.filename,
        report.detected_format.as_str(),
        report.mode.as_str(),
        report.sections.len(),
        report.candidates.len(),
        report.changed_anchors.len()
    );
    let added = report.asserted_facts_count + report.planted_l2_cell_ids.len();
    let rev = match mgr.commit_staged_mutation(id, staged, "ingest_document", summary, added, 0) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"report\":{},\"dialog4\":{}}}",
        rev,
        document_ingest_report_to_json(&report),
        dialog4_json
    ))
    .with_revision_etag(rev)
}

/// `GET /api/v1/cartridges/catalog`
pub(crate) fn handle_cartridge_catalog() -> HttpResponse {
    let catalog = builtin_cartridge_catalog();
    let items: Vec<String> = catalog.iter().map(DomainCartridgePack::to_json).collect();
    HttpResponse::ok_json(format!(
        "{{\"count\":{},\"cartridges\":[{}]}}",
        items.len(),
        items.join(",")
    ))
}

/// `POST /api/v1/cartridges/verify`
pub(crate) fn handle_verify_cartridge(req: &HttpRequest) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let pack_val = body.get("pack").unwrap_or(&body);
    match DomainCartridgePack::parse_and_verify(pack_val) {
        Ok(pack) => HttpResponse::ok_json(format!(
            "{{\"valid\":true,\"cartridge_id\":{},\"name\":{},\"version\":{},\"domain\":{},\"pack_sha256\":{},\"ed25519_verified\":{},\"signer_id\":{},\"signer_pubkey_hex\":{}}}",
            json_str(&pack.cartridge_id),
            json_str(&pack.name),
            json_str(&pack.version),
            json_str(&pack.domain),
            json_str(&pack.pack_sha256),
            pack.signature_hex.is_some(),
            json_opt_str(pack.signer_id.as_deref()),
            json_opt_str(pack.signer_pubkey_hex.as_deref())
        )),
        Err(msg) => {
            HttpResponse::error_json(400, "Bad Request", "CARTRIDGE_INTEGRITY_FAILED", &msg)
        }
    }
}

/// `POST /api/v1/kb/{id}/cartridges/export`
pub(crate) fn handle_export_cartridge(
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

    let cartridge_id = body
        .get("cartridge_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&ws.id);
    let name = body
        .get("name")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&ws.name);
    let version = body
        .get("version")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("1.0.0");
    let domain = body
        .get("domain")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("custom");
    let description = body
        .get("description")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&ws.description);
    let author = body
        .get("author")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("abrial_workspace_author");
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
                    let who = signer_id.as_deref().unwrap_or("cartridge_author");
                    Ed25519Keypair::from_passphrase(who, pass).seed_hex()
                })
        });

    let pack = match DomainCartridgePack::export_from_network(
        &ws.network,
        cartridge_id,
        name,
        version,
        domain,
        description,
        author,
        now_unix_secs(),
        signer_id,
        signing_seed_hex.as_deref(),
    ) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(pack.to_json()).with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/cartridges/install`
pub(crate) fn handle_install_cartridge(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let run_rules = body
        .get("run_rules")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let dry_run = body
        .get("dry_run")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let pack = if let Some(pack_val) = body.get("pack") {
        match DomainCartridgePack::parse_and_verify(pack_val) {
            Ok(p) => p,
            Err(msg) => {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "CARTRIDGE_INTEGRITY_FAILED",
                    &msg,
                );
            }
        }
    } else if let Some(cid) = body
        .get("cartridge_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match builtin_cartridge_catalog()
            .into_iter()
            .find(|p| p.cartridge_id == cid)
        {
            Some(p) => p,
            None => {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "CARTRIDGE_NOT_FOUND",
                    &format!("Built-in cartridge '{cid}' not found in catalog"),
                );
            }
        }
    } else if body.get("format").is_some() {
        match DomainCartridgePack::parse_and_verify(&body) {
            Ok(p) => p,
            Err(msg) => {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "CARTRIDGE_INTEGRITY_FAILED",
                    &msg,
                );
            }
        }
    } else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_CARTRIDGE",
            "Provide either 'cartridge_id' (from catalog) or a signed 'pack' JSON object",
        );
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    // Pilot Stage 0: no rule bypass in a rules-enforced workspace (installing a cartridge also adds
    // rules, which the central policy leaves to an Admin).
    if let Some(resp) = crate::router::reject_rule_bypass(&mgr, id, run_rules) {
        return resp;
    }
    let (current_rev, mut staged) = match mgr.workspaces.get(id) {
        Some(ws) => (ws.revision, ws.network.clone()),
        None => return kb_not_found(id),
    };
    if !dry_run {
        if let Some(conflict) = check_if_match(req, current_rev) {
            return conflict;
        }
    }

    let report = match staged.install_cartridge_pack(&pack, run_rules) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    if dry_run {
        return HttpResponse::ok_json(format!(
            "{{\"revision\":{},\"dry_run\":true,\"report\":{}}}",
            current_rev,
            cartridge_install_report_to_json(&report)
        ))
        .with_revision_etag(current_rev);
    }

    let summary = format!(
        "Installed cartridge '{}' v{} ({} classes, {} links, {} facts, tests {}/{})",
        report.cartridge_id,
        report.version,
        report.classes_loaded,
        report.links_loaded,
        report.facts_loaded,
        report.tests.passed,
        report.tests.total
    );
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "install_cartridge",
        summary,
        report.facts_loaded,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"dry_run\":false,\"report\":{}}}",
        rev,
        cartridge_install_report_to_json(&report)
    ))
    .with_revision_etag(rev)
}
