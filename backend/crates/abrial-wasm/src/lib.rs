//! Zero-dependency WebAssembly (`wasm32-unknown-unknown`) C-ABI + JSON bridge
//! for running `abrial-core` and `abrial-macro` locally in browsers and Node.js (`C4`).
//!
//! ABI contract:
//! - Host allocates input bytes via `abrial_alloc(len)`, writes UTF-8 JSON into linear memory,
//!   and calls `abrial_exec_json(ptr, len)`.
//! - Return value is a packed `u64`: `((out_ptr as u64) << 32) | (out_len as u64)`.
//! - Host reads `out_len` UTF-8 JSON bytes at `out_ptr`, then frees both buffers with
//!   `abrial_dealloc(ptr, len)`.

use abrial_core::ddl::ast::FactAst;
use abrial_core::ddl::{parse_query_atom, resolve_fact_args};
use abrial_core::json::{
    analysis_report_to_json, anchor_impact_report_to_json, auditor_bundle_check_to_json,
    crdt_op_to_json, crdt_sync_report_to_json, dataflow_graph_to_json, dataflow_preview_to_json,
    dialog4_command_result_to_json, dialog4_state_to_json, distill_report_to_json,
    hypertable_page_to_json, impact_report_to_json, intervention_report_to_json, json_opt_str,
    json_str, living_doc_report_to_json, load_report_to_json, ltl_report_to_json, matrix2d_to_json,
    matrix_graph_projection_to_json, matrix_verify_report_to_json, nl_compile_report_to_json,
    parse_crdt_op_json, parse_dataflow_graph_json, parse_trust_store_json,
    provenance_levels_report_to_json, query_plan_to_json, query_result_to_json, rca_report_to_json,
    semantic_hit_to_json, stats_to_json, test_suite_report_to_json,
    trust_verification_report_to_json, tx_report_to_json, ukif_import_report_to_json,
};
use abrial_core::{
    a2ui_catalogs_to_json, a2ui_surface_bundle_to_json, a2ui_validation_report_to_json,
    builtin_a2ui_catalogs, builtin_cartridge_catalog, code_grep_scope,
    code_grep_scope_report_to_json, code_scan_ingest_report_to_json, code_structural_match,
    document_ingest_report_to_json, export_ddl, export_network_sql, export_ukif,
    formal_audit_report_to_json, handle_mcp_jsonrpc, import_ukif, lean4_export_bundle_to_json,
    load_ddl, parse_code_files_json, parse_ddl_to_dataflow, parse_json, refresh_dataflow_graph,
    sql_export_report_to_json, structural_scan_report_to_json, validate_a2ui_stream,
    verify_auditor_bundle_json, verify_signature_hex, verify_trust_store, A2uiCallerKind,
    ActorKind, AudienceLevel, CodeScanIngestRequest, CrdtOpKind, CrdtReplica, DocumentFormat,
    DocumentIngestRequest, DomainCartridgePack, Ed25519Keypair, FactId, HypertableQuery,
    IngestMode, JsonValue, LivingDocOptions, LtlFormula, MatrixGraphFilter, Network, NucleoConfig,
    ProvenanceLevelsRequest, QueryOptions, SqlDialect, StructuralMatchOptions,
};
use abrial_macro::{
    builtin_pipeline_presets, eval_template, pipeline_run_report_to_json, run_pipeline,
    MacroOptions, PipelineSpec,
};
use std::collections::{BTreeMap, HashMap};
use std::slice;
use std::sync::{Mutex, OnceLock};

struct SessionEntry {
    network: Network,
    crdt: CrdtReplica,
}

struct SessionStore {
    next_id: u64,
    sessions: BTreeMap<u64, SessionEntry>,
}

fn store() -> &'static Mutex<SessionStore> {
    static STORE: OnceLock<Mutex<SessionStore>> = OnceLock::new();
    STORE.get_or_init(|| {
        Mutex::new(SessionStore {
            next_id: 1,
            sessions: BTreeMap::new(),
        })
    })
}

fn alloc_string_buf(s: String) -> (*mut u8, usize) {
    let bytes = s.into_bytes();
    let len = bytes.len();
    let ptr = alloc_bytes(len);
    if len > 0 && !ptr.is_null() {
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, len);
        }
    }
    (ptr, len)
}

fn pack_string(s: String) -> u64 {
    let (ptr, len) = alloc_string_buf(s);
    (((ptr as usize as u32) as u64) << 32) | ((len as u32) as u64)
}

fn alloc_bytes(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let mut buf = vec![0u8; len];
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Allocates `len` bytes inside linear memory for the host to write UTF-8 request data.
#[no_mangle]
pub extern "C" fn abrial_alloc(len: usize) -> *mut u8 {
    alloc_bytes(len)
}

/// Frees a buffer previously allocated by `abrial_alloc` or returned by `abrial_exec_json`.
///
/// # Safety
/// `ptr` and `len` must match a live allocation created by `abrial_alloc` / `pack_string`.
#[no_mangle]
pub unsafe extern "C" fn abrial_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() && len > 0 {
        let _ = Vec::from_raw_parts(ptr, len, len);
    }
}

/// Returns packed `(ptr << 32) | len` pointing to UTF-8 JSON with engine & WASM bridge version.
#[no_mangle]
pub extern "C" fn abrial_version() -> u64 {
    pack_string(format!(
        "{{\"engine\":\"abrial-core\",\"wasm_bridge\":{},\"ukif_version\":\"1.0\"}}",
        json_str(env!("CARGO_PKG_VERSION"))
    ))
}

/// Pointer-width-independent C-ABI variant for 64-bit native embedding tests.
///
/// # Safety
/// `in_ptr` must point to `in_len` valid bytes, and `out_ptr`/`out_len` must be valid writable pointers.
#[no_mangle]
pub unsafe extern "C" fn abrial_exec_json_out(
    in_ptr: *const u8,
    in_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) {
    let input = if in_ptr.is_null() || in_len == 0 {
        ""
    } else {
        let bytes = slice::from_raw_parts(in_ptr, in_len);
        match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                let (p, l) = alloc_string_buf(err_json("INVALID_UTF8", &e.to_string()));
                *out_ptr = p;
                *out_len = l;
                return;
            }
        }
    };
    let (p, l) = alloc_string_buf(exec_json_str(input));
    *out_ptr = p;
    *out_len = l;
}

/// Executes a JSON command against `abrial-core` / `abrial-macro` and returns packed `(ptr << 32) | len`
/// (intended for 32-bit `wasm32-unknown-unknown` hosts).
///
/// # Safety
/// `ptr` must point to `len` valid bytes inside linear memory.
#[no_mangle]
pub unsafe extern "C" fn abrial_exec_json(ptr: *const u8, len: usize) -> u64 {
    let input = if ptr.is_null() || len == 0 {
        ""
    } else {
        let bytes = slice::from_raw_parts(ptr, len);
        match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => return pack_string(err_json("INVALID_UTF8", &e.to_string())),
        }
    };
    pack_string(exec_json_str(input))
}

fn err_json(code: &str, msg: &str) -> String {
    format!(
        "{{\"ok\":false,\"error\":{{\"code\":{},\"message\":{}}}}}",
        json_str(code),
        json_str(msg)
    )
}

fn load_network_from_req(req: &JsonValue) -> Result<Network, String> {
    let strict_v16 = req
        .get("strict_v16")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let run_rules = req
        .get("run_rules")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let ddl = req.get("ddl").and_then(JsonValue::as_str).unwrap_or("");
    let mut net = Network::with_config(NucleoConfig { strict_v16 }).map_err(|e| e.to_string())?;
    if !ddl.trim().is_empty() {
        load_ddl(&mut net, ddl, run_rules).map_err(|e| e.to_string())?;
    }
    Ok(net)
}

/// Pure-Rust JSON dispatcher shared by both native tests and WASM exports.
pub fn exec_json_str(input: &str) -> String {
    let req = match parse_json(input) {
        Ok(v) => v,
        Err(e) => return err_json("INVALID_JSON", &e),
    };
    let Some(op) = req.get("op").and_then(JsonValue::as_str) else {
        return err_json("MISSING_OP", "Field 'op' is required");
    };

    match op {
        "check" => {
            let strict_v16 = req
                .get("strict_v16")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let run_rules = req
                .get("run_rules")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let ddl = req.get("ddl").and_then(JsonValue::as_str).unwrap_or("");
            let mut net = match Network::with_config(NucleoConfig { strict_v16 }) {
                Ok(n) => n,
                Err(e) => return err_json("INIT_ERROR", &e.to_string()),
            };
            match load_ddl(&mut net, ddl, run_rules) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"stats\":{}}}",
                    load_report_to_json(&rep),
                    stats_to_json(&net.stats())
                ),
                Err(e) => err_json("DDL_ERROR", &e.to_string()),
            }
        }
        "query" => {
            let Some(expr) = req.get("expr").and_then(JsonValue::as_str) else {
                return err_json("MISSING_EXPR", "Field 'expr' is required");
            };
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let opts = QueryOptions {
                allow_open_scan: req
                    .get("open_scan")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false),
                record_trace: req
                    .get("trace")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false),
                ..QueryOptions::default()
            };
            match net.query_str(expr, opts) {
                Ok(res) => format!("{{\"ok\":true,\"result\":{}}}", query_result_to_json(&res)),
                Err(e) => err_json("QUERY_ERROR", &e.to_string()),
            }
        }
        "explain" => {
            let Some(expr) = req.get("expr").and_then(JsonValue::as_str) else {
                return err_json("MISSING_EXPR", "Field 'expr' is required");
            };
            let analyze = req
                .get("analyze")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.explain_query(expr, QueryOptions::default(), analyze) {
                Ok(plan) => format!("{{\"ok\":true,\"plan\":{}}}", query_plan_to_json(&plan)),
                Err(e) => err_json("EXPLAIN_ERROR", &e.to_string()),
            }
        }
        "analyze" => {
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let report = net.analyze_rules();
            let impact_json = if let Some(rel) = req.get("impact").and_then(JsonValue::as_str) {
                match net.impact_analysis(rel) {
                    Ok(imp) => Some(impact_report_to_json(&imp)),
                    Err(e) => return err_json("IMPACT_ERROR", &e.to_string()),
                }
            } else {
                None
            };
            match impact_json {
                Some(imp) => format!(
                    "{{\"ok\":true,\"analysis\":{},\"impact\":{imp}}}",
                    analysis_report_to_json(&report)
                ),
                None => format!(
                    "{{\"ok\":true,\"analysis\":{}}}",
                    analysis_report_to_json(&report)
                ),
            }
        }
        "test" => {
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let suite = net.run_tests();
            format!(
                "{{\"ok\":true,\"suite\":{}}}",
                test_suite_report_to_json(&suite)
            )
        }
        "export_ukif" => {
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let ts = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            format!("{{\"ok\":true,\"ukif\":{}}}", export_ukif(&net, ts))
        }
        "macro" => {
            let Some(template) = req.get("template").and_then(JsonValue::as_str) else {
                return err_json("MISSING_TEMPLATE", "Field 'template' is required");
            };
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let allow_mutations = req
                .get("allow_mutations")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let opts = MacroOptions {
                allow_mutations,
                ..MacroOptions::default()
            };
            match eval_template(&mut net, template, opts) {
                Ok(out) => format!(
                    "{{\"ok\":true,\"output\":{},\"steps\":{}}}",
                    json_str(&out.output),
                    out.steps
                ),
                Err(e) => err_json("MACRO_ERROR", &e.to_string()),
            }
        }
        "hypertable" => {
            let Some(class_name) = req.get("class_name").and_then(JsonValue::as_str) else {
                return err_json("MISSING_CLASS", "Field 'class_name' is required");
            };
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.class_hypertable(class_name, HypertableQuery::default()) {
                Ok(page) => format!(
                    "{{\"ok\":true,\"page\":{}}}",
                    hypertable_page_to_json(&page)
                ),
                Err(e) => err_json("VIEW_ERROR", &e.to_string()),
            }
        }

        // Stateful local-first session operations
        "session_create" => {
            let strict_v16 = req
                .get("strict_v16")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let peer_id = req
                .get("peer_id")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("browser-wasm");
            let net = match Network::with_config(NucleoConfig { strict_v16 }) {
                Ok(n) => n,
                Err(e) => return err_json("INIT_ERROR", &e.to_string()),
            };
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let sid = st.next_id;
            st.next_id += 1;
            let crdt = CrdtReplica::new(format!("{peer_id}-{sid}"));
            st.sessions.insert(sid, SessionEntry { network: net, crdt });
            format!("{{\"ok\":true,\"session_id\":{sid}}}")
        }
        "session_load_ddl" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let ddl = req.get("ddl").and_then(JsonValue::as_str).unwrap_or("");
            let run_rules = req
                .get("run_rules")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let record_crdt = req
                .get("record_crdt")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match load_ddl(&mut entry.network, ddl, run_rules) {
                Ok(rep) => {
                    let op_json = if record_crdt && !ddl.trim().is_empty() {
                        let op = entry.crdt.record_local(CrdtOpKind::LoadDdl {
                            ddl: ddl.to_string(),
                        });
                        crdt_op_to_json(&op)
                    } else {
                        "null".to_string()
                    };
                    format!(
                        "{{\"ok\":true,\"report\":{},\"stats\":{},\"crdt_op\":{}}}",
                        load_report_to_json(&rep),
                        stats_to_json(&entry.network.stats()),
                        op_json
                    )
                }
                Err(e) => err_json("DDL_ERROR", &e.to_string()),
            }
        }
        "session_stats" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            format!(
                "{{\"ok\":true,\"stats\":{},\"crdt_clock\":{},\"peer_id\":{}}}",
                stats_to_json(&entry.network.stats()),
                entry.crdt.clock,
                json_str(&entry.crdt.peer_id)
            )
        }
        "session_assert_fact" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Some(expr) = req.get("expr").and_then(JsonValue::as_str) else {
                return err_json("MISSING_EXPR", "Field 'expr' is required");
            };
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            let atom = match parse_query_atom(expr) {
                Ok(a) => a,
                Err(e) => return err_json("PARSE_ERROR", &e.to_string()),
            };
            let fast = FactAst {
                rel_name: atom.rel_name,
                args: atom.args,
                arg_roles: atom.arg_roles,
                meta: None,
                span: atom.span,
            };
            let mut smap = HashMap::new();
            let (lid, args) = match resolve_fact_args(&mut entry.network, &fast, &mut smap) {
                Ok(v) => v,
                Err(e) => return err_json("RESOLVE_ERROR", &e.to_string()),
            };
            match entry.network.assert_fact_tx(lid, args) {
                Ok(tx) => {
                    let op = entry.crdt.record_local(CrdtOpKind::AssertFact {
                        expr: expr.trim().to_string(),
                    });
                    format!(
                        "{{\"ok\":true,\"tx\":{},\"crdt_op\":{},\"stats\":{},\"ddl\":{}}}",
                        tx_report_to_json(&tx),
                        crdt_op_to_json(&op),
                        stats_to_json(&entry.network.stats()),
                        json_str(&export_ddl(&entry.network))
                    )
                }
                Err(e) => err_json("RULE_ERROR", &e.to_string()),
            }
        }
        "session_crdt_state" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            let ops: Vec<String> = entry.crdt.all_ops().iter().map(crdt_op_to_json).collect();
            format!(
                "{{\"ok\":true,\"peer_id\":{},\"clock\":{},\"ops\":[{}]}}",
                json_str(&entry.crdt.peer_id),
                entry.crdt.clock,
                ops.join(",")
            )
        }
        "session_crdt_sync" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let since_clock = req
                .get("since_clock")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let run_rules = req
                .get("run_rules")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let mut remote_ops = Vec::new();
            if let Some(arr) = req.get("ops").and_then(JsonValue::as_array) {
                for item in arr {
                    match parse_crdt_op_json(item) {
                        Ok(op) => remote_ops.push(op),
                        Err(e) => return err_json("INVALID_CRDT_OP", &e),
                    }
                }
            }
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match entry
                .crdt
                .sync_remote(&mut entry.network, &remote_ops, since_clock, run_rules)
            {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"stats\":{},\"ddl\":{}}}",
                    crdt_sync_report_to_json(&rep),
                    stats_to_json(&entry.network.stats()),
                    json_str(&export_ddl(&entry.network))
                ),
                Err(e) => err_json("CRDT_ERROR", &e.to_string()),
            }
        }
        "session_dialog4_state" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            format!(
                "{{\"ok\":true,\"dialog4\":{}}}",
                dialog4_state_to_json(entry.network.dialog4())
            )
        }
        "session_dialog4_command" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Some(command) = req.get("command").and_then(JsonValue::as_str) else {
                return err_json("MISSING_COMMAND", "Field 'command' is required");
            };
            let actor_id = req
                .get("actor_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("local_user");
            let actor_kind = req
                .get("actor_kind")
                .and_then(JsonValue::as_str)
                .and_then(ActorKind::parse)
                .unwrap_or(ActorKind::Human);
            let timestamp = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match entry
                .network
                .dialog4_exec_command(command, actor_id, actor_kind, timestamp, None)
            {
                Ok(res) => format!(
                    "{{\"ok\":true,\"result\":{},\"dialog4\":{}}}",
                    dialog4_command_result_to_json(&res),
                    dialog4_state_to_json(entry.network.dialog4())
                ),
                Err(e) => err_json("DIALOG4_ERROR", &e.to_string()),
            }
        }
        "session_dialog4_distill" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let actor_id = req
                .get("actor_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("ai_extractor");
            let timestamp = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match entry
                .network
                .dialog4_distill_stream(actor_id, None, timestamp)
            {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"dialog4\":{}}}",
                    distill_report_to_json(&rep),
                    dialog4_state_to_json(entry.network.dialog4())
                ),
                Err(e) => err_json("DIALOG4_ERROR", &e.to_string()),
            }
        }
        "session_import_ukif" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Some(ukif) = req.get("ukif").and_then(JsonValue::as_str) else {
                return err_json("MISSING_UKIF", "Field 'ukif' (JSON string) is required");
            };
            let run_rules = req
                .get("run_rules")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match import_ukif(&mut entry.network, ukif, run_rules) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    ukif_import_report_to_json(&rep)
                ),
                Err(e) => err_json("UKIF_ERROR", &e.to_string()),
            }
        }
        "session_query" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Some(expr) = req.get("expr").and_then(JsonValue::as_str) else {
                return err_json("MISSING_EXPR", "Field 'expr' is required");
            };
            let allow_open_scan = req
                .get("open_scan")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let record_trace = req
                .get("trace")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match entry.network.query_str(
                expr,
                QueryOptions {
                    allow_open_scan,
                    record_trace,
                    max_depth: 64,
                    max_steps: 50_000,
                },
            ) {
                Ok(res) => format!("{{\"ok\":true,\"result\":{}}}", query_result_to_json(&res)),
                Err(e) => err_json("QUERY_ERROR", &e.to_string()),
            }
        }
        "session_export_ddl" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            format!(
                "{{\"ok\":true,\"ddl\":{}}}",
                json_str(&export_ddl(&entry.network))
            )
        }
        "session_export_ukif" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let ts = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(entry) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            format!(
                "{{\"ok\":true,\"ukif\":{}}}",
                export_ukif(&entry.network, ts)
            )
        }
        "session_drop" => {
            let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) else {
                return err_json("MISSING_SESSION", "Field 'session_id' is required");
            };
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let existed = st.sessions.remove(&sid).is_some();
            format!("{{\"ok\":true,\"dropped\":{existed}}}")
        }
        "temporal_query" => {
            let Some(expr) = req.get("expr").and_then(JsonValue::as_str) else {
                return err_json("MISSING_EXPR", "Field 'expr' is required");
            };
            let at_ts = req.get("at_ts").and_then(JsonValue::as_i64).unwrap_or(0);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.query_at_time(expr, at_ts, QueryOptions::default()) {
                Ok(res) => format!(
                    "{{\"ok\":true,\"at_ts\":{at_ts},\"result\":{}}}",
                    query_result_to_json(&res)
                ),
                Err(e) => err_json("TEMPORAL_ERROR", &e.to_string()),
            }
        }
        "ltl_verify" => {
            let Some(kind) = req
                .get("kind")
                .and_then(JsonValue::as_str)
                .map(|s| s.trim().to_ascii_uppercase())
            else {
                return err_json("MISSING_KIND", "Field 'kind' is required");
            };
            let Some(p) = req.get("p").and_then(JsonValue::as_str) else {
                return err_json("MISSING_P", "Field 'p' is required");
            };
            let q = req.get("q").and_then(JsonValue::as_str);
            let formula = match kind.as_str() {
                "ALWAYS" | "G" => LtlFormula::Always(p.to_string()),
                "EVENTUALLY" | "F" => LtlFormula::Eventually(p.to_string()),
                "NEVER" => LtlFormula::Never(p.to_string()),
                "UNTIL" | "U" => match q {
                    Some(qv) => LtlFormula::Until {
                        p: p.to_string(),
                        q: qv.to_string(),
                    },
                    None => return err_json("MISSING_Q", "Field 'q' is required for UNTIL"),
                },
                "IMPLIES_EVENTUALLY" | "RESPONSE" => match q {
                    Some(qv) => LtlFormula::ImpliesEventually {
                        p: p.to_string(),
                        q: qv.to_string(),
                    },
                    None => {
                        return err_json(
                            "MISSING_Q",
                            "Field 'q' is required for IMPLIES_EVENTUALLY",
                        )
                    }
                },
                other => {
                    return err_json("INVALID_KIND", &format!("Unsupported LTL kind '{other}'"))
                }
            };
            let timestamps: Vec<i64> = req
                .get("timestamps")
                .and_then(JsonValue::as_array)
                .map(|arr| arr.iter().filter_map(JsonValue::as_i64).collect())
                .unwrap_or_default();
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.verify_ltl(&formula, &timestamps, QueryOptions::default()) {
                Ok(rep) => format!("{{\"ok\":true,\"report\":{}}}", ltl_report_to_json(&rep)),
                Err(e) => err_json("LTL_ERROR", &e.to_string()),
            }
        }
        "causal_intervene" => {
            let Some(intervention) = req.get("intervention").and_then(JsonValue::as_str) else {
                return err_json("MISSING_INTERVENTION", "Field 'intervention' is required");
            };
            let Some(target_query) = req.get("target_query").and_then(JsonValue::as_str) else {
                return err_json("MISSING_TARGET_QUERY", "Field 'target_query' is required");
            };
            let is_event = req
                .get("is_event")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.intervene_predict(intervention, target_query, is_event) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    intervention_report_to_json(&rep)
                ),
                Err(e) => err_json("CAUSAL_ERROR", &e.to_string()),
            }
        }
        "rca" => {
            let fact_id = req
                .get("fact_id")
                .and_then(JsonValue::as_u64)
                .and_then(FactId::new);
            let expr = req.get("expr").and_then(JsonValue::as_str);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.root_cause_analysis(fact_id, expr) {
                Ok(rep) => format!("{{\"ok\":true,\"report\":{}}}", rca_report_to_json(&rep)),
                Err(e) => err_json("RCA_ERROR", &e.to_string()),
            }
        }
        "neuro_search" => {
            let Some(query) = req.get("query").and_then(JsonValue::as_str) else {
                return err_json("MISSING_QUERY", "Field 'query' is required");
            };
            let class_filter = req.get("class").and_then(JsonValue::as_str);
            let top_k = req
                .get("top_k")
                .and_then(JsonValue::as_u64)
                .unwrap_or(10)
                .clamp(1, 100) as usize;
            let min_sim = req
                .get("min_similarity")
                .and_then(JsonValue::as_f64)
                .unwrap_or(-1.0);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.semantic_nearest(query, class_filter, top_k, min_sim) {
                Ok(hits) => {
                    let items: Vec<String> = hits.iter().map(semantic_hit_to_json).collect();
                    format!("{{\"ok\":true,\"hits\":[{}]}}", items.join(","))
                }
                Err(e) => err_json("NEURO_ERROR", &e.to_string()),
            }
        }
        "compile_nl_rule" => {
            let Some(prompt) = req.get("prompt").and_then(JsonValue::as_str) else {
                return err_json("MISSING_PROMPT", "Field 'prompt' is required");
            };
            let rule_name = req.get("rule_name").and_then(JsonValue::as_str);
            let priority = req
                .get("priority")
                .and_then(JsonValue::as_i64)
                .map(|v| v as i32);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.compile_nl_to_rule(prompt, rule_name, priority, &[]) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    nl_compile_report_to_json(&rep)
                ),
                Err(e) => err_json("COMPILE_ERROR", &e.to_string()),
            }
        }
        "matrix2d" => {
            let Some(row_class) = req.get("row_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_ROW_CLASS", "Field 'row_class' is required");
            };
            let Some(col_class) = req.get("col_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_COL_CLASS", "Field 'col_class' is required");
            };
            let cell_link = req.get("cell_link").and_then(JsonValue::as_str);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.project_2d_matrix(row_class, col_class, cell_link) {
                Ok(mat) => format!("{{\"ok\":true,\"matrix\":{}}}", matrix2d_to_json(&mat)),
                Err(e) => err_json("MATRIX_ERROR", &e.to_string()),
            }
        }
        "crdt_sync" => {
            let peer_id = req
                .get("peer_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("wasm-peer");
            let since_clock = req
                .get("since_clock")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let run_rules = req
                .get("run_rules")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let mut remote_ops = Vec::new();
            if let Some(arr) = req.get("ops").and_then(JsonValue::as_array) {
                for item in arr {
                    match parse_crdt_op_json(item) {
                        Ok(op) => remote_ops.push(op),
                        Err(e) => return err_json("INVALID_CRDT_OP", &e),
                    }
                }
            }
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let mut rep = CrdtReplica::new(peer_id);
            match rep.sync_remote(&mut net, &remote_ops, since_clock, run_rules) {
                Ok(sync_rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"ddl\":{}}}",
                    crdt_sync_report_to_json(&sync_rep),
                    json_str(&export_ddl(&net))
                ),
                Err(e) => err_json("CRDT_ERROR", &e.to_string()),
            }
        }
        "matrix_graph_project" => {
            let Some(row_class) = req.get("row_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_ROW_CLASS", "Field 'row_class' is required");
            };
            let Some(col_class) = req.get("col_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_COL_CLASS", "Field 'col_class' is required");
            };
            let include_derived = req
                .get("include_derived")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let hide_empty_axes = req
                .get("hide_empty_axes")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let filter = MatrixGraphFilter {
                row_class: row_class.to_string(),
                col_class: col_class.to_string(),
                include_derived,
                hide_empty_axes,
                ..MatrixGraphFilter::default()
            };
            match net.project_matrix_graph(&filter) {
                Ok(proj) => format!(
                    "{{\"ok\":true,\"projection\":{}}}",
                    matrix_graph_projection_to_json(&proj)
                ),
                Err(e) => err_json("MATRIX_GRAPH_ERROR", &e.to_string()),
            }
        }
        "matrix_graph_verify" => {
            let Some(row_class) = req.get("row_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_ROW_CLASS", "Field 'row_class' is required");
            };
            let Some(col_class) = req.get("col_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_COL_CLASS", "Field 'col_class' is required");
            };
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let filter = MatrixGraphFilter {
                row_class: row_class.to_string(),
                col_class: col_class.to_string(),
                include_derived: req
                    .get("include_derived")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true),
                ..MatrixGraphFilter::default()
            };
            match net.project_matrix_graph(&filter) {
                Ok(proj) => {
                    let rep = net.verify_matrix_graph(&proj);
                    format!(
                        "{{\"ok\":true,\"report\":{}}}",
                        matrix_verify_report_to_json(&rep)
                    )
                }
                Err(e) => err_json("MATRIX_GRAPH_ERROR", &e.to_string()),
            }
        }
        "matrix_graph_impact" => {
            let Some(row_class) = req.get("row_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_ROW_CLASS", "Field 'row_class' is required");
            };
            let Some(col_class) = req.get("col_class").and_then(JsonValue::as_str) else {
                return err_json("MISSING_COL_CLASS", "Field 'col_class' is required");
            };
            let Some(file) = req.get("file").and_then(JsonValue::as_str) else {
                return err_json("MISSING_FILE", "Field 'file' is required");
            };
            let anchor = req.get("anchor").and_then(JsonValue::as_str);
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let filter = MatrixGraphFilter {
                row_class: row_class.to_string(),
                col_class: col_class.to_string(),
                include_derived: true,
                ..MatrixGraphFilter::default()
            };
            match net.analyze_anchor_impact(&filter, file, anchor, None, false) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    anchor_impact_report_to_json(&rep)
                ),
                Err(e) => err_json("MATRIX_GRAPH_ERROR", &e.to_string()),
            }
        }
        // Stage 11: Client-side RFC 8032 Ed25519 + Trust Verification + 5-Level Provenance
        "ed25519_keygen" => {
            let kp = if let Some(seed) = req.get("seed_hex").and_then(JsonValue::as_str) {
                match Ed25519Keypair::from_seed_hex(seed) {
                    Ok(k) => k,
                    Err(e) => return err_json("INVALID_SEED", &e),
                }
            } else if let Some(pass) = req.get("passphrase").and_then(JsonValue::as_str) {
                let actor = req
                    .get("actor_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("actor");
                Ed25519Keypair::from_passphrase(actor, pass)
            } else {
                Ed25519Keypair::generate()
            };
            format!(
                "{{\"ok\":true,\"algorithm\":\"Ed25519-RFC8032\",\"public_key_hex\":{},\"seed_hex\":{}}}",
                json_str(&kp.public_key_hex()),
                json_str(&kp.seed_hex())
            )
        }
        "ed25519_sign" => {
            let Some(message) = req.get("message").and_then(JsonValue::as_str) else {
                return err_json("MISSING_MESSAGE", "Field 'message' is required");
            };
            let kp = if let Some(seed) = req.get("seed_hex").and_then(JsonValue::as_str) {
                match Ed25519Keypair::from_seed_hex(seed) {
                    Ok(k) => k,
                    Err(e) => return err_json("INVALID_SEED", &e),
                }
            } else if let Some(pass) = req.get("passphrase").and_then(JsonValue::as_str) {
                let actor = req
                    .get("actor_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("actor");
                Ed25519Keypair::from_passphrase(actor, pass)
            } else {
                return err_json("MISSING_SEED", "Provide 'seed_hex' or 'passphrase'");
            };
            let sig = kp.sign_hex(message.as_bytes());
            format!(
                "{{\"ok\":true,\"public_key_hex\":{},\"signature_hex\":{}}}",
                json_str(&kp.public_key_hex()),
                json_str(&sig)
            )
        }
        "ed25519_verify" => {
            let Some(pk) = req.get("public_key_hex").and_then(JsonValue::as_str) else {
                return err_json("MISSING_PUBKEY", "Field 'public_key_hex' is required");
            };
            let Some(message) = req.get("message").and_then(JsonValue::as_str) else {
                return err_json("MISSING_MESSAGE", "Field 'message' is required");
            };
            let Some(sig) = req.get("signature_hex").and_then(JsonValue::as_str) else {
                return err_json("MISSING_SIG", "Field 'signature_hex' is required");
            };
            match verify_signature_hex(pk, message.as_bytes(), sig) {
                Ok(()) => "{\"ok\":true,\"valid\":true}".to_string(),
                Err(e) => format!(
                    "{{\"ok\":true,\"valid\":false,\"reason\":{}}}",
                    json_str(&e)
                ),
            }
        }
        "trust_verify_ledger" => {
            let Some(trust_val) = req.get("trust") else {
                return err_json("MISSING_TRUST", "Field 'trust' object is required");
            };
            match parse_trust_store_json(trust_val) {
                Ok(store) => {
                    let rep = verify_trust_store(&store);
                    format!(
                        "{{\"ok\":true,\"report\":{}}}",
                        trust_verification_report_to_json(&rep)
                    )
                }
                Err(e) => err_json("INVALID_TRUST_JSON", &e),
            }
        }
        "verify_auditor_bundle" => {
            let target = req.get("bundle").unwrap_or(&req);
            let check = verify_auditor_bundle_json(target);
            format!(
                "{{\"ok\":true,\"check\":{}}}",
                auditor_bundle_check_to_json(&check)
            )
        }
        "provenance_levels" => {
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let fact_id = req
                .get("fact_id")
                .and_then(JsonValue::as_u64)
                .and_then(FactId::new);
            let query = req
                .get("query")
                .and_then(JsonValue::as_str)
                .map(String::from);
            let why_not_expr = req
                .get("why_not_expr")
                .and_then(JsonValue::as_str)
                .map(String::from);
            let is_event = req
                .get("is_event")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let level = req
                .get("level")
                .and_then(JsonValue::as_str)
                .and_then(AudienceLevel::parse);
            let locale = req
                .get("locale")
                .and_then(JsonValue::as_str)
                .unwrap_or("ru")
                .to_string();
            let bundle_signing_seed_hex = req
                .get("bundle_signing_seed_hex")
                .and_then(JsonValue::as_str)
                .map(String::from);
            let bundle_signer_id = req
                .get("bundle_signer_id")
                .and_then(JsonValue::as_str)
                .map(String::from);
            match net.project_provenance_levels(&ProvenanceLevelsRequest {
                fact_id,
                query,
                why_not_expr,
                is_event,
                level,
                locale,
                bundle_signing_seed_hex,
                bundle_signer_id,
                ..Default::default()
            }) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    provenance_levels_report_to_json(&rep)
                ),
                Err(e) => err_json("PROVENANCE_ERROR", &e.to_string()),
            }
        }
        "dataflow_parse" => {
            let Some(ddl) = req.get("ddl").and_then(JsonValue::as_str) else {
                return err_json("MISSING_DDL", "Field 'ddl' is required");
            };
            match parse_ddl_to_dataflow(ddl) {
                Ok(graphs) => {
                    let items: Vec<String> = graphs.iter().map(dataflow_graph_to_json).collect();
                    format!("{{\"ok\":true,\"graphs\":[{}]}}", items.join(","))
                }
                Err(e) => err_json("DATAFLOW_PARSE_ERROR", &e.to_string()),
            }
        }
        "dataflow_compile" => {
            let Some(graph_val) = req.get("graph") else {
                return err_json("MISSING_GRAPH", "Field 'graph' object is required");
            };
            let graph = match parse_dataflow_graph_json(graph_val) {
                Ok(g) => g,
                Err(e) => return err_json("INVALID_GRAPH", &e),
            };
            let trigger_expr = req
                .get("trigger_expr")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let is_event = req
                .get("is_event")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let net = if let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) {
                let Ok(st) = store().lock() else {
                    return err_json("LOCK_ERROR", "session store poisoned");
                };
                match st.sessions.get(&sid) {
                    Some(entry) => entry.network.clone(),
                    None => {
                        return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"))
                    }
                }
            } else if req.get("ddl").and_then(JsonValue::as_str).is_some() {
                match load_network_from_req(&req) {
                    Ok(n) => n,
                    Err(e) => return err_json("DDL_ERROR", &e),
                }
            } else {
                Network::new()
            };
            let preview = match net.preview_dataflow_graph(&graph, trigger_expr, is_event) {
                Ok(p) => p,
                Err(e) => return err_json("DATAFLOW_COMPILE_ERROR", &e.to_string()),
            };
            let refreshed = refresh_dataflow_graph(graph.clone()).unwrap_or(graph);
            format!(
                "{{\"ok\":true,\"graph\":{},\"preview\":{}}}",
                dataflow_graph_to_json(&refreshed),
                dataflow_preview_to_json(&preview)
            )
        }
        "living_docs_generate" => {
            let net = if let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) {
                let Ok(st) = store().lock() else {
                    return err_json("LOCK_ERROR", "session store poisoned");
                };
                match st.sessions.get(&sid) {
                    Some(entry) => entry.network.clone(),
                    None => {
                        return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"))
                    }
                }
            } else {
                match load_network_from_req(&req) {
                    Ok(n) => n,
                    Err(e) => return err_json("DDL_ERROR", &e),
                }
            };
            let signer_id = req
                .get("signer_id")
                .and_then(JsonValue::as_str)
                .map(String::from);
            let signing_seed_hex = req
                .get("signing_seed_hex")
                .and_then(JsonValue::as_str)
                .map(String::from)
                .or_else(|| {
                    req.get("signing_passphrase")
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                        .map(|pass| {
                            let who = signer_id.as_deref().unwrap_or("wasm_docs");
                            Ed25519Keypair::from_passphrase(who, pass).seed_hex()
                        })
                });
            let opts = LivingDocOptions {
                title: req
                    .get("title")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                locale: req
                    .get("locale")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("ru")
                    .to_string(),
                include_matrix_graph: req
                    .get("include_matrix_graph")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true),
                include_trust_appendix: req
                    .get("include_trust_appendix")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true),
                include_mermaid: req
                    .get("include_mermaid")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true),
                matrix_row_class: req
                    .get("matrix_row_class")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                matrix_col_class: req
                    .get("matrix_col_class")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                generated_at: req
                    .get("timestamp")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(0),
                signing_seed_hex,
                signer_id,
            };
            match net.generate_living_documentation(&opts) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    living_doc_report_to_json(&rep)
                ),
                Err(e) => err_json("LIVING_DOCS_ERROR", &e.to_string()),
            }
        }
        "mcp_rpc" => {
            let Some(rpc_req) = req.get("request") else {
                return err_json(
                    "MISSING_REQUEST",
                    "Field 'request' (JSON-RPC 2.0 object) is required",
                );
            };
            let ts = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            if let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) {
                let Ok(mut st) = store().lock() else {
                    return err_json("LOCK_ERROR", "session store poisoned");
                };
                let Some(entry) = st.sessions.get_mut(&sid) else {
                    return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
                };
                let res = handle_mcp_jsonrpc(&mut entry.network, rpc_req, ts);
                let resp_raw = res.response_json.unwrap_or_else(|| "null".to_string());
                format!(
                    "{{\"ok\":true,\"mutated\":{},\"response\":{resp_raw}}}",
                    res.mutated
                )
            } else {
                let mut net = match load_network_from_req(&req) {
                    Ok(n) => n,
                    Err(e) => return err_json("DDL_ERROR", &e),
                };
                let res = handle_mcp_jsonrpc(&mut net, rpc_req, ts);
                let resp_raw = res.response_json.unwrap_or_else(|| "null".to_string());
                format!(
                    "{{\"ok\":true,\"mutated\":{},\"response\":{resp_raw}}}",
                    res.mutated
                )
            }
        }
        "sql_export" => {
            let dialect_raw = req
                .get("dialect")
                .and_then(JsonValue::as_str)
                .unwrap_or("sqlite");
            let Some(dialect) = SqlDialect::parse(dialect_raw) else {
                return err_json(
                    "INVALID_DIALECT",
                    &format!(
                        "Unsupported SQL dialect '{dialect_raw}' (expected sqlite or postgres)"
                    ),
                );
            };
            let ws_id = req
                .get("workspace_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("wasm-local");
            let net = if let Some(sid) = req.get("session_id").and_then(JsonValue::as_u64) {
                let Ok(st) = store().lock() else {
                    return err_json("LOCK_ERROR", "session store poisoned");
                };
                match st.sessions.get(&sid) {
                    Some(entry) => entry.network.clone(),
                    None => {
                        return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"))
                    }
                }
            } else {
                match load_network_from_req(&req) {
                    Ok(n) => n,
                    Err(e) => return err_json("DDL_ERROR", &e),
                }
            };
            let rep = export_network_sql(&net, ws_id, ws_id, 1, dialect);
            format!(
                "{{\"ok\":true,\"report\":{}}}",
                sql_export_report_to_json(&rep)
            )
        }
        "ingest_document" => {
            let Some(content) = req
                .get("content")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                return err_json("MISSING_CONTENT", "Field 'content' is required");
            };
            let filename = req
                .get("filename")
                .and_then(JsonValue::as_str)
                .unwrap_or("document.md")
                .to_string();
            let format_raw = req
                .get("format")
                .and_then(JsonValue::as_str)
                .unwrap_or("auto");
            let Some(format) = DocumentFormat::parse(format_raw) else {
                return err_json(
                    "INVALID_FORMAT",
                    &format!("Unsupported format '{format_raw}'"),
                );
            };
            let mode_raw = req
                .get("mode")
                .and_then(JsonValue::as_str)
                .unwrap_or("draft_l2");
            let Some(mode) = IngestMode::parse(mode_raw) else {
                return err_json(
                    "INVALID_INGEST_MODE",
                    &format!("Unsupported mode '{mode_raw}'"),
                );
            };
            let version = req
                .get("version")
                .and_then(JsonValue::as_str)
                .unwrap_or("v1")
                .to_string();
            let actor_id = req
                .get("actor_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("wasm_doc_ingestor")
                .to_string();
            let check_anchor_impact = req
                .get("check_anchor_impact")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let max_candidates = req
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
                timestamp: req
                    .get("timestamp")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(0),
                max_candidates,
            };
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.ingest_document(&ingest_req) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"exported_ddl\":{}}}",
                    document_ingest_report_to_json(&rep),
                    json_str(&export_ddl(&net))
                ),
                Err(e) => err_json("INGEST_ERROR", &e.to_string()),
            }
        }
        "cartridge_catalog" => {
            let items: Vec<String> = builtin_cartridge_catalog()
                .iter()
                .map(DomainCartridgePack::to_json)
                .collect();
            format!(
                "{{\"ok\":true,\"count\":{},\"cartridges\":[{}]}}",
                items.len(),
                items.join(",")
            )
        }
        "cartridge_verify" => {
            let Some(pack_val) = req.get("pack") else {
                return err_json("MISSING_PACK", "Field 'pack' is required");
            };
            match DomainCartridgePack::parse_and_verify(pack_val) {
                Ok(pack) => format!(
                    "{{\"ok\":true,\"valid\":true,\"cartridge_id\":{},\"name\":{},\"version\":{},\"domain\":{},\"pack_sha256\":{},\"ed25519_verified\":{},\"signer_id\":{}}}",
                    json_str(&pack.cartridge_id),
                    json_str(&pack.name),
                    json_str(&pack.version),
                    json_str(&pack.domain),
                    json_str(&pack.pack_sha256),
                    pack.signature_hex.is_some(),
                    json_opt_str(pack.signer_id.as_deref())
                ),
                Err(msg) => err_json("CARTRIDGE_INTEGRITY_FAILED", &msg),
            }
        }
        "code_grep_scope" => {
            let Some(pattern) = req
                .get("pattern")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                return err_json("MISSING_PATTERN", "Field 'pattern' is required");
            };
            let Some(files_val) = req.get("files") else {
                return err_json("MISSING_FILES", "Field 'files' is required");
            };
            let files = match parse_code_files_json(files_val) {
                Ok(f) => f,
                Err(msg) => return err_json("INVALID_FILES", &msg),
            };
            let ignore_case = req
                .get("ignore_case")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let exclude_comments = req
                .get("exclude_comments")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            match code_grep_scope(&files, pattern, ignore_case, exclude_comments) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    code_grep_scope_report_to_json(&rep)
                ),
                Err(e) => err_json("CODE_GREP_ERROR", &e.to_string()),
            }
        }
        "code_structural_match" => {
            let Some(files_val) = req.get("files") else {
                return err_json("MISSING_FILES", "Field 'files' is required");
            };
            let files = match parse_code_files_json(files_val) {
                Ok(f) => f,
                Err(msg) => return err_json("INVALID_FILES", &msg),
            };
            let opts = StructuralMatchOptions {
                custom_pattern: req
                    .get("custom_pattern")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from),
                inside_scope: req
                    .get("inside_scope")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from),
                service_name: req
                    .get("service_name")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from),
            };
            match code_structural_match(&files, &opts) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    structural_scan_report_to_json(&rep)
                ),
                Err(e) => err_json("CODE_SCAN_ERROR", &e.to_string()),
            }
        }
        "ingest_code" => {
            let Some(files_val) = req.get("files") else {
                return err_json("MISSING_FILES", "Field 'files' is required");
            };
            let files = match parse_code_files_json(files_val) {
                Ok(f) => f,
                Err(msg) => return err_json("INVALID_FILES", &msg),
            };
            let mode_raw = req
                .get("mode")
                .and_then(JsonValue::as_str)
                .unwrap_or("draft_l2");
            let Some(mode) = IngestMode::parse(mode_raw) else {
                return err_json(
                    "INVALID_INGEST_MODE",
                    &format!("Unsupported mode '{mode_raw}'"),
                );
            };
            let ingest_req = CodeScanIngestRequest {
                files,
                service_name: req
                    .get("service_name")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                version: req
                    .get("version")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("v1")
                    .to_string(),
                mode,
                actor_id: req
                    .get("actor_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("wasm_code_scanner")
                    .to_string(),
                check_anchor_impact: req
                    .get("check_anchor_impact")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true),
                custom_pattern: req
                    .get("custom_pattern")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                inside_scope: req
                    .get("inside_scope")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                timestamp: req
                    .get("timestamp")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(0),
            };
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.ingest_code_scan(&ingest_req) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"exported_ddl\":{}}}",
                    code_scan_ingest_report_to_json(&rep),
                    json_str(&export_ddl(&net))
                ),
                Err(e) => err_json("CODE_INGEST_ERROR", &e.to_string()),
            }
        }
        "pipeline_presets" => {
            let items: Vec<String> = builtin_pipeline_presets()
                .iter()
                .map(PipelineSpec::to_json)
                .collect();
            format!(
                "{{\"ok\":true,\"count\":{},\"pipelines\":[{}]}}",
                items.len(),
                items.join(",")
            )
        }
        "pipeline_run" => {
            let dry_run = req
                .get("dry_run")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let spec = if let Some(pv) = req.get("pipeline") {
                match PipelineSpec::parse_json(pv) {
                    Ok(s) => s,
                    Err(msg) => return err_json("INVALID_PIPELINE", &msg),
                }
            } else if let Some(pid) = req.get("pipeline_id").and_then(JsonValue::as_str) {
                match builtin_pipeline_presets()
                    .into_iter()
                    .find(|p| p.pipeline_id == pid)
                {
                    Some(s) => s,
                    None => {
                        return err_json("PIPELINE_NOT_FOUND", &format!("Preset '{pid}' not found"))
                    }
                }
            } else {
                return err_json("MISSING_PIPELINE", "Provide 'pipeline_id' or 'pipeline'");
            };
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let ts = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let rep = run_pipeline(&mut net, &spec, dry_run, ts);
            format!(
                "{{\"ok\":true,\"report\":{},\"exported_ddl\":{}}}",
                pipeline_run_report_to_json(&rep),
                json_str(&export_ddl(&net))
            )
        }
        "formal_audit" => {
            let expr = req
                .get("expr")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let open_scan = req
                .get("open_scan")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.audit_axiom_footprint(expr, open_scan) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{}}}",
                    formal_audit_report_to_json(&rep)
                ),
                Err(e) => err_json("FORMAL_AUDIT_ERROR", &e.to_string()),
            }
        }
        "export_lean4" => {
            let ws_id = req
                .get("workspace_id")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("wasm_kb");
            let signer_id = req
                .get("signer_id")
                .and_then(JsonValue::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let seed_hex = if let Some(s) = req
                .get("signing_seed_hex")
                .and_then(JsonValue::as_str)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
            {
                Some(s)
            } else if let Some(pass) = req
                .get("signing_passphrase")
                .and_then(JsonValue::as_str)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
            {
                let sid = signer_id.as_deref().unwrap_or("wasm_formal_auditor");
                Some(Ed25519Keypair::from_passphrase(sid, &pass).seed_hex())
            } else {
                None
            };
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.export_lean4_bundle(ws_id, 0, signer_id, seed_hex.as_deref()) {
                Ok(bundle) => format!(
                    "{{\"ok\":true,\"bundle\":{}}}",
                    lean4_export_bundle_to_json(&bundle)
                ),
                Err(e) => err_json("LEAN4_EXPORT_ERROR", &e.to_string()),
            }
        }
        "a2ui_catalogs" => {
            let cats = builtin_a2ui_catalogs();
            format!("{{\"ok\":true,\"data\":{}}}", a2ui_catalogs_to_json(&cats))
        }
        "a2ui_surface" => {
            let preset = req
                .get("preset")
                .and_then(JsonValue::as_str)
                .unwrap_or("overview");
            let ws_id = req
                .get("workspace_id")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("wasm_kb");
            let class_name = req.get("class_name").and_then(JsonValue::as_str);
            let signer_id = req
                .get("signer_id")
                .and_then(JsonValue::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let seed_hex = req
                .get("signing_passphrase")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|pass| {
                    let sid = signer_id.as_deref().unwrap_or("wasm_kernel");
                    Ed25519Keypair::from_passphrase(sid, pass).seed_hex()
                });
            let net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            match net.generate_a2ui_surface(
                preset,
                ws_id,
                class_name,
                signer_id,
                seed_hex.as_deref(),
            ) {
                Ok(bundle) => format!(
                    "{{\"ok\":true,\"bundle\":{}}}",
                    a2ui_surface_bundle_to_json(&bundle)
                ),
                Err(e) => err_json("A2UI_ERROR", &e.to_string()),
            }
        }
        "a2ui_validate" => {
            let caller_raw = req
                .get("caller")
                .and_then(JsonValue::as_str)
                .unwrap_or("agent");
            let Some(caller) = A2uiCallerKind::parse(caller_raw) else {
                return err_json("INVALID_CALLER", "Invalid caller (expected agent|renderer)");
            };
            let target = req.get("messages").unwrap_or(&req);
            let rep = validate_a2ui_stream(target, caller);
            format!(
                "{{\"ok\":true,\"report\":{}}}",
                a2ui_validation_report_to_json(&rep)
            )
        }
        "a2ui_rpc" => {
            let caller_raw = req
                .get("caller")
                .and_then(JsonValue::as_str)
                .unwrap_or("renderer");
            let Some(caller) = A2uiCallerKind::parse(caller_raw) else {
                return err_json("INVALID_CALLER", "Invalid caller (expected agent|renderer)");
            };
            let ws_id = req
                .get("workspace_id")
                .and_then(JsonValue::as_str)
                .unwrap_or("wasm_kb");
            let ts = req
                .get("timestamp")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let mut net = match load_network_from_req(&req) {
                Ok(n) => n,
                Err(e) => return err_json("DDL_ERROR", &e),
            };
            let res = net.dispatch_a2ui_rpc(ws_id, 0, caller, &req, ts);
            format!(
                "{{\"ok\":{},\"mutated\":{},\"error_code\":{},\"envelope\":{}}}",
                res.ok,
                res.mutated,
                json_opt_str(res.error_code.as_deref()),
                res.response_envelope_json
            )
        }
        other => err_json("UNKNOWN_OP", &format!("Unsupported op '{other}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_bridge_stateless_and_stateful_roundtrip() {
        // 1. Stateless query + custom primitive + macro
        let q = exec_json_str(
            r#"{
              "op": "query",
              "ddl": "Item:CLASS()\nPrice:LINK(I:Item, P:[INT])\nVat:PRIMITIVE(IN=(X:INT), OUT=Y:INT, EXPR=\"round(X*0.2)\")\nBook:Item\nPrice(Book, 100)",
              "expr": "Vat(100, R)"
            }"#,
        );
        let parsed = parse_json(&q).expect("valid json");
        assert_eq!(parsed.get("ok").and_then(JsonValue::as_bool), Some(true));
        assert!(q.contains("20"));

        let m = exec_json_str(
            r#"{
              "op": "macro",
              "ddl": "City:CLASS()\nParis:City\nBerlin:City",
              "template": "<#FOROBJ N=\"Paris\" C=\"City\">City:<#NAME><#/>"
            }"#,
        );
        assert!(m.contains("City:Paris"), "macro out: {m}");

        // 2. Stateful local-first session
        let s = parse_json(&exec_json_str(r#"{"op":"session_create"}"#)).unwrap();
        let sid = s.get("session_id").and_then(JsonValue::as_u64).unwrap();
        let loaded = exec_json_str(&format!(
            r#"{{"op":"session_load_ddl","session_id":{sid},"ddl":"Person:CLASS()\nAge:LINK(P:Person, A:[INT])\nAlice:Person\nAge(Alice, 31)"}}"#
        ));
        assert!(loaded.contains("\"ok\":true"));

        let q2 = exec_json_str(&format!(
            r#"{{"op":"session_query","session_id":{sid},"expr":"Age(Alice, A)"}}"#
        ));
        assert!(q2.contains("31"), "session query: {q2}");

        let ukif = exec_json_str(&format!(
            r#"{{"op":"session_export_ukif","session_id":{sid}}}"#
        ));
        assert!(ukif.contains("\"ukif_version\":\"1.0\""));

        let drop_res = exec_json_str(&format!(r#"{{"op":"session_drop","session_id":{sid}}}"#));
        assert!(drop_res.contains("\"dropped\":true"));

        // 3. Raw C-ABI alloc / exec / dealloc smoke test (pointer-width safe on 64-bit native & 32-bit wasm)
        let req_bytes = br#"{"op":"check","ddl":"A:CLASS()"}"#;
        unsafe {
            let in_ptr = abrial_alloc(req_bytes.len());
            std::ptr::copy_nonoverlapping(req_bytes.as_ptr(), in_ptr, req_bytes.len());
            let mut out_ptr: *mut u8 = std::ptr::null_mut();
            let mut out_len: usize = 0;
            abrial_exec_json_out(in_ptr, req_bytes.len(), &mut out_ptr, &mut out_len);
            abrial_dealloc(in_ptr, req_bytes.len());
            let out_str = std::str::from_utf8(slice::from_raw_parts(out_ptr, out_len))
                .unwrap()
                .to_string();
            abrial_dealloc(out_ptr, out_len);
            assert!(out_str.contains("\"ok\":true"), "ABI out: {out_str}");
        }

        // 4. Stage 9D WASM ops: LTL, Neuro Search, AI2DTab Matrix2D
        let ltl = exec_json_str(
            r#"{
              "op": "ltl_verify",
              "ddl": "P:CLASS()\nS:CLASS()\nA:P\nOk:S\nState:LINK(X:{&P}, Y:{&S})\nState(A, Ok) @VALID(10..20)",
              "kind": "EVENTUALLY",
              "p": "State(A, Ok)",
              "timestamps": [5, 15, 25]
            }"#,
        );
        assert!(ltl.contains("\"satisfied\":true"), "ltl out: {ltl}");

        let neuro = exec_json_str(
            r#"{
              "op": "neuro_search",
              "ddl": "Doc:CLASS()\nTitle:LINK(D:&Doc, T:[STR])\nD1:Doc\nD2:Doc\nTitle(D1, \"semantic graph database\")\nTitle(D2, \"bakery recipe\")",
              "query": "graph database",
              "class": "Doc",
              "top_k": 1
            }"#,
        );
        assert!(neuro.contains("\"D1\""), "neuro out: {neuro}");

        // 5. Stage 10 WASM ops: matrix_graph_project & matrix_graph_verify
        let mg = exec_json_str(
            r#"{
              "op": "matrix_graph_verify",
              "ddl": "Comp:CLASS()\nA:Comp\nB:Comp\nC:Comp\nStep:LINK(From:{&Comp}, To:{&Comp}, Status:[STR])\nRoute:LINK(From(X):{&Comp}, To(Y):{&Comp})\nStep(A, B, \"measured_pass\")\nStep(B, C, \"human_verified\")\nRoute(X, Y) :- Step(X, Y, S).\nRoute(X, Z) :- Step(X, Y, S), Route(Y, Z).",
              "row_class": "Comp",
              "col_class": "Comp",
              "include_derived": true
            }"#,
        );
        assert!(mg.contains("\"all_ok\":true"), "matrix_graph_verify: {mg}");

        // 6. Stage 11 WASM ops: RFC 8032 Ed25519 Test 1 + 5-Level Provenance
        let sig_res = exec_json_str(
            r#"{
              "op": "ed25519_sign",
              "seed_hex": "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
              "message": ""
            }"#,
        );
        assert!(
            sig_res.contains("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"),
            "RFC 8032 test 1 mismatch in WASM: {sig_res}"
        );
        let ver_res = exec_json_str(
            r#"{
              "op": "ed25519_verify",
              "public_key_hex": "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
              "message": "",
              "signature_hex": "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
            }"#,
        );
        assert!(ver_res.contains("\"valid\":true"), "verify out: {ver_res}");

        let pl = exec_json_str(
            r#"{
              "op": "provenance_levels",
              "ddl": "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nRuleNonNeg:RULE(Balance(A, V) => GE(V, 0))\nRuleTransfer:RULE(Transfer(F, T, Amt), Balance(F, Bf), Balance(T, Bt) => INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf), INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt))\nAlice:Account\nBob:Account\nBalance(Alice, 100)\nBalance(Bob, 50)",
              "why_not_expr": "Transfer(Alice, Bob, 500)",
              "is_event": true,
              "locale": "ru"
            }"#,
        );
        assert!(
            pl.contains("\"REJECTED_ROLLBACK\""),
            "provenance_levels out: {pl}"
        );

        // 7. Stage 12 WASM local-first session: assert_fact -> CRDT op -> dialog4 PLANT & FETCH
        let s12 = parse_json(&exec_json_str(
            r#"{"op":"session_create","peer_id":"browser-1"}"#,
        ))
        .unwrap();
        let sid12 = s12.get("session_id").and_then(JsonValue::as_u64).unwrap();
        let l12 = exec_json_str(&format!(
            r#"{{"op":"session_load_ddl","session_id":{sid12},"ddl":"Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nAlice:Account\nBob:Account"}}"#
        ));
        assert!(l12.contains("\"ok\":true"), "l12: {l12}");
        let af12 = exec_json_str(&format!(
            r#"{{"op":"session_assert_fact","session_id":{sid12},"expr":"Balance(Alice, 150)"}}"#
        ));
        assert!(af12.contains("\"assert_fact\""), "af12: {af12}");
        let d4_cmd = exec_json_str(&format!(
            r#"{{"op":"session_dialog4_command","session_id":{sid12},"command":"PLANT Bob | Opening | Balance(Bob, 90) | Local browser draft","actor_id":"local_user"}}"#
        ));
        assert!(d4_cmd.contains("\"c-0001\""), "d4_cmd: {d4_cmd}");
        let d4_fetch = exec_json_str(&format!(
            r#"{{"op":"session_dialog4_command","session_id":{sid12},"command":"FETCH Balance(Alice, V)","actor_id":"local_user"}}"#
        ));
        assert!(d4_fetch.contains("150"), "d4_fetch: {d4_fetch}");
        let _ = exec_json_str(&format!(r#"{{"op":"session_drop","session_id":{sid12}}}"#));

        // 8. Stage 13 WASM ops: dataflow_parse, dataflow_compile, living_docs_generate
        let df_p = exec_json_str(
            r#"{
              "op": "dataflow_parse",
              "ddl": "RuleCheck:RULE(PRIORITY=5; Balance(A, V) => GE(V, 0))"
            }"#,
        );
        assert!(df_p.contains("\"RuleCheck\""), "df_p: {df_p}");
        let df_parsed = parse_json(&df_p).unwrap();
        let g0 = &df_parsed.get("graphs").unwrap().as_array().unwrap()[0];
        let g0_str = dataflow_graph_to_json(&parse_dataflow_graph_json(g0).unwrap());
        let df_c = exec_json_str(&format!(
            r#"{{"op":"dataflow_compile","ddl":"Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nAlice:Account","graph":{g0_str},"trigger_expr":"Balance(Alice, 50)"}}"#
        ));
        assert!(df_c.contains("\"committed\":true"), "df_c: {df_c}");

        let ld = exec_json_str(
            r#"{
              "op": "living_docs_generate",
              "ddl": "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nRuleNonNeg:RULE(Balance(A, V) => GE(V, 0))\nAlice:Account\nBalance(Alice, 100)",
              "locale": "ru",
              "signer_id": "wasm_signer",
              "signing_passphrase": "offline-pass"
            }"#,
        );
        assert!(ld.contains("\"doc_sha256\""), "ld: {ld}");
        assert!(ld.contains("\"signature_hex\""), "ld: {ld}");
        assert!(ld.contains("<!doctype html>"), "ld: {ld}");

        // 9. Stage 14A WASM op: mcp_rpc (initialize + abrial_query + Machine Canon block)
        let mcp_q = exec_json_str(
            r#"{
              "op": "mcp_rpc",
              "ddl": "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nAlice:Account\nBalance(Alice, 333)",
              "request": {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"abrial_query","arguments":{"expr":"Balance(Alice, V)"}}}
            }"#,
        );
        assert!(mcp_q.contains("333"), "mcp_q: {mcp_q}");
        let mcp_blk = exec_json_str(
            r#"{
              "op": "mcp_rpc",
              "ddl": "Account:CLASS()",
              "request": {"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"accept_canon","arguments":{}}}
            }"#,
        );
        assert!(
            mcp_blk.contains("MACHINE_CANNOT_APPROVE_CANON"),
            "mcp_blk: {mcp_blk}"
        );

        // 10. Stage 14B WASM op: sql_export (SQLite WAL & PostgreSQL)
        let sql_out = exec_json_str(
            r#"{
              "op": "sql_export",
              "dialect": "sqlite",
              "ddl": "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nAlice:Account\nBalance(Alice, 99)"
            }"#,
        );
        assert!(
            sql_out.contains("PRAGMA journal_mode = WAL;"),
            "sql_out: {sql_out}"
        );

        // 11. Stage 14C WASM ops: ingest_document, cartridge_catalog & cartridge_verify
        let ing_out = exec_json_str(
            r##"{
              "op": "ingest_document",
              "filename": "notes.md",
              "mode": "draft_l2",
              "content": "# Controls\nEnforce `RBAC_Gate` per `REQ-07`.\n"
            }"##,
        );
        assert!(ing_out.contains("\"ok\":true"), "ing_out: {ing_out}");
        assert!(
            ing_out.contains("\"detected_format\":\"markdown\""),
            "ing_out: {ing_out}"
        );

        let cat_out = exec_json_str(r#"{"op":"cartridge_catalog"}"#);
        let cat_val = parse_json(&cat_out).unwrap();
        let pack0 = &cat_val.get("cartridges").unwrap().as_array().unwrap()[0];
        let pack0_json = DomainCartridgePack::parse_and_verify(pack0)
            .unwrap()
            .to_json();
        let ver_ok = exec_json_str(&format!(
            "{{\"op\":\"cartridge_verify\",\"pack\":{pack0_json}}}"
        ));
        assert!(
            ver_ok.contains("\"ed25519_verified\":true"),
            "ver_ok: {ver_ok}"
        );
        let tampered_pack = pack0_json.replace("Technical Architecture", "Tampered Architecture");
        let ver_bad = exec_json_str(&format!(
            "{{\"op\":\"cartridge_verify\",\"pack\":{tampered_pack}}}"
        ));
        assert!(
            ver_bad.contains("CARTRIDGE_INTEGRITY_FAILED"),
            "ver_bad: {ver_bad}"
        );

        // 12. Stage 15 WASM ops: code_grep_scope & code_structural_match
        let cg = exec_json_str(
            r#"{
              "op": "code_grep_scope",
              "pattern": "@PostMapping|@GetMapping",
              "files": [{"path":"Orders.kt","content":"/** @GetMapping(\"/fake\") */\nclass Orders {\n @PostMapping(\"/orders\")\n fun create() { kafkaTemplate.send(\"orders.created\", id) }\n}\n"}]
            }"#,
        );
        assert!(cg.contains("\"false_positive_comment_hits\":1"), "cg: {cg}");
        let cs = exec_json_str(
            r#"{
              "op": "code_structural_match",
              "files": [{"path":"Orders.kt","content":"/** @GetMapping(\"/fake\") */\nclass Orders {\n @PostMapping(\"/orders\")\n fun create() { kafkaTemplate.send(\"orders.created\", id) }\n}\n"}]
            }"#,
        );
        assert!(cs.contains("\"stage2_confirmed_matches\":2"), "cs: {cs}");
        assert!(cs.contains("\"rejected_false_positives\":1"), "cs: {cs}");
        assert!(cs.contains("\"/orders\""), "cs: {cs}");

        // 13. Stage 16 WASM ops: pipeline_presets & pipeline_run
        let pp = exec_json_str(r#"{"op":"pipeline_presets"}"#);
        assert!(pp.contains("\"count\":7"), "pp: {pp}");
        let pr = exec_json_str(
            r#"{"op":"pipeline_run","pipeline_id":"ecom-4stage-rest-kafka","dry_run":false}"#,
        );
        assert!(pr.contains("\"all_ok\":true"), "pr: {pr}");
        assert!(pr.contains("E-com 4-Stage Pipeline"), "pr: {pr}");

        // 14. Stage 17 WASM ops: formal_audit & export_lean4
        let fa = exec_json_str(
            r#"{
              "op": "formal_audit",
              "ddl": "Claim:CLASS()\nThm:Claim\nAx:Claim\nDep:LINK(A:{&Claim}, B:{&Claim}, Status:[STR])\nDep(Thm, Ax, \"megatheorem\")"
            }"#,
        );
        assert!(fa.contains("KERNEL_VALID_WITH_AXIOMS"), "fa: {fa}");
        assert!(fa.contains("UNALIGNED_NEEDS_HUMAN_REVIEW"), "fa: {fa}");
        let l4 = exec_json_str(
            r#"{
              "op": "export_lean4",
              "workspace_id": "wasm_paper",
              "ddl": "Claim:CLASS()\nThm:Claim\nAx:Claim\nDep:LINK(A:{&Claim}, B:{&Claim}, Status:[STR])\nDep(Thm, Ax, \"megatheorem\")",
              "signer_id": "wasm_auditor",
              "signing_passphrase": "secret"
            }"#,
        );
        assert!(l4.contains("\"no_sorry\":true"), "l4: {l4}");
        assert!(l4.contains("axiom megatheorem_"), "l4: {l4}");
        assert!(l4.contains("abrial-formalization-v1"), "l4: {l4}");

        // 15. Stage 18 WASM ops: Google A2UI 1.0 catalogs, surface, validate & bidirectional RPC
        let a2_cat = exec_json_str(r#"{"op":"a2ui_catalogs"}"#);
        assert!(a2_cat.contains("application/a2ui+json"), "a2_cat: {a2_cat}");
        let a2_surf = exec_json_str(
            r#"{
              "op": "a2ui_surface",
              "preset": "formal_audit",
              "workspace_id": "wasm_a2ui",
              "ddl": "Claim:CLASS()\nThm:Claim\nAx:Claim\nDep:LINK(A:{&Claim}, B:{&Claim}, Status:[STR])\nDep(Thm, Ax, \"megatheorem\")",
              "signer_id": "wasm_kernel",
              "signing_passphrase": "seal"
            }"#,
        );
        assert!(
            a2_surf.contains("\"protocolVersion\":\"1.0\""),
            "a2_surf: {a2_surf}"
        );
        assert!(
            a2_surf.contains("AxiomFootprintGauge"),
            "a2_surf: {a2_surf}"
        );
        let a2_atk = exec_json_str(
            r#"{
              "op": "a2ui_rpc",
              "caller": "agent",
              "ddl": "Claim:CLASS()",
              "callRendererFunction": {"surfaceId":"s1","callId":"c1","name":"abrial.acceptL3Canon","arguments":{"cell_id":"c-0001"}}
            }"#,
        );
        assert!(a2_atk.contains("INVALID_FUNCTION_CALL"), "a2_atk: {a2_atk}");
    }
}
