//! Stage 9D REST & SSE endpoints:
//! - Temporal Core (`@VALID`, `@TTL`, `query_at_time`, `past_not_present`, `sweep_expired`, LTL)
//! - 5-Factor Confidence Calibration, Causal `do`-Calculus & Automated RCA
//! - Neuro-Symbolic Embeddings (`EMBED` / `COSINE`), Hybrid Semantic Search & NL→DDL Rule Compiler
//! - AI2DTab 2D Card-Matrix & Weighted Card Composition
//! - Real-Time Semantic CRDT Sync & Server-Sent Events (SSE)

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::{
    combine_cards_report_to_json, confidence_eval_to_json, crdt_op_to_json,
    crdt_sync_report_to_json, embedding_record_to_json, fact_confidence_to_json,
    intervention_report_to_json, json_str, ltl_report_to_json, matrix2d_to_json,
    nl_compile_report_to_json, parse_crdt_op_json, past_not_present_to_json, query_result_to_json,
    rca_report_to_json, semantic_hit_to_json, stats_to_json, sweep_report_to_json,
    temporal_meta_to_json,
};
use abrial_core::{
    load_ddl, ConfidenceFactors, FactConfidence, FactId, JsonValue, LtlFormula, NlRuleExample,
    ObjectId, QueryOptions, TemporalMeta,
};
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn now_unix_i64() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `POST /api/v1/kb/{id}/temporal/query`
/// Supports either:
/// - `{ "expr": "Rel(...)", "at_ts": 150, "open_scan": false, "trace": false }`
/// - `{ "mode": "past_not_present", "relation": "State", "past_ts": 150, "now_ts": 250 }`
pub(crate) fn handle_temporal_query(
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

    let mode = body
        .get("mode")
        .and_then(JsonValue::as_str)
        .unwrap_or("at_time");
    if mode.eq_ignore_ascii_case("past_not_present") {
        let Some(relation) = body
            .get("relation")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "MISSING_RELATION",
                "Field 'relation' is required for past_not_present mode",
            );
        };
        let past_ts = body.get("past_ts").and_then(JsonValue::as_i64).unwrap_or(0);
        let now_ts = body
            .get("now_ts")
            .and_then(JsonValue::as_i64)
            .unwrap_or_else(now_unix_i64);
        return match ws.network.past_not_present(relation, past_ts, now_ts) {
            Ok(rep) => HttpResponse::ok_json(past_not_present_to_json(&rep))
                .with_revision_etag(ws.revision),
            Err(e) => map_abrial_error(e),
        };
    }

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
            "Field 'expr' is required for temporal query",
        );
    };
    let at_ts = body
        .get("at_ts")
        .and_then(JsonValue::as_i64)
        .unwrap_or_else(now_unix_i64);
    let opts = QueryOptions {
        allow_open_scan: body
            .get("open_scan")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        record_trace: body
            .get("trace")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        ..QueryOptions::default()
    };
    match ws.network.query_at_time(expr, at_ts, opts) {
        Ok(res) => HttpResponse::ok_json(format!(
            "{{\"at_ts\":{},\"result\":{}}}",
            at_ts,
            query_result_to_json(&res)
        ))
        .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/temporal/sweep`
pub(crate) fn handle_temporal_sweep(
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
    let now_ts = body
        .get("now_ts")
        .and_then(JsonValue::as_i64)
        .unwrap_or_else(now_unix_i64);
    let fire_events = body
        .get("fire_events")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);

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

    let report = match staged.sweep_expired(now_ts, fire_events) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let expired_count = report.expired_fact_ids.len();
    let rev = if expired_count > 0 {
        match mgr.commit_staged_mutation(
            id,
            staged,
            "temporal_sweep",
            format!("Sweep expired facts at ts={now_ts} (removed {expired_count})"),
            expired_count,
            report.triggered_events.len(),
        ) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        }
    } else {
        current_rev
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"report\":{}}}",
        rev,
        sweep_report_to_json(&report)
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/temporal/ltl`
pub(crate) fn handle_temporal_ltl(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(kind) = body
        .get("kind")
        .and_then(JsonValue::as_str)
        .map(|s| s.trim().to_ascii_uppercase())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_LTL_KIND",
            "Field 'kind' (ALWAYS | EVENTUALLY | NEVER | UNTIL | IMPLIES_EVENTUALLY) is required",
        );
    };
    let Some(p) = body
        .get("p")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FORMULA_P",
            "Field 'p' (Abrial query atom) is required",
        );
    };
    let q_opt = body
        .get("q")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let formula = match kind.as_str() {
        "ALWAYS" | "G" => LtlFormula::Always(p.to_string()),
        "EVENTUALLY" | "F" => LtlFormula::Eventually(p.to_string()),
        "NEVER" => LtlFormula::Never(p.to_string()),
        "UNTIL" | "U" => {
            let Some(q) = q_opt else {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "MISSING_FORMULA_Q",
                    "Field 'q' is required for UNTIL",
                );
            };
            LtlFormula::Until {
                p: p.to_string(),
                q: q.to_string(),
            }
        }
        "IMPLIES_EVENTUALLY" | "RESPONSE" => {
            let Some(q) = q_opt else {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "MISSING_FORMULA_Q",
                    "Field 'q' is required for IMPLIES_EVENTUALLY",
                );
            };
            LtlFormula::ImpliesEventually {
                p: p.to_string(),
                q: q.to_string(),
            }
        }
        other => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_LTL_KIND",
                &format!("Unsupported LTL kind '{other}'"),
            );
        }
    };

    let timestamps: Vec<i64> = body
        .get("timestamps")
        .and_then(JsonValue::as_array)
        .map(|arr| arr.iter().filter_map(JsonValue::as_i64).collect())
        .unwrap_or_default();

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws
        .network
        .verify_ltl(&formula, &timestamps, QueryOptions::default())
    {
        Ok(rep) => HttpResponse::ok_json(ltl_report_to_json(&rep)).with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `PUT /api/v1/kb/{id}/facts/{fid}/meta`
pub(crate) fn handle_set_fact_meta(
    req: &HttpRequest,
    id: &str,
    fid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let Some(fid) = fid_str.parse::<u64>().ok().and_then(FactId::new) else {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_FACT_ID", "Invalid fact id");
    };
    let fid_num = fid.get();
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
    if let Some(tobj) = body.get("temporal").and_then(JsonValue::as_object) {
        let tmeta = TemporalMeta {
            valid_from: tobj.get("valid_from").and_then(JsonValue::as_i64),
            valid_to: tobj.get("valid_to").and_then(JsonValue::as_i64),
            created_at: tobj
                .get("created_at")
                .and_then(JsonValue::as_i64)
                .unwrap_or_else(now_unix_i64),
            ttl_seconds: tobj.get("ttl_seconds").and_then(JsonValue::as_u64),
            on_expire_event: tobj
                .get("on_expire_event")
                .and_then(JsonValue::as_str)
                .map(String::from),
        };
        if let Err(e) = staged.set_fact_temporal(fid, tmeta) {
            return map_abrial_error(e);
        }
    }

    if let Some(cval) = body.get("confidence") {
        let conf = if let Some(score) = cval.as_f64() {
            FactConfidence {
                factors: ConfidenceFactors::uniform(score),
                ..FactConfidence::default()
            }
        } else if let Some(cobj) = cval.as_object() {
            let fobj = cobj
                .get("factors")
                .and_then(JsonValue::as_object)
                .unwrap_or(cobj);
            let default_score = cobj.get("score").and_then(JsonValue::as_f64).unwrap_or(1.0);
            FactConfidence {
                factors: ConfidenceFactors {
                    data_quality: fobj
                        .get("data_quality")
                        .and_then(JsonValue::as_f64)
                        .unwrap_or(default_score),
                    rule_validity: fobj
                        .get("rule_validity")
                        .and_then(JsonValue::as_f64)
                        .unwrap_or(default_score),
                    model_agreement: fobj
                        .get("model_agreement")
                        .and_then(JsonValue::as_f64)
                        .unwrap_or(default_score),
                    data_freshness: fobj
                        .get("data_freshness")
                        .and_then(JsonValue::as_f64)
                        .unwrap_or(default_score),
                    semantic_coverage: fobj
                        .get("semantic_coverage")
                        .and_then(JsonValue::as_f64)
                        .unwrap_or(default_score),
                },
                source: cobj
                    .get("source")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                approve_threshold: cobj
                    .get("approve_threshold")
                    .and_then(JsonValue::as_f64)
                    .unwrap_or(0.80),
                decline_threshold: cobj
                    .get("decline_threshold")
                    .and_then(JsonValue::as_f64)
                    .unwrap_or(0.45),
            }
        } else {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_CONFIDENCE",
                "Field 'confidence' must be a number [0..1] or object",
            );
        };
        if let Err(e) = staged.set_fact_confidence(fid, conf) {
            return map_abrial_error(e);
        }
    }

    let t_json = staged
        .fact_temporal(fid)
        .map(temporal_meta_to_json)
        .unwrap_or_else(|| "null".to_string());
    let c_json = staged
        .fact_confidence(fid)
        .map(fact_confidence_to_json)
        .unwrap_or_else(|| "null".to_string());
    let eval_json = staged
        .evaluate_fact_confidence(fid, None)
        .map(|r| confidence_eval_to_json(&r))
        .unwrap_or_else(|_| "null".to_string());

    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "set_fact_meta",
        format!("Updated temporal/confidence metadata on fact #{fid_num}"),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"fact_id\":{},\"temporal\":{},\"confidence\":{},\"evaluation\":{}}}",
        rev, fid_num, t_json, c_json, eval_json
    ))
    .with_revision_etag(rev)
}

/// `GET /api/v1/kb/{id}/facts/{fid}/confidence[?now_ts=...]`
pub(crate) fn handle_get_fact_confidence(
    req: &HttpRequest,
    id: &str,
    fid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let Some(fid) = fid_str.parse::<u64>().ok().and_then(FactId::new) else {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_FACT_ID", "Invalid fact id");
    };
    let now_ts = req
        .query
        .get("now_ts")
        .and_then(|s| s.trim().parse::<i64>().ok());
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws.network.evaluate_fact_confidence(fid, now_ts) {
        Ok(rep) => {
            HttpResponse::ok_json(confidence_eval_to_json(&rep)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/causal/intervene`
pub(crate) fn handle_causal_intervene(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(intervention) = body
        .get("intervention")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_INTERVENTION",
            "Field 'intervention' (fact or event expression) is required",
        );
    };
    let Some(target_query) = body
        .get("target_query")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_TARGET_QUERY",
            "Field 'target_query' is required",
        );
    };
    let is_event = body
        .get("is_event")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws
        .network
        .intervene_predict(intervention, target_query, is_event)
    {
        Ok(rep) => {
            HttpResponse::ok_json(intervention_report_to_json(&rep)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/causal/rca`
pub(crate) fn handle_causal_rca(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let fact_id = body
        .get("fact_id")
        .and_then(JsonValue::as_u64)
        .and_then(FactId::new);
    let expr = body
        .get("expr")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws.network.root_cause_analysis(fact_id, expr) {
        Ok(rep) => HttpResponse::ok_json(rca_report_to_json(&rep)).with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `PUT /api/v1/kb/{id}/embeddings/{oid}`
pub(crate) fn handle_put_embedding(
    req: &HttpRequest,
    id: &str,
    oid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let Some(oid) = oid_str.parse::<u64>().ok().and_then(ObjectId::new) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_OBJECT_ID",
            "Invalid object id",
        );
    };
    let oid_num = oid.get();
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let model = body
        .get("model")
        .and_then(JsonValue::as_str)
        .unwrap_or("external")
        .to_string();
    let Some(arr) = body.get("vector").and_then(JsonValue::as_array) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_VECTOR",
            "Field 'vector' (array of floats) is required",
        );
    };
    let vector: Vec<f32> = arr
        .iter()
        .filter_map(JsonValue::as_f64)
        .map(|f| f as f32)
        .collect();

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

    if let Err(e) = staged.set_embedding(oid, model, vector) {
        return map_abrial_error(e);
    }
    let rec_json = staged
        .get_embedding(oid)
        .map(embedding_record_to_json)
        .unwrap_or_else(|| "null".to_string());
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "set_embedding",
        format!("Updated embedding for object #{oid_num}"),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"embedding\":{}}}",
        rev, rec_json
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/neuro/search`
pub(crate) fn handle_neuro_search(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(query) = body
        .get("query")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_QUERY",
            "Field 'query' text is required",
        );
    };
    let class_filter = body
        .get("class")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let top_k = body
        .get("top_k")
        .and_then(JsonValue::as_u64)
        .unwrap_or(10)
        .clamp(1, 100) as usize;
    let min_sim = body
        .get("min_similarity")
        .and_then(JsonValue::as_f64)
        .unwrap_or(-1.0);

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws
        .network
        .semantic_nearest(query, class_filter, top_k, min_sim)
    {
        Ok(hits) => {
            let items: Vec<String> = hits.iter().map(semantic_hit_to_json).collect();
            HttpResponse::ok_json(format!(
                "{{\"query\":{},\"count\":{},\"hits\":[{}]}}",
                json_str(query),
                hits.len(),
                items.join(",")
            ))
            .with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/neuro/compile-rule`
pub(crate) fn handle_nl_compile_rule(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(prompt) = body
        .get("prompt")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_PROMPT",
            "Field 'prompt' (RU/EN natural language rule description) is required",
        );
    };
    let rule_name = body
        .get("rule_name")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let priority = body
        .get("priority")
        .and_then(JsonValue::as_i64)
        .map(|v| v as i32);
    let apply = body
        .get("apply")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let examples: Vec<NlRuleExample> = body
        .get("examples")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let trigger_expr = e
                        .get("trigger_expr")
                        .and_then(JsonValue::as_str)?
                        .to_string();
                    let label = e
                        .get("label")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("example")
                        .to_string();
                    let setup_facts = e
                        .get("setup_facts")
                        .and_then(JsonValue::as_array)
                        .map(|s| {
                            s.iter()
                                .filter_map(JsonValue::as_str)
                                .map(String::from)
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(NlRuleExample {
                        label,
                        setup_facts,
                        trigger_expr,
                        is_event: e
                            .get("is_event")
                            .and_then(JsonValue::as_bool)
                            .unwrap_or(false),
                        expect_query: e
                            .get("expect_query")
                            .and_then(JsonValue::as_str)
                            .map(String::from),
                        expect_empty: e
                            .get("expect_empty")
                            .and_then(JsonValue::as_str)
                            .map(String::from),
                        expect_rollback: e
                            .get("expect_rollback")
                            .and_then(JsonValue::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if apply {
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
        let report = match staged.compile_nl_to_rule(prompt, rule_name, priority, &examples) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        };
        if !report.all_verified {
            return HttpResponse::json(
                422,
                "Unprocessable Entity",
                format!(
                    "{{\"applied\":false,\"report\":{}}}",
                    nl_compile_report_to_json(&report)
                ),
            );
        }
        if let Err(e) = load_ddl(&mut staged, &report.generated_ddl, false) {
            return map_abrial_error(e);
        }
        let rev = match mgr.commit_staged_mutation(
            id,
            staged,
            "nl_compile_apply",
            format!("Applied verified NL rule '{}'", report.rule_name),
            1,
            0,
        ) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        };
        return HttpResponse::ok_json(format!(
            "{{\"applied\":true,\"revision\":{},\"report\":{}}}",
            rev,
            nl_compile_report_to_json(&report)
        ))
        .with_revision_etag(rev);
    }

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    match ws
        .network
        .compile_nl_to_rule(prompt, rule_name, priority, &examples)
    {
        Ok(rep) => HttpResponse::ok_json(format!(
            "{{\"applied\":false,\"report\":{}}}",
            nl_compile_report_to_json(&rep)
        ))
        .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `GET /api/v1/kb/{id}/matrix2d?row_class=...&col_class=...[&cell_link=...]`
pub(crate) fn handle_matrix2d(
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

    let row_class = req
        .query
        .get("row_class")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let col_class = req
        .query
        .get("col_class")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let cell_link = req
        .query
        .get("cell_link")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    // Auto-select first user classes if not explicitly provided so UI opens cleanly with zero config!
    let mut user_classes: Vec<String> = ws
        .network
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| c.name.clone())
        .collect();
    user_classes.sort();

    let resolved_row = row_class
        .map(String::from)
        .or_else(|| user_classes.first().cloned());
    let resolved_col = col_class
        .map(String::from)
        .or_else(|| user_classes.get(1).cloned())
        .or_else(|| user_classes.first().cloned());

    let (Some(rc), Some(cc)) = (resolved_row, resolved_col) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "NO_USER_CLASSES",
            "Workspace has no user classes to project into a 2D card matrix",
        );
    };

    match ws.network.project_2d_matrix(&rc, &cc, cell_link) {
        Ok(m) => HttpResponse::ok_json(matrix2d_to_json(&m)).with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/matrix2d/combine`
pub(crate) fn handle_matrix2d_combine(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(oid_a) = body
        .get("object_a")
        .and_then(JsonValue::as_u64)
        .and_then(ObjectId::new)
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_OBJECT_A",
            "Field 'object_a' (positive numeric ObjectId) is required",
        );
    };
    let Some(oid_b) = body
        .get("object_b")
        .and_then(JsonValue::as_u64)
        .and_then(ObjectId::new)
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_OBJECT_B",
            "Field 'object_b' (positive numeric ObjectId) is required",
        );
    };
    let Some(target_name) = body
        .get("target_name")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_TARGET_NAME",
            "Field 'target_name' is required",
        );
    };
    let run_rules = body
        .get("run_rules")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    // Pilot Stage 0: no rule bypass in a rules-enforced workspace.
    if let Some(resp) = crate::router::reject_rule_bypass(&mgr, id, run_rules) {
        return resp;
    }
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

    let report = match staged.combine_cards(oid_a, oid_b, target_name, run_rules) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let rep_json = combine_cards_report_to_json(&report);
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "combine_cards",
        format!(
            "Combined cards '{}' + '{}' -> '{}' (score {:.1}/10)",
            report.source_a, report.source_b, report.target_name, report.combined_score_10
        ),
        report.facts_written,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"report\":{}}}",
        rev, rep_json
    ))
    .with_revision_etag(rev)
}

/// `GET /api/v1/kb/{id}/crdt/state`
pub(crate) fn handle_crdt_state(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let ops: Vec<String> = ws.crdt.all_ops().iter().map(crdt_op_to_json).collect();
    HttpResponse::ok_json(format!(
        "{{\"workspace_id\":{},\"peer_id\":{},\"clock\":{},\"revision\":{},\"ops\":[{}]}}",
        json_str(id),
        json_str(&ws.crdt.peer_id),
        ws.crdt.clock,
        ws.revision,
        ops.join(",")
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/crdt/sync`
pub(crate) fn handle_crdt_sync(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let since_clock = body
        .get("since_clock")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0);
    let run_rules = body
        .get("run_rules")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let mut remote_ops = Vec::new();
    if let Some(arr) = body.get("ops").and_then(JsonValue::as_array) {
        for item in arr {
            match parse_crdt_op_json(item) {
                Ok(op) => remote_ops.push(op),
                Err(e) => {
                    return HttpResponse::error_json(400, "Bad Request", "INVALID_CRDT_OP", &e);
                }
            }
        }
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    // Pilot Stage 0: no rule bypass in a rules-enforced workspace.
    if let Some(resp) = crate::router::reject_rule_bypass(&mgr, id, run_rules) {
        return resp;
    }
    let Some((current_rev, mut staged, mut crdt_copy)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.clone(), ws.crdt.clone()))
    else {
        return kb_not_found(id);
    };

    let report = match crdt_copy.sync_remote(&mut staged, &remote_ops, since_clock, run_rules) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let rep_json = crdt_sync_report_to_json(&report);
    let stats_json = stats_to_json(&staged.stats());

    let rev = if report.applied_count > 0 {
        let rev_new = match mgr.commit_staged_mutation(
            id,
            staged,
            "crdt_sync",
            format!(
                "CRDT sync applied {} op(s), {} conflict(s) (clock={})",
                report.applied_count,
                report.conflicts.len(),
                report.server_clock
            ),
            report.applied_count,
            0,
        ) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        };
        if let Some(ws) = mgr.workspaces.get_mut(id) {
            ws.crdt = crdt_copy;
        }
        rev_new
    } else {
        if let Some(ws) = mgr.workspaces.get_mut(id) {
            ws.crdt = crdt_copy;
        }
        current_rev
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"report\":{},\"stats\":{}}}",
        rev, rep_json, stats_json
    ))
    .with_revision_etag(rev)
}

/// Builds a single SSE snapshot payload (`GET /api/v1/kb/{id}/events/stream?once=1`).
pub(crate) fn handle_events_sse_once(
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
    let data = sse_state_payload(
        ws.id.as_str(),
        ws.revision,
        ws.crdt.clock,
        ws.network.stats().total_facts,
    );
    let body = format!("retry: 2000\nevent: state\ndata: {data}\n\n");
    HttpResponse {
        status: 200,
        reason: "OK",
        content_type: "text/event-stream; charset=utf-8",
        body: body.into_bytes(),
        etag: None,
        extra_headers: vec![
            ("Cache-Control".to_string(), "no-cache".to_string()),
            ("X-Accel-Buffering".to_string(), "no".to_string()),
        ],
    }
}

fn sse_state_payload(ws_id: &str, revision: u64, crdt_clock: u64, facts: usize) -> String {
    format!(
        "{{\"workspace_id\":{},\"revision\":{},\"crdt_clock\":{},\"total_facts\":{},\"ts\":{}}}",
        json_str(ws_id),
        revision,
        crdt_clock,
        facts,
        now_unix_i64()
    )
}

/// Streams real-time Server-Sent Events (`GET /api/v1/kb/{id}/events/stream`) directly on `TcpStream`,
/// sending immediate workspace state plus live revision/CRDT updates for up to 8 seconds before cleanly
/// closing (so browser `EventSource` seamlessly reconnects and worker threads are never starved).
pub(crate) fn stream_sse_connection(
    stream: &mut TcpStream,
    req: &HttpRequest,
    ws_id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
    cors_origin: &str,
    shutdown: &AtomicBool,
) -> u16 {
    let once = req.query_bool("once", false);
    let snapshot = {
        let Ok(mgr) = state.read() else {
            let resp = HttpResponse::error_json(
                503,
                "Service Unavailable",
                "STATE_LOCK_POISONED",
                "Server state lock is poisoned",
            );
            let _ = resp.write_to(stream, cors_origin);
            return 503;
        };
        let Some(ws) = mgr.workspaces.get(ws_id) else {
            let resp = kb_not_found(ws_id);
            let _ = resp.write_to(stream, cors_origin);
            return 404;
        };
        (ws.revision, ws.crdt.clock, ws.network.stats().total_facts)
    };

    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: text/event-stream; charset=utf-8\r\n\
         Cache-Control: no-cache\r\n\
         X-Accel-Buffering: no\r\n\
         Access-Control-Allow-Origin: {cors_origin}\r\n\
         Access-Control-Allow-Headers: Content-Type, Authorization, X-API-Key, If-Match\r\n\
         Connection: close\r\n\
         \r\n"
    );
    if stream.write_all(header.as_bytes()).is_err() {
        return 200;
    }

    let (mut last_rev, mut last_clock, facts) = snapshot;
    let first = format!(
        "retry: 2000\nevent: state\ndata: {}\n\n",
        sse_state_payload(ws_id, last_rev, last_clock, facts)
    );
    if stream.write_all(first.as_bytes()).is_err() || stream.flush().is_err() {
        return 200;
    }
    if once {
        return 200;
    }

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut tick = 0u32;
    while Instant::now() < deadline && !shutdown.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(250));
        tick += 1;
        let current = {
            let Ok(mgr) = state.read() else {
                break;
            };
            mgr.workspaces
                .get(ws_id)
                .map(|ws| (ws.revision, ws.crdt.clock, ws.network.stats().total_facts))
        };
        let Some((rev, clk, total_facts)) = current else {
            let _ =
                stream.write_all(b"event: closed\ndata: {\"reason\":\"workspace_deleted\"}\n\n");
            let _ = stream.flush();
            break;
        };
        if rev != last_rev || clk != last_clock {
            last_rev = rev;
            last_clock = clk;
            let frame = format!(
                "event: update\ndata: {}\n\n",
                sse_state_payload(ws_id, rev, clk, total_facts)
            );
            if stream.write_all(frame.as_bytes()).is_err() || stream.flush().is_err() {
                break;
            }
        } else if tick % 12 == 0 {
            if stream.write_all(b": keepalive\n\n").is_err() || stream.flush().is_err() {
                break;
            }
        }
    }
    200
}
