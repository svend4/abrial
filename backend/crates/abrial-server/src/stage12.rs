//! Stage 12 REST handlers: 4-Beat AI2DTab Dialog Pipeline (`L1 -> PLANT -> L2 -> ACCEPT -> L3 -> RUN -> L4`, `FETCH`).
//!
//! Routes:
//! - `GET  /api/v1/kb/{id}/dialog4`
//! - `POST /api/v1/kb/{id}/dialog4/command`
//! - `POST /api/v1/kb/{id}/dialog4/distill`
//! - `POST /api/v1/kb/{id}/dialog4/cells/{cell_id}/accept`
//! - `POST /api/v1/kb/{id}/dialog4/run`
//! - `POST /api/v1/kb/{id}/dialog4/demo-seed`

use crate::http::{HttpRequest, HttpResponse};
use crate::persistence::now_unix_secs;
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::{
    action_log_entry_to_json, dialog4_command_result_to_json, dialog4_state_to_json,
    distill_report_to_json, draft_cell_to_json, json_str, stream_message_to_json,
};
use abrial_core::{
    ActorKind, Dialog4AcceptContext, Ed25519Keypair, JsonValue, SigningProof, TrustRole,
};
use std::sync::{Arc, RwLock};

fn optional_proof(
    actor_id: &str,
    body: &JsonValue,
    sig_field: &str,
    seed_field: &str,
    pass_field: &str,
) -> Option<SigningProof> {
    if let Some(sig) = body
        .get(sig_field)
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(SigningProof::ExternalSignatureHex(sig.to_string()));
    }
    if let Some(seed) = body
        .get(seed_field)
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(SigningProof::SeedHex(seed.to_string()));
    }
    if let Some(pass) = body
        .get(pass_field)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
    {
        let kp = Ed25519Keypair::from_passphrase(actor_id, pass);
        return Some(SigningProof::SeedHex(kp.seed_hex()));
    }
    None
}

/// `GET /api/v1/kb/{id}/dialog4`
pub(crate) fn handle_get_dialog4(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    HttpResponse::ok_json(format!(
        "{{\"workspace_id\":{},\"revision\":{},\"dialog4\":{}}}",
        json_str(&ws.id),
        ws.revision,
        dialog4_state_to_json(ws.network.dialog4())
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/dialog4/command`
pub(crate) fn handle_dialog4_command(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(command) = body
        .get("command")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_COMMAND",
            "Field 'command' is required",
        );
    };
    let caller_actor_id = body
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("analyst_alice");
    let caller_kind = body
        .get("actor_kind")
        .and_then(JsonValue::as_str)
        .and_then(ActorKind::parse)
        .unwrap_or(ActorKind::Human);

    let reviewer_id = body
        .get("reviewer_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let accept_ctx = Dialog4AcceptContext {
        author_proof: optional_proof(
            caller_actor_id,
            &body,
            "author_signature_hex",
            "author_seed_hex",
            "author_passphrase",
        ),
        reviewer_proof: reviewer_id.as_deref().and_then(|rid| {
            optional_proof(
                rid,
                &body,
                "reviewer_signature_hex",
                "reviewer_seed_hex",
                "reviewer_passphrase",
            )
        }),
        reviewer_id,
        review_note: body
            .get("review_note")
            .and_then(JsonValue::as_str)
            .map(String::from),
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
    let res = match staged.dialog4_exec_command(
        command,
        caller_actor_id,
        caller_kind,
        now,
        Some(&accept_ctx),
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    let state_json = dialog4_state_to_json(staged.dialog4());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dialog4_command",
        format!("AI2DTab {}: {}", res.verb, res.summary),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"result\":{},\"dialog4\":{}}}",
        rev,
        dialog4_command_result_to_json(&res),
        state_json
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/dialog4/distill`
pub(crate) fn handle_dialog4_distill(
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
    let machine_actor_id = body
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ai_extractor");
    let msg_ids: Option<Vec<String>> =
        body.get("message_ids")
            .and_then(JsonValue::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(JsonValue::as_str)
                    .map(String::from)
                    .collect()
            });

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
    let rep = match staged.dialog4_distill_stream(machine_actor_id, msg_ids.as_deref(), now) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let state_json = dialog4_state_to_json(staged.dialog4());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dialog4_distill",
        format!(
            "Distilled {} L2 cell(s) from {} L1 message(s)",
            rep.planted_cells.len(),
            rep.scanned_messages
        ),
        rep.planted_cells.len(),
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"report\":{},\"dialog4\":{}}}",
        rev,
        distill_report_to_json(&rep),
        state_json
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/dialog4/cells/{cell_id}/accept`
pub(crate) fn handle_dialog4_accept_cell(
    req: &HttpRequest,
    id: &str,
    cell_id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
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

    let author_id = staged
        .dialog4()
        .cells
        .get(cell_id)
        .map(|c| c.author_id.clone())
        .unwrap_or_else(|| "ai_extractor".to_string());
    let reviewer_id = body
        .get("reviewer_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let ctx = Dialog4AcceptContext {
        author_proof: optional_proof(
            &author_id,
            &body,
            "author_signature_hex",
            "author_seed_hex",
            "author_passphrase",
        ),
        reviewer_proof: reviewer_id.as_deref().and_then(|rid| {
            optional_proof(
                rid,
                &body,
                "reviewer_signature_hex",
                "reviewer_seed_hex",
                "reviewer_passphrase",
            )
        }),
        reviewer_id: reviewer_id.clone(),
        review_note: body
            .get("review_note")
            .and_then(JsonValue::as_str)
            .map(String::from),
    };

    let now = now_unix_secs();
    let cell = match staged.dialog4_accept_cell(cell_id, now, &ctx) {
        Ok(c) => c,
        Err(e) => return map_abrial_error(e),
    };
    let state_json = dialog4_state_to_json(staged.dialog4());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dialog4_accept",
        format!(
            "ACCEPT cell {} -> {} (proposal: {})",
            cell.cell_id,
            cell.status.as_str(),
            cell.linked_proposal_id.as_deref().unwrap_or("-")
        ),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"cell\":{},\"dialog4\":{}}}",
        rev,
        draft_cell_to_json(&cell),
        state_json
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/dialog4/run`
pub(crate) fn handle_dialog4_run(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let kind = body
        .get("kind")
        .and_then(JsonValue::as_str)
        .unwrap_or("query");
    let Some(expr) = body
        .get("expr")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_EXPR",
            "Field 'expr' is required",
        );
    };
    let actor_id = body
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .unwrap_or("analyst_alice");
    let fetch_to_l1 = body
        .get("fetch_to_l1")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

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
    let (entry, fetched) = match staged.dialog4_run_action(kind, expr, actor_id, fetch_to_l1, now) {
        Ok(v) => v,
        Err(e) => return map_abrial_error(e),
    };
    let state_json = dialog4_state_to_json(staged.dialog4());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dialog4_run",
        format!("L4 {} '{}'", entry.kind, entry.expr),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    let fetched_json = fetched
        .as_ref()
        .map(stream_message_to_json)
        .unwrap_or_else(|| "null".to_string());
    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"action\":{},\"fetched_message\":{},\"dialog4\":{}}}",
        rev,
        action_log_entry_to_json(&entry),
        fetched_json,
        state_json
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/dialog4/demo-seed`
pub(crate) fn handle_dialog4_demo_seed(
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
    // Ensure demo Trust actors exist so ACCEPT works seamlessly right away.
    let alice_kp = Ed25519Keypair::from_passphrase("analyst_alice", "demo-alice-2026");
    let bot_kp = Ed25519Keypair::from_passphrase("ai_extractor", "demo-ai-2026");
    let bob_kp = Ed25519Keypair::from_passphrase("guardian_bob", "demo-bob-2026");
    for (aid, name, kind, role, kp) in [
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
    ] {
        if !staged.trust().actors.contains_key(aid) {
            let _ = staged.trust_register_actor(
                aid,
                name,
                kind,
                role,
                &kp.public_key_hex(),
                now,
                Some(&SigningProof::SeedHex(kp.seed_hex())),
            );
        }
    }

    if staged.dialog4().stream.is_empty() {
        let (say_human, say_ai, plant_row, plant_col, plant_ddl, fetch_q) = match preset.as_str() {
            "doc-cartridge" => (
                "Проверяем применимость § 78 SGB IX (ночное сопровождение) по документу Doc_NightSupport.",
                "ИИ извлёк черновик: NormApplicable(Doc_NightSupport, SGB9_Sec78, \"Awake night watch verified\", \"ai_extractor\", \"guardian_bob\", \"measured_pass\")",
                "Doc_NightSupport",
                "SGB9_Sec78",
                "NormApplicable(Doc_NightSupport, SGB9_Sec78, \"Verified awake night watch criteria\", \"ai_extractor\", \"guardian_bob\", \"human_verified\")",
                "ServiceNormChain(S, N)",
            ),
            "spec-matrix" => (
                "Нужно зафиксировать проверку идемпотентности для маршрута сохранения дедлайна.",
                "ИИ предложил тест-ребро: TestCheck(UI_SaveBtn, A_Proxy, \"assert_csrf_and_retry\", \"v2\", \"measured_pass\")",
                "UI_SaveBtn",
                "A_Proxy",
                "TestCheck(UI_SaveBtn, A_Proxy, \"assert_csrf_and_retry\", \"v2\", \"measured_pass\")",
                "ReachesVia(UI_SaveBtn, D_DbRecord)",
            ),
            _ => (
                "Начинаем 4-тактную проработку модели: L1 поток -> L2 плоскость черновиков -> L3 канон -> L4 действие.",
                "DDL: DialogFact:CLASS()\nItem_L2_Demo:DialogFact",
                "Domain",
                "DraftItem",
                "DialogFact:CLASS()\nItem_L2_Demo:DialogFact",
                "CLASS(X)",
            ),
        };
        let m1 = match staged.dialog4_say(
            ActorKind::Human,
            "analyst_alice",
            say_human,
            now,
            None,
            vec!["brief".to_string()],
        ) {
            Ok(m) => m,
            Err(e) => return map_abrial_error(e),
        };
        let m2 = match staged.dialog4_say(
            ActorKind::Machine,
            "ai_extractor",
            say_ai,
            now + 1,
            None,
            vec!["ai_candidate".to_string()],
        ) {
            Ok(m) => m,
            Err(e) => return map_abrial_error(e),
        };
        if let Err(e) = staged.dialog4_plant_cell(
            plant_row,
            plant_col,
            &format!("AI Draft: {plant_row} → {plant_col}"),
            plant_ddl,
            "Извлечено из L1, ожидает независимой Ed25519-подписи Human Guardian",
            vec![m1.id, m2.id],
            "ai_extractor",
            ActorKind::Machine,
            now + 2,
        ) {
            return map_abrial_error(e);
        }
        let _ = staged.dialog4_run_action("fetch", fetch_q, "abrial_engine", true, now + 3);
    }

    let state_json = dialog4_state_to_json(staged.dialog4());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dialog4_demo_seed",
        "Seed 4-beat AI2DTab L1-L4 demo session",
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"dialog4\":{},\"demo_seeds\":{{\"analyst_alice\":{},\"ai_extractor\":{},\"guardian_bob\":{}}}}}",
        rev,
        state_json,
        json_str(&alice_kp.seed_hex()),
        json_str(&bot_kp.seed_hex()),
        json_str(&bob_kp.seed_hex())
    ))
    .with_revision_etag(rev)
}
