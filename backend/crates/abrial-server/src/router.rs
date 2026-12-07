use crate::diff::diff_lines;
use crate::http::{HttpRequest, HttpResponse};
use crate::metrics::ServerMetrics;
use crate::openapi::{openapi_spec_json, DOCS_HTML};
use crate::persistence::verify_journal_chain;
use crate::state::{BranchRecord, Workspace, WorkspaceManager};
use abrial_core::ddl::ast::Statement;
use abrial_core::ddl::resolve_fact_args;
use abrial_core::json::{
    analysis_report_to_json, aspect_summary_to_json, association_def_to_json, class_def_to_json,
    custom_primitive_to_json, fact_provenance_to_json, fact_record_to_json, graph_payload_to_json,
    hypertable_page_to_json, impact_report_to_json, json_opt_str, json_str, link_def_to_json,
    load_report_to_json, merge_report_to_json, nav_virtual_tuple_to_json, object_form_to_json,
    query_plan_to_json, query_result_to_json, rule_def_to_json, stats_to_json,
    test_suite_report_to_json, tx_report_to_json, tx_trace_event_to_json,
    ukif_import_report_to_json, why_not_report_to_json,
};
use abrial_core::{
    export_ddl_scoped, export_ukif, import_ukif, load_ddl, load_statements, parse_ddl, parse_json,
    AbrialError, CustomPrimitiveDef, ExportScope, FactId, GraphMode, GraphQuery, HypertableQuery,
    JsonValue, LinkType, MergeStrategy, Network, NucleoConfig, ObjectId, PrimParamSpec,
    QueryOptions, TxReport, Value,
};
use abrial_macro::{
    delete_db_macro, eval_method, eval_template, list_db_macros, upsert_db_macro, MacroError,
    MacroOptions, DEFAULT_MAX_STEPS, HARD_MAX_STEPS,
};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Routes an HTTP request against `/api/v1/*`, `/metrics`, or optional static frontend files.
pub fn handle_request(
    req: &HttpRequest,
    state: &Arc<RwLock<WorkspaceManager>>,
    static_dir: Option<&Path>,
) -> HttpResponse {
    handle_request_with_metrics(req, state, static_dir, None)
}

/// Routes an HTTP request with an optional live `ServerMetrics` collector for `GET /metrics`.
pub fn handle_request_with_metrics(
    req: &HttpRequest,
    state: &Arc<RwLock<WorkspaceManager>>,
    static_dir: Option<&Path>,
    metrics: Option<&ServerMetrics>,
) -> HttpResponse {
    if req.method == "OPTIONS" {
        return HttpResponse::no_content();
    }

    let path = req.path.trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    if req.method == "GET" && segments.as_slice() == ["metrics"] {
        return render_metrics_response(state, metrics);
    }

    if segments.len() >= 2 && segments[0] == "api" && segments[1] == "v1" {
        return handle_api_v1(req, &segments[2..], state, metrics);
    }

    if let Some(dir) = static_dir {
        if req.method == "GET" {
            return serve_static(dir, &req.path);
        }
    }

    HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "Endpoint not found")
}

fn render_metrics_response(
    state: &Arc<RwLock<WorkspaceManager>>,
    metrics: Option<&ServerMetrics>,
) -> HttpResponse {
    let body = match metrics {
        Some(m) => m.render_prometheus(state),
        None => ServerMetrics::new().render_prometheus(state),
    };
    HttpResponse::prometheus(body)
}

fn handle_api_v1(
    req: &HttpRequest,
    segs: &[&str],
    state: &Arc<RwLock<WorkspaceManager>>,
    metrics: Option<&ServerMetrics>,
) -> HttpResponse {
    match (req.method.as_str(), segs) {
        // GET /api/v1/metrics
        ("GET", ["metrics"]) => render_metrics_response(state, metrics),

        // GET /api/v1/openapi.json
        ("GET", ["openapi.json"]) => HttpResponse::ok_json(openapi_spec_json()),

        // GET /api/v1/docs
        ("GET", ["docs"]) => HttpResponse::html(200, "OK", DOCS_HTML.to_string()),

        // Pilot Stage 0: GET /api/v1/auth/whoami — who the server thinks the caller is.
        ("GET", ["auth", "whoami"]) => handle_whoami(),

        // Pilot Stage 0: POST /api/v1/kb/{id}/policy — rules-enforced workspace policy (Admin).
        ("POST", ["kb", id, "policy"]) => handle_set_policy(req, id, state),

        // GET /api/v1/health
        ("GET", ["health"]) => {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            match state.read() {
                Ok(m) => HttpResponse::ok_json(format!(
                    "{{\"status\":\"healthy\",\"version\":{},\"engine\":\"abrial-core\",\"workspaces\":{},\"persistent\":{},\"timestamp\":{}}}",
                    json_str(env!("CARGO_PKG_VERSION")),
                    m.workspaces.len(),
                    m.is_persistent(),
                    ts
                )),
                Err(_) => HttpResponse::json(
                    503,
                    "Service Unavailable",
                    format!(
                        "{{\"status\":\"degraded\",\"reason\":\"state_lock_poisoned\",\"version\":{},\"engine\":\"abrial-core\",\"timestamp\":{}}}",
                        json_str(env!("CARGO_PKG_VERSION")),
                        ts
                    ),
                ),
            }
        }

        // GET /api/v1/kb
        ("GET", ["kb"]) => {
            let mgr = match read_state(state) {
                Ok(g) => g,
                Err(resp) => return resp,
            };
            let items: Vec<String> = mgr
                .workspaces
                .values()
                .map(workspace_summary_json)
                .collect();
            HttpResponse::ok_json(format!(
                "{{\"knowledge_bases\":[{}],\"count\":{}}}",
                items.join(","),
                items.len()
            ))
        }

        // POST /api/v1/kb
        ("POST", ["kb"]) => handle_create_kb(req, state),

        // GET /api/v1/kb/{id}
        ("GET", ["kb", id]) => handle_inspect_kb(req, id, state),

        // DELETE /api/v1/kb/{id}
        ("DELETE", ["kb", id]) => {
            let mut mgr = match write_state(state) {
                Ok(g) => g,
                Err(resp) => return resp,
            };
            let Some(current_rev) = mgr.workspaces.get(*id).map(|ws| ws.revision) else {
                return kb_not_found(id);
            };
            if let Some(resp) = check_if_match(req, current_rev) {
                return resp;
            }
            match mgr.delete(id) {
                Ok(true) => HttpResponse::no_content(),
                Ok(false) => kb_not_found(id),
                Err(e) => map_abrial_error(e),
            }
        }

        // GET /api/v1/kb/{id}/history
        ("GET", ["kb", id, "history"]) => handle_history(req, id, state),

        // GET /api/v1/kb/{id}/revisions
        ("GET", ["kb", id, "revisions"]) => handle_list_revisions(id, state),

        // GET /api/v1/kb/{id}/diff
        ("GET", ["kb", id, "diff"]) => handle_diff_revisions(req, id, state),

        // POST /api/v1/kb/{id}/revisions/{rev}/restore
        ("POST", ["kb", id, "revisions", rev_str, "restore"]) => {
            handle_restore_revision(req, id, rev_str, state)
        }

        // POST /api/v1/kb/{id}/list/move
        ("POST", ["kb", id, "list", "move"]) => handle_move_list_fact(req, id, state),

        // POST /api/v1/kb/{id}/undo
        ("POST", ["kb", id, "undo"]) => handle_undo_redo_reset(req, id, state, HistoryAction::Undo),

        // POST /api/v1/kb/{id}/redo
        ("POST", ["kb", id, "redo"]) => handle_undo_redo_reset(req, id, state, HistoryAction::Redo),

        // POST /api/v1/kb/{id}/reset
        ("POST", ["kb", id, "reset"]) => {
            handle_undo_redo_reset(req, id, state, HistoryAction::Reset)
        }

        // POST /api/v1/kb/{id}/ddl
        ("POST", ["kb", id, "ddl"]) => handle_load_ddl(req, id, state),

        // GET /api/v1/kb/{id}/export?scope=all|struct|data|classes|links&format=json|text
        ("GET", ["kb", id, "export"]) => {
            let mgr = match read_state(state) {
                Ok(g) => g,
                Err(resp) => return resp,
            };
            let Some(ws) = mgr.workspaces.get(*id) else {
                return kb_not_found(id);
            };
            let scope_raw = req.query.get("scope").map(String::as_str).unwrap_or("all");
            let Some(scope) = ExportScope::from_str_name(scope_raw) else {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_SCOPE",
                    &format!(
                        "Invalid export scope '{scope_raw}' (expected: all, struct, data, classes, links)"
                    ),
                );
            };
            let ddl = export_ddl_scoped(&ws.network, scope);
            if req.query.get("format").map(String::as_str) == Some("json") {
                HttpResponse::ok_json(format!(
                    "{{\"id\":{},\"revision\":{},\"scope\":{},\"ddl\":{}}}",
                    json_str(id),
                    ws.revision,
                    json_str(scope.as_str()),
                    json_str(&ddl)
                ))
                .with_revision_etag(ws.revision)
            } else {
                HttpResponse::text(200, "OK", ddl).with_revision_etag(ws.revision)
            }
        }

        // GET /api/v1/kb/{id}/graph
        ("GET", ["kb", id, "graph"]) => {
            let mgr = match read_state(state) {
                Ok(g) => g,
                Err(resp) => return resp,
            };
            let Some(ws) = mgr.workspaces.get(*id) else {
                return kb_not_found(id);
            };
            let mode = req
                .query
                .get("mode")
                .map(|s| GraphMode::from_str_name(s))
                .unwrap_or(GraphMode::Data);
            let include_nucleo = req.query_bool("include_nucleo", false);
            let limit = req.query_usize("limit", 300).clamp(1, 2000);
            let search = req
                .query
                .get("search")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let relation = req
                .query
                .get("relation")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let class_filter = req
                .query
                .get("class")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let focus_object_id = req
                .query
                .get("focus")
                .and_then(|s| s.trim().parse::<u64>().ok());
            let hops = req.query_usize("hops", 1).clamp(1, 3);
            let payload = ws.network.to_graph_filtered(&GraphQuery {
                mode,
                include_nucleo,
                limit,
                search,
                relation,
                class_filter,
                focus_object_id,
                hops,
            });
            HttpResponse::ok_json(graph_payload_to_json(&payload)).with_revision_etag(ws.revision)
        }

        // GET /api/v1/kb/{id}/facts
        ("GET", ["kb", id, "facts"]) => handle_list_facts(req, id, state),

        // POST /api/v1/kb/{id}/facts
        ("POST", ["kb", id, "facts"]) => handle_assert_fact(req, id, state, false),

        // DELETE /api/v1/kb/{id}/facts/{fact_id}
        ("DELETE", ["kb", id, "facts", fid_str]) => handle_delete_fact(req, id, fid_str, state),

        // POST /api/v1/kb/{id}/events
        ("POST", ["kb", id, "events"]) => handle_assert_fact(req, id, state, true),

        // POST /api/v1/kb/{id}/query
        ("POST", ["kb", id, "query"]) => handle_query(req, id, state),

        // GET /api/v1/kb/{id}/objects
        ("GET", ["kb", id, "objects"]) => handle_list_objects(req, id, state),

        // POST /api/v1/kb/{id}/objects
        ("POST", ["kb", id, "objects"]) => handle_create_object(req, id, state),

        // PATCH /api/v1/kb/{id}/objects/{oid}
        ("PATCH", ["kb", id, "objects", oid_str]) => handle_patch_object(req, id, oid_str, state),

        // DELETE /api/v1/kb/{id}/objects/{oid}
        ("DELETE", ["kb", id, "objects", oid_str]) => handle_delete_object(req, id, oid_str, state),

        // POST /api/v1/kb/{id}/unary/toggle
        ("POST", ["kb", id, "unary", "toggle"]) => handle_toggle_unary(req, id, state),

        // DELETE /api/v1/kb/{id}/schema/isa/{sub}/{sup}
        ("DELETE", ["kb", id, "schema", "isa", sub, sup]) => {
            handle_remove_isa(req, id, sub, sup, state)
        }

        // DELETE /api/v1/kb/{id}/schema/{kind}/{name}
        ("DELETE", ["kb", id, "schema", kind, name]) => {
            handle_delete_schema(req, id, kind, name, state)
        }

        // GET /api/v1/kb/{id}/nav/{obj_id}
        ("GET", ["kb", id, "nav", oid_str]) => handle_nav_object(req, id, oid_str, state),

        // DELETE /api/v1/kb/{id}/nav/{obj_id}/aspects/{link}/{aspect}
        ("DELETE", ["kb", id, "nav", oid_str, "aspects", link_name, aspect_name]) => {
            handle_clear_aspect_links(req, id, oid_str, link_name, aspect_name, state)
        }

        // POST /api/v1/kb/{id}/macro/eval
        ("POST", ["kb", id, "macro", "eval"]) => handle_macro_eval(req, id, state),

        // GET /api/v1/kb/{id}/macros
        ("GET", ["kb", id, "macros"]) => handle_list_macros(id, state),

        // PUT /api/v1/kb/{id}/macros/{name}
        ("PUT", ["kb", id, "macros", raw_name]) => handle_put_macro(req, id, raw_name, state),

        // DELETE /api/v1/kb/{id}/macros/{name}
        ("DELETE", ["kb", id, "macros", raw_name]) => handle_delete_macro(req, id, raw_name, state),

        // PATCH /api/v1/kb/{id}/rules/{name}
        ("PATCH", ["kb", id, "rules", rule_name]) => handle_patch_rule(req, id, rule_name, state),

        // GET /api/v1/kb/{id}/analysis[?impact=<rel>]
        ("GET", ["kb", id, "analysis"]) => handle_analysis(req, id, state),

        // POST /api/v1/kb/{id}/tests/run
        ("POST", ["kb", id, "tests", "run"]) => handle_run_tests(id, state),

        // POST /api/v1/kb/{id}/explain
        ("POST", ["kb", id, "explain"]) => handle_explain(req, id, state),

        // GET /api/v1/kb/{id}/facts/{fid}/why
        ("GET", ["kb", id, "facts", fid_str, "why"]) => handle_why_fact(id, fid_str, state),

        // POST /api/v1/kb/{id}/why-not
        ("POST", ["kb", id, "why-not"]) => handle_why_not(req, id, state),

        // GET /api/v1/kb/{id}/provenance/verify
        ("GET", ["kb", id, "provenance", "verify"]) => handle_verify_provenance(id, state),

        // GET /api/v1/kb/{id}/branches
        ("GET", ["kb", id, "branches"]) => handle_list_branches(id, state),

        // POST /api/v1/kb/{id}/branches
        ("POST", ["kb", id, "branches"]) => handle_create_branch(req, id, state),

        // POST /api/v1/kb/{id}/branches/merge
        ("POST", ["kb", id, "branches", "merge"]) => handle_merge_branch(req, id, state),

        // POST /api/v1/kb/{id}/branches/{name}/checkout
        ("POST", ["kb", id, "branches", name, "checkout"]) => {
            handle_checkout_branch(req, id, name, state)
        }

        // DELETE /api/v1/kb/{id}/branches/{name}
        ("DELETE", ["kb", id, "branches", name]) => handle_delete_branch(req, id, name, state),

        // GET /api/v1/kb/{id}/views/class/{class_name}
        ("GET", ["kb", id, "views", "class", class_name]) => {
            handle_class_hypertable(req, id, class_name, state)
        }

        // GET /api/v1/kb/{id}/views/object/{oid}/form
        ("GET", ["kb", id, "views", "object", oid_str, "form"]) => {
            handle_object_form(id, oid_str, state)
        }

        // GET /api/v1/kb/{id}/primitives
        ("GET", ["kb", id, "primitives"]) => handle_list_primitives(id, state),

        // POST /api/v1/kb/{id}/primitives
        ("POST", ["kb", id, "primitives"]) => handle_upsert_primitive(req, id, state),

        // DELETE /api/v1/kb/{id}/primitives/{name}
        ("DELETE", ["kb", id, "primitives", name]) => handle_delete_primitive(req, id, name, state),

        // GET /api/v1/kb/{id}/ukif
        ("GET", ["kb", id, "ukif"]) => handle_export_ukif(id, state),

        // POST /api/v1/kb/{id}/ukif
        ("POST", ["kb", id, "ukif"]) => handle_import_ukif(req, id, state),

        // Stage 9D: Temporal Core & LTL
        ("POST", ["kb", id, "temporal", "query"]) => {
            crate::stage9d::handle_temporal_query(req, id, state)
        }
        ("POST", ["kb", id, "temporal", "sweep"]) => {
            crate::stage9d::handle_temporal_sweep(req, id, state)
        }
        ("POST", ["kb", id, "temporal", "ltl"]) => {
            crate::stage9d::handle_temporal_ltl(req, id, state)
        }

        // Stage 9D: 5-Factor Confidence & Causal do-Calculus / RCA
        ("PUT", ["kb", id, "facts", fid_str, "meta"]) => {
            crate::stage9d::handle_set_fact_meta(req, id, fid_str, state)
        }
        ("GET", ["kb", id, "facts", fid_str, "confidence"]) => {
            crate::stage9d::handle_get_fact_confidence(req, id, fid_str, state)
        }
        ("POST", ["kb", id, "causal", "intervene"]) => {
            crate::stage9d::handle_causal_intervene(req, id, state)
        }
        ("POST", ["kb", id, "causal", "rca"]) => crate::stage9d::handle_causal_rca(req, id, state),

        // Stage 9D: Neuro-Symbolic Embeddings, Search & Verified NL->DDL Rule Compiler
        ("PUT", ["kb", id, "embeddings", oid_str]) => {
            crate::stage9d::handle_put_embedding(req, id, oid_str, state)
        }
        ("POST", ["kb", id, "neuro", "search"]) => {
            crate::stage9d::handle_neuro_search(req, id, state)
        }
        ("POST", ["kb", id, "neuro", "compile-rule"]) => {
            crate::stage9d::handle_nl_compile_rule(req, id, state)
        }

        // Stage 9D: AI2DTab 2D Card-Matrix & Combine
        ("GET", ["kb", id, "matrix2d"]) => crate::stage9d::handle_matrix2d(req, id, state),
        ("POST", ["kb", id, "matrix2d", "combine"]) => {
            crate::stage9d::handle_matrix2d_combine(req, id, state)
        }

        // Stage 9D: Lamport-Clock CRDT & SSE Snapshot fallback
        ("GET", ["kb", id, "crdt", "state"]) => crate::stage9d::handle_crdt_state(id, state),
        ("POST", ["kb", id, "crdt", "sync"]) => crate::stage9d::handle_crdt_sync(req, id, state),
        ("GET", ["kb", id, "events", "stream"]) => {
            crate::stage9d::handle_events_sse_once(id, state)
        }

        // Stage 10: Reversible Graph-Matrix Specification & Evidence Workbench
        ("POST", ["kb", id, "matrix-graph", "project"]) => {
            crate::stage10::handle_matrix_graph_project(req, id, state)
        }
        ("POST", ["kb", id, "matrix-graph", "verify"]) => {
            crate::stage10::handle_matrix_graph_verify(req, id, state)
        }
        ("POST", ["kb", id, "matrix-graph", "impact"]) => {
            crate::stage10::handle_matrix_graph_impact(req, id, state)
        }
        // Pilot Stage 0: hash-based drift check over any `*Anchor` link.
        ("POST", ["kb", id, "matrix-graph", "drift"]) => {
            crate::stage10::handle_matrix_graph_drift(req, id, state)
        }
        ("POST", ["kb", id, "matrix-graph", "compare"]) => {
            crate::stage10::handle_matrix_graph_compare(req, id, state)
        }

        // Stage 11: Cryptographic Trust (Ed25519 + Human vs Machine) & 5-Level Audience Provenance
        ("GET", ["kb", id, "trust", "actors"]) => {
            crate::stage11::handle_list_trust_actors(id, state)
        }
        ("POST", ["kb", id, "trust", "actors"]) => {
            crate::stage11::handle_register_trust_actor(req, id, state)
        }
        ("POST", ["kb", id, "trust", "actors", actor_id, "revoke"]) => {
            crate::stage11::handle_revoke_trust_actor(req, id, actor_id, state)
        }
        ("GET", ["kb", id, "trust", "proposals"]) => {
            crate::stage11::handle_list_trust_proposals(req, id, state)
        }
        ("POST", ["kb", id, "trust", "proposals"]) => {
            crate::stage11::handle_submit_trust_proposal(req, id, state)
        }
        ("POST", ["kb", id, "trust", "proposals", pid, "review"]) => {
            crate::stage11::handle_review_trust_proposal(req, id, pid, state)
        }
        ("POST", ["kb", id, "trust", "proposals", pid, "appeal"]) => {
            crate::stage11::handle_file_trust_appeal(req, id, pid, state)
        }
        ("POST", ["kb", id, "trust", "proposals", pid, "appeal", "resolve"]) => {
            crate::stage11::handle_resolve_trust_appeal(req, id, pid, state)
        }
        ("GET", ["kb", id, "trust", "audit"]) => crate::stage11::handle_trust_audit(req, id, state),
        ("POST", ["kb", id, "trust", "demo-seed"]) => {
            crate::stage11::handle_trust_demo_seed(req, id, state)
        }
        ("POST", ["kb", id, "provenance", "levels"]) => {
            crate::stage11::handle_provenance_levels(req, id, state)
        }

        // Stage 12: 4-Beat AI2DTab Dialog Pipeline (L1 -> PLANT -> L2 -> ACCEPT -> L3 -> RUN -> L4, FETCH)
        ("GET", ["kb", id, "dialog4"]) => crate::stage12::handle_get_dialog4(id, state),
        ("POST", ["kb", id, "dialog4", "command"]) => {
            crate::stage12::handle_dialog4_command(req, id, state)
        }
        ("POST", ["kb", id, "dialog4", "distill"]) => {
            crate::stage12::handle_dialog4_distill(req, id, state)
        }
        ("POST", ["kb", id, "dialog4", "cells", cell_id, "accept"]) => {
            crate::stage12::handle_dialog4_accept_cell(req, id, cell_id, state)
        }
        ("POST", ["kb", id, "dialog4", "run"]) => {
            crate::stage12::handle_dialog4_run(req, id, state)
        }
        ("POST", ["kb", id, "dialog4", "demo-seed"]) => {
            crate::stage12::handle_dialog4_demo_seed(req, id, state)
        }

        // Stage 13: Visual Dataflow Rule/VR Builder & Living Documentation Portal
        ("GET", ["kb", id, "dataflow"]) => crate::stage13::handle_list_dataflow(id, state),
        ("POST", ["kb", id, "dataflow", "parse"]) => {
            crate::stage13::handle_parse_dataflow(req, id, state)
        }
        ("POST", ["kb", id, "dataflow", "compile"]) => {
            crate::stage13::handle_compile_dataflow(req, id, state)
        }
        ("POST", ["kb", id, "dataflow", "apply"]) => {
            crate::stage13::handle_apply_dataflow(req, id, state)
        }
        ("POST", ["kb", id, "docs", "generate"]) => {
            crate::stage13::handle_generate_living_docs(req, id, state)
        }
        ("GET", ["kb", id, "docs", "living"]) => {
            crate::stage13::handle_get_living_docs(req, id, state)
        }

        // Stage 14A: Zero-dep Streamable HTTP MCP Server & OpenAI-Compatible LLM Distill Bridge
        ("GET", ["mcp", "config"]) => crate::stage14a::handle_mcp_config(state),
        ("POST", ["mcp"]) => crate::stage14a::handle_mcp_http(req, None, state),
        ("POST", ["kb", id, "mcp"]) => crate::stage14a::handle_mcp_http(req, Some(id), state),
        ("GET", ["kb", id, "llm", "status"]) => crate::stage14a::handle_llm_status(id, state),
        ("POST", ["kb", id, "dialog4", "distill-llm"]) => {
            crate::stage14a::handle_dialog4_distill_llm(req, id, state)
        }

        // Stage 14B: Crash-Safe WAL Storage, Checkpointing, SQLite/PostgreSQL Export & Signed Backups
        ("GET", ["kb", id, "storage", "status"]) => {
            crate::stage14b::handle_storage_status(id, state)
        }
        ("POST", ["kb", id, "storage", "checkpoint"]) => {
            crate::stage14b::handle_storage_checkpoint(req, id, state)
        }
        ("GET", ["kb", id, "storage", "export-sql"]) => {
            crate::stage14b::handle_export_sql(req, id, state)
        }
        ("POST", ["kb", id, "storage", "backup"]) => {
            crate::stage14b::handle_create_backup(req, id, state)
        }
        ("POST", ["kb", id, "storage", "restore-backup"]) => {
            crate::stage14b::handle_restore_backup(req, id, state)
        }

        // Stage 14C: Real Document Ingestion (SourceAnchor + Drift) & Signed Domain Cartridge Packs
        ("POST", ["kb", id, "ingest", "document"]) => {
            crate::stage14c::handle_ingest_document(req, id, state)
        }
        ("GET", ["cartridges", "catalog"]) => crate::stage14c::handle_cartridge_catalog(),
        ("POST", ["cartridges", "verify"]) => crate::stage14c::handle_verify_cartridge(req),
        ("POST", ["kb", id, "cartridges", "export"]) => {
            crate::stage14c::handle_export_cartridge(req, id, state)
        }
        ("POST", ["kb", id, "cartridges", "install"]) => {
            crate::stage14c::handle_install_cartridge(req, id, state)
        }

        // Stage 15: Two-Stage Code Reverse-Engineering (Scope-Grep -> Structural Capture -> KB)
        ("POST", ["code", "grep-scope"]) => crate::stage15::handle_code_grep_scope(req),
        ("POST", ["code", "structural-match"]) => crate::stage15::handle_code_structural_match(req),
        ("POST", ["kb", id, "ingest", "code"]) => {
            crate::stage15::handle_ingest_code(req, id, state)
        }

        // Stage 16: Executable 4-Stage Pipeline Macro Engine (`abrial-pipeline-v1`)
        ("GET", ["pipelines", "presets"]) => crate::stage16::handle_pipeline_presets(),
        ("POST", ["kb", id, "pipeline", "run"]) => {
            crate::stage16::handle_run_pipeline(req, id, state)
        }

        // Stage 17: Formal Verification Kernel Audit (`Axiom Footprint`), Source Faithfulness & Lean 4 Export
        ("POST", ["kb", id, "formal", "audit"]) => {
            crate::stage17::handle_formal_audit(req, id, state)
        }
        ("POST", ["kb", id, "formal", "faithfulness"]) => {
            crate::stage17::handle_record_faithfulness(req, id, state)
        }
        ("GET", ["kb", id, "formal", "export-lean4"]) => {
            crate::stage17::handle_export_lean4(req, id, state)
        }

        // Stage 18: Google A2UI 1.0 (`application/a2ui+json`) Multi-Catalog Engine & Bidirectional RPC
        ("GET", ["a2ui", "catalogs"]) => crate::stage18::handle_a2ui_catalogs(),
        ("POST", ["a2ui", "validate"]) => crate::stage18::handle_a2ui_validate(req),
        ("POST", ["kb", id, "a2ui", "surface"]) => {
            crate::stage18::handle_a2ui_surface(req, id, state)
        }
        ("POST", ["kb", id, "a2ui", "rpc"]) => crate::stage18::handle_a2ui_rpc(req, id, state),

        _ => HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "API endpoint not found"),
    }
}

#[derive(Clone, Copy)]
enum HistoryAction {
    Undo,
    Redo,
    Reset,
}

pub(crate) fn read_state(
    state: &Arc<RwLock<WorkspaceManager>>,
) -> Result<std::sync::RwLockReadGuard<'_, WorkspaceManager>, HttpResponse> {
    state.read().map_err(|_| {
        HttpResponse::error_json(
            503,
            "Service Unavailable",
            "STATE_LOCK_POISONED",
            "Server state lock is poisoned",
        )
    })
}

pub(crate) fn write_state(
    state: &Arc<RwLock<WorkspaceManager>>,
) -> Result<std::sync::RwLockWriteGuard<'_, WorkspaceManager>, HttpResponse> {
    state.write().map_err(|_| {
        HttpResponse::error_json(
            503,
            "Service Unavailable",
            "STATE_LOCK_POISONED",
            "Server state lock is poisoned",
        )
    })
}

pub(crate) fn kb_not_found(id: &str) -> HttpResponse {
    HttpResponse::error_json(
        404,
        "Not Found",
        "KB_NOT_FOUND",
        &format!("Workspace '{id}' not found"),
    )
}

fn workspace_summary_json(ws: &Workspace) -> String {
    format!(
        "{{\"id\":{},\"name\":{},\"description\":{},\"preset\":{},\"strict_v16\":{},\"revision\":{},\"updated_at\":{},\"active_branch\":{},\"branches_count\":{},\"tests_count\":{},\"can_undo\":{},\"can_redo\":{},\"undo_label\":{},\"redo_label\":{},\"stats\":{},\"rules_enforced\":{}}}",
        json_str(&ws.id),
        json_str(&ws.name),
        json_str(&ws.description),
        json_str(&ws.preset),
        ws.network.config().strict_v16,
        ws.revision,
        ws.updated_at,
        json_str(&ws.active_branch),
        ws.branches.len(),
        ws.network.tests().count(),
        !ws.undo_stack.is_empty(),
        !ws.redo_stack.is_empty(),
        json_opt_str(ws.undo_label()),
        json_opt_str(ws.redo_label()),
        stats_to_json(&ws.network.stats()),
        ws.rules_enforced
    )
}

/// Pilot Stage 0: refuses `run_rules=false` for a rules-enforced workspace (HTTP 409 `RULES_ENFORCED`).
pub(crate) fn reject_rule_bypass(
    mgr: &WorkspaceManager,
    id: &str,
    run_rules: bool,
) -> Option<HttpResponse> {
    if run_rules || !mgr.workspaces.get(id).is_some_and(|ws| ws.rules_enforced) {
        return None;
    }
    Some(HttpResponse::error_json(
        409,
        "Conflict",
        "RULES_ENFORCED",
        "Workspace enforces rules: run_rules=false is not allowed",
    ))
}

/// Pilot Stage 0: `POST /api/v1/kb/{id}/policy` with `{"rules_enforced": bool}`. Admin only (RBAC),
/// and the caller must be authenticated even when it reaches this handler.
fn handle_set_policy(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(enforced) = body.get("rules_enforced").and_then(|v| v.as_bool()) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_RULES_ENFORCED",
            "Field 'rules_enforced' (boolean) is required",
        );
    };
    match crate::security::current_auth() {
        Some(auth) if auth.role >= crate::security::Role::Admin => {}
        Some(_) => {
            return HttpResponse::error_json(
                403,
                "Forbidden",
                "FORBIDDEN",
                "Changing the workspace policy needs the admin role",
            );
        }
        None => {
            return HttpResponse::error_json(
                401,
                "Unauthorized",
                "ACTOR_REQUIRED",
                "Changing the workspace policy needs an authenticated admin API key",
            );
        }
    }
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
        }
        None => return kb_not_found(id),
    }
    match mgr.set_rules_enforced(id, enforced) {
        Ok(rev) => HttpResponse::ok_json(format!(
            "{{\"ok\":true,\"revision\":{},\"workspace\":{}}}",
            rev,
            workspace_summary_json(&mgr.workspaces[id])
        ))
        .with_revision_etag(rev),
        Err(e) => map_abrial_error(e),
    }
}

pub(crate) fn check_if_match(req: &HttpRequest, current_rev: u64) -> Option<HttpResponse> {
    match req.if_match_revision() {
        Ok(Some(expected)) if expected != current_rev => Some(HttpResponse::json(
            409,
            "Conflict",
            format!(
                "{{\"error\":{{\"code\":\"REVISION_CONFLICT\",\"message\":{},\"expected_revision\":{},\"current_revision\":{}}}}}",
                json_str(&format!(
                    "Workspace revision mismatch: expected {expected}, current is {current_rev}"
                )),
                expected,
                current_rev
            ),
        )),
        Ok(_) => None,
        Err(msg) => Some(HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_IF_MATCH",
            &msg,
        )),
    }
}

pub(crate) fn parse_json_body(req: &HttpRequest) -> Result<abrial_core::JsonValue, HttpResponse> {
    let text = req
        .body_str()
        .map_err(|e| HttpResponse::error_json(400, "Bad Request", "INVALID_UTF8", &e))?;
    parse_json(text).map_err(|e| HttpResponse::error_json(400, "Bad Request", "INVALID_JSON", &e))
}

fn handle_create_kb(req: &HttpRequest, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(name) = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_NAME",
            "Field 'name' is required",
        );
    };
    let description = body
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let preset = body
        .get("preset")
        .and_then(|v| v.as_str())
        .unwrap_or("empty");
    let strict_v16 = body
        .get("strict_v16")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let initial_ddl = body.get("ddl").and_then(|v| v.as_str());
    // Pilot Stage 0: optional rules-enforced policy at creation (needs an authenticated admin).
    let rules_enforced = body
        .get("rules_enforced")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if rules_enforced
        && !crate::security::current_auth().is_some_and(|a| a.role >= crate::security::Role::Admin)
    {
        return HttpResponse::error_json(
            401,
            "Unauthorized",
            "ACTOR_REQUIRED",
            "Creating a rules-enforced workspace needs an authenticated admin API key",
        );
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    match mgr.create(
        name,
        description,
        preset,
        NucleoConfig { strict_v16 },
        initial_ddl,
    ) {
        Ok(ws) => {
            if rules_enforced {
                let new_id = ws.id.clone();
                if let Err(e) = mgr.set_rules_enforced(&new_id, true) {
                    return map_abrial_error(e);
                }
                let ws = &mgr.workspaces[&new_id];
                return HttpResponse::created_json(workspace_summary_json(ws))
                    .with_revision_etag(ws.revision);
            }
            HttpResponse::created_json(workspace_summary_json(ws)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_inspect_kb(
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
    let include_nucleo = req.query_bool("include_nucleo", false);
    let net = &ws.network;
    let classes: Vec<String> = net
        .classes()
        .filter(|c| include_nucleo || !c.is_nucleo)
        .map(|c| class_def_to_json(net, c))
        .collect();
    let links: Vec<String> = net
        .links()
        .filter(|l| (include_nucleo || !l.is_nucleo) && l.ltype != LinkType::Event)
        .map(link_def_to_json)
        .collect();
    let associations: Vec<String> = net.associations().map(association_def_to_json).collect();
    let rules: Vec<String> = net.rules().map(rule_def_to_json).collect();
    let metadata: Vec<String> = net
        .v3_metadata()
        .into_iter()
        .map(|(rel, target, text)| {
            format!(
                "{{\"relation\":{},\"target\":{},\"text\":{}}}",
                json_str(&rel),
                json_str(&target),
                json_str(&text)
            )
        })
        .collect();
    let saved_revs: Vec<String> = ws
        .saved_revisions()
        .into_iter()
        .map(|r| r.to_string())
        .collect();

    HttpResponse::ok_json(format!(
        "{{\"id\":{},\"name\":{},\"description\":{},\"preset\":{},\"strict_v16\":{},\"revision\":{},\"updated_at\":{},\"can_undo\":{},\"can_redo\":{},\"undo_label\":{},\"redo_label\":{},\"revisions\":[{}],\"metadata\":[{}],\"stats\":{},\"classes\":[{}],\"links\":[{}],\"associations\":[{}],\"rules\":[{}],\"rules_enforced\":{}}}",
        json_str(&ws.id),
        json_str(&ws.name),
        json_str(&ws.description),
        json_str(&ws.preset),
        net.config().strict_v16,
        ws.revision,
        ws.updated_at,
        !ws.undo_stack.is_empty(),
        !ws.redo_stack.is_empty(),
        json_opt_str(ws.undo_label()),
        json_opt_str(ws.redo_label()),
        saved_revs.join(","),
        metadata.join(","),
        stats_to_json(&net.stats()),
        classes.join(","),
        links.join(","),
        associations.join(","),
        rules.join(","),
        ws.rules_enforced
    ))
    .with_revision_etag(ws.revision)
}

fn handle_list_revisions(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let revs: Vec<String> = ws
        .saved_revisions()
        .into_iter()
        .map(|r| r.to_string())
        .collect();
    HttpResponse::ok_json(format!(
        "{{\"id\":{},\"current_revision\":{},\"revisions\":[{}]}}",
        json_str(&ws.id),
        ws.revision,
        revs.join(",")
    ))
    .with_revision_etag(ws.revision)
}

fn handle_diff_revisions(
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
    let saved = ws.saved_revisions();
    let to_rev = req
        .query
        .get("to")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(ws.revision);
    let default_from = saved
        .iter()
        .rev()
        .copied()
        .find(|&r| r < to_rev)
        .unwrap_or(to_rev);
    let from_rev = req
        .query
        .get("from")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(default_from);

    let Some(from_ddl) = ws.snapshot_for_revision(from_rev) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "REVISION_NOT_FOUND",
            &format!("Revision #{from_rev} snapshot not found"),
        );
    };
    let Some(to_ddl) = ws.snapshot_for_revision(to_rev) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "REVISION_NOT_FOUND",
            &format!("Revision #{to_rev} snapshot not found"),
        );
    };

    let result = diff_lines(from_rev, &from_ddl, to_rev, &to_ddl);
    HttpResponse::ok_json(result.to_json()).with_revision_etag(ws.revision)
}

fn handle_restore_revision(
    req: &HttpRequest,
    id: &str,
    rev_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let Ok(target_rev) = rev_str.parse::<u64>() else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_REVISION",
            "Invalid revision number",
        );
    };
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(current_rev) = mgr.workspaces.get(id).map(|ws| ws.revision) else {
        return kb_not_found(id);
    };
    if let Some(resp) = check_if_match(req, current_rev) {
        return resp;
    }
    match mgr.restore_revision(id, target_rev) {
        Ok(ws) => HttpResponse::ok_json(format!(
            "{{\"ok\":true,\"restored_from\":{},\"workspace\":{}}}",
            target_rev,
            workspace_summary_json(ws)
        ))
        .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

fn handle_move_list_fact(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(link_name) = body
        .get("link_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FIELD",
            "Field 'link_name' is required",
        );
    };
    let Some(aspect_name) = body
        .get("aspect_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FIELD",
            "Field 'aspect_name' is required",
        );
    };
    let Some(obj_id) = body
        .get("object_id")
        .and_then(|v| v.as_u64())
        .and_then(ObjectId::new)
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_OBJECT_ID",
            "Valid 'object_id' is required",
        );
    };
    let Some(fact_id) = body
        .get("fact_id")
        .and_then(|v| v.as_u64())
        .and_then(FactId::new)
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_FACT_ID",
            "Valid 'fact_id' is required",
        );
    };
    let Some(new_pos) = body
        .get("new_pos")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FIELD",
            "Numeric 'new_pos' (0-based) is required",
        );
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let Some(link_id) = staged.link_id(link_name) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "LINK_NOT_FOUND",
            &format!("Link '{link_name}' not found"),
        );
    };
    let Some(aspect_idx) = staged
        .link_def(link_id)
        .and_then(|l| l.aspects.iter().position(|a| a.name == aspect_name))
    else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "ASPECT_NOT_FOUND",
            &format!("Aspect '{aspect_name}' not found on link '{link_name}'"),
        );
    };

    match staged.move_list_fact(link_id, aspect_idx, obj_id, fact_id, new_pos) {
        Ok(()) => {
            let summary =
                format!("Move {link_name}.{aspect_name} fact #{fact_id} -> pos {new_pos}");
            let rev = match mgr.commit_staged_mutation(id, staged, "move_list", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"revision\":{},\"workspace\":{}}}",
                rev,
                workspace_summary_json(&mgr.workspaces[id])
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_history(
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
    let limit = req.query_usize("limit", 50).clamp(1, 500);
    let entries: Vec<String> = ws
        .journal
        .iter()
        .rev()
        .take(limit)
        .map(|e| e.to_json())
        .collect();

    HttpResponse::ok_json(format!(
        "{{\"id\":{},\"revision\":{},\"can_undo\":{},\"can_redo\":{},\"undo_label\":{},\"redo_label\":{},\"total\":{},\"entries\":[{}]}}",
        json_str(&ws.id),
        ws.revision,
        !ws.undo_stack.is_empty(),
        !ws.redo_stack.is_empty(),
        json_opt_str(ws.undo_label()),
        json_opt_str(ws.redo_label()),
        ws.journal.len(),
        entries.join(",")
    ))
    .with_revision_etag(ws.revision)
}

fn handle_undo_redo_reset(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
    action: HistoryAction,
) -> HttpResponse {
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(current_rev) = mgr.workspaces.get(id).map(|ws| ws.revision) else {
        return kb_not_found(id);
    };
    if let Some(resp) = check_if_match(req, current_rev) {
        return resp;
    }
    let res = match action {
        HistoryAction::Undo => mgr.undo(id),
        HistoryAction::Redo => mgr.redo(id),
        HistoryAction::Reset => mgr.reset(id),
    };
    match res {
        Ok(ws) => HttpResponse::ok_json(format!(
            "{{\"ok\":true,\"workspace\":{}}}",
            workspace_summary_json(ws)
        ))
        .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

fn handle_load_ddl(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(ddl) = body.get("ddl").and_then(|v| v.as_str()) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_DDL",
            "Field 'ddl' is required",
        );
    };
    let run_rules = body
        .get("run_rules")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    // Pilot Stage 0: a rules-enforced workspace never loads facts with rules switched off.
    if let Some(resp) = reject_rule_bypass(&mgr, id, run_rules) {
        return resp;
    }
    // Pilot Stage 0: fact annotations (valid time, TTL, on-expire events, confidence) are written
    // after the rule transaction, even onto facts that already exist, so in a rules-enforced
    // workspace only an Admin may send them.
    if mgr.workspaces.get(id).is_some_and(|ws| ws.rules_enforced)
        && !crate::security::current_auth().is_some_and(|a| a.role >= crate::security::Role::Admin)
    {
        if let Ok(stmts) = parse_ddl(ddl) {
            if stmts
                .iter()
                .any(|s| matches!(s, Statement::Fact(f) if f.meta.is_some()))
            {
                return HttpResponse::error_json(
                    403,
                    "Forbidden",
                    "FACT_METADATA_REQUIRES_ADMIN",
                    "Workspace enforces rules: fact annotations (valid time, TTL, on-expire events, confidence) need the admin role",
                );
            }
        }
    }
    // Validate If-Match BEFORE cloning the workspace network.
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };

    match load_ddl(&mut staged, ddl, run_rules) {
        Ok(report) => {
            let summary = format!(
                "Load DDL ({} classes, {} links, {} facts, {} VR, {} rules)",
                report.classes_loaded,
                report.links_loaded,
                report.facts_loaded,
                report.associations_loaded,
                report.rules_loaded
            );
            let rev = match mgr.commit_staged_mutation(id, staged, "load_ddl", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"revision\":{},\"load_report\":{},\"stats\":{}}}",
                rev,
                load_report_to_json(&report),
                stats_json
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_list_facts(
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
    let include_nucleo = req.query_bool("include_nucleo", false);
    let relation_filter = req.query.get("relation").map(String::as_str);
    let limit = req.query_usize("limit", 100).clamp(1, 1000);
    let offset = req.query_usize("offset", 0);

    let net = &ws.network;
    let nuc = net.nucleo();

    let all: Vec<_> = net
        .facts()
        .filter(|f| {
            if f.is_event {
                return false;
            }
            if !include_nucleo && (f.is_nucleo || nuc.is_auto_reflexive_link(f.link_id)) {
                return false;
            }
            if let Some(rel) = relation_filter {
                if !rel.is_empty() {
                    return net.link_def(f.link_id).is_some_and(|l| l.name == rel);
                }
            }
            true
        })
        .collect();

    let total = all.len();
    let page: Vec<String> = all
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|f| fact_record_to_json(net, f))
        .collect();

    HttpResponse::ok_json(format!(
        "{{\"facts\":[{}],\"count\":{},\"total\":{},\"offset\":{},\"limit\":{}}}",
        page.join(","),
        page.len(),
        total,
        offset,
        limit
    ))
    .with_revision_etag(ws.revision)
}

fn handle_assert_fact(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
    is_event: bool,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(expr) = body
        .get("expr")
        .or_else(|| body.get("fact"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_EXPR",
            "Field 'expr' (e.g. 'Beg(W1, 10)') is required",
        );
    };

    let stmts = match parse_ddl(expr) {
        Ok(s) => s,
        Err(e) => return map_abrial_error(e),
    };
    if stmts.len() != 1 {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "SINGLE_FACT_REQUIRED",
            "Provide a single fact or event expression (use /ddl for multi-statement blocks)",
        );
    }
    let Statement::Fact(ref fact_ast) = stmts[0] else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "EXPECTED_FACT",
            "Expression must be a fact/event call like Rel(arg1, arg2)",
        );
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let tx_res = if !is_event && matches!(fact_ast.rel_name.as_str(), "ISA" | "CATEG" | "GENLK") {
        // Route schema-modifying `ISA`/`CATEG` statements through `load_statements` so
        // `ClassDef.parents` and `ClassDef.categ` remain synchronized (matching CLI REPL).
        load_statements(&mut staged, &stmts, true).map(|_| TxReport {
            committed: true,
            root_fact: None,
            steps: 0,
            trace: vec![format!("[schema] applied {expr}")],
            events: Vec::new(),
        })
    } else {
        let mut smap = HashMap::new();
        let (link_id, args) = match resolve_fact_args(&mut staged, fact_ast, &mut smap) {
            Ok(pair) => pair,
            Err(e) => return map_abrial_error(e),
        };
        if is_event {
            staged.assert_event_tx(link_id, args)
        } else {
            staged.assert_fact_tx(link_id, args)
        }
    };

    match tx_res {
        Ok(report) => {
            let op = if is_event {
                "assert_event"
            } else {
                "assert_fact"
            };
            let summary = if is_event {
                format!("Event {expr}")
            } else {
                format!("Assert {expr}")
            };
            let rev = match mgr.commit_staged_mutation(
                id,
                staged,
                op,
                summary,
                report.steps,
                report.events.len(),
            ) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let status = if is_event { 200 } else { 201 };
            let reason = if is_event { "OK" } else { "Created" };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::json(
                status,
                reason,
                format!(
                    "{{\"ok\":true,\"revision\":{},\"tx\":{},\"stats\":{}}}",
                    rev,
                    tx_report_to_json(&report),
                    stats_json
                ),
            )
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_delete_fact(
    req: &HttpRequest,
    id: &str,
    fid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let raw_id = match fid_str.parse::<u64>().ok().and_then(FactId::new) {
        Some(f) => f,
        None => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_FACT_ID",
                "Invalid fact ID",
            );
        }
    };
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (mut staged, rel_label) = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            let Some(fact) = ws.network.fact(raw_id) else {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "FACT_NOT_FOUND",
                    "Fact not found",
                );
            };
            let rel = ws
                .network
                .link_def(fact.link_id)
                .map(|l| l.name.clone())
                .unwrap_or_else(|| "?".to_string());
            (ws.network.clone(), rel)
        }
        None => return kb_not_found(id),
    };

    match staged.retract_fact_tx(raw_id) {
        Ok(report) => {
            let summary = format!("Retract fact #{raw_id} ({rel_label})");
            let rev = match mgr.commit_staged_mutation(
                id,
                staged,
                "retract_fact",
                summary,
                report.steps,
                report.events.len(),
            ) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            HttpResponse::no_content().with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_query(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(expr) = body
        .get("expr")
        .or_else(|| body.get("query"))
        .and_then(|v| v.as_str())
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
    let trace = body.get("trace").and_then(|v| v.as_bool()).unwrap_or(true);
    let open_scan = body
        .get("open_scan")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };

    let opts = QueryOptions {
        allow_open_scan: open_scan,
        record_trace: trace,
        ..Default::default()
    };
    match ws.network.query_str(expr, opts) {
        Ok(result) => {
            HttpResponse::ok_json(query_result_to_json(&result)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_nav_object(
    req: &HttpRequest,
    id: &str,
    oid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let oid = match oid_str.parse::<u64>().ok().and_then(ObjectId::new) {
        Some(o) => o,
        None => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_OBJECT_ID",
                "Invalid object ID",
            );
        }
    };
    let include_nucleo = req.query_bool("include_nucleo", false);
    let include_empty = req.query_bool("include_empty", false);

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let net = &ws.network;
    let Some(obj) = net.object(oid) else {
        return HttpResponse::error_json(404, "Not Found", "OBJECT_NOT_FOUND", "Object not found");
    };
    let cdef = net.class_def(obj.class_id);
    let class_name = cdef.map(|c| c.name.as_str()).unwrap_or("TOBJ");
    let categ = cdef.map(|c| c.categ.as_str()).unwrap_or("ITEM");

    let aspects = match net.nav_aspects_with_rows(oid, include_nucleo, include_empty) {
        Ok(a) => a,
        Err(e) => return map_abrial_error(e),
    };

    let mut aspect_entries = Vec::with_capacity(aspects.len());
    for (asp, facts, virt_rows) in &aspects {
        let facts_json: Vec<String> = if asp.is_virtual {
            virt_rows.iter().map(nav_virtual_tuple_to_json).collect()
        } else {
            facts
                .iter()
                .filter_map(|&fid| net.fact(fid).map(|f| fact_record_to_json(net, f)))
                .collect()
        };
        aspect_entries.push(format!(
            "{{\"summary\":{},\"facts\":[{}]}}",
            aspect_summary_to_json(asp),
            facts_json.join(",")
        ));
    }

    HttpResponse::ok_json(format!(
        "{{\"object_id\":{},\"display\":{},\"name\":{},\"class_name\":{},\"categ\":{},\"value\":{},\"is_nucleo\":{},\"aspects\":[{}]}}",
        oid.get(),
        json_str(&net.display_object(oid)),
        json_opt_str(obj.name.as_deref()),
        json_str(class_name),
        json_str(categ),
        scalar_value_to_json(obj.value.as_ref()),
        obj.is_nucleo,
        aspect_entries.join(",")
    ))
    .with_revision_etag(ws.revision)
}

fn scalar_value_to_json(val: Option<&Value>) -> String {
    match val {
        None => "null".to_string(),
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Num(n)) => {
            if n.is_finite() {
                format!("{n}")
            } else {
                "null".to_string()
            }
        }
        Some(Value::Str(s)) => json_str(s),
    }
}

fn object_summary_json(net: &Network, oid: ObjectId) -> String {
    let Some(obj) = net.object(oid) else {
        return format!("{{\"object_id\":{}}}", oid.get());
    };
    let cdef = net.class_def(obj.class_id);
    let class_name = cdef.map(|c| c.name.as_str()).unwrap_or("TOBJ");
    let categ = cdef.map(|c| c.categ.as_str()).unwrap_or("ITEM");
    format!(
        "{{\"object_id\":{},\"display\":{},\"name\":{},\"class_name\":{},\"categ\":{},\"value\":{},\"is_nucleo\":{}}}",
        oid.get(),
        json_str(&net.display_object(oid)),
        json_opt_str(obj.name.as_deref()),
        json_str(class_name),
        json_str(categ),
        scalar_value_to_json(obj.value.as_ref()),
        obj.is_nucleo
    )
}

fn handle_list_objects(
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
    let net = &ws.network;
    let include_nucleo = req.query_bool("include_nucleo", false);
    let include_subclasses = req.query_bool("include_subclasses", true);
    let class_filter = req
        .query
        .get("class")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let search_lower = req
        .query
        .get("search")
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let limit = req.query_usize("limit", 100).clamp(1, 1000);
    let offset = req.query_usize("offset", 0);

    let candidate_ids: Vec<ObjectId> = if let Some(cls_name) = class_filter {
        let Some(cid) = net.class_id(cls_name) else {
            return HttpResponse::error_json(
                404,
                "Not Found",
                "CLASS_NOT_FOUND",
                &format!("Class '{cls_name}' not found"),
            );
        };
        match net.objects_of_class(cid, include_subclasses) {
            Ok(ids) => ids
                .into_iter()
                .filter(|&oid| include_nucleo || !net.object(oid).is_some_and(|o| o.is_nucleo))
                .collect(),
            Err(e) => return map_abrial_error(e),
        }
    } else {
        net.objects()
            .filter(|o| include_nucleo || !net.is_meta_object(o.id))
            .map(|o| o.id)
            .collect()
    };

    let filtered: Vec<ObjectId> = if let Some(ref q) = search_lower {
        candidate_ids
            .into_iter()
            .filter(|&oid| {
                let disp = net.display_object(oid).to_lowercase();
                let cls = net
                    .object(oid)
                    .and_then(|o| net.class_def(o.class_id))
                    .map(|c| c.name.to_lowercase())
                    .unwrap_or_default();
                let id_str = format!("#{}", oid.get());
                disp.contains(q) || cls.contains(q) || id_str.contains(q)
            })
            .collect()
    } else {
        candidate_ids
    };

    let total = filtered.len();
    let page: Vec<String> = filtered
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|oid| object_summary_json(net, oid))
        .collect();

    HttpResponse::ok_json(format!(
        "{{\"objects\":[{}],\"count\":{},\"total\":{},\"offset\":{},\"limit\":{}}}",
        page.join(","),
        page.len(),
        total,
        offset,
        limit
    ))
    .with_revision_etag(ws.revision)
}

fn handle_create_object(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(class_name) = body
        .get("class")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_CLASS",
            "Field 'class' is required",
        );
    };
    let anonymous = body
        .get("anonymous")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let path_vec: Option<Vec<String>> = match body.get("path") {
        Some(JsonValue::Array(arr)) => {
            let mut segs = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    return HttpResponse::error_json(
                        400,
                        "Bad Request",
                        "INVALID_PATH",
                        "Field 'path' array elements must be non-empty strings",
                    );
                };
                segs.push(s.to_string());
            }
            if segs.is_empty() {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_PATH",
                    "Field 'path' cannot be empty",
                );
            }
            Some(segs)
        }
        Some(JsonValue::String(raw)) => {
            let segs: Vec<String> = raw
                .split('\\')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if segs.is_empty() {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_PATH",
                    "Field 'path' cannot be empty",
                );
            }
            Some(segs)
        }
        Some(_) => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_PATH",
                "Field 'path' must be a string or array of strings",
            );
        }
        None => None,
    };
    let name_opt = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if !anonymous && path_vec.is_none() && name_opt.is_none() {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FIELD",
            "Provide 'name', 'path', or 'anonymous: true'",
        );
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let Some(cid) = staged.class_id(class_name) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "CLASS_NOT_FOUND",
            &format!("Class '{class_name}' not found"),
        );
    };

    let created = if anonymous {
        staged.create_data_object(cid)
    } else if let Some(segs) = path_vec {
        staged.resolve_or_create_path(&segs, cid)
    } else {
        let name = name_opt.unwrap();
        if name.contains('\\') {
            let segs: Vec<String> = name
                .split('\\')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            staged.resolve_or_create_path(&segs, cid)
        } else {
            staged.get_or_create_item(cid, name)
        }
    };

    match created {
        Ok(oid) => {
            let display = staged.display_object(oid);
            let obj_json = object_summary_json(&staged, oid);
            let summary = format!("Create {display}:{class_name} (#{})", oid.get());
            let rev = match mgr.commit_staged_mutation(id, staged, "create_object", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::created_json(format!(
                "{{\"ok\":true,\"revision\":{},\"object_id\":{},\"object\":{},\"stats\":{}}}",
                rev,
                oid.get(),
                obj_json,
                stats_json
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_patch_object(
    req: &HttpRequest,
    id: &str,
    oid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let oid = match oid_str.parse::<u64>().ok().and_then(ObjectId::new) {
        Some(o) => o,
        None => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_OBJECT_ID",
                "Invalid object ID",
            );
        }
    };
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };

    let has_name = body.get("name").is_some();
    let has_value = body.get("value").is_some();
    if has_name == has_value {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_PATCH",
            "Provide exactly one of 'name' (RENAME) or 'value' (_TEXT)",
        );
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (mut staged, old_display, is_num_cls) = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            let Some(existing_obj) = ws.network.object(oid) else {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "OBJECT_NOT_FOUND",
                    "Object not found",
                );
            };
            let is_num = existing_obj.class_id == ws.network.nucleo().num;
            let disp = ws.network.display_object(oid);
            (ws.network.clone(), disp, is_num)
        }
        None => return kb_not_found(id),
    };

    if has_name {
        let Some(new_name) = body
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_NAME",
                "Field 'name' must be a non-empty string",
            );
        };
        match staged.rename_object(oid, new_name) {
            Ok(()) => {
                let new_display = staged.display_object(oid);
                let obj_json = object_summary_json(&staged, oid);
                let summary = format!("Rename #{oid} '{old_display}' -> '{new_display}'");
                let rev =
                    match mgr.commit_staged_mutation(id, staged, "rename_object", summary, 0, 0) {
                        Ok(r) => r,
                        Err(e) => return map_abrial_error(e),
                    };
                let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
                HttpResponse::ok_json(format!(
                    "{{\"ok\":true,\"revision\":{},\"object\":{},\"stats\":{}}}",
                    rev, obj_json, stats_json
                ))
                .with_revision_etag(rev)
            }
            Err(e) => map_abrial_error(e),
        }
    } else {
        let new_val = match body.get("value").unwrap() {
            JsonValue::String(s) => Value::Str(s.clone()),
            JsonValue::Number(n) if n.is_finite() => {
                if is_num_cls || n.fract() != 0.0 {
                    Value::num(*n)
                } else {
                    Value::Int(*n as i64)
                }
            }
            _ => {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_VALUE",
                    "Field 'value' must be a finite number or string",
                );
            }
        };
        let val_repr = new_val.format_ddl();
        match staged.update_value_tx(oid, new_val) {
            Ok(report) => {
                let obj_json = object_summary_json(&staged, oid);
                let summary = format!("Update value #{oid} {old_display} -> {val_repr}");
                let rev = match mgr.commit_staged_mutation(
                    id,
                    staged,
                    "update_value",
                    summary,
                    report.steps,
                    report.events.len(),
                ) {
                    Ok(r) => r,
                    Err(e) => return map_abrial_error(e),
                };
                let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
                HttpResponse::ok_json(format!(
                    "{{\"ok\":true,\"revision\":{},\"object\":{},\"tx\":{},\"stats\":{}}}",
                    rev,
                    obj_json,
                    tx_report_to_json(&report),
                    stats_json
                ))
                .with_revision_etag(rev)
            }
            Err(e) => map_abrial_error(e),
        }
    }
}

fn handle_delete_object(
    req: &HttpRequest,
    id: &str,
    oid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let oid = match oid_str.parse::<u64>().ok().and_then(ObjectId::new) {
        Some(o) => o,
        None => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_OBJECT_ID",
                "Invalid object ID",
            );
        }
    };
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (mut staged, display) = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            if ws.network.object(oid).is_none() {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "OBJECT_NOT_FOUND",
                    "Object not found",
                );
            }
            (ws.network.clone(), ws.network.display_object(oid))
        }
        None => return kb_not_found(id),
    };

    match staged.delete_object(oid) {
        Ok(()) => {
            let summary = format!("Delete object #{oid} ({display})");
            let rev = match mgr.commit_staged_mutation(id, staged, "delete_object", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            HttpResponse::no_content().with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_clear_aspect_links(
    req: &HttpRequest,
    id: &str,
    oid_str: &str,
    link_name: &str,
    aspect_name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let oid = match oid_str.parse::<u64>().ok().and_then(ObjectId::new) {
        Some(o) => o,
        None => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_OBJECT_ID",
                "Invalid object ID",
            );
        }
    };
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let (mut staged, display) = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            if ws.network.object(oid).is_none() {
                return HttpResponse::error_json(
                    404,
                    "Not Found",
                    "OBJECT_NOT_FOUND",
                    "Object not found",
                );
            }
            (ws.network.clone(), ws.network.display_object(oid))
        }
        None => return kb_not_found(id),
    };

    let Some(link_id) = staged.link_id(link_name) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "LINK_NOT_FOUND",
            &format!("Link '{link_name}' not found"),
        );
    };
    let Some(aspect_idx) = staged
        .link_def(link_id)
        .and_then(|l| l.aspect_index(aspect_name))
    else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "ASPECT_NOT_FOUND",
            &format!("Aspect '{aspect_name}' not found on link '{link_name}'"),
        );
    };

    match staged.delete_aspect_links(oid, link_id, aspect_idx) {
        Ok(deleted) => {
            let summary = format!("Clear {link_name}.{aspect_name} on {display} ({deleted} facts)");
            let rev = match mgr.commit_staged_mutation(id, staged, "clear_aspect", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"deleted\":{},\"revision\":{},\"stats\":{}}}",
                deleted, rev, stats_json
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_toggle_unary(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(link_name) = body
        .get("link_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FIELD",
            "Field 'link_name' is required",
        );
    };
    let Some(obj_id) = body
        .get("object_id")
        .and_then(|v| v.as_u64())
        .and_then(ObjectId::new)
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_OBJECT_ID",
            "Valid numeric 'object_id' is required",
        );
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let Some(link_id) = staged.link_id(link_name) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "LINK_NOT_FOUND",
            &format!("Link '{link_name}' not found"),
        );
    };
    if staged.object(obj_id).is_none() {
        return HttpResponse::error_json(404, "Not Found", "OBJECT_NOT_FOUND", "Object not found");
    }
    let display = staged.display_object(obj_id);

    match staged.toggle_unary_fact(link_id, obj_id) {
        Ok(present) => {
            let summary = format!("Toggle {link_name}({display}) -> {present}");
            let rev = match mgr.commit_staged_mutation(id, staged, "toggle_unary", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"present\":{},\"revision\":{},\"stats\":{}}}",
                present, rev, stats_json
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_delete_schema(
    req: &HttpRequest,
    id: &str,
    kind: &str,
    name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    if !matches!(kind, "class" | "link" | "rule" | "association") {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_SCHEMA_KIND",
            &format!("Unsupported schema kind '{kind}' (expected: class, link, rule, association)"),
        );
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let res = match kind {
        "class" => staged.delete_class(name),
        "link" => staged.delete_link(name),
        "rule" => staged.delete_rule(name),
        "association" => staged.delete_association(name),
        _ => unreachable!(),
    };

    match res {
        Ok(()) => {
            let summary = format!("Delete {kind} '{name}'");
            let rev = match mgr.commit_staged_mutation(id, staged, "delete_schema", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"kind\":{},\"name\":{},\"revision\":{},\"stats\":{}}}",
                json_str(kind),
                json_str(name),
                rev,
                stats_json
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_remove_isa(
    req: &HttpRequest,
    id: &str,
    sub_name: &str,
    sup_name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(resp) = check_if_match(req, ws.revision) {
                return resp;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let Some(sub_id) = staged.class_id(sub_name) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "CLASS_NOT_FOUND",
            &format!("Class '{sub_name}' not found"),
        );
    };
    let Some(sup_id) = staged.class_id(sup_name) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "CLASS_NOT_FOUND",
            &format!("Class '{sup_name}' not found"),
        );
    };

    match staged.remove_isa(sub_id, sup_id) {
        Ok(()) => {
            let summary = format!("Remove ISA({sub_name}, {sup_name})");
            let rev = match mgr.commit_staged_mutation(id, staged, "remove_isa", summary, 0, 0) {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
            let stats_json = stats_to_json(&mgr.workspaces[id].network.stats());
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"sub\":{},\"super\":{},\"revision\":{},\"stats\":{}}}",
                json_str(sub_name),
                json_str(sup_name),
                rev,
                stats_json
            ))
            .with_revision_etag(rev)
        }
        Err(e) => map_abrial_error(e),
    }
}

pub(crate) fn map_abrial_error(err: AbrialError) -> HttpResponse {
    match err {
        AbrialError::Parse { .. } => {
            HttpResponse::error_json(400, "Bad Request", "PARSE_ERROR", &err.to_string())
        }
        AbrialError::ArityMismatch { .. } | AbrialError::DomainMismatch { .. } => {
            HttpResponse::error_json(422, "Unprocessable Entity", "TYPE_ERROR", &err.to_string())
        }
        AbrialError::UnboundAssociation(_) => HttpResponse::error_json(
            422,
            "Unprocessable Entity",
            "UNBOUND_ASSOCIATION",
            &err.to_string(),
        ),
        AbrialError::TransactionRollback {
            reason,
            trace,
            events,
        } => {
            let trace_json: Vec<String> = trace.iter().map(|s| json_str(s)).collect();
            let events_json: Vec<String> = events.iter().map(tx_trace_event_to_json).collect();
            let payload = format!(
                "{{\"error\":{{\"code\":\"TRANSACTION_ROLLBACK\",\"message\":{},\"trace\":[{}],\"events\":[{}]}}}}",
                json_str(&reason),
                trace_json.join(","),
                events_json.join(",")
            );
            HttpResponse::json(409, "Conflict", payload)
        }
        AbrialError::HoldingAspectProtected { .. } => HttpResponse::error_json(
            409,
            "Conflict",
            "HOLDING_ASPECT_PROTECTED",
            &err.to_string(),
        ),
        AbrialError::TrustViolation { code, message } => {
            let (status, reason) = match code.as_str() {
                "ACTOR_NOT_FOUND" | "PROPOSAL_NOT_FOUND" => (404, "Not Found"),
                "ACTOR_ALREADY_EXISTS" | "INVALID_PROPOSAL_STATE" | "NO_PENDING_APPEAL" => {
                    (409, "Conflict")
                }
                "INVALID_ACTOR_ID"
                | "INVALID_PUBLIC_KEY"
                | "INVALID_SIGNING_SEED"
                | "EMPTY_PROPOSAL_DDL"
                | "EMPTY_APPEAL_RATIONALE" => (400, "Bad Request"),
                // Pilot Stage 0: rules-enforced workspace policy.
                "ACTOR_REQUIRED" => (401, "Unauthorized"),
                "RULES_ENFORCED" => (409, "Conflict"),
                _ => (403, "Forbidden"),
            };
            HttpResponse::error_json(status, reason, &code, &message)
        }
        AbrialError::ImmutableNucleo(_)
        | AbrialError::UniqViolation { .. }
        | AbrialError::KeyViolation { .. }
        | AbrialError::IsaCycle(_) => {
            HttpResponse::error_json(409, "Conflict", "CONSTRAINT_VIOLATION", &err.to_string())
        }
        AbrialError::Schema(_) | AbrialError::Query(_) => {
            HttpResponse::error_json(400, "Bad Request", "BAD_REQUEST", &err.to_string())
        }
        AbrialError::StepLimitExceeded(_) => HttpResponse::error_json(
            422,
            "Unprocessable Entity",
            "STEP_LIMIT_EXCEEDED",
            &err.to_string(),
        ),
        AbrialError::Io(_) => {
            HttpResponse::error_json(500, "Internal Server Error", "IO_ERROR", &err.to_string())
        }
    }
}

fn serve_static(dir: &Path, req_path: &str) -> HttpResponse {
    let rel = req_path.trim_start_matches(['/', '\\']);
    // Guard against path traversal (`..` across both POSIX `/` and Windows `\`) and null bytes.
    if rel.contains('\0') || rel.contains(':') || rel.split(['/', '\\']).any(|seg| seg == "..") {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_PATH", "Invalid static path");
    }
    let Ok(canon_dir) = fs::canonicalize(dir) else {
        return HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "Static root not found");
    };
    let candidate = if rel.is_empty() {
        dir.join("index.html")
    } else {
        let p = dir.join(rel);
        if p.is_file() {
            p
        } else {
            dir.join("index.html")
        }
    };
    let Ok(canon_candidate) = fs::canonicalize(&candidate) else {
        return HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "Static asset not found");
    };
    if !canon_candidate.starts_with(&canon_dir) {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_PATH", "Invalid static path");
    }
    let Ok(bytes) = fs::read(&canon_candidate) else {
        return HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "Static asset not found");
    };
    let content_type = match candidate.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json; charset=utf-8",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    HttpResponse {
        status: 200,
        reason: "OK",
        content_type,
        etag: None,
        extra_headers: Vec::new(),
        body: bytes,
    }
}

// -----------------------------------------------------------------------------
// Stage 8C: Abris 1 Macro Engine & DB `MACRO\MACRO` Library Endpoints
// -----------------------------------------------------------------------------

fn macro_error_response(err: MacroError) -> HttpResponse {
    match err {
        MacroError::Parse(_) => {
            HttpResponse::error_json(400, "Bad Request", "MACRO_PARSE_ERROR", &err.to_string())
        }
        MacroError::MethodNotFound(_) => {
            HttpResponse::error_json(404, "Not Found", "MACRO_NOT_FOUND", &err.to_string())
        }
        MacroError::MutationNotAllowed(_) => {
            HttpResponse::error_json(403, "Forbidden", "MUTATION_NOT_ALLOWED", &err.to_string())
        }
        MacroError::StepLimitExceeded(_)
        | MacroError::DepthLimitExceeded(_)
        | MacroError::OutputLimitExceeded(_) => HttpResponse::error_json(
            422,
            "Unprocessable Entity",
            "MACRO_LIMIT_EXCEEDED",
            &err.to_string(),
        ),
        MacroError::Database(_) => {
            HttpResponse::error_json(409, "Conflict", "MACRO_DB_ERROR", &err.to_string())
        }
    }
}

fn resolve_macro_initial_object(
    net: &Network,
    body: &JsonValue,
) -> Result<Option<ObjectId>, HttpResponse> {
    if let Some(raw_id) = body.get("object_id").and_then(|v| v.as_u64()) {
        let Some(oid) = ObjectId::new(raw_id) else {
            return Err(HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_OBJECT_ID",
                "object_id must be a positive integer",
            ));
        };
        if net.object(oid).is_none() {
            return Err(HttpResponse::error_json(
                404,
                "Not Found",
                "OBJECT_NOT_FOUND",
                &format!("Object #{raw_id} not found"),
            ));
        }
        return Ok(Some(oid));
    }
    if let (Some(name), Some(cls)) = (
        body.get("object_name").and_then(|v| v.as_str()),
        body.get("class_name").and_then(|v| v.as_str()),
    ) {
        let n = name.trim();
        let c = cls.trim();
        if !n.is_empty() && !c.is_empty() {
            let oid = if c == "CLASS" {
                net.class_id(n)
            } else if c == "LINK" {
                net.link_id(n)
            } else {
                net.class_id(c).and_then(|cid| net.find_item(cid, n))
            };
            let Some(oid) = oid else {
                return Err(HttpResponse::error_json(
                    404,
                    "Not Found",
                    "OBJECT_NOT_FOUND",
                    &format!("Object '{n}:{c}' not found"),
                ));
            };
            return Ok(Some(oid));
        }
    }
    Ok(None)
}

fn resolve_macro_initial_aspect(net: &Network, body: &JsonValue) -> Option<ObjectId> {
    let raw = body.get("aspect").and_then(|v| v.as_str())?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((link_name, asp_name)) = raw.split_once('\\').or_else(|| raw.split_once('/')) {
        let lid = net.link_id(link_name.trim())?;
        let ldef = net.link_def(lid)?;
        let idx = ldef.aspect_index(asp_name.trim())?;
        return Some(ldef.aspects[idx].id);
    }
    if let Ok(num) = raw.parse::<u64>() {
        return ObjectId::new(num);
    }
    for ldef in net.links() {
        if let Some(idx) = ldef.aspect_index(raw) {
            return Some(ldef.aspects[idx].id);
        }
    }
    None
}

fn handle_macro_eval(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(j) => j,
        Err(resp) => return resp,
    };

    let template = body
        .get("template")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let macro_name = body
        .get("macro_name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if template.is_none() && macro_name.is_none() {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_TEMPLATE",
            "Request must specify 'template' or 'macro_name'",
        );
    }

    let allow_mutations = body
        .get("allow_mutations")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let max_steps = body
        .get("max_steps")
        .and_then(|v| v.as_u64())
        .map(|n| (n as usize).clamp(1, HARD_MAX_STEPS))
        .unwrap_or(DEFAULT_MAX_STEPS);

    let json_to_abris_str = |v: &JsonValue| -> String {
        match v {
            JsonValue::String(s) => s.clone(),
            JsonValue::Number(n) => {
                if (n - n.trunc()).abs() < 1e-12 {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            JsonValue::Bool(b) => if *b { " " } else { "" }.to_string(),
            _ => String::new(),
        }
    };

    let mut env = BTreeMap::new();
    if let Some(JsonValue::Object(obj)) = body.get("env") {
        for (k, v) in obj {
            env.insert(k.clone(), json_to_abris_str(v));
        }
    }
    let mut args = Vec::new();
    if let Some(arr) = body.get("args").and_then(|v| v.as_array()) {
        for v in arr {
            args.push(json_to_abris_str(v));
        }
    }

    // Clone workspace network so evaluation is 100% atomic (zero partial mutations on failure).
    let (mut working_net, before_rev) = {
        let mgr = match read_state(state) {
            Ok(g) => g,
            Err(resp) => return resp,
        };
        let Some(ws) = mgr.workspaces.get(id) else {
            return kb_not_found(id);
        };
        if allow_mutations {
            if let Some(conflict) = check_if_match(req, ws.revision) {
                return conflict;
            }
        }
        (ws.network.clone(), ws.revision)
    };

    let initial_object = match resolve_macro_initial_object(&working_net, &body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let initial_aspect = resolve_macro_initial_aspect(&working_net, &body);

    let opts = MacroOptions {
        allow_mutations,
        max_steps,
        initial_object,
        initial_aspect,
        env,
        args,
        ..Default::default()
    };

    let report = match (&macro_name, &template) {
        (Some(mname), _) => eval_method(&mut working_net, mname, opts),
        (None, Some(tpl)) => eval_template(&mut working_net, tpl, opts),
        (None, None) => unreachable!(),
    };
    let report = match report {
        Ok(r) => r,
        Err(err) => return macro_error_response(err),
    };

    let (final_rev, final_stats) = if allow_mutations && report.mutated {
        let mut mgr = match write_state(state) {
            Ok(g) => g,
            Err(resp) => return resp,
        };
        let Some(ws) = mgr.workspaces.get(id) else {
            return kb_not_found(id);
        };
        if let Some(conflict) = check_if_match(req, ws.revision) {
            return conflict;
        }
        // Prevent TOCTOU lost updates even when the client omitted `If-Match`.
        if ws.revision != before_rev {
            return HttpResponse::json(
                409,
                "Conflict",
                format!(
                    "{{\"error\":{{\"code\":\"REVISION_CONFLICT\",\"message\":{},\"expected_revision\":{},\"current_revision\":{}}}}}",
                    json_str(&format!(
                        "Workspace was modified concurrently during macro execution (started at revision {before_rev}, current is {})",
                        ws.revision
                    )),
                    before_rev,
                    ws.revision
                ),
            );
        }
        let label = match &macro_name {
            Some(m) => format!("Macro method '{m}'"),
            None => "Macro eval (mutating)".to_string(),
        };
        let rev =
            match mgr.commit_staged_mutation(id, working_net, "macro_eval", label, report.steps, 0)
            {
                Ok(r) => r,
                Err(e) => return map_abrial_error(e),
            };
        let stats = mgr.workspaces.get(id).unwrap().network.stats();
        (rev, stats)
    } else {
        (before_rev, working_net.stats())
    };

    let globals_json: Vec<String> = report
        .globals
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    let errors_json: Vec<String> = report.errors.iter().map(|s| json_str(s)).collect();
    let warnings_json: Vec<String> = report.warnings.iter().map(|s| json_str(s)).collect();

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"output\":{},\"mutated\":{},\"revision\":{},\"steps\":{},\"resolved_method\":{},\"globals\":{{{}}},\"result\":{},\"errors\":[{}],\"warnings\":[{}],\"stats\":{}}}",
        json_str(&report.output),
        report.mutated,
        final_rev,
        report.steps,
        json_opt_str(report.resolved_method.as_deref()),
        globals_json.join(","),
        json_str(&report.result),
        errors_json.join(","),
        warnings_json.join(","),
        stats_to_json(&final_stats)
    ))
    .with_revision_etag(final_rev)
}

fn handle_list_macros(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let macros = list_db_macros(&ws.network);
    let items: Vec<String> = macros
        .iter()
        .map(|m| {
            format!(
                "{{\"name\":{},\"object_id\":{},\"body\":{},\"length\":{}}}",
                json_str(&m.name),
                m.object_id.get(),
                json_str(&m.body),
                m.body.len()
            )
        })
        .collect();
    HttpResponse::ok_json(format!(
        "{{\"macros\":[{}],\"count\":{}}}",
        items.join(","),
        items.len()
    ))
    .with_revision_etag(ws.revision)
}

fn handle_put_macro(
    req: &HttpRequest,
    id: &str,
    raw_name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    // Path segment is already percent-decoded once by `read_http_request` (preserving `+`).
    let name = raw_name.trim().to_string();
    if name.is_empty() {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_NAME", "Macro name is empty");
    }
    let body_json = match parse_json_body(req) {
        Ok(j) => j,
        Err(resp) => return resp,
    };
    let macro_body = match body_json
        .get("body")
        .or_else(|| body_json.get("template"))
        .and_then(|v| v.as_str())
    {
        Some(s) => s.to_string(),
        None => {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "MISSING_BODY",
                "Request must provide 'body' string",
            )
        }
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut next_net = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(conflict) = check_if_match(req, ws.revision) {
                return conflict;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let rec = match upsert_db_macro(&mut next_net, &name, &macro_body) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let rev = match mgr.commit_staged_mutation(
        id,
        next_net,
        "macro_save",
        format!("Save macro MACRO\\{name}"),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let stats = mgr.workspaces.get(id).unwrap().network.stats();
    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"macro\":{{\"name\":{},\"object_id\":{},\"body\":{},\"length\":{}}},\"stats\":{}}}",
        rev,
        json_str(&rec.name),
        rec.object_id.get(),
        json_str(&rec.body),
        rec.body.len(),
        stats_to_json(&stats)
    ))
    .with_revision_etag(rev)
}

fn handle_delete_macro(
    req: &HttpRequest,
    id: &str,
    raw_name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    // Path segment is already percent-decoded once by `read_http_request` (preserving `+`).
    let name = raw_name.trim().to_string();
    if name.is_empty() {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_NAME", "Macro name is empty");
    }
    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut next_net = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(conflict) = check_if_match(req, ws.revision) {
                return conflict;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };
    let deleted = match delete_db_macro(&mut next_net, &name) {
        Ok(d) => d,
        Err(e) => return map_abrial_error(e),
    };
    if !deleted {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "MACRO_NOT_FOUND",
            &format!("Macro '{name}' not found in MACRO\\MACRO library"),
        );
    }
    let rev = match mgr.commit_staged_mutation(
        id,
        next_net,
        "macro_delete",
        format!("Delete macro MACRO\\{name}"),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let stats = mgr.workspaces.get(id).unwrap().network.stats();
    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"deleted\":{},\"revision\":{},\"stats\":{}}}",
        json_str(&name),
        rev,
        stats_to_json(&stats)
    ))
    .with_revision_etag(rev)
}

fn branch_record_to_json(b: &BranchRecord, is_active: bool) -> String {
    format!(
        "{{\"name\":{},\"parent_branch\":{},\"base_revision\":{},\"head_revision\":{},\"updated_at\":{},\"active\":{}}}",
        json_str(&b.name),
        json_opt_str(b.parent_branch.as_deref()),
        b.base_revision,
        b.head_revision,
        b.updated_at,
        is_active
    )
}

/// Pilot Stage 0: `GET /api/v1/auth/whoami`. With auth enabled the request only gets here with a
/// valid key; with auth disabled the answer is `authenticated: false`.
fn handle_whoami() -> HttpResponse {
    match crate::security::current_auth() {
        Some(auth) => HttpResponse::ok_json(format!(
            "{{\"authenticated\":true,\"actor\":{},\"role\":{}}}",
            json_str(&auth.actor),
            json_str(auth.role.as_str())
        )),
        None => HttpResponse::ok_json(
            "{\"authenticated\":false,\"actor\":null,\"role\":null}".to_string(),
        ),
    }
}

fn handle_patch_rule(
    req: &HttpRequest,
    id: &str,
    rule_name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let priority_opt = match body.get("priority") {
        Some(v) => match v.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(p) => Some(p),
            None => {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_PRIORITY",
                    "Field 'priority' must be a 32-bit integer",
                );
            }
        },
        None => None,
    };
    let enabled_opt = match body.get("enabled") {
        Some(v) => match v.as_bool() {
            Some(e) => Some(e),
            None => {
                return HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_ENABLED",
                    "Field 'enabled' must be a boolean",
                );
            }
        },
        None => None,
    };
    if priority_opt.is_none() && enabled_opt.is_none() {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "EMPTY_PATCH",
            "At least one of 'priority' or 'enabled' is required",
        );
    }

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let mut staged = match mgr.workspaces.get(id) {
        Some(ws) => {
            if let Some(conflict) = check_if_match(req, ws.revision) {
                return conflict;
            }
            ws.network.clone()
        }
        None => return kb_not_found(id),
    };

    if let Some(p) = priority_opt {
        if let Err(e) = staged.set_rule_priority(rule_name, p) {
            return map_abrial_error(e);
        }
    }
    if let Some(en) = enabled_opt {
        if let Err(e) = staged.set_rule_enabled(rule_name, en) {
            return map_abrial_error(e);
        }
    }
    let rule_json = staged
        .rules()
        .find(|r| r.name == rule_name)
        .map(rule_def_to_json)
        .unwrap_or_else(|| "null".to_string());

    let mut changes = Vec::new();
    if let Some(p) = priority_opt {
        changes.push(format!("priority={p}"));
    }
    if let Some(en) = enabled_opt {
        changes.push(format!("enabled={en}"));
    }
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "rule_patch",
        format!("Update rule '{}' ({})", rule_name, changes.join(", ")),
        0,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"rule\":{}}}",
        rev, rule_json
    ))
    .with_revision_etag(rev)
}

fn handle_analysis(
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
    let report = ws.network.analyze_rules();
    let impact_rel = req
        .query
        .get("impact")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    let impact_json = if let Some(rel) = impact_rel {
        match ws.network.impact_analysis(rel) {
            Ok(imp) => Some(impact_report_to_json(&imp)),
            Err(e) => return map_abrial_error(e),
        }
    } else {
        None
    };

    let base = analysis_report_to_json(&report);
    let body = if let Some(imp) = impact_json {
        // Inject `"impact":...` cleanly into the JSON object.
        let trimmed = base.trim_end_matches('}');
        format!("{trimmed},\"impact\":{imp}}}")
    } else {
        base
    };
    HttpResponse::ok_json(body).with_revision_etag(ws.revision)
}

fn handle_run_tests(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let report = ws.network.run_tests();
    HttpResponse::ok_json(test_suite_report_to_json(&report)).with_revision_etag(ws.revision)
}

fn handle_explain(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(expr) = body
        .get("expr")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_EXPR",
            "Field 'expr' is required (e.g. \"Брат(Иван, X)\")",
        );
    };
    let allow_open_scan = body
        .get("allow_open_scan")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let analyze = body
        .get("analyze")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let opts = QueryOptions {
        allow_open_scan,
        ..QueryOptions::default()
    };
    match ws.network.explain_query(expr, opts, analyze) {
        Ok(plan) => {
            HttpResponse::ok_json(query_plan_to_json(&plan)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_why_fact(id: &str, fid_str: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let Some(fid) = fid_str.parse::<u64>().ok().and_then(FactId::new) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_FACT_ID",
            &format!("Invalid fact id '{fid_str}'"),
        );
    };
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let Some(fact) = ws.network.fact(fid) else {
        return HttpResponse::error_json(
            404,
            "Not Found",
            "FACT_NOT_FOUND",
            &format!("Fact #{fid} not found"),
        );
    };
    let fact_json = fact_record_to_json(&ws.network, fact);
    match ws.network.why_fact(fid) {
        Some(prov) => HttpResponse::ok_json(format!(
            "{{\"fact_id\":{},\"origin\":\"rule_tx\",\"fact\":{},\"provenance\":{}}}",
            fid.get(),
            fact_json,
            fact_provenance_to_json(prov)
        ))
        .with_revision_etag(ws.revision),
        None => HttpResponse::ok_json(format!(
            "{{\"fact_id\":{},\"origin\":\"direct\",\"fact\":{},\"provenance\":null}}",
            fid.get(),
            fact_json
        ))
        .with_revision_etag(ws.revision),
    }
}

fn handle_why_not(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(expr) = body
        .get("expr")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_EXPR",
            "Field 'expr' is required (e.g. \"Transfer(Alice, Bob, 500)\")",
        );
    };
    let is_event = body
        .get("is_event")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    match ws.network.explain_why_not(expr, is_event) {
        Ok(report) => {
            HttpResponse::ok_json(why_not_report_to_json(&report)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_verify_provenance(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let verification = verify_journal_chain(&ws.journal);
    HttpResponse::ok_json(verification.to_json()).with_revision_etag(ws.revision)
}

fn handle_list_branches(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let items: Vec<String> = ws
        .branches
        .values()
        .map(|b| branch_record_to_json(b, b.name == ws.active_branch))
        .collect();
    HttpResponse::ok_json(format!(
        "{{\"active_branch\":{},\"count\":{},\"branches\":[{}]}}",
        json_str(&ws.active_branch),
        items.len(),
        items.join(",")
    ))
    .with_revision_etag(ws.revision)
}

fn handle_create_branch(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(name) = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_NAME",
            "Field 'name' is required",
        );
    };
    let from_branch = body
        .get("from")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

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
    match mgr.create_branch(id, name, from_branch) {
        Ok(rec) => {
            let ws = mgr.workspaces.get(id).unwrap();
            HttpResponse::created_json(format!(
                "{{\"ok\":true,\"active_branch\":{},\"branch\":{}}}",
                json_str(&ws.active_branch),
                branch_record_to_json(&rec, false)
            ))
            .with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_checkout_branch(
    req: &HttpRequest,
    id: &str,
    name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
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
    match mgr.checkout_branch(id, name) {
        Ok(ws) => HttpResponse::ok_json(workspace_summary_json(ws)).with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

fn handle_merge_branch(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(source) = body
        .get("source")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_SOURCE",
            "Field 'source' (branch name to merge into active branch) is required",
        );
    };
    let strat_raw = body
        .get("strategy")
        .and_then(|v| v.as_str())
        .unwrap_or("strict");
    let Some(strategy) = MergeStrategy::from_str_name(strat_raw) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_STRATEGY",
            &format!("Invalid merge strategy '{strat_raw}' (expected strict, ours, or theirs)"),
        );
    };
    let dry_run = body
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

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

    match mgr.merge_branch(id, source, strategy, dry_run) {
        Ok(report) => {
            let ws = mgr.workspaces.get(id).unwrap();
            let base_json = merge_report_to_json(&report);
            let trimmed = base_json.trim_end_matches('}');
            let payload = format!(
                "{trimmed},\"active_branch\":{},\"source\":{},\"revision\":{}}}",
                json_str(&ws.active_branch),
                json_str(source),
                ws.revision
            );
            if !report.ok && !dry_run {
                HttpResponse::json(409, "Conflict", payload).with_revision_etag(ws.revision)
            } else {
                HttpResponse::ok_json(payload).with_revision_etag(ws.revision)
            }
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_delete_branch(
    req: &HttpRequest,
    id: &str,
    name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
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
    match mgr.delete_branch(id, name) {
        Ok(true) => HttpResponse::no_content(),
        Ok(false) => HttpResponse::error_json(
            404,
            "Not Found",
            "BRANCH_NOT_FOUND",
            &format!("Branch '{name}' not found"),
        ),
        Err(e) => map_abrial_error(e),
    }
}

// =============================================================================
// Stage 9C Handlers: CQRS Views/Forms, DB Custom Primitives, UKIF v1.0
// =============================================================================

fn handle_class_hypertable(
    req: &HttpRequest,
    id: &str,
    class_name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let query = HypertableQuery {
        search: req
            .query
            .get("search")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        sort_by: req
            .query
            .get("sort_by")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        sort_desc: req.query_bool("sort_desc", false),
        offset: req.query_usize("offset", 0),
        limit: req.query_usize("limit", 100),
        include_subclasses: req.query_bool("include_subclasses", true),
    };
    match ws.network.class_hypertable(class_name, query) {
        Ok(page) => {
            HttpResponse::ok_json(hypertable_page_to_json(&page)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_object_form(
    id: &str,
    oid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let Ok(raw_id) = oid_str.parse::<u64>() else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_OBJECT_ID",
            &format!("Invalid object id '{oid_str}'"),
        );
    };
    let Some(oid) = ObjectId::new(raw_id) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "INVALID_OBJECT_ID",
            "Object id must be > 0",
        );
    };
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    match ws.network.object_form(oid) {
        Ok(form) => {
            HttpResponse::ok_json(object_form_to_json(&form)).with_revision_etag(ws.revision)
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_list_primitives(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let custom: Vec<String> = ws
        .network
        .custom_primitives()
        .map(custom_primitive_to_json)
        .collect();
    let builtin: Vec<String> = ws
        .network
        .links()
        .filter(|l| l.is_nucleo && l.ltype == LinkType::Prim)
        .map(|l| json_str(&l.name))
        .collect();
    HttpResponse::ok_json(format!(
        "{{\"custom\":[{}],\"builtin\":[{}],\"custom_count\":{},\"builtin_count\":{}}}",
        custom.join(","),
        builtin.join(","),
        custom.len(),
        builtin.len()
    ))
    .with_revision_etag(ws.revision)
}

fn handle_upsert_primitive(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(name) = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_NAME",
            "Field 'name' is required",
        );
    };
    let Some(expr) = body
        .get("expr")
        .and_then(|v| v.as_str())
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
    let inputs: Vec<PrimParamSpec> = body
        .get("inputs")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let pname = item.get("name")?.as_str()?.trim().to_string();
                    if pname.is_empty() {
                        return None;
                    }
                    let domain = item
                        .get("domain")
                        .and_then(|v| v.as_str())
                        .unwrap_or("INT")
                        .trim()
                        .to_string();
                    Some(PrimParamSpec {
                        name: pname,
                        domain_name: domain,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let output = body
        .get("output")
        .and_then(|o| {
            let pname = o.get("name")?.as_str()?.trim().to_string();
            let domain = o
                .get("domain")
                .and_then(|v| v.as_str())
                .unwrap_or("INT")
                .trim()
                .to_string();
            Some(PrimParamSpec {
                name: pname,
                domain_name: domain,
            })
        })
        .unwrap_or(PrimParamSpec {
            name: "Result".to_string(),
            domain_name: "INT".to_string(),
        });

    let def = CustomPrimitiveDef {
        name: name.to_string(),
        inputs,
        output,
        multi: body.get("multi").and_then(|v| v.as_bool()).unwrap_or(false),
        expr: expr.to_string(),
        doc: body
            .get("doc")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        version: body.get("version").and_then(|v| v.as_i64()).unwrap_or(1),
        author: body
            .get("author")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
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

    if let Err(e) = staged.define_custom_primitive(def.clone()) {
        return map_abrial_error(e);
    }
    let prim_json = custom_primitive_to_json(&def);
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "primitive_upsert",
        format!("Define custom primitive '{}'", def.name),
        0,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    HttpResponse::created_json(format!(
        "{{\"ok\":true,\"revision\":{},\"primitive\":{}}}",
        rev, prim_json
    ))
    .with_revision_etag(rev)
}

fn handle_delete_primitive(
    req: &HttpRequest,
    id: &str,
    name: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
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
    if let Err(e) = staged.delete_custom_primitive(name) {
        return map_abrial_error(e);
    }
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "primitive_delete",
        format!("Delete custom primitive '{name}'"),
        0,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"deleted\":{},\"revision\":{}}}",
        json_str(name),
        rev
    ))
    .with_revision_etag(rev)
}

fn handle_export_ukif(id: &str, state: &Arc<RwLock<WorkspaceManager>>) -> HttpResponse {
    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let json = export_ukif(&ws.network, ts);
    HttpResponse::ok_json(json).with_revision_etag(ws.revision)
}

fn handle_import_ukif(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let mode = body.get("mode").and_then(|v| v.as_str()).unwrap_or("merge");
    let run_rules = body
        .get("run_rules")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Accept either `{ "ukif": "<json string>", "mode": ..., "run_rules": ... }`
    // or a direct UKIF v1.0 JSON document passed as the request body!
    let ukif_text = if let Some(s) = body.get("ukif").and_then(|v| v.as_str()) {
        s.to_string()
    } else if body.get("ukif_version").is_some() {
        match req.body_str() {
            Ok(raw) => raw.to_string(),
            Err(e) => {
                return HttpResponse::error_json(400, "Bad Request", "INVALID_UTF8", &e);
            }
        }
    } else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_UKIF",
            "Provide either a UKIF v1.0 document or field 'ukif' containing UKIF JSON",
        );
    };

    let mut mgr = match write_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    // Pilot Stage 0: UKIF defaults to `run_rules=false`; a rules-enforced workspace needs `true`.
    if let Some(resp) = reject_rule_bypass(&mgr, id, run_rules) {
        return resp;
    }
    let Some((current_rev, existing_cfg, existing_net)) = mgr
        .workspaces
        .get(id)
        .map(|ws| (ws.revision, ws.network.config(), ws.network.clone()))
    else {
        return kb_not_found(id);
    };
    if let Some(conflict) = check_if_match(req, current_rev) {
        return conflict;
    }

    let mut staged = if mode.eq_ignore_ascii_case("replace") {
        match Network::with_config(existing_cfg) {
            Ok(n) => n,
            Err(e) => return map_abrial_error(e),
        }
    } else {
        existing_net
    };

    let report = match import_ukif(&mut staged, &ukif_text, run_rules) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    let stats_json = stats_to_json(&staged.stats());
    let rep_json = ukif_import_report_to_json(&report);
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "ukif_import",
        format!(
            "Import UKIF v{} (mode={}, classes={}, facts={})",
            report.ukif_version, mode, report.classes_imported, report.facts_imported
        ),
        report.facts_imported,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"ok\":true,\"revision\":{},\"report\":{},\"stats\":{}}}",
        rev, rep_json, stats_json
    ))
    .with_revision_etag(rev)
}
