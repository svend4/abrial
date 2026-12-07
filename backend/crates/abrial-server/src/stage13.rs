//! Stage 13 REST handlers: Bidirectional Visual Dataflow Rule/VR Builder & Living Documentation Portal.
//!
//! Routes:
//! - `GET  /api/v1/kb/{id}/dataflow`
//! - `POST /api/v1/kb/{id}/dataflow/parse`
//! - `POST /api/v1/kb/{id}/dataflow/compile`
//! - `POST /api/v1/kb/{id}/dataflow/apply`
//! - `POST /api/v1/kb/{id}/docs/generate`
//! - `GET  /api/v1/kb/{id}/docs/living`

use crate::http::{HttpRequest, HttpResponse};
use crate::persistence::now_unix_secs;
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::{
    dataflow_graph_to_json, dataflow_preview_to_json, governance_proposal_to_json, json_str,
    living_doc_report_to_json, parse_dataflow_graph_json,
};
use abrial_core::{
    compile_dataflow_to_ddl, parse_ddl_to_dataflow, refresh_dataflow_graph, Ed25519Keypair,
    JsonValue, LivingDocOptions, SigningProof,
};
use std::sync::{Arc, RwLock};

fn optional_signing_proof(actor_id: &str, body: &JsonValue) -> Option<SigningProof> {
    if let Some(sig) = body
        .get("author_signature_hex")
        .or_else(|| body.get("signature_hex"))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(SigningProof::ExternalSignatureHex(sig.to_string()));
    }
    if let Some(seed) = body
        .get("author_seed_hex")
        .or_else(|| body.get("seed_hex"))
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(SigningProof::SeedHex(seed.to_string()));
    }
    if let Some(pass) = body
        .get("author_passphrase")
        .or_else(|| body.get("passphrase"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
    {
        let kp = Ed25519Keypair::from_passphrase(actor_id, pass);
        return Some(SigningProof::SeedHex(kp.seed_hex()));
    }
    None
}

/// `GET /api/v1/kb/{id}/dataflow`
pub(crate) fn handle_list_dataflow(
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
    let graphs: Vec<String> = ws
        .network
        .list_dataflow_graphs()
        .iter()
        .map(dataflow_graph_to_json)
        .collect();

    let mut relations: Vec<String> = ws
        .network
        .links()
        .filter(|l| !l.is_nucleo)
        .map(|l| {
            let aspects: Vec<String> = l.aspects.iter().map(|a| json_str(&a.name)).collect();
            format!(
                "{{\"name\":{},\"ltype\":{},\"arity\":{},\"aspects\":[{}]}}",
                json_str(&l.name),
                json_str(l.ltype.as_str()),
                l.arity(),
                aspects.join(",")
            )
        })
        .collect();
    relations.sort();

    let mut classes: Vec<String> = ws
        .network
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| json_str(&c.name))
        .collect();
    classes.sort();

    HttpResponse::ok_json(format!(
        "{{\"workspace_id\":{},\"revision\":{},\"graphs\":[{}],\"schema_relations\":[{}],\"schema_classes\":[{}]}}",
        json_str(&ws.id),
        ws.revision,
        graphs.join(","),
        relations.join(","),
        classes.join(",")
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/dataflow/parse`
pub(crate) fn handle_parse_dataflow(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(ddl) = body
        .get("ddl")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_DDL",
            "Field 'ddl' is required",
        );
    };

    let mgr = match read_state(state) {
        Ok(g) => g,
        Err(resp) => return resp,
    };
    let Some(ws) = mgr.workspaces.get(id) else {
        return kb_not_found(id);
    };
    let graphs = match parse_ddl_to_dataflow(ddl) {
        Ok(g) => g,
        Err(e) => return map_abrial_error(e),
    };
    let items: Vec<String> = graphs.iter().map(dataflow_graph_to_json).collect();
    HttpResponse::ok_json(format!(
        "{{\"workspace_id\":{},\"revision\":{},\"graphs\":[{}]}}",
        json_str(&ws.id),
        ws.revision,
        items.join(",")
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/dataflow/compile`
pub(crate) fn handle_compile_dataflow(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let graph_val = body.get("graph").unwrap_or(&body);
    let graph = match parse_dataflow_graph_json(graph_val) {
        Ok(g) => g,
        Err(msg) => {
            return HttpResponse::error_json(400, "Bad Request", "INVALID_DATAFLOW_GRAPH", &msg);
        }
    };
    let trigger_expr = body
        .get("trigger_expr")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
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

    let preview = match ws
        .network
        .preview_dataflow_graph(&graph, trigger_expr, is_event)
    {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };
    let refreshed = refresh_dataflow_graph(graph.clone()).unwrap_or(graph);

    HttpResponse::ok_json(format!(
        "{{\"workspace_id\":{},\"revision\":{},\"graph\":{},\"preview\":{}}}",
        json_str(&ws.id),
        ws.revision,
        dataflow_graph_to_json(&refreshed),
        dataflow_preview_to_json(&preview)
    ))
    .with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/dataflow/apply`
pub(crate) fn handle_apply_dataflow(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let graph_val = body.get("graph").unwrap_or(&body);
    let graph = match parse_dataflow_graph_json(graph_val) {
        Ok(g) => g,
        Err(msg) => {
            return HttpResponse::error_json(400, "Bad Request", "INVALID_DATAFLOW_GRAPH", &msg);
        }
    };
    let replace_existing = body
        .get("replace_existing")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let as_draft = body
        .get("as_draft")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let refreshed = match refresh_dataflow_graph(graph) {
        Ok(g) => g,
        Err(e) => return map_abrial_error(e),
    };
    let compiled_ddl = match compile_dataflow_to_ddl(&refreshed) {
        Ok(d) => d,
        Err(e) => return map_abrial_error(e),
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

    if as_draft {
        let actor_id = body
            .get("actor_id")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("analyst_alice");
        let Some(proof) = optional_signing_proof(actor_id, &body) else {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "MISSING_SIGNING_PROOF",
                "Submitting as Trust Draft requires 'author_seed_hex', 'author_passphrase', or 'author_signature_hex'",
            );
        };
        let title = body
            .get("title")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Visual Rule Studio: {}", refreshed.name));
        let rationale = body
            .get("rationale")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&refreshed.narrative_ru);
        let now = now_unix_secs();
        let prop = match staged.trust_submit_draft(
            actor_id,
            &title,
            &compiled_ddl,
            rationale,
            Vec::new(),
            now,
            &proof,
        ) {
            Ok(p) => p,
            Err(e) => return map_abrial_error(e),
        };
        let rev = match mgr.commit_staged_mutation(
            id,
            staged,
            "dataflow_submit_draft",
            format!(
                "Submitted visual {} '{}' as Trust Draft {}",
                refreshed.kind.as_str(),
                refreshed.name,
                prop.id
            ),
            1,
            0,
        ) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        };
        return HttpResponse::ok_json(format!(
            "{{\"revision\":{},\"mode\":\"trust_draft\",\"compiled_ddl\":{},\"graph\":{},\"proposal\":{}}}",
            rev,
            json_str(&compiled_ddl),
            dataflow_graph_to_json(&refreshed),
            governance_proposal_to_json(&prop)
        ))
        .with_revision_etag(rev);
    }

    if let Err(e) = staged.apply_dataflow_graph(&refreshed, replace_existing) {
        return map_abrial_error(e);
    }
    let rev = match mgr.commit_staged_mutation(
        id,
        staged,
        "dataflow_apply",
        format!(
            "Applied visual {} '{}' to knowledge base",
            refreshed.kind.as_str(),
            refreshed.name
        ),
        1,
        0,
    ) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"mode\":\"applied\",\"compiled_ddl\":{},\"graph\":{}}}",
        rev,
        json_str(&compiled_ddl),
        dataflow_graph_to_json(&refreshed)
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/docs/generate`
pub(crate) fn handle_generate_living_docs(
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
                    let who = signer_id.as_deref().unwrap_or("living_docs");
                    Ed25519Keypair::from_passphrase(who, pass).seed_hex()
                })
        });

    let opts = LivingDocOptions {
        title: body
            .get("title")
            .and_then(JsonValue::as_str)
            .map(String::from)
            .or_else(|| Some(format!("{} — Living Specification", ws.name))),
        locale: body
            .get("locale")
            .and_then(JsonValue::as_str)
            .unwrap_or("ru")
            .to_string(),
        include_matrix_graph: body
            .get("include_matrix_graph")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true),
        include_trust_appendix: body
            .get("include_trust_appendix")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true),
        include_mermaid: body
            .get("include_mermaid")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true),
        matrix_row_class: body
            .get("matrix_row_class")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        matrix_col_class: body
            .get("matrix_col_class")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        generated_at: now_unix_secs(),
        signing_seed_hex,
        signer_id,
    };

    let rep = match ws.network.generate_living_documentation(&opts) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    HttpResponse::ok_json(living_doc_report_to_json(&rep)).with_revision_etag(ws.revision)
}

/// `GET /api/v1/kb/{id}/docs/living?format=html|md|json&locale=ru|en`
pub(crate) fn handle_get_living_docs(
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

    let format = req
        .query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "html".to_string());
    let locale = req
        .query
        .get("locale")
        .cloned()
        .unwrap_or_else(|| "ru".to_string());
    let title = req
        .query
        .get("title")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| Some(format!("{} — Living Specification", ws.name)));

    let opts = LivingDocOptions {
        title,
        locale,
        include_matrix_graph: req.query_bool("include_matrix_graph", true),
        include_trust_appendix: req.query_bool("include_trust_appendix", true),
        include_mermaid: req.query_bool("include_mermaid", true),
        matrix_row_class: req
            .query
            .get("row_class")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        matrix_col_class: req
            .query
            .get("col_class")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        generated_at: now_unix_secs(),
        signing_seed_hex: None,
        signer_id: None,
    };

    let rep = match ws.network.generate_living_documentation(&opts) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };

    match format.as_str() {
        "json" => {
            HttpResponse::ok_json(living_doc_report_to_json(&rep)).with_revision_etag(ws.revision)
        }
        "md" | "markdown" => HttpResponse::text(200, "OK", rep.markdown)
            .with_header(
                "Content-Disposition",
                format!("inline; filename=\"{}-living-spec.md\"", ws.id),
            )
            .with_revision_etag(ws.revision),
        _ => HttpResponse::html(200, "OK", rep.html)
            .with_header(
                "Content-Security-Policy",
                "default-src 'none'; style-src 'unsafe-inline'",
            )
            .with_revision_etag(ws.revision),
    }
}
