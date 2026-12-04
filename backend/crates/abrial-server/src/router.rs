use crate::http::{HttpRequest, HttpResponse};
use crate::state::WorkspaceManager;
use abrial_core::ddl::ast::Statement;
use abrial_core::ddl::resolve_fact_args;
use abrial_core::json::{
    aspect_summary_to_json, association_def_to_json, class_def_to_json, fact_record_to_json,
    graph_payload_to_json, json_str, link_def_to_json, load_report_to_json, query_result_to_json,
    rule_def_to_json, stats_to_json, tx_report_to_json,
};
use abrial_core::{
    export_ddl, load_ddl, parse_ddl, parse_json, AbrialError, FactId, GraphMode, LinkType,
    NucleoConfig, ObjectId, QueryOptions,
};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Routes an HTTP request against `/api/v1/*` (or optional static frontend files).
pub fn handle_request(
    req: &HttpRequest,
    state: &Arc<RwLock<WorkspaceManager>>,
    static_dir: Option<&Path>,
) -> HttpResponse {
    if req.method == "OPTIONS" {
        return HttpResponse::no_content();
    }

    let path = req.path.trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    if segments.len() >= 2 && segments[0] == "api" && segments[1] == "v1" {
        return handle_api_v1(req, &segments[2..], state);
    }

    if let Some(dir) = static_dir {
        if req.method == "GET" {
            return serve_static(dir, &req.path);
        }
    }

    HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "Endpoint not found")
}

fn handle_api_v1(
    req: &HttpRequest,
    segs: &[&str],
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    match (req.method.as_str(), segs) {
        // GET /api/v1/health
        ("GET", ["health"]) => {
            let count = state.read().map(|m| m.workspaces.len()).unwrap_or(0);
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            HttpResponse::ok_json(format!(
                "{{\"status\":\"healthy\",\"version\":{},\"engine\":\"abrial-core\",\"workspaces\":{},\"timestamp\":{}}}",
                json_str(env!("CARGO_PKG_VERSION")),
                count,
                ts
            ))
        }

        // GET /api/v1/kb
        ("GET", ["kb"]) => {
            let mgr = state.read().unwrap();
            let items: Vec<String> = mgr
                .workspaces
                .values()
                .map(|ws| {
                    format!(
                        "{{\"id\":{},\"name\":{},\"description\":{},\"preset\":{},\"strict_v16\":{},\"stats\":{}}}",
                        json_str(&ws.id),
                        json_str(&ws.name),
                        json_str(&ws.description),
                        json_str(&ws.preset),
                        ws.network.config().strict_v16,
                        stats_to_json(&ws.network.stats())
                    )
                })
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
            let mut mgr = state.write().unwrap();
            if mgr.delete(id) {
                HttpResponse::no_content()
            } else {
                HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"))
            }
        }

        // POST /api/v1/kb/{id}/ddl
        ("POST", ["kb", id, "ddl"]) => handle_load_ddl(req, id, state),

        // GET /api/v1/kb/{id}/export
        ("GET", ["kb", id, "export"]) => {
            let mgr = state.read().unwrap();
            let Some(ws) = mgr.workspaces.get(*id) else {
                return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
            };
            let ddl = export_ddl(&ws.network);
            if req.query.get("format").map(String::as_str) == Some("json") {
                HttpResponse::ok_json(format!("{{\"id\":{},\"ddl\":{}}}", json_str(id), json_str(&ddl)))
            } else {
                HttpResponse::text(200, "OK", ddl)
            }
        }

        // GET /api/v1/kb/{id}/graph
        ("GET", ["kb", id, "graph"]) => {
            let mgr = state.read().unwrap();
            let Some(ws) = mgr.workspaces.get(*id) else {
                return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
            };
            let mode = req
                .query
                .get("mode")
                .map(|s| GraphMode::from_str_name(s))
                .unwrap_or(GraphMode::Data);
            let include_nucleo = req.query_bool("include_nucleo", false);
            let limit = req.query_usize("limit", 300).clamp(1, 2000);
            let payload = ws.network.to_graph(mode, include_nucleo, limit);
            HttpResponse::ok_json(graph_payload_to_json(&payload))
        }

        // GET /api/v1/kb/{id}/facts
        ("GET", ["kb", id, "facts"]) => handle_list_facts(req, id, state),

        // POST /api/v1/kb/{id}/facts
        ("POST", ["kb", id, "facts"]) => handle_assert_fact(req, id, state, false),

        // DELETE /api/v1/kb/{id}/facts/{fact_id}
        ("DELETE", ["kb", id, "facts", fid_str]) => handle_delete_fact(id, fid_str, state),

        // POST /api/v1/kb/{id}/events
        ("POST", ["kb", id, "events"]) => handle_assert_fact(req, id, state, true),

        // POST /api/v1/kb/{id}/query
        ("POST", ["kb", id, "query"]) => handle_query(req, id, state),

        // GET /api/v1/kb/{id}/nav/{obj_id}
        ("GET", ["kb", id, "nav", oid_str]) => handle_nav_object(req, id, oid_str, state),

        _ => HttpResponse::error_json(404, "Not Found", "NOT_FOUND", "API endpoint not found"),
    }
}

fn parse_json_body(req: &HttpRequest) -> Result<abrial_core::JsonValue, HttpResponse> {
    let text = req
        .body_str()
        .map_err(|e| HttpResponse::error_json(400, "Bad Request", "INVALID_UTF8", &e))?;
    parse_json(text)
        .map_err(|e| HttpResponse::error_json(400, "Bad Request", "INVALID_JSON", &e))
}

fn handle_create_kb(
    req: &HttpRequest,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(name) = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
        return HttpResponse::error_json(400, "Bad Request", "MISSING_NAME", "Field 'name' is required");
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

    let mut mgr = state.write().unwrap();
    match mgr.create(
        name,
        description,
        preset,
        NucleoConfig { strict_v16 },
        initial_ddl,
    ) {
        Ok(ws) => HttpResponse::created_json(format!(
            "{{\"id\":{},\"name\":{},\"description\":{},\"preset\":{},\"strict_v16\":{},\"stats\":{}}}",
            json_str(&ws.id),
            json_str(&ws.name),
            json_str(&ws.description),
            json_str(&ws.preset),
            ws.network.config().strict_v16,
            stats_to_json(&ws.network.stats())
        )),
        Err(e) => map_abrial_error(e),
    }
}

fn handle_inspect_kb(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mgr = state.read().unwrap();
    let Some(ws) = mgr.workspaces.get(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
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

    HttpResponse::ok_json(format!(
        "{{\"id\":{},\"name\":{},\"description\":{},\"preset\":{},\"strict_v16\":{},\"stats\":{},\"classes\":[{}],\"links\":[{}],\"associations\":[{}],\"rules\":[{}]}}",
        json_str(&ws.id),
        json_str(&ws.name),
        json_str(&ws.description),
        json_str(&ws.preset),
        net.config().strict_v16,
        stats_to_json(&net.stats()),
        classes.join(","),
        links.join(","),
        associations.join(","),
        rules.join(",")
    ))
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
        return HttpResponse::error_json(400, "Bad Request", "MISSING_DDL", "Field 'ddl' is required");
    };
    let run_rules = body
        .get("run_rules")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let mut mgr = state.write().unwrap();
    let Some(ws) = mgr.workspaces.get_mut(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
    };

    // Clone network before applying multi-statement DDL so syntax/schema failures never half-mutate the KB!
    let mut staged = ws.network.clone();
    match load_ddl(&mut staged, ddl, run_rules) {
        Ok(report) => {
            ws.network = staged;
            HttpResponse::ok_json(format!(
                "{{\"ok\":true,\"load_report\":{},\"stats\":{}}}",
                load_report_to_json(&report),
                stats_to_json(&ws.network.stats())
            ))
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_list_facts(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let mgr = state.read().unwrap();
    let Some(ws) = mgr.workspaces.get(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
    };
    let include_nucleo = req.query_bool("include_nucleo", false);
    let relation_filter = req.query.get("relation").map(String::as_str);
    let limit = req.query_usize("limit", 100).clamp(1, 1000);
    let offset = req.query_usize("offset", 0);

    let net = &ws.network;
    let nuc = net.nucleo();
    let skip_reflexive = [
        nuc.rel_categ,
        nuc.rel_isa,
        nuc.rel_ltype,
        nuc.rel_sl_lk,
        nuc.rel_domain,
        nuc.rel_atype,
        nuc.rel_hold,
        nuc.rel_sour,
        nuc.rel_poly,
        nuc.rel_local,
        nuc.rel_genlk,
    ];

    let all: Vec<_> = net
        .facts()
        .filter(|f| {
            if f.is_event {
                return false;
            }
            if !include_nucleo && (f.is_nucleo || skip_reflexive.contains(&f.link_id)) {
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

    let mut mgr = state.write().unwrap();
    let Some(ws) = mgr.workspaces.get_mut(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
    };

    let mut smap = HashMap::new();
    let (link_id, args) = match resolve_fact_args(&mut ws.network, fact_ast, &mut smap) {
        Ok(pair) => pair,
        Err(e) => return map_abrial_error(e),
    };

    let tx_res = if is_event {
        ws.network.assert_event_tx(link_id, args)
    } else {
        ws.network.assert_fact_tx(link_id, args)
    };

    match tx_res {
        Ok(report) => {
            let status = if is_event { 200 } else { 201 };
            let reason = if is_event { "OK" } else { "Created" };
            HttpResponse::json(
                status,
                reason,
                format!(
                    "{{\"ok\":true,\"tx\":{},\"stats\":{}}}",
                    tx_report_to_json(&report),
                    stats_to_json(&ws.network.stats())
                ),
            )
        }
        Err(e) => map_abrial_error(e),
    }
}

fn handle_delete_fact(
    id: &str,
    fid_str: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let raw_id = match fid_str.parse::<u64>().ok().and_then(FactId::new) {
        Some(f) => f,
        None => {
            return HttpResponse::error_json(400, "Bad Request", "INVALID_FACT_ID", "Invalid fact ID");
        }
    };
    let mut mgr = state.write().unwrap();
    let Some(ws) = mgr.workspaces.get_mut(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
    };
    if ws.network.fact(raw_id).is_none() {
        return HttpResponse::error_json(404, "Not Found", "FACT_NOT_FOUND", "Fact not found");
    }
    match ws.network.retract_fact(raw_id) {
        Ok(()) => HttpResponse::no_content(),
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
        return HttpResponse::error_json(400, "Bad Request", "MISSING_EXPR", "Field 'expr' is required");
    };
    let trace = body.get("trace").and_then(|v| v.as_bool()).unwrap_or(true);
    let open_scan = body
        .get("open_scan")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mgr = state.read().unwrap();
    let Some(ws) = mgr.workspaces.get(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
    };

    let opts = QueryOptions {
        allow_open_scan: open_scan,
        record_trace: trace,
        ..Default::default()
    };
    match ws.network.query_str(expr, opts) {
        Ok(result) => HttpResponse::ok_json(query_result_to_json(&result)),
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
            return HttpResponse::error_json(400, "Bad Request", "INVALID_OBJECT_ID", "Invalid object ID");
        }
    };
    let include_nucleo = req.query_bool("include_nucleo", false);

    let mgr = state.read().unwrap();
    let Some(ws) = mgr.workspaces.get(id) else {
        return HttpResponse::error_json(404, "Not Found", "KB_NOT_FOUND", &format!("Workspace '{id}' not found"));
    };
    let net = &ws.network;
    let Some(obj) = net.object(oid) else {
        return HttpResponse::error_json(404, "Not Found", "OBJECT_NOT_FOUND", "Object not found");
    };
    let class_name = net
        .class_def(obj.class_id)
        .map(|c| c.name.as_str())
        .unwrap_or("TOBJ");

    let aspects = match net.nav_non_empty_aspects(oid, include_nucleo) {
        Ok(a) => a,
        Err(e) => return map_abrial_error(e),
    };

    let mut aspect_entries = Vec::with_capacity(aspects.len());
    for asp in &aspects {
        let fids = net
            .nav_aspect_facts(oid, &asp.link_name, &asp.aspect_name)
            .unwrap_or_default();
        let facts_json: Vec<String> = fids
            .iter()
            .filter_map(|&fid| net.fact(fid).map(|f| fact_record_to_json(net, f)))
            .collect();
        aspect_entries.push(format!(
            "{{\"summary\":{},\"facts\":[{}]}}",
            aspect_summary_to_json(asp),
            facts_json.join(",")
        ));
    }

    HttpResponse::ok_json(format!(
        "{{\"object_id\":{},\"display\":{},\"class_name\":{},\"is_nucleo\":{},\"aspects\":[{}]}}",
        oid.get(),
        json_str(&net.display_object(oid)),
        json_str(class_name),
        obj.is_nucleo,
        aspect_entries.join(",")
    ))
}

fn map_abrial_error(err: AbrialError) -> HttpResponse {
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
        AbrialError::TransactionRollback { reason, trace } => {
            let trace_json: Vec<String> = trace.iter().map(|s| json_str(s)).collect();
            let payload = format!(
                "{{\"error\":{{\"code\":\"TRANSACTION_ROLLBACK\",\"message\":{},\"trace\":[{}]}}}}",
                json_str(&reason),
                trace_json.join(",")
            );
            HttpResponse::json(409, "Conflict", payload)
        }
        AbrialError::ImmutableNucleo(_)
        | AbrialError::UniqViolation { .. }
        | AbrialError::KeyViolation { .. }
        | AbrialError::HoldingAspectProtected { .. }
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
        AbrialError::Io(_) => HttpResponse::error_json(
            500,
            "Internal Server Error",
            "IO_ERROR",
            &err.to_string(),
        ),
    }
}

fn serve_static(dir: &Path, req_path: &str) -> HttpResponse {
    let rel = req_path.trim_start_matches('/');
    // Guard against path traversal (`..`).
    if rel.split('/').any(|seg| seg == "..") {
        return HttpResponse::error_json(400, "Bad Request", "INVALID_PATH", "Invalid static path");
    }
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
    let Ok(bytes) = fs::read(&candidate) else {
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
        body: bytes,
    }
}
