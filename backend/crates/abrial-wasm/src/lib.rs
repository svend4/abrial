//! Zero-dependency WebAssembly (`wasm32-unknown-unknown`) C-ABI + JSON bridge
//! for running `abrial-core` and `abrial-macro` locally in browsers and Node.js (`C4`).
//!
//! ABI contract:
//! - Host allocates input bytes via `abrial_alloc(len)`, writes UTF-8 JSON into linear memory,
//!   and calls `abrial_exec_json(ptr, len)`.
//! - Return value is a packed `u64`: `((out_ptr as u64) << 32) | (out_len as u64)`.
//! - Host reads `out_len` UTF-8 JSON bytes at `out_ptr`, then frees both buffers with
//!   `abrial_dealloc(ptr, len)`.

use abrial_core::json::{
    analysis_report_to_json, hypertable_page_to_json, impact_report_to_json, json_str,
    load_report_to_json, query_plan_to_json, query_result_to_json, stats_to_json,
    test_suite_report_to_json, ukif_import_report_to_json,
};
use abrial_core::{
    export_ddl, export_ukif, import_ukif, load_ddl, parse_json, HypertableQuery, JsonValue,
    Network, NucleoConfig, QueryOptions,
};
use abrial_macro::{eval_template, MacroOptions};
use std::collections::BTreeMap;
use std::slice;
use std::sync::{Mutex, OnceLock};

struct SessionStore {
    next_id: u64,
    sessions: BTreeMap<u64, Network>,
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
            let net = match Network::with_config(NucleoConfig { strict_v16 }) {
                Ok(n) => n,
                Err(e) => return err_json("INIT_ERROR", &e.to_string()),
            };
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let sid = st.next_id;
            st.next_id += 1;
            st.sessions.insert(sid, net);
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
            let Ok(mut st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(net) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match load_ddl(net, ddl, run_rules) {
                Ok(rep) => format!(
                    "{{\"ok\":true,\"report\":{},\"stats\":{}}}",
                    load_report_to_json(&rep),
                    stats_to_json(&net.stats())
                ),
                Err(e) => err_json("DDL_ERROR", &e.to_string()),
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
            let Some(net) = st.sessions.get_mut(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match import_ukif(net, ukif, run_rules) {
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
            let Ok(st) = store().lock() else {
                return err_json("LOCK_ERROR", "session store poisoned");
            };
            let Some(net) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            match net.query_str(expr, QueryOptions::default()) {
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
            let Some(net) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            format!("{{\"ok\":true,\"ddl\":{}}}", json_str(&export_ddl(net)))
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
            let Some(net) = st.sessions.get(&sid) else {
                return err_json("SESSION_NOT_FOUND", &format!("session {sid} not found"));
            };
            format!("{{\"ok\":true,\"ukif\":{}}}", export_ukif(net, ts))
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
    }
}
