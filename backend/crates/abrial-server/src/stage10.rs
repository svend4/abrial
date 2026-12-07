//! Stage 10 REST handlers for the Reversible Graph-Matrix Specification & Evidence Workbench:
//! - `POST /api/v1/kb/{id}/matrix-graph/project`
//! - `POST /api/v1/kb/{id}/matrix-graph/verify`
//! - `POST /api/v1/kb/{id}/matrix-graph/impact`
//! - `POST /api/v1/kb/{id}/matrix-graph/compare`
//! - `POST /api/v1/kb/{id}/matrix-graph/drift` (pilot Stage 0: hash-based drift check)

use crate::http::{HttpRequest, HttpResponse};
use crate::router::{
    check_if_match, kb_not_found, map_abrial_error, parse_json_body, read_state, write_state,
};
use crate::state::WorkspaceManager;
use abrial_core::json::anchor_drift_report_to_json;
use abrial_core::json::{
    anchor_impact_report_to_json, matrix_graph_projection_to_json, matrix_verify_report_to_json,
    pairwise_compare_report_to_json,
};
use abrial_core::{
    compare_matrix_graphs, load_ddl, EpistemicStatus, JsonValue, MatrixGraphFilter, Network,
};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

fn parse_matrix_filter(net: &Network, body: &JsonValue) -> Result<MatrixGraphFilter, HttpResponse> {
    let mut user_classes: Vec<String> = net
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| c.name.clone())
        .collect();
    user_classes.sort();

    let row_class = body
        .get("row_class")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| user_classes.first().cloned());
    let col_class = body
        .get("col_class")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| row_class.clone());

    let (Some(rc), Some(cc)) = (row_class, col_class) else {
        return Err(HttpResponse::error_json(
            400,
            "Bad Request",
            "NO_USER_CLASSES",
            "Workspace has no user classes to build a Graph-Matrix projection",
        ));
    };

    let relations: Vec<String> = body
        .get("relations")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let status = match body
        .get("status")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match EpistemicStatus::parse(raw) {
            Some(s) => Some(s),
            None => {
                return Err(HttpResponse::error_json(
                    400,
                    "Bad Request",
                    "INVALID_STATUS",
                    &format!("Unknown epistemic status '{raw}'"),
                ));
            }
        },
        None => None,
    };

    Ok(MatrixGraphFilter {
        title: body
            .get("title")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        row_class: rc,
        col_class: cc,
        relations,
        include_derived: body
            .get("include_derived")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true),
        role: body
            .get("role")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        edition: body
            .get("edition")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        version: body
            .get("version")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        status,
        hide_empty_axes: body
            .get("hide_empty_axes")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
    })
}

/// `POST /api/v1/kb/{id}/matrix-graph/project`
pub(crate) fn handle_matrix_graph_project(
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
    let filter = match parse_matrix_filter(&ws.network, &body) {
        Ok(f) => f,
        Err(resp) => return resp,
    };

    match ws.network.project_matrix_graph(&filter) {
        Ok(proj) => HttpResponse::ok_json(matrix_graph_projection_to_json(&proj))
            .with_revision_etag(ws.revision),
        Err(e) => map_abrial_error(e),
    }
}

/// `POST /api/v1/kb/{id}/matrix-graph/verify`
pub(crate) fn handle_matrix_graph_verify(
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
    let filter = match parse_matrix_filter(&ws.network, &body) {
        Ok(f) => f,
        Err(resp) => return resp,
    };

    let proj = match ws.network.project_matrix_graph(&filter) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };
    let report = ws.network.verify_matrix_graph(&proj);
    HttpResponse::ok_json(matrix_verify_report_to_json(&report)).with_revision_etag(ws.revision)
}

/// `POST /api/v1/kb/{id}/matrix-graph/impact`
pub(crate) fn handle_matrix_graph_impact(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(file) = body
        .get("file")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FILE",
            "Field 'file' is required for source anchor impact analysis",
        );
    };
    let anchor = body
        .get("anchor")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let new_hash = body
        .get("new_hash")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mark_stale = body
        .get("mark_stale")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    if !mark_stale {
        let mgr = match read_state(state) {
            Ok(g) => g,
            Err(resp) => return resp,
        };
        let Some(ws) = mgr.workspaces.get(id) else {
            return kb_not_found(id);
        };
        let filter = match parse_matrix_filter(&ws.network, &body) {
            Ok(f) => f,
            Err(resp) => return resp,
        };
        let mut clone = ws.network.clone();
        return match clone.analyze_anchor_impact(&filter, file, anchor, new_hash, false) {
            Ok(rep) => HttpResponse::ok_json(format!(
                "{{\"revision\":{},\"report\":{}}}",
                ws.revision,
                anchor_impact_report_to_json(&rep)
            ))
            .with_revision_etag(ws.revision),
            Err(e) => map_abrial_error(e),
        };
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
    let filter = match parse_matrix_filter(&staged, &body) {
        Ok(f) => f,
        Err(resp) => return resp,
    };

    let rep = match staged.analyze_anchor_impact(&filter, file, anchor, new_hash, true) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    // Pilot Stage 0: replacing stored hashes ("re-baseline") makes later drift checks report
    // "unchanged", so it is journaled as its own operation; a rules-enforced workspace leaves it
    // to an Admin, while plain stale marking stays open to Editors.
    let op = if new_hash.is_some() {
        "matrix_anchor_rebaseline"
    } else {
        "matrix_anchor_impact"
    };
    let rev = if rep.marked_stale_count > 0 || new_hash.is_some() {
        match mgr.commit_staged_mutation(
            id,
            staged,
            op,
            format!(
                "Anchor change '{file}' marked {} edge(s) needs_reverification",
                rep.marked_stale_count
            ),
            rep.marked_stale_count,
            0,
        ) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        }
    } else {
        current_rev
    };

    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"report\":{}}}",
        rev,
        anchor_impact_report_to_json(&rep)
    ))
    .with_revision_etag(rev)
}

/// `POST /api/v1/kb/{id}/matrix-graph/compare`
/// Supports either:
/// - branch-vs-branch: `{ "left_branch": "main", "right_branch": "v2", ...filter }`
/// - time-vs-time: `{ "left_ts": 100, "right_ts": 250, ...filter }`
pub(crate) fn handle_matrix_graph_compare(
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
    let filter = match parse_matrix_filter(&ws.network, &body) {
        Ok(f) => f,
        Err(resp) => return resp,
    };

    let left_ts = body.get("left_ts").and_then(JsonValue::as_i64);
    let right_ts = body.get("right_ts").and_then(JsonValue::as_i64);

    let (left_label, left_net, right_label, right_net) = if let (Some(ts_a), Some(ts_b)) =
        (left_ts, right_ts)
    {
        (
            format!("t={ts_a}"),
            ws.network.snapshot_at_time(ts_a),
            format!("t={ts_b}"),
            ws.network.snapshot_at_time(ts_b),
        )
    } else {
        let lb = body
            .get("left_branch")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("main");
        let rb = body
            .get("right_branch")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(ws.active_branch.as_str());

        let build_branch_net = |bname: &str| -> Result<Network, HttpResponse> {
            if bname == ws.active_branch {
                return Ok(ws.network.clone());
            }
            let Some(brec) = ws.branches.get(bname) else {
                return Err(HttpResponse::error_json(
                    404,
                    "Not Found",
                    "BRANCH_NOT_FOUND",
                    &format!("Branch '{bname}' not found"),
                ));
            };
            let mut net = Network::with_config(ws.network.config()).map_err(map_abrial_error)?;
            load_ddl(&mut net, &brec.head_ddl, false).map_err(map_abrial_error)?;
            Ok(net)
        };

        let lnet = match build_branch_net(lb) {
            Ok(n) => n,
            Err(resp) => return resp,
        };
        let rnet = match build_branch_net(rb) {
            Ok(n) => n,
            Err(resp) => return resp,
        };
        (lb.to_string(), lnet, rb.to_string(), rnet)
    };

    let left_proj = match left_net.project_matrix_graph(&filter) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };
    let right_proj = match right_net.project_matrix_graph(&filter) {
        Ok(p) => p,
        Err(e) => return map_abrial_error(e),
    };

    let report = compare_matrix_graphs(&left_label, &left_proj, &right_label, &right_proj);
    HttpResponse::ok_json(pairwise_compare_report_to_json(&report)).with_revision_etag(ws.revision)
}

/// Pilot Stage 0: `POST /api/v1/kb/{id}/matrix-graph/drift`.
///
/// Body: `{"row_class", "col_class", "file", "anchors": {"<anchor>": "<sha256>"}, "mark_stale",
/// "update_hashes"}`. The client hashes the current document locally and sends only
/// `anchor -> hash`; the server compares them with the `Hash` slot of every `*Anchor` fact for that
/// exact `file`. Without `mark_stale` the check is read-only. With `mark_stale: true` dependent edges
/// become `needs_reverification` (op `matrix_anchor_drift`). With `update_hashes: true` as well, the
/// stored hashes are replaced (op `matrix_anchor_rebaseline`, Admin-only in rules-enforced
/// workspaces). Changed anchors without dependent edges in the projection are reported in
/// `unlinked` and left untouched.
pub fn handle_matrix_graph_drift(
    req: &HttpRequest,
    id: &str,
    state: &Arc<RwLock<WorkspaceManager>>,
) -> HttpResponse {
    let body = match parse_json_body(req) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let Some(file) = body
        .get("file")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_FILE",
            "Field 'file' is required for a drift check",
        );
    };
    let Some(anchor_map) = body.get("anchors").and_then(JsonValue::as_object) else {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "MISSING_ANCHORS",
            "Field 'anchors' must be an object {\"<anchor>\": \"<hash>\"}",
        );
    };
    let mut current: BTreeMap<String, String> = BTreeMap::new();
    for (anchor, hash) in anchor_map {
        let Some(h) = hash.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return HttpResponse::error_json(
                400,
                "Bad Request",
                "INVALID_ANCHOR_HASH",
                &format!("Hash for anchor '{anchor}' must be a non-empty string"),
            );
        };
        current.insert(anchor.clone(), h.to_string());
    }
    if current.is_empty() {
        return HttpResponse::error_json(
            400,
            "Bad Request",
            "EMPTY_ANCHORS",
            "Field 'anchors' must contain at least one anchor",
        );
    }
    let mark_stale = body
        .get("mark_stale")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    // Re-baselining (replacing stored hashes) only together with stale marking.
    let update_hashes = mark_stale
        && body
            .get("update_hashes")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);

    if !mark_stale {
        let mgr = match read_state(state) {
            Ok(g) => g,
            Err(resp) => return resp,
        };
        let Some(ws) = mgr.workspaces.get(id) else {
            return kb_not_found(id);
        };
        let filter = match parse_matrix_filter(&ws.network, &body) {
            Ok(f) => f,
            Err(resp) => return resp,
        };
        let mut clone = ws.network.clone();
        return match clone.check_anchor_drift(&filter, file, &current, false, false) {
            Ok(rep) => HttpResponse::ok_json(format!(
                "{{\"revision\":{},\"report\":{}}}",
                ws.revision,
                anchor_drift_report_to_json(&rep)
            ))
            .with_revision_etag(ws.revision),
            Err(e) => map_abrial_error(e),
        };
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
    let filter = match parse_matrix_filter(&staged, &body) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let rep = match staged.check_anchor_drift(&filter, file, &current, true, update_hashes) {
        Ok(r) => r,
        Err(e) => return map_abrial_error(e),
    };
    // Pilot Stage 0: re-baselining is its own (privileged in enforced workspaces) operation.
    let op = if update_hashes {
        "matrix_anchor_rebaseline"
    } else {
        "matrix_anchor_drift"
    };
    let rev = if rep.marked_stale_count == 0 && rep.rebaselined.is_empty() {
        current_rev
    } else {
        match mgr.commit_staged_mutation(
            id,
            staged,
            op,
            format!(
                "Anchor drift '{file}': {} changed anchor(s), {} value(s) marked needs_reverification, {} re-baselined",
                rep.changed.len(),
                rep.marked_stale_count,
                rep.rebaselined.len()
            ),
            rep.marked_stale_count,
            0,
        ) {
            Ok(r) => r,
            Err(e) => return map_abrial_error(e),
        }
    };
    HttpResponse::ok_json(format!(
        "{{\"revision\":{},\"report\":{}}}",
        rev,
        anchor_drift_report_to_json(&rep)
    ))
    .with_revision_etag(rev)
}
