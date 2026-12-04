//! Stage 11 REST handlers: Cryptographic Trust Layer (`Ed25519` + `Human vs Machine` Governance)
//! and 5-Level Audience-Projected Provenance (`Executive -> Auditor`).
//!
//! Routes:
//! - `GET  /api/v1/kb/{id}/trust/actors`
//! - `POST /api/v1/kb/{id}/trust/actors`
//! - `POST /api/v1/kb/{id}/trust/actors/{actor_id}/revoke`
//! - `GET  /api/v1/kb/{id}/trust/proposals`
//! - `POST /api/v1/kb/{id}/trust/proposals`
//! - `POST /api/v1/kb/{id}/trust/proposals/{pid}/review`
//! - `POST /api/v1/kb/{id}/trust/proposals/{pid}/appeal`
//! - `POST /api/v1/kb/{id}/trust/proposals/{pid}/appeal/resolve`
//! - `GET  /api/v1/kb/{id}/trust/audit`
//! - `POST /api/v1/kb/{id}/trust/demo-seed`
//! - `POST /api/v1/kb/{id}/provenance/levels`

use crate::http::{HttpRequest, HttpResponse};
use crate::persistence::{now_unix_secs, verify_journal_chain};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::{
    actor_record_to_json, governance_proposal_to_json, json_opt_str, json_str,
    parse_source_anchor_json, provenance_levels_report_to_json, signed_trust_event_to_json,
    trust_verification_report_to_json,
};
use abrial_core::{
    ActorKind, AudienceLevel, AuditLedgerFilter, Ed25519Keypair, FactId, JsonValue, ProposalStatus,
    ProvenanceLevelsRequest, SigningProof, SourceAnchor, TrustRole,
};
use std::sync::{Arc, RwLock};

fn extract_signing_proof(actor_id: &str, body: &JsonValue) -> Result<SigningProof, HttpResponse> {
    if let Some(sig) = body
        .get("signature_hex")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(SigningProof::ExternalSignatureHex(sig.to_string()));
    }
    if let Some(seed) = body
        .get("signing_seed_hex")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(SigningProof::SeedHex(seed.to_string()));
    }
    if let Some(pass) = body
        .get("passphrase")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
    {
        let kp = Ed25519Keypair::from_passphrase(actor_id, pass);
        return Ok(SigningProof::SeedHex(kp.seed_hex()));
    }
    Err(HttpResponse::error_json(
        400,
        "Bad Request",
        "MISSING_SIGNING_PROOF",
        "Provide 'signature_hex' (external Ed25519 signature), 'signing_seed_hex', or 'passphrase'",
    ))
}

/// `GET /api/v1/kb/{id}/trust/actors`
pub(crate) fn handle_list_trust_actors(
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
    let items: Vec<String> = ws
        .network
        .trust()
        .actors
        .values()
        .map(actor_record_to_json)
        .collect();
    let verify = ws.network.verify_trust_ledger();
    HttpResponse::ok_json(format!(
        "{{\"actors\":[{}],\"count\":{},\"ledger_valid\":{},\"head_hash\":{}}}",
        items.join(","),
        items.len(),
        verify.valid,
        json_str(&verify.head_hash)
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/trust/actors`
pub(crate) fn handle_register_trust_actor(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(actor_id) = body
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_ACTOR_ID",
            "Field 'actor_id' is required",
        );
    };
    let display_name = body
        .get("display_name")
        .and_then(JsonValue::as_str)
        .unwrap_or(actor_id);
    let kind_raw = body
        .get("kind")
        .and_then(JsonValue::as_str)
        .unwrap_or("human");
    let Some(kind) = ActorKind::parse(kind_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_ACTOR_KIND",
            "Field 'kind' must be 'human' or 'machine'",
        );
    };
    let role_raw = body
        .get("role")
        .and_then(JsonValue::as_str)
        .unwrap_or("author");
    let Some(role) = TrustRole::parse(role_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_TRUST_ROLE",
            "Field 'role' must be 'reader', 'author', 'guardian', or 'steward'",
        );
    };

    // Determine Ed25519 keypair / public key.
    let mut generated_seed_hex: Option<String> = None;
    let (public_key_hex, self_proof): (String, Option<SigningProof>) = if let Some(pk) = body
        .get("public_key_hex")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let proof = body
            .get("signature_hex")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| SigningProof::ExternalSignatureHex(s.to_string()));
        (pk.to_string(), proof)
    } else if let Some(pass) = body
        .get("passphrase")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
    {
        let kp = Ed25519Keypair::from_passphrase(actor_id, pass);
        let seed = kp.seed_hex();
        let pk = kp.public_key_hex();
        generated_seed_hex = Some(seed.clone());
        (pk, Some(SigningProof::SeedHex(seed)))
    } else {
        let kp = Ed25519Keypair::generate();
        let seed = kp.seed_hex();
        let pk = kp.public_key_hex();
        generated_seed_hex = Some(seed.clone());
        (pk, Some(SigningProof::SeedHex(seed)))
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let actor = match staged.trust_register_actor(
        actor_id,
        display_name,
        kind,
        role,
        &public_key_hex,
        now,
        self_proof.as_ref(),
    ) {
        Ok(a) => a,
        Err(e) => return map_abrial_error(e),
    };
    let last_sig = staged
        .trust()
        .ledger
        .last()
        .filter(|e| e.action == "register_actor" && e.actor_id == actor.actor_id)
        .map(|e| e.signature_hex.clone());
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        "trust_register_actor",
        format!(
            "Register {} actor '{}' ({})",
            actor.kind.as_str(),
            actor.actor_id,
            actor.role.as_str()
        ),
        Some(actor.actor_id.clone()),
        Some(actor.kind.as_str().to_string()),
        Some(actor.public_key_hex.clone()),
        last_sig,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::json(
        201,
        "Created",
        format!(
            "{{\"revision\":{},\"actor\":{},\"generated_seed_hex\":{}}}",
            rev,
            actor_record_to_json(&actor),
            json_opt_str(generated_seed_hex.as_deref())
        ),
    )
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/trust/actors/{actor_id}/revoke`
pub(crate) fn handle_revoke_trust_actor(
    req: &HttpRequest,
    id: &str,
    target_actor_id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(revoked_by) = body
        .get("revoked_by")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_REVOKED_BY",
            "Field 'revoked_by' (Human Guardian or Steward actor_id) is required",
        );
    };
    let reason = body
        .get("reason")
        .and_then(JsonValue::as_str)
        .unwrap_or("Key revoked");
    let proof = match extract_signing_proof(revoked_by, &body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let updated = match staged.trust_revoke_actor(target_actor_id, revoked_by, reason, now, &proof)
    {
        Ok(a) => a,
        Err(e) => return map_abrial_error(e),
    };
    let last_ev = staged.trust().ledger.last().cloned();
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        "trust_revoke_actor",
        format!("Revoke actor '{}' by '{}'", target_actor_id, revoked_by),
        Some(revoked_by.to_string()),
        Some("human".to_string()),
        last_ev.as_ref().map(|e| e.public_key_hex.clone()),
        last_ev.as_ref().map(|e| e.signature_hex.clone()),
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"actor\":{}}}",
        rev,
        actor_record_to_json(&updated)
    ))
    .with_revision_etag(rev)
}

/// `GET /api/v1/kb/{id}/trust/proposals`
pub(crate) fn handle_list_trust_proposals(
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

    let status_filter = req
        .query
        .get("status")
        .and_then(|s| ProposalStatus::parse(s));
    let author_filter = req
        .query
        .get("author_id")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let kind_filter = req
        .query
        .get("author_kind")
        .and_then(|s| ActorKind::parse(s));

    let items: Vec<String> = ws
        .network
        .trust()
        .proposals
        .values()
        .filter(|p| {
            if let Some(st) = status_filter {
                if p.status != st {
                    return false;
                }
            }
            if let Some(a) = author_filter {
                if !p.author_id.eq_ignore_ascii_case(a) {
                    return false;
                }
            }
            if let Some(k) = kind_filter {
                if p.author_kind != k {
                    return false;
                }
            }
            true
        })
        .map(governance_proposal_to_json)
        .collect();

    HttpResponse::ok_json(format!(
        "{{\"proposals\":[{}],\"count\":{}}}",
        items.join(","),
        items.len()
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/trust/proposals`
pub(crate) fn handle_submit_trust_proposal(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(author_id) = body
        .get("author_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_AUTHOR_ID",
            "Field 'author_id' is required",
        );
    };
    let title = body.get("title").and_then(JsonValue::as_str).unwrap_or("");
    let ddl = body.get("ddl").and_then(JsonValue::as_str).unwrap_or("");
    let rationale = body
        .get("rationale")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let anchors: Vec<SourceAnchor> = body
        .get("source_anchors")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| parse_source_anchor_json(x).ok())
                .collect()
        })
        .unwrap_or_default();
    let proof = match extract_signing_proof(author_id, &body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let prop =
        match staged.trust_submit_draft(author_id, title, ddl, rationale, anchors, now, &proof) {
            Ok(p) => p,
            Err(e) => return map_abrial_error(e),
        };
    let last_ev = staged.trust().ledger.last().cloned();
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        "trust_submit_draft",
        format!(
            "Submit Draft '{}' by {} ({})",
            prop.id,
            prop.author_id,
            prop.author_kind.as_str()
        ),
        Some(prop.author_id.clone()),
        Some(prop.author_kind.as_str().to_string()),
        last_ev.as_ref().map(|e| e.public_key_hex.clone()),
        Some(prop.author_signature_hex.clone()),
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::json(
        201,
        "Created",
        format!(
            "{{\"revision\":{},\"proposal\":{}}}",
            rev,
            governance_proposal_to_json(&prop)
        ),
    )
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/trust/proposals/{pid}/review`
pub(crate) fn handle_review_trust_proposal(
    req: &HttpRequest,
    id: &str,
    pid: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(reviewer_id) = body
        .get("reviewer_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_REVIEWER_ID",
            "Field 'reviewer_id' is required",
        );
    };
    let approve = body
        .get("approve")
        .and_then(JsonValue::as_bool)
        .or_else(|| {
            body.get("decision")
                .and_then(JsonValue::as_str)
                .map(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "approve" | "canon"))
        })
        .unwrap_or(true);
    let note = body.get("note").and_then(JsonValue::as_str).unwrap_or("");
    let proof = match extract_signing_proof(reviewer_id, &body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let prop = match staged.trust_review_proposal(pid, reviewer_id, approve, note, now, &proof) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };
    let last_ev = staged.trust().ledger.last().cloned();
    let op = if approve {
        "trust_canon_approve"
    } else {
        "trust_draft_reject"
    };
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        op,
        format!(
            "{} proposal '{}' by Human Guardian '{}'",
            if approve { "Approve Canon" } else { "Reject" },
            prop.id,
            reviewer_id
        ),
        Some(reviewer_id.to_string()),
        Some("human".to_string()),
        last_ev.as_ref().map(|e| e.public_key_hex.clone()),
        prop.review_signature_hex.clone(),
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"proposal\":{}}}",
        rev,
        governance_proposal_to_json(&prop)
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/trust/proposals/{pid}/appeal`
pub(crate) fn handle_file_trust_appeal(
    req: &HttpRequest,
    id: &str,
    pid: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(appellant_id) = body
        .get("appellant_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_APPELLANT_ID",
            "Field 'appellant_id' is required",
        );
    };
    let rationale = body
        .get("rationale")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let proof = match extract_signing_proof(appellant_id, &body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let prop = match staged.trust_file_appeal(pid, appellant_id, rationale, now, &proof) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };
    let last_ev = staged.trust().ledger.last().cloned();
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        "trust_file_appeal",
        format!("File appeal on '{}' by '{}'", prop.id, appellant_id),
        Some(appellant_id.to_string()),
        Some("human".to_string()),
        last_ev.as_ref().map(|e| e.public_key_hex.clone()),
        last_ev.as_ref().map(|e| e.signature_hex.clone()),
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"proposal\":{}}}",
        rev,
        governance_proposal_to_json(&prop)
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/trust/proposals/{pid}/appeal/resolve`
pub(crate) fn handle_resolve_trust_appeal(
    req: &HttpRequest,
    id: &str,
    pid: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(resolver_id) = body
        .get("resolver_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_RESOLVER_ID",
            "Field 'resolver_id' is required",
        );
    };
    let uphold = body
        .get("uphold")
        .and_then(JsonValue::as_bool)
        .or_else(|| {
            body.get("outcome").and_then(JsonValue::as_str).map(|s| {
                s.trim().eq_ignore_ascii_case("upheld") || s.trim().eq_ignore_ascii_case("uphold")
            })
        })
        .unwrap_or(false);
    let note = body.get("note").and_then(JsonValue::as_str).unwrap_or("");
    let proof = match extract_signing_proof(resolver_id, &body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let prop = match staged.trust_resolve_appeal(pid, resolver_id, uphold, note, now, &proof) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };
    let last_ev = staged.trust().ledger.last().cloned();
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        "trust_resolve_appeal",
        format!(
            "Resolve appeal on '{}' by '{}' ({})",
            prop.id,
            resolver_id,
            if uphold { "upheld" } else { "dismissed" }
        ),
        Some(resolver_id.to_string()),
        Some("human".to_string()),
        last_ev.as_ref().map(|e| e.public_key_hex.clone()),
        last_ev.as_ref().map(|e| e.signature_hex.clone()),
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"proposal\":{}}}",
        rev,
        governance_proposal_to_json(&prop)
    ))
    .with_revision_etag(rev)
}

/// `GET /api/v1/kb/{id}/trust/audit`
pub(crate) fn handle_trust_audit(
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

    let filter = AuditLedgerFilter {
        performed_by: req
            .query
            .get("performed_by")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        actor_kind: req
            .query
            .get("actor_kind")
            .and_then(|s| ActorKind::parse(s)),
        action: req
            .query
            .get("action")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        proposal_id: req
            .query
            .get("proposal_id")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        since: req.query.get("since").and_then(|s| s.parse::<u64>().ok()),
        until: req.query.get("until").and_then(|s| s.parse::<u64>().ok()),
    };

    let events: Vec<String> = ws
        .network
        .trust_query_audit(&filter)
        .iter()
        .map(signed_trust_event_to_json)
        .collect();
    let trust_verify = ws.network.verify_trust_ledger();
    let journal_verify = verify_journal_chain(&ws.journal);
    let journal_entries: Vec<String> = ws
        .journal
        .iter()
        .filter(|j| {
            if let Some(ref who) = filter.performed_by {
                if j.actor_id
                    .as_deref()
                    .is_none_or(|a| !a.eq_ignore_ascii_case(who))
                {
                    return false;
                }
            }
            if let Some(kind) = filter.actor_kind {
                if j.actor_kind.as_deref() != Some(kind.as_str()) {
                    return false;
                }
            }
            true
        })
        .map(|j| j.to_json())
        .collect();

    HttpResponse::ok_json(format!(
        "{{\"trust_verification\":{},\"journal_verification\":{},\"events\":[{}],\"events_count\":{},\"journal_entries\":[{}],\"journal_count\":{}}}",
        trust_verification_report_to_json(&trust_verify),
        journal_verify.to_json(),
        events.join(","),
        events.len(),
        journal_entries.join(","),
        journal_entries.len()
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/trust/demo-seed`
/// Seeds 4 real RFC 8032 Ed25519 actors (`analyst_alice`, `ai_extractor`, `guardian_bob`, `steward_carol`)
/// plus one pending AI `Draft` and one independently approved `Canon` proposal.
pub(crate) fn handle_trust_demo_seed(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some((current_rev, preset, mut staged)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.preset.clone(), ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let now = now_unix_secs();
    let alice_kp = Ed25519Keypair::from_passphrase("analyst_alice", "demo-alice-2026");
    let bot_kp = Ed25519Keypair::from_passphrase("ai_extractor", "demo-ai-2026");
    let bob_kp = Ed25519Keypair::from_passphrase("guardian_bob", "demo-bob-2026");
    let carol_kp = Ed25519Keypair::from_passphrase("steward_carol", "demo-carol-2026");

    let actors_spec = [
        (
            "analyst_alice",
            "Alice (Human Analyst)",
            ActorKind::Human,
            TrustRole::Author,
            &alice_kp,
        ),
        (
            "ai_extractor",
            "LLM Extractor (Machine — Draft Only)",
            ActorKind::Machine,
            TrustRole::Author,
            &bot_kp,
        ),
        (
            "guardian_bob",
            "Bob (Independent Human Guardian)",
            ActorKind::Human,
            TrustRole::Guardian,
            &bob_kp,
        ),
        (
            "steward_carol",
            "Carol (Human Steward / Appeals)",
            ActorKind::Human,
            TrustRole::Steward,
            &carol_kp,
        ),
    ];

    for (aid, name, kind, role, kp) in actors_spec {
        if !staged.trust().actors.contains_key(aid) {
            if let Err(e) = staged.trust_register_actor(
                aid,
                name,
                kind,
                role,
                &kp.public_key_hex(),
                now,
                Some(&SigningProof::SeedHex(kp.seed_hex())),
            ) {
                return map_abrial_error(e);
            }
        }
    }

    // Seed workspace-appropriate proposals if none exist yet.
    if staged.trust().proposals.is_empty() {
        let (canon_title, canon_ddl, canon_anchor, draft_title, draft_ddl) =
            match preset.as_str() {
                "doc-cartridge" => (
                    "Verify applicability of SGG_Sec84 in Doc_AppealGuide",
                    "NormApplicable(Doc_AppealGuide, SGG_Sec84, \"Verified 1-month Widerspruch statutory deadline\", \"analyst_alice\", \"guardian_bob\", \"human_verified\")",
                    SourceAnchor {
                        file: "docs/appeal_guide.md".to_string(),
                        anchor: "1-month Widerspruch statutory deadline".to_string(),
                        version: "2026-01".to_string(),
                        content_hash: Some("sha_a1".to_string()),
                        note: None,
                    },
                    "AI Draft: Propose SGB9_Sec78 night-watch applicability (needs Human Guardian)",
                    "NormApplicable(Doc_NightSupport, SGB9_Sec78, \"AI-extracted draft: awake night watch criteria\", \"ai_extractor\", \"guardian_bob\", \"measured_pass\")",
                ),
                "spec-matrix" => (
                    "Verify audit log step C_SaveOp -> E_AuditLog",
                    "TestCheck(C_SaveOp, E_AuditLog, \"assert_audit_append_atomic\", \"v2\", \"measured_pass\")",
                    SourceAnchor {
                        file: "pflege_core/cases_db.py".to_string(),
                        anchor: "add_deadline(case_id, date)".to_string(),
                        version: "v2".to_string(),
                        content_hash: Some("sha_db_1".to_string()),
                        note: None,
                    },
                    "AI Draft: Add retry check UI_SaveBtn -> A_Proxy (awaiting Guardian)",
                    "TestCheck(UI_SaveBtn, A_Proxy, \"assert_csrf_and_retry\", \"v2\", \"measured_pass\")",
                ),
                _ => (
                    "Canonical Trust Attestation Record",
                    "TrustNote:CLASS()\nNote_Canon_1:TrustNote",
                    SourceAnchor {
                        file: "policy/trust_charter.md".to_string(),
                        anchor: "Section 2: Human Guardian Sign-Off".to_string(),
                        version: "v1".to_string(),
                        content_hash: Some("sha_charter_1".to_string()),
                        note: None,
                    },
                    "AI Draft: Proposed note awaiting independent Human Guardian review",
                    "TrustNote:CLASS()\nNote_AI_Draft_2:TrustNote",
                ),
            };

        let p1 = match staged.trust_submit_draft(
            "analyst_alice",
            canon_title,
            canon_ddl,
            "Prepared with primary source anchor for independent verification",
            vec![canon_anchor],
            now + 1,
            &SigningProof::SeedHex(alice_kp.seed_hex()),
        ) {
            Ok(p) => p,
            Err(e) => return map_abrial_error(e),
        };
        if let Err(e) = staged.trust_review_proposal(
            &p1.id,
            "guardian_bob",
            true,
            "Independently verified source anchor and active rules; promoted to Canon",
            now + 2,
            &SigningProof::SeedHex(bob_kp.seed_hex()),
        ) {
            return map_abrial_error(e);
        }
        if let Err(e) = staged.trust_submit_draft(
            "ai_extractor",
            draft_title,
            draft_ddl,
            "Extracted automatically by LLM pipeline — requires Human Guardian review before Canon",
            vec![],
            now + 3,
            &SigningProof::SeedHex(bot_kp.seed_hex()),
        ) {
            return map_abrial_error(e);
        }
    }

    let verify = staged.verify_trust_ledger();
    let rev = match mgr.commit_trust_mutation(
        id,
        staged,
        "trust_demo_seed",
        "Seed RFC 8032 Ed25519 demo actors & proposals",
        Some("steward_carol".to_string()),
        Some("human".to_string()),
        Some(carol_kp.public_key_hex()),
        None,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"verification\":{},\"demo_seeds\":{{\"analyst_alice\":{},\"ai_extractor\":{},\"guardian_bob\":{},\"steward_carol\":{}}}}}",
        rev,
        trust_verification_report_to_json(&verify),
        json_str(&alice_kp.seed_hex()),
        json_str(&bot_kp.seed_hex()),
        json_str(&bob_kp.seed_hex()),
        json_str(&carol_kp.seed_hex())
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/provenance/levels`
pub(crate) fn handle_provenance_levels(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    let fact_id = body
        .get("fact_id")
        .and_then(JsonValue::as_u64)
        .and_then(FactId::new);
    let query = body
        .get("query")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let why_not_expr = body
        .get("why_not_expr")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let is_event = body
        .get("is_event")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let level = match body
        .get("level")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        Some(raw) => match AudienceLevel::parse(raw) {
            Some(l) => Some(l),
            None => {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_AUDIENCE_LEVEL",
                    "Field 'level' must be executive, manager, analyst, evidence, auditor, or all",
                );
            }
        },
        None => None,
    };
    let locale = body
        .get("locale")
        .and_then(JsonValue::as_str)
        .unwrap_or("ru")
        .to_string();
    let now_ts = body.get("now_ts").and_then(JsonValue::as_i64);
    let bundle_signer_id = body
        .get("bundle_signer_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let bundle_signing_seed_hex = body
        .get("bundle_signing_seed_hex")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            body.get("bundle_passphrase")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(|pass| {
                    let who = bundle_signer_id.as_deref().unwrap_or("auditor");
                    Ed25519Keypair::from_passphrase(who, pass).seed_hex()
                })
        });

    let prov_req = ProvenanceLevelsRequest {
        fact_id,
        query,
        why_not_expr,
        is_event,
        level,
        locale,
        now_ts,
        bundle_signing_seed_hex,
        bundle_signer_id,
    };
    match ws.network.project_provenance_levels(&prov_req) {
        Ok(report) => HttpResponse::ok_json(provenance_levels_report_to_json(&report))
            .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}
