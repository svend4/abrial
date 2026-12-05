//! Stage 14A REST & Streamable HTTP MCP handlers:
//! - `POST /api/v1/mcp`
//! - `POST /api/v1/kb/{id}/mcp`
//! - `GET  /api/v1/mcp/config`
//! - `GET  /api/v1/kb/{id}/llm/status`
//! - `POST /api/v1/kb/{id}/dialog4/distill-llm`

use crate::http::{HttpRequest, HttpResponse};
use crate::llm_bridge::{call_openai_compatible_distill, LlmEnvConfig};
use crate::persistence::now_unix_secs;
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::{dialog4_state_to_json, draft_cell_to_json, json_str};
use abrial_core::{
    build_llm_distill_prompt, handle_mcp_jsonrpc, mcp_resources_catalog_json,
    mcp_tools_catalog_json, ActorKind, JsonValue, MCP_PROTOCOL_VERSION,
};
use std::sync::{Arc, RwLock};

/// `GET /api/v1/mcp/config`
pub(crate) fn handle_mcp_config(state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let ws_ids: Vec<String> = mgr.workspaces.keys().map(|id| json_str(id)).collect();
    let sample_ws = mgr
        .workspaces
        .keys()
        .next()
        .map(String::as_str)
        .unwrap_or("spec-matrix-pilot");
    HttpResponse::ok_json(format!(
        "{{\"protocol_version\":{},\"server_name\":\"abrial-mcp\",\"http_endpoint\":\"/api/v1/mcp\",\"workspace_http_endpoint_template\":\"/api/v1/kb/{{id}}/mcp\",\"sample_workspace_http_endpoint\":{},\"stdio_command\":{{\"command\":\"abrial\",\"args\":[\"mcp\",\"workspace.ab\"]}},\"workspaces\":[{}],\"security_policy\":\"Machine-only Drafts (MCP callers cannot promote to L3 Canon; independent Human Guardian Ed25519 signature required)\",\"tools\":{},\"resources\":{}}}",
        json_str(MCP_PROTOCOL_VERSION),
        json_str(&format!("/api/v1/kb/{sample_ws}/mcp")),
        ws_ids.join(","),
        mcp_tools_catalog_json(),
        mcp_resources_catalog_json()
    ))
}

/// `POST /api/v1/mcp` or `POST /api/v1/kb/{id}/mcp`
pub(crate) fn handle_mcp_http(
    req: &HttpRequest,
    path_kb_id: Option<&str>,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };

    // Determine target workspace ID: URL path > params.arguments.workspace_id > params.workspace_id > first workspace.
    let param_ws = body
        .get("params")
        .and_then(|p| {
            p.get("arguments")
                .and_then(|a| a.get("workspace_id"))
                .or_else(|| p.get("workspace_id"))
        })
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let method = body.get("method").and_then(JsonValue::as_str).unwrap_or("");
    let may_mutate = method == "tools/call";

    if !may_mutate {
        let mgr = match read_state(state) {
            Ok(g) => g,
            Err(resp) => return resp,
        };
        let target_id = match path_kb_id
            .map(String::from)
            .or(param_ws)
            .or_else(|| mgr.workspaces.keys().next().cloned())
        {
            Some(id) => id,
            None => {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "NO_WORKSPACES",
                    "No workspaces available for MCP dispatch",
                );
            }
        };
        let Some(ws) = mgr.workspaces.get(&target_id) else {
            return kb_not_found(&target_id);
        };
        let mut net_clone = ws.network.clone();
        let res = handle_mcp_jsonrpc(&mut net_clone, &body, now_unix_secs());
        return match res.response_json {
            Some(json) => HttpResponse::ok_json(json).with_revision_etag(ws.revision),
            None => HttpResponse::json(202, "Accepted", "{\"ok\":true}".to_string()),
        };
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let target_id = match path_kb_id
        .map(String::from)
        .or(param_ws)
        .or_else(|| mgr.workspaces.keys().next().cloned())
    {
        Some(id) => id,
        None => {
            return HttpResponse::error_json(
                404,
                "Not Found",
                "NO_WORKSPACES",
                "No workspaces available for MCP dispatch",
            );
        }
    };
    let Some((current_rev, mut staged)) = mgr
        .workspaces
        .get(&target_id)
        .map(|ws| (ws.revision, ws.network.clone()))
    else {
        return kb_not_found(&target_id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let res = handle_mcp_jsonrpc(&mut staged, &body, now_unix_secs());
    let final_rev = if res.mutated {
        let summary = res
            .audit_summary
            .unwrap_or_else(|| "MCP tool mutation (Machine Draft)".to_string());
        match mgr.commit_staged_mutation(&target_id, staged, "mcp_tool_call", summary, 1, 0) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        }
    } else {
        current_rev
    };

    match res.response_json {
        Some(json) => HttpResponse::ok_json(json).with_revision_etag(final_rev),
        None => HttpResponse::json(202, "Accepted", "{\"ok\":true}".to_string()),
    }
}

/// `GET /api/v1/kb/{id}/llm/status`
pub(crate) fn handle_llm_status(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let env_cfg = LlmEnvConfig::from_env();
    let configured = env_cfg.endpoint_url.is_some();
    let endpoint_hint = env_cfg
        .endpoint_url
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());
    HttpResponse::ok_json(format!(
        "{{\"workspace_id\":{},\"configured\":{},\"endpoint_hint\":{},\"default_model\":{},\"has_api_key\":{},\"privacy_mode\":\"opt_in_draft_only\",\"presets\":[{{\"id\":\"ollama\",\"label\":\"Ollama (local)\",\"endpoint_url\":\"http://127.0.0.1:11434/v1/chat/completions\",\"model\":\"qwen2.5:7b\"}},{{\"id\":\"lmstudio\",\"label\":\"LM Studio (local)\",\"endpoint_url\":\"http://127.0.0.1:1234/v1/chat/completions\",\"model\":\"local-model\"}},{{\"id\":\"offline\",\"label\":\"Offline Schema Distiller (built-in)\",\"endpoint_url\":\"\",\"model\":\"deterministic-offline\"}}]}}",
        json_str(&ws.id),
        configured,
        endpoint_hint,
        json_str(&env_cfg.default_model),
        env_cfg.api_key.is_some()
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/dialog4/distill-llm`
pub(crate) fn handle_dialog4_distill_llm(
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
    let env_cfg = LlmEnvConfig::from_env();
    let endpoint_url = body
        .get("endpoint_url")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or(env_cfg.endpoint_url);
    let model = body
        .get("model")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(env_cfg.default_model);
    let api_key = body
        .get("api_key")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or(env_cfg.api_key);
    let actor_id = body
        .get("actor_id")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("llm_distiller");
    let fallback_offline = body
        .get("fallback_offline")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let max_candidates = body
        .get("max_candidates")
        .and_then(JsonValue::as_u64)
        .unwrap_or(8)
        .clamp(1, 20) as usize;
    let timeout_secs = body
        .get("timeout_secs")
        .and_then(JsonValue::as_u64)
        .unwrap_or(15);
    let message_ids: Option<Vec<String>> = body
        .get("message_ids")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        });

    // Build prompt under a short read lock so network I/O NEVER holds the workspace write lock!
    let (sys_prompt, user_prompt, default_source_ids) = {
        let mgr = match read_state(state) {
            Ok(g) => g,
            Err(resp) => return resp,
        };
        let Some(ws) = mgr.workspaces.get(id) else {
            return kb_not_found(id);
        };
        build_llm_distill_prompt(&ws.network, message_ids.as_deref())
    };

    let mut warnings = Vec::new();
    let mut provider = "offline_fallback".to_string();
    let mut fallback_used = false;
    let mut llm_candidates = Vec::new();

    if let Some(ref ep) = endpoint_url {
        match call_openai_compatible_distill(
            ep,
            &model,
            api_key.as_deref(),
            &sys_prompt,
            &user_prompt,
            &default_source_ids,
            max_candidates,
            timeout_secs,
        ) {
            Ok((cands, mut w)) => {
                provider = "llm".to_string();
                warnings.append(&mut w);
                llm_candidates = cands;
            }
            Err(err_msg) => {
                if !fallback_offline {
                    return HttpResponse::error_json(
                        502,
                        "Bad Gateway",
                        "LLM_CALL_FAILED",
                        &err_msg,
                    );
                }
                fallback_used = true;
                warnings.push(format!(
                    "External LLM unavailable ({err_msg}); fell back to built-in offline schema distiller."
                ));
            }
        }
    } else {
        fallback_used = true;
        warnings.push(
            "No external LLM endpoint configured; using built-in deterministic offline schema distiller."
                .to_string(),
        );
    }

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
    let mut planted = Vec::new();

    if provider == "llm" {
        for cand in &llm_candidates {
            // Strictly ActorKind::Machine — verified on isolated clone and placed ONLY in L2 Draft!
            match staged.dialog4_plant_cell(
                &cand.row_label,
                &cand.col_label,
                &cand.title,
                &cand.candidate_ddl,
                &cand.note,
                cand.source_l1_ids.clone(),
                actor_id,
                ActorKind::Machine,
                now,
            ) {
                Ok(cell) => planted.push(cell),
                Err(e) => warnings.push(format!("Skipped candidate '{}': {e}", cand.title)),
            }
        }
    } else {
        match staged.dialog4_distill_stream(actor_id, message_ids.as_deref(), now) {
            Ok(rep) => {
                planted = rep.planted_cells;
                warnings.extend(rep.notes);
            }
            Err(e) => return map_abrial_error(e),
        }
    }

    let state_json = dialog4_state_to_json(staged.dialog4());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dialog4_distill_llm",
        format!(
            "Distilled {} L2 Machine Draft cell(s) via {} ({})",
            planted.len(),
            provider,
            model
        ),
        planted.len(),
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    let planted_json: Vec<String> = planted.iter().map(draft_cell_to_json).collect();
    let warns_json: Vec<String> = warnings.iter().map(|w| json_str(w)).collect();
    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"provider\":{},\"model\":{},\"fallback_used\":{},\"planted_count\":{},\"planted_cells\":[{}],\"warnings\":[{}],\"dialog4\":{}}}",
        rev,
        json_str(&provider),
        json_str(&model),
        fallback_used,
        planted.len(),
        planted_json.join(","),
        warns_json.join(","),
        state_json
    ))
    .with_revision_etag(rev)
}
