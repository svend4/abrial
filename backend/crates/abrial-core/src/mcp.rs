//! Stage 14A: Zero-dependency Model Context Protocol (MCP 2024-11-05) JSON-RPC 2.0 engine.
//!
//! Shared by:
//! - `abrial mcp` stdio server (`abrial-cli`)
//! - `POST /api/v1/mcp` & `POST /api/v1/kb/{id}/mcp` Streamable HTTP endpoint (`abrial-server`)
//! - `mcp_rpc` browser-local operation (`abrial-wasm`)
//!
//! Security invariant (Stage 11 & 12):
//! All MCP mutation tools execute strictly as `ActorKind::Machine` and may only append `L1`
//! observations, plant `L2` Draft cells (with isolated-clone Dry-Run verification), or submit
//! cryptographically signed `Draft` proposals to `TrustStore`. An MCP caller can **never**
//! approve or promote changes to `L3 Canon`.

use crate::a2ui::{
    a2ui_surface_bundle_to_json, a2ui_validation_report_to_json, validate_a2ui_stream,
    A2uiCallerKind,
};
use crate::cartridge::IngestMode;
use crate::code_scan::{
    code_grep_scope, code_grep_scope_report_to_json, code_scan_ingest_report_to_json,
    code_structural_match, parse_code_files_json, structural_scan_report_to_json,
    CodeScanIngestRequest, StructuralMatchOptions,
};
use crate::ddl::export_ddl;
use crate::ed25519::Ed25519Keypair;
use crate::explain_levels::{AudienceLevel, ProvenanceLevelsRequest};
use crate::formal_audit::{formal_audit_report_to_json, lean4_export_bundle_to_json};
use crate::ids::{FactId, LinkType};
use crate::json::{
    dataflow_graph_to_json, dialog4_state_to_json, draft_cell_to_json, governance_proposal_to_json,
    json_str, living_doc_report_to_json, matrix_graph_projection_to_json,
    matrix_verify_report_to_json, provenance_levels_report_to_json, query_result_to_json,
    stats_to_json, stream_message_to_json, trust_verification_report_to_json,
};
use crate::living_docs::LivingDocOptions;
use crate::matrix_graph::MatrixGraphFilter;
use crate::storage::Network;
use crate::trust::{ActorKind, SigningProof};
use crate::vr::QueryOptions;
use crate::JsonValue;

/// Supported MCP specification protocol version.
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// Outcome of handling a single MCP JSON-RPC 2.0 message against a live `Network`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpDispatchResult {
    /// Serialized JSON-RPC 2.0 response string (`None` for notifications with no `id`).
    pub response_json: Option<String>,
    /// True if the call mutated `Network` state (e.g. `L1` message, `L2` draft cell, `Trust` draft).
    pub mutated: bool,
    /// Optional human-readable audit summary for server journaling.
    pub audit_summary: Option<String>,
}

/// Formats a JSON-RPC `id` token (integer, string, or null).
fn format_rpc_id(id_val: Option<&JsonValue>) -> String {
    match id_val {
        Some(JsonValue::Number(n)) if n.is_finite() && n.fract() == 0.0 => format!("{}", *n as i64),
        Some(JsonValue::Number(n)) if n.is_finite() => format!("{n}"),
        Some(JsonValue::String(s)) => json_str(s),
        _ => "null".to_string(),
    }
}

fn rpc_ok(id_raw: &str, result_json: &str) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{id_raw},\"result\":{result_json}}}")
}

fn rpc_err(id_raw: &str, code: i32, message: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{id_raw},\"error\":{{\"code\":{code},\"message\":{}}}}}",
        json_str(message)
    )
}

fn tool_ok(text: &str, structured_json: Option<&str>) -> String {
    match structured_json {
        Some(sc) => format!(
            "{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"structuredContent\":{sc},\"isError\":false}}",
            json_str(text)
        ),
        None => format!(
            "{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":false}}",
            json_str(text)
        ),
    }
}

fn tool_err(code: &str, message: &str) -> String {
    let text = format!("[{code}] {message}");
    format!(
        "{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"structuredContent\":{{\"error\":{{\"code\":{},\"message\":{}}}}},\"isError\":true}}",
        json_str(&text),
        json_str(code),
        json_str(message)
    )
}

fn compact_static_json(pretty: &str) -> String {
    pretty.lines().map(str::trim).collect::<Vec<_>>().join("")
}

/// Returns the compact single-line JSON array of all 10 MCP tool descriptors exposed by Abrial.
pub fn mcp_tools_catalog_json() -> String {
    compact_static_json(
        r#"[
  {
    "name": "abrial_inspect_schema",
    "description": "Inspect the active Abrial semantic network schema: user CLASS declarations, n-ary LINKs, RULEs, VIRT associations, and network telemetry.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string", "description": "Optional workspace ID (HTTP mode)" }
      }
    }
  },
  {
    "name": "abrial_query",
    "description": "Evaluate a relational, virtual association (VIRT), or primitive (PRIM) query against the Abrial knowledge base with optional derivation trace.",
    "inputSchema": {
      "type": "object",
      "required": ["expr"],
      "properties": {
        "workspace_id": { "type": "string" },
        "expr": { "type": "string", "description": "Abrial query atom, e.g. ReachesVia(UI_SaveBtn, X) or Balance(Alice, V)" },
        "open_scan": { "type": "boolean", "default": true },
        "trace": { "type": "boolean", "default": true }
      }
    }
  },
  {
    "name": "abrial_explain_levels",
    "description": "Generate 5-Level Audience-Projected Provenance (Executive -> Manager -> Analyst -> Evidence -> Auditor) for a fact, query, or counterfactual Why-Not expression.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "fact_id": { "type": "integer" },
        "query": { "type": "string" },
        "why_not_expr": { "type": "string" },
        "is_event": { "type": "boolean", "default": false },
        "level": { "type": "string", "enum": ["all", "executive", "manager", "analyst", "evidence", "auditor"], "default": "all" },
        "locale": { "type": "string", "enum": ["ru", "en"], "default": "ru" }
      }
    }
  },
  {
    "name": "abrial_matrix_project",
    "description": "Project a reversible 2D Matrix <-> Graph view over row_class x col_class with honest coverage denominators (Mentioned != Applicable) and SourceAnchors.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "row_class": { "type": "string" },
        "col_class": { "type": "string" },
        "include_derived": { "type": "boolean", "default": true }
      }
    }
  },
  {
    "name": "abrial_matrix_verify",
    "description": "Run the 5-gate Graph-Matrix integrity audit (edges<->cells reversibility, unique IDs, unique anchors, path compatibility, independent review).",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "row_class": { "type": "string" },
        "col_class": { "type": "string" },
        "include_derived": { "type": "boolean", "default": true }
      }
    }
  },
  {
    "name": "abrial_dataflow_list",
    "description": "Export active production RULEs and VIRT clauses as structured visual DataflowGraphs with RU/EN narratives and Mermaid flowcharts.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "rule": { "type": "string", "description": "Optional rule or VR name filter" }
      }
    }
  },
  {
    "name": "abrial_living_docs",
    "description": "Synthesize self-contained Living Documentation (Markdown + SHA-256 digest + optional HTML5) directly from live Nucleo schema, rules, Matrix-Graph, and TrustLedger.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "locale": { "type": "string", "enum": ["ru", "en"], "default": "ru" },
        "format": { "type": "string", "enum": ["markdown", "html", "json"], "default": "markdown" },
        "title": { "type": "string" }
      }
    }
  },
  {
    "name": "abrial_dialog4_say",
    "description": "Append a Machine-authored observation or analysis note into the AI2DTab L1 dialog stream.",
    "inputSchema": {
      "type": "object",
      "required": ["text"],
      "properties": {
        "workspace_id": { "type": "string" },
        "actor_id": { "type": "string", "default": "mcp_agent" },
        "text": { "type": "string" },
        "tags": { "type": "array", "items": { "type": "string" } }
      }
    }
  },
  {
    "name": "abrial_dialog4_plant",
    "description": "Plant a candidate Abrial DDL snippet into the L2 Draft Matrix with isolated-clone Dry-Run verification and 0..10 scoring. Strictly Machine Draft only (cannot promote to L3 Canon).",
    "inputSchema": {
      "type": "object",
      "required": ["row_label", "col_label", "candidate_ddl"],
      "properties": {
        "workspace_id": { "type": "string" },
        "row_label": { "type": "string" },
        "col_label": { "type": "string" },
        "title": { "type": "string" },
        "candidate_ddl": { "type": "string" },
        "note": { "type": "string" },
        "source_l1_ids": { "type": "array", "items": { "type": "string" } },
        "actor_id": { "type": "string", "default": "mcp_agent" }
      }
    }
  },
  {
    "name": "abrial_submit_trust_draft",
    "description": "Submit a cryptographically Ed25519-signed Draft proposal to Stage 11 TrustStore for independent Human Guardian review. Machine actors can NEVER approve or promote to Canon.",
    "inputSchema": {
      "type": "object",
      "required": ["actor_id", "title", "ddl"],
      "properties": {
        "workspace_id": { "type": "string" },
        "actor_id": { "type": "string" },
        "title": { "type": "string" },
        "ddl": { "type": "string" },
        "rationale": { "type": "string" },
        "seed_hex": { "type": "string" },
        "passphrase": { "type": "string" }
      }
    }
  },
  {
    "name": "abrial_code_grep_scope",
    "description": "Stage 1 wide code search (zero-dep grep-ast): searches source files by pattern and renders hierarchical parent/child AST-scope context with | / block / elision markers plus comment false-positive diagnostics.",
    "inputSchema": {
      "type": "object",
      "required": ["pattern", "files"],
      "properties": {
        "workspace_id": { "type": "string" },
        "pattern": { "type": "string", "description": "Wide pattern supporting | alternation and .* wildcard, e.g. @GetMapping|@PostMapping|KafkaTemplate" },
        "ignore_case": { "type": "boolean", "default": false },
        "exclude_comments": { "type": "boolean", "default": false },
        "files": { "type": "array", "items": { "type": "object", "required": ["path", "content"], "properties": { "path": { "type": "string" }, "content": { "type": "string" }, "language": { "type": "string" } } } }
      }
    }
  },
  {
    "name": "abrial_code_structural_match",
    "description": "Stage 2 structural code matcher (zero-dep ast-grep): filters out comments and string literals, extracts REST endpoints & Kafka producers/consumers (or custom $VAR patterns) with $METHOD/$PATH/$HANDLER/$TOPIC captures, and optionally plants Machine L2 Drafts.",
    "inputSchema": {
      "type": "object",
      "required": ["files"],
      "properties": {
        "workspace_id": { "type": "string" },
        "custom_pattern": { "type": "string", "description": "Optional $VAR pattern such as $ROUTER.GET($PATH, $HANDLER)" },
        "inside_scope": { "type": "string", "enum": ["any", "function", "class"], "default": "any" },
        "service_name": { "type": "string" },
        "plant_l2": { "type": "boolean", "default": false, "description": "When true, plants verified matches into Stage 12 L2 Machine Drafts (never L3 Canon)" },
        "version": { "type": "string", "default": "v1" },
        "actor_id": { "type": "string", "default": "mcp_code_agent" },
        "files": { "type": "array", "items": { "type": "object", "required": ["path", "content"], "properties": { "path": { "type": "string" }, "content": { "type": "string" }, "language": { "type": "string" } } } }
      }
    }
  },
  {
    "name": "abrial_formal_audit",
    "description": "Stage 17 DeepMind-style Dual-Axis Formal Audit (lake exe axioms footprint + independent human Source Faithfulness & Discrepancy Notes) with optional zero-sorry Lean 4 (.lean) + formalization.yaml export.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "expr": { "type": "string", "description": "Optional VIRT/REAL query expression to audit its transitive axiom footprint, e.g. PaperDependsOn(Theorem_MainConvergence, B)" },
        "open_scan": { "type": "boolean", "default": true },
        "include_lean4": { "type": "boolean", "default": false, "description": "When true, also includes zero-sorry Lean 4 (.lean) code and formalization.yaml manifest" }
      }
    }
  },
  {
    "name": "abrial_render_a2ui",
    "description": "Stage 18 Google A2UI 1.0 (application/a2ui+json) surface generator & validator: compiles live Abrial KB screens (overview, l2_review, formal_audit, entity_form) into safe multi-catalog declarative JSON with host-side secret redaction, or validates an agent A2UI stream against allowedCallers / requiresUserActivation.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "workspace_id": { "type": "string" },
        "preset": { "type": "string", "enum": ["overview", "l2_review", "formal_audit", "entity_form"], "default": "overview" },
        "class_name": { "type": "string", "description": "Optional Nucleo CLASS name when preset='entity_form'" },
        "validate_messages": { "type": "array", "description": "Optional A2UI 1.0 message array to validate under Agent caller guard (returns INVALID_FUNCTION_CALL on unauthorized calls)" }
      }
    }
  }
]"#,
    )
}

/// Returns the compact single-line JSON array of MCP resources exposed for a workspace.
pub fn mcp_resources_catalog_json() -> String {
    compact_static_json(
        r#"[
  {"uri":"abrial://schema","name":"Abrial Nucleo Schema","description":"User CLASS, LINK, RULE, and VIRT catalog","mimeType":"application/json"},
  {"uri":"abrial://stats","name":"Abrial Telemetry","description":"Counts of classes, links, objects, facts, rules, and associations","mimeType":"application/json"},
  {"uri":"abrial://ddl","name":"Canonical Abrial DDL","description":"Full canonical .AB DDL export of the workspace","mimeType":"text/plain"},
  {"uri":"abrial://dialog4","name":"AI2DTab L1-L4 State","description":"Current L1 stream, L2 draft cells, and L4 action log","mimeType":"application/json"},
  {"uri":"abrial://trust/status","name":"Ed25519 TrustLedger Verification","description":"SHA-256 chain & RFC 8032 Ed25519 signature verification report","mimeType":"application/json"},
  {"uri":"abrial://living-docs/ru","name":"Living Documentation (RU Markdown)","description":"Auto-generated Russian living specification with Mermaid and SHA-256 digest","mimeType":"text/markdown"},
  {"uri":"abrial://living-docs/en","name":"Living Documentation (EN Markdown)","description":"Auto-generated English living specification with Mermaid and SHA-256 digest","mimeType":"text/markdown"}
]"#,
    )
}

fn build_schema_json(net: &Network) -> String {
    let mut classes: Vec<String> = net
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| {
            let parents: Vec<String> = c
                .parents
                .iter()
                .filter_map(|pid| net.class_def(*pid).map(|p| json_str(&p.name)))
                .collect();
            format!(
                "{{\"name\":{},\"categ\":{},\"parents\":[{}]}}",
                json_str(&c.name),
                json_str(c.categ.as_str()),
                parents.join(",")
            )
        })
        .collect();
    classes.sort();

    let mut links: Vec<String> = net
        .links()
        .filter(|l| !l.is_nucleo)
        .map(|l| {
            let aspects: Vec<String> = l
                .aspects
                .iter()
                .map(|a| {
                    format!(
                        "{{\"name\":{},\"form\":{}}}",
                        json_str(&a.name),
                        json_str(&a.form.format_ddl())
                    )
                })
                .collect();
            format!(
                "{{\"name\":{},\"ltype\":{},\"arity\":{},\"aspects\":[{}]}}",
                json_str(&l.name),
                json_str(l.ltype.as_str()),
                l.arity(),
                aspects.join(",")
            )
        })
        .collect();
    links.sort();

    let mut rules: Vec<String> = net
        .rules()
        .filter(|r| !r.is_nucleo)
        .map(|r| {
            format!(
                "{{\"name\":{},\"priority\":{},\"enabled\":{}}}",
                json_str(&r.name),
                r.ast.priority,
                r.ast.enabled
            )
        })
        .collect();
    rules.sort();

    let mut vrs: Vec<String> = net
        .associations()
        .map(|a| {
            format!(
                "{{\"name\":{},\"clauses\":{}}}",
                json_str(&a.link_name),
                a.clauses.len()
            )
        })
        .collect();
    vrs.sort();

    format!(
        "{{\"stats\":{},\"classes\":[{}],\"links\":[{}],\"rules\":[{}],\"associations\":[{}]}}",
        stats_to_json(&net.stats()),
        classes.join(","),
        links.join(","),
        rules.join(","),
        vrs.join(",")
    )
}

fn default_primary_class(net: &Network) -> Option<String> {
    let mut names: Vec<String> = net
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| c.name.clone())
        .collect();
    names.sort();
    names.into_iter().next()
}

/// Dispatches one parsed MCP JSON-RPC 2.0 request object against `net`.
pub fn handle_mcp_jsonrpc(net: &mut Network, req: &JsonValue, now_ts: u64) -> McpDispatchResult {
    let id_val = req.get("id");
    let is_notification = id_val.is_none();
    let id_raw = format_rpc_id(id_val);

    let Some(method) = req.get("method").and_then(JsonValue::as_str) else {
        return McpDispatchResult {
            response_json: if is_notification {
                None
            } else {
                Some(rpc_err(
                    &id_raw,
                    -32600,
                    "Invalid Request: missing 'method'",
                ))
            },
            mutated: false,
            audit_summary: None,
        };
    };

    let params = req.get("params");

    match method {
        "initialize" => {
            let client_ver = params
                .and_then(|p| p.get("protocolVersion"))
                .and_then(JsonValue::as_str)
                .filter(|v| !v.trim().is_empty())
                .unwrap_or(MCP_PROTOCOL_VERSION);
            let res = format!(
                "{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{\"listChanged\":false}},\"resources\":{{\"subscribe\":false,\"listChanged\":false}}}},\"serverInfo\":{{\"name\":\"abrial-mcp\",\"version\":\"0.1.0\"}},\"instructions\":\"Abrial Active Semantic Network MCP Server. Read-only queries, 5-level provenance, Matrix<->Graph verification, Living Docs, and Machine-only L2 Draft planting (Human Guardian required for L3 Canon).\"}}",
                json_str(client_ver)
            );
            McpDispatchResult {
                response_json: Some(rpc_ok(&id_raw, &res)),
                mutated: false,
                audit_summary: None,
            }
        }
        "notifications/initialized" | "notifications/cancelled" => McpDispatchResult {
            response_json: None,
            mutated: false,
            audit_summary: None,
        },
        "ping" => McpDispatchResult {
            response_json: Some(rpc_ok(&id_raw, "{}")),
            mutated: false,
            audit_summary: None,
        },
        "tools/list" => {
            let res = format!("{{\"tools\":{}}}", mcp_tools_catalog_json());
            McpDispatchResult {
                response_json: Some(rpc_ok(&id_raw, &res)),
                mutated: false,
                audit_summary: None,
            }
        }
        "resources/list" => {
            let res = format!("{{\"resources\":{}}}", mcp_resources_catalog_json());
            McpDispatchResult {
                response_json: Some(rpc_ok(&id_raw, &res)),
                mutated: false,
                audit_summary: None,
            }
        }
        "resources/read" => {
            let Some(uri) = params
                .and_then(|p| p.get("uri"))
                .and_then(JsonValue::as_str)
            else {
                return McpDispatchResult {
                    response_json: Some(rpc_err(&id_raw, -32602, "Missing params.uri")),
                    mutated: false,
                    audit_summary: None,
                };
            };
            let (mime, text) = match uri {
                "abrial://schema" => ("application/json", build_schema_json(net)),
                "abrial://stats" => ("application/json", stats_to_json(&net.stats())),
                "abrial://ddl" => ("text/plain", export_ddl(net)),
                "abrial://dialog4" => ("application/json", dialog4_state_to_json(net.dialog4())),
                "abrial://trust/status" => (
                    "application/json",
                    trust_verification_report_to_json(&net.verify_trust_ledger()),
                ),
                "abrial://living-docs/ru" => {
                    let opts = LivingDocOptions {
                        locale: "ru".to_string(),
                        generated_at: now_ts,
                        ..LivingDocOptions::default()
                    };
                    match net.generate_living_documentation(&opts) {
                        Ok(rep) => ("text/markdown", rep.markdown),
                        Err(e) => {
                            return McpDispatchResult {
                                response_json: Some(rpc_err(&id_raw, -32603, &e.to_string())),
                                mutated: false,
                                audit_summary: None,
                            };
                        }
                    }
                }
                "abrial://living-docs/en" => {
                    let opts = LivingDocOptions {
                        locale: "en".to_string(),
                        generated_at: now_ts,
                        ..LivingDocOptions::default()
                    };
                    match net.generate_living_documentation(&opts) {
                        Ok(rep) => ("text/markdown", rep.markdown),
                        Err(e) => {
                            return McpDispatchResult {
                                response_json: Some(rpc_err(&id_raw, -32603, &e.to_string())),
                                mutated: false,
                                audit_summary: None,
                            };
                        }
                    }
                }
                other => {
                    return McpDispatchResult {
                        response_json: Some(rpc_err(
                            &id_raw,
                            -32002,
                            &format!("Unknown Abrial resource URI '{other}'"),
                        )),
                        mutated: false,
                        audit_summary: None,
                    };
                }
            };
            let res = format!(
                "{{\"contents\":[{{\"uri\":{},\"mimeType\":{},\"text\":{}}}]}}",
                json_str(uri),
                json_str(mime),
                json_str(&text)
            );
            McpDispatchResult {
                response_json: Some(rpc_ok(&id_raw, &res)),
                mutated: false,
                audit_summary: None,
            }
        }
        "tools/call" => {
            let Some(tool_name) = params
                .and_then(|p| p.get("name"))
                .and_then(JsonValue::as_str)
            else {
                return McpDispatchResult {
                    response_json: Some(rpc_err(&id_raw, -32602, "Missing params.name")),
                    mutated: false,
                    audit_summary: None,
                };
            };
            let empty_args = JsonValue::Object(Default::default());
            let args = params
                .and_then(|p| p.get("arguments"))
                .unwrap_or(&empty_args);
            let (tool_res, mutated, audit_summary) =
                dispatch_tool_call(net, tool_name, args, now_ts);
            McpDispatchResult {
                response_json: Some(rpc_ok(&id_raw, &tool_res)),
                mutated,
                audit_summary,
            }
        }
        other => McpDispatchResult {
            response_json: if is_notification {
                None
            } else {
                Some(rpc_err(
                    &id_raw,
                    -32601,
                    &format!("Method not found: '{other}'"),
                ))
            },
            mutated: false,
            audit_summary: None,
        },
    }
}

fn dispatch_tool_call(
    net: &mut Network,
    name: &str,
    args: &JsonValue,
    now_ts: u64,
) -> (String, bool, Option<String>) {
    match name {
        // Hard constitutional boundary: Machine/MCP callers can NEVER approve Canon!
        "accept_canon" | "approve_proposal" | "abrial_accept_canon" | "abrial_trust_review" => (
            tool_err(
                "MACHINE_CANNOT_APPROVE_CANON",
                "MCP callers run as Machine actors and are strictly forbidden from approving or promoting proposals to L3 Canon (independent Human Guardian signature required).",
            ),
            false,
            None,
        ),

        "abrial_inspect_schema" => {
            let sc = build_schema_json(net);
            let stats = net.stats();
            let text = format!(
                "Abrial schema: {} user classes, {} user links, {} objects, {} facts, {} rules, {} VIRT associations.",
                stats.user_classes,
                stats.user_links,
                stats.user_objects,
                stats.user_facts,
                stats.rules,
                stats.associations
            );
            (tool_ok(&text, Some(&sc)), false, None)
        }

        "abrial_query" => {
            let Some(expr) = args
                .get("expr")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (tool_err("MISSING_EXPR", "Argument 'expr' is required"), false, None);
            };
            let open_scan = args
                .get("open_scan")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let trace = args
                .get("trace")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            match net.query_str(
                expr,
                QueryOptions {
                    allow_open_scan: open_scan,
                    record_trace: trace,
                    ..QueryOptions::default()
                },
            ) {
                Ok(res) => {
                    let sc = query_result_to_json(&res);
                    let text = format!(
                        "Query '{}' matched {} row(s) (is_true={}).",
                        expr,
                        res.rows.len(),
                        res.is_true()
                    );
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("QUERY_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_explain_levels" => {
            let fact_id = args
                .get("fact_id")
                .and_then(JsonValue::as_u64)
                .and_then(FactId::new);
            let query = args
                .get("query")
                .and_then(JsonValue::as_str)
                .map(String::from);
            let why_not_expr = args
                .get("why_not_expr")
                .and_then(JsonValue::as_str)
                .map(String::from);
            let is_event = args
                .get("is_event")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let level = args
                .get("level")
                .and_then(JsonValue::as_str)
                .and_then(|s| {
                    if s.eq_ignore_ascii_case("all") {
                        None
                    } else {
                        AudienceLevel::parse(s)
                    }
                });
            let locale = args
                .get("locale")
                .and_then(JsonValue::as_str)
                .unwrap_or("ru")
                .to_string();
            match net.project_provenance_levels(&ProvenanceLevelsRequest {
                fact_id,
                query,
                why_not_expr,
                is_event,
                level,
                locale,
                ..Default::default()
            }) {
                Ok(rep) => {
                    let sc = provenance_levels_report_to_json(&rep);
                    let summary = rep
                        .executive
                        .as_ref()
                        .map(|e| e.summary.as_str())
                        .unwrap_or(&rep.verdict);
                    let text = format!("5-Level Provenance [{}]: {}", rep.verdict, summary);
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("PROVENANCE_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_matrix_project" => {
            let Some(rc) = args
                .get("row_class")
                .and_then(JsonValue::as_str)
                .map(String::from)
                .or_else(|| default_primary_class(net))
            else {
                return (
                    tool_err("NO_CLASSES", "Workspace has no user classes to project"),
                    false,
                    None,
                );
            };
            let cc = args
                .get("col_class")
                .and_then(JsonValue::as_str)
                .map(String::from)
                .unwrap_or_else(|| rc.clone());
            let include_derived = args
                .get("include_derived")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            match net.project_matrix_graph(&MatrixGraphFilter {
                row_class: rc,
                col_class: cc,
                include_derived,
                ..MatrixGraphFilter::default()
            }) {
                Ok(proj) => {
                    let sc = matrix_graph_projection_to_json(&proj);
                    let text = format!(
                        "Matrix<->Graph {} x {}: direct={}, derived={}, coverage={}",
                        proj.row_class,
                        proj.col_class,
                        proj.denominator.direct_count,
                        proj.denominator.derived_count,
                        proj.denominator.coverage_summary
                    );
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("MATRIX_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_matrix_verify" => {
            let Some(rc) = args
                .get("row_class")
                .and_then(JsonValue::as_str)
                .map(String::from)
                .or_else(|| default_primary_class(net))
            else {
                return (
                    tool_err("NO_CLASSES", "Workspace has no user classes to verify"),
                    false,
                    None,
                );
            };
            let cc = args
                .get("col_class")
                .and_then(JsonValue::as_str)
                .map(String::from)
                .unwrap_or_else(|| rc.clone());
            let include_derived = args
                .get("include_derived")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            match net.project_matrix_graph(&MatrixGraphFilter {
                row_class: rc,
                col_class: cc,
                include_derived,
                ..MatrixGraphFilter::default()
            }) {
                Ok(proj) => {
                    let ver = net.verify_matrix_graph(&proj);
                    let sc = matrix_verify_report_to_json(&ver);
                    let text = format!(
                        "Matrix Verify Gate: all_ok={} (reversible={}, unique_anchors={}, indep_review={}, errors={})",
                        ver.all_ok,
                        ver.reversible_ok,
                        ver.unique_anchors_ok,
                        ver.independent_review_ok,
                        ver.errors.len()
                    );
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("MATRIX_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_dataflow_list" => {
            let rule_filter = args.get("rule").and_then(JsonValue::as_str);
            let mut graphs = net.list_dataflow_graphs();
            if let Some(wanted) = rule_filter.map(str::trim).filter(|s| !s.is_empty()) {
                graphs.retain(|g| {
                    g.name.eq_ignore_ascii_case(wanted)
                        || g.name
                            .split('#')
                            .next()
                            .is_some_and(|b| b.eq_ignore_ascii_case(wanted))
                });
            }
            let items: Vec<String> = graphs.iter().map(dataflow_graph_to_json).collect();
            let sc = format!("{{\"count\":{},\"graphs\":[{}]}}", items.len(), items.join(","));
            let text = format!("Listed {} RULE/VIRT DataflowGraph(s).", items.len());
            (tool_ok(&text, Some(&sc)), false, None)
        }

        "abrial_living_docs" => {
            let locale = args
                .get("locale")
                .and_then(JsonValue::as_str)
                .unwrap_or("ru")
                .to_string();
            let format = args
                .get("format")
                .and_then(JsonValue::as_str)
                .unwrap_or("markdown");
            let opts = LivingDocOptions {
                title: args
                    .get("title")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                locale,
                generated_at: now_ts,
                ..LivingDocOptions::default()
            };
            match net.generate_living_documentation(&opts) {
                Ok(rep) => {
                    let sc = living_doc_report_to_json(&rep);
                    let text = match format {
                        "html" => rep.html,
                        "json" => format!(
                            "Living Documentation generated (sha256={}, classes={}, rules={}, tests={}/{}).",
                            rep.doc_sha256,
                            rep.classes_count,
                            rep.rules_count,
                            rep.tests_passed,
                            rep.tests_total
                        ),
                        _ => rep.markdown,
                    };
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("LIVING_DOCS_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_dialog4_say" => {
            let Some(text) = args
                .get("text")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (tool_err("MISSING_TEXT", "Argument 'text' is required"), false, None);
            };
            let actor_id = args
                .get("actor_id")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mcp_agent");
            let mut tags: Vec<String> = args
                .get("tags")
                .and_then(JsonValue::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(JsonValue::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if !tags.iter().any(|t| t == "mcp") {
                tags.push("mcp".to_string());
            }
            match net.dialog4_say(ActorKind::Machine, actor_id, text, now_ts, None, tags) {
                Ok(msg) => {
                    let sc = stream_message_to_json(&msg);
                    let out = format!(
                        "Appended Machine L1 message {} by '{}'.",
                        msg.id, msg.actor_id
                    );
                    (
                        tool_ok(&out, Some(&sc)),
                        true,
                        Some(format!("MCP abrial_dialog4_say ({}) by {}", msg.id, actor_id)),
                    )
                }
                Err(e) => (tool_err("DIALOG4_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_dialog4_plant" => {
            let Some(row_label) = args
                .get("row_label")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (tool_err("MISSING_ROW", "Argument 'row_label' is required"), false, None);
            };
            let Some(col_label) = args
                .get("col_label")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (tool_err("MISSING_COL", "Argument 'col_label' is required"), false, None);
            };
            let Some(candidate_ddl) = args
                .get("candidate_ddl")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    tool_err("MISSING_DDL", "Argument 'candidate_ddl' is required"),
                    false,
                    None,
                );
            };
            let title = args
                .get("title")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("MCP Draft: {row_label} -> {col_label}"));
            let note = args
                .get("note")
                .and_then(JsonValue::as_str)
                .unwrap_or("Planted via MCP (Machine Draft — requires Human Guardian ACCEPT)");
            let source_l1_ids: Vec<String> = args
                .get("source_l1_ids")
                .and_then(JsonValue::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(JsonValue::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let actor_id = args
                .get("actor_id")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mcp_agent");

            // Always ActorKind::Machine — never trusted as Human!
            match net.dialog4_plant_cell(
                row_label,
                col_label,
                &title,
                candidate_ddl,
                note,
                source_l1_ids,
                actor_id,
                ActorKind::Machine,
                now_ts,
            ) {
                Ok(cell) => {
                    let sc = draft_cell_to_json(&cell);
                    let out = format!(
                        "Planted L2 Machine Draft {} at ({} x {}): dry_run_ok={}, score={:.1}/10. Independent Human Guardian ACCEPT required to promote to L3 Canon.",
                        cell.cell_id, cell.row_label, cell.col_label, cell.dry_run_ok, cell.score_10
                    );
                    (
                        tool_ok(&out, Some(&sc)),
                        true,
                        Some(format!(
                            "MCP abrial_dialog4_plant {} ({} x {}, score={:.1})",
                            cell.cell_id, cell.row_label, cell.col_label, cell.score_10
                        )),
                    )
                }
                Err(e) => (tool_err("DIALOG4_PLANT_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_submit_trust_draft" => {
            let Some(actor_id) = args
                .get("actor_id")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    tool_err("MISSING_ACTOR", "Argument 'actor_id' is required"),
                    false,
                    None,
                );
            };
            let Some(title) = args
                .get("title")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    tool_err("MISSING_TITLE", "Argument 'title' is required"),
                    false,
                    None,
                );
            };
            let Some(ddl) = args
                .get("ddl")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    tool_err("MISSING_DDL", "Argument 'ddl' is required"),
                    false,
                    None,
                );
            };
            let rationale = args
                .get("rationale")
                .and_then(JsonValue::as_str)
                .unwrap_or("Submitted via MCP as Machine Draft");
            let proof = if let Some(seed) = args
                .get("seed_hex")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                SigningProof::SeedHex(seed.to_string())
            } else if let Some(pass) = args
                .get("passphrase")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
            {
                let kp = Ed25519Keypair::from_passphrase(actor_id, pass);
                SigningProof::SeedHex(kp.seed_hex())
            } else {
                return (
                    tool_err(
                        "MISSING_SIGNING_PROOF",
                        "Provide 'seed_hex' or 'passphrase' to cryptographically sign the Draft proposal",
                    ),
                    false,
                    None,
                );
            };
            match net.trust_submit_draft(actor_id, title, ddl, rationale, Vec::new(), now_ts, &proof) {
                Ok(prop) => {
                    let sc = governance_proposal_to_json(&prop);
                    let out = format!(
                        "Submitted signed Trust Draft {} ('{}') by '{}'. Status=draft; awaiting independent Human Guardian review.",
                        prop.id, prop.title, prop.author_id
                    );
                    (
                        tool_ok(&out, Some(&sc)),
                        true,
                        Some(format!("MCP submit_trust_draft {} by {}", prop.id, actor_id)),
                    )
                }
                Err(e) => (tool_err("TRUST_DRAFT_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_code_grep_scope" => {
            let Some(pattern) = args
                .get("pattern")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                return (
                    tool_err("MISSING_PATTERN", "Argument 'pattern' is required"),
                    false,
                    None,
                );
            };
            let Some(files_val) = args.get("files") else {
                return (
                    tool_err("MISSING_FILES", "Argument 'files' array is required"),
                    false,
                    None,
                );
            };
            let files = match parse_code_files_json(files_val) {
                Ok(f) => f,
                Err(msg) => return (tool_err("INVALID_FILES", &msg), false, None),
            };
            let ignore_case = args
                .get("ignore_case")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let exclude_comments = args
                .get("exclude_comments")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            match code_grep_scope(&files, pattern, ignore_case, exclude_comments) {
                Ok(rep) => {
                    let sc = code_grep_scope_report_to_json(&rep);
                    let mut text = format!(
                        "Stage 1 Scope-Grep '{}': {}/{} files matched, {} hit line(s) ({} in comments/strings).\n",
                        rep.pattern,
                        rep.files_matched,
                        rep.files_scanned,
                        rep.total_hit_lines,
                        rep.false_positive_comment_hits
                    );
                    for m in &rep.matches {
                        text.push_str(&format!("\n--- {} ({}) ---\n{}", m.path, m.language.as_str(), m.rendered_context));
                    }
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("CODE_GREP_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_code_structural_match" => {
            let Some(files_val) = args.get("files") else {
                return (
                    tool_err("MISSING_FILES", "Argument 'files' array is required"),
                    false,
                    None,
                );
            };
            let files = match parse_code_files_json(files_val) {
                Ok(f) => f,
                Err(msg) => return (tool_err("INVALID_FILES", &msg), false, None),
            };
            let custom_pattern = args
                .get("custom_pattern")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let inside_scope = args
                .get("inside_scope")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let service_name = args
                .get("service_name")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let plant_l2 = args
                .get("plant_l2")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);

            if plant_l2 {
                // Strictly ActorKind::Machine L2 Drafts — NEVER L3 Canon!
                let version = args
                    .get("version")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("v1")
                    .to_string();
                let actor_id = args
                    .get("actor_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("mcp_code_agent")
                    .to_string();
                let req = CodeScanIngestRequest {
                    files,
                    service_name,
                    version,
                    mode: IngestMode::DraftL2,
                    actor_id,
                    check_anchor_impact: true,
                    custom_pattern,
                    inside_scope,
                    timestamp: now_ts,
                };
                match net.ingest_code_scan(&req) {
                    Ok(rep) => {
                        let sc = code_scan_ingest_report_to_json(&rep);
                        let out = format!(
                            "Stage 2 Structural Match + L2 Plant: confirmed {} matches (rejected {} FPs, {}%), planted {} Machine L2 draft(s). Independent Human Guardian ACCEPT required for L3 Canon.",
                            rep.scan.stage2_confirmed_matches,
                            rep.scan.rejected_false_positives,
                            rep.scan.false_positive_reduction_pct,
                            rep.planted_l2_cell_ids.len()
                        );
                        (
                            tool_ok(&out, Some(&sc)),
                            true,
                            Some(format!(
                                "MCP abrial_code_structural_match planted {} L2 drafts",
                                rep.planted_l2_cell_ids.len()
                            )),
                        )
                    }
                    Err(e) => (tool_err("CODE_SCAN_ERROR", &e.to_string()), false, None),
                }
            } else {
                let opts = StructuralMatchOptions {
                    custom_pattern,
                    inside_scope,
                    service_name,
                };
                match code_structural_match(&files, &opts) {
                    Ok(rep) => {
                        let sc = structural_scan_report_to_json(&rep);
                        let out = format!(
                            "Stage 2 Structural Match: raw={} -> confirmed={} (rejected {} FPs, {}%, rag_fallback={}).",
                            rep.stage1_raw_candidates,
                            rep.stage2_confirmed_matches,
                            rep.rejected_false_positives,
                            rep.false_positive_reduction_pct,
                            rep.rag_fallback_recommended
                        );
                        (tool_ok(&out, Some(&sc)), false, None)
                    }
                    Err(e) => (tool_err("CODE_SCAN_ERROR", &e.to_string()), false, None),
                }
            }
        }

        "abrial_formal_audit" => {
            let expr = args
                .get("expr")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let open_scan = args
                .get("open_scan")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            let include_lean4 = args
                .get("include_lean4")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let ws_id = args
                .get("workspace_id")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("mcp-workspace");

            match net.audit_axiom_footprint(expr, open_scan) {
                Ok(rep) => {
                    let audit_json = formal_audit_report_to_json(&rep);
                    let sc = if include_lean4 {
                        match net.export_lean4_bundle(ws_id, 0, None, None) {
                            Ok(bundle) => format!(
                                "{{\"audit\":{},\"lean4\":{}}}",
                                audit_json,
                                lean4_export_bundle_to_json(&bundle)
                            ),
                            Err(e) => return (tool_err("LEAN4_EXPORT_ERROR", &e.to_string()), false, None),
                        }
                    } else {
                        audit_json
                    };
                    let text = format!(
                        "Formal Audit Verdict: {} (proven={}, @[megatheorem]={}, unverified={}, stale={}, discrepancies={}).",
                        rep.overall_verdict,
                        rep.proven_facts_count,
                        rep.megatheorem_axioms_count,
                        rep.unverified_leaves_count,
                        rep.stale_leaves_count,
                        rep.discrepancy_count
                    );
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("FORMAL_AUDIT_ERROR", &e.to_string()), false, None),
            }
        }

        "abrial_render_a2ui" => {
            if let Some(validate_payload) = args.get("validate_messages") {
                let rep = validate_a2ui_stream(validate_payload, A2uiCallerKind::Agent);
                let sc = a2ui_validation_report_to_json(&rep);
                let text = format!(
                    "A2UI 1.0 validation: valid={}, messages={}, blocked_calls={}, issues={}.",
                    rep.valid,
                    rep.messages_checked,
                    rep.blocked_function_calls,
                    rep.issues.len()
                );
                return (tool_ok(&text, Some(&sc)), false, None);
            }
            let preset = args
                .get("preset")
                .and_then(JsonValue::as_str)
                .unwrap_or("overview");
            let class_name = args.get("class_name").and_then(JsonValue::as_str);
            let ws_id = args
                .get("workspace_id")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("mcp-workspace");
            match net.generate_a2ui_surface(preset, ws_id, class_name, None, None) {
                Ok(bundle) => {
                    // Notice: MCP caller receives ONLY the redacted agent-safe view + declarative stream (no secrets!)
                    let sc = a2ui_surface_bundle_to_json(&bundle);
                    let text = format!(
                        "Generated A2UI 1.0 surface '{}' (preset={}, MIME={}, catalogs={}, sha256={}...). Host secrets redacted.",
                        bundle.surface_id,
                        bundle.preset,
                        bundle.mime_type,
                        bundle.catalogs.join("+"),
                        &bundle.surface_sha256[..12]
                    );
                    (tool_ok(&text, Some(&sc)), false, None)
                }
                Err(e) => (tool_err("A2UI_ERROR", &e.to_string()), false, None),
            }
        }

        other => (
            tool_err(
                "UNKNOWN_TOOL",
                &format!("Unknown Abrial MCP tool '{other}' (call tools/list for available tools)"),
            ),
            false,
            None,
        ),
    }
}

/// Builds a compact schema-aware prompt describing the live `Network` for external LLM `L1 -> L2` distillation.
pub fn build_llm_distill_prompt(
    net: &Network,
    message_ids: Option<&[String]>,
) -> (String, String, Vec<String>) {
    let mut classes: Vec<String> = net
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| format!("{}:CLASS({})", c.name, c.categ.as_str()))
        .collect();
    classes.sort();

    let mut links: Vec<String> = net
        .links()
        .filter(|l| !l.is_nucleo && l.ltype != LinkType::Event)
        .map(|l| {
            let asps: Vec<String> = l
                .aspects
                .iter()
                .map(|a| format!("{}:{}", a.name, a.form.format_ddl()))
                .collect();
            format!("{}:LINK({})", l.name, asps.join(", "))
        })
        .collect();
    links.sort();

    let mut selected_msgs = Vec::new();
    let mut selected_ids = Vec::new();
    for m in &net.dialog4().stream {
        if let Some(filter) = message_ids {
            if !filter.iter().any(|id| id == &m.id) {
                continue;
            }
        }
        selected_ids.push(m.id.clone());
        selected_msgs.push(format!(
            "[{}] ({}:{}) {}",
            m.id,
            m.speaker.as_str(),
            m.actor_id,
            m.text
        ));
    }

    let system_prompt = format!(
        "You are an Abrial Active Semantic Network L1->L2 distiller.\n\
Extract verifiable candidate facts or rules in valid Abrial DDL strictly matching the live Nucleo schema below.\n\
NEVER claim approval or Canon status; every output is an unverified L2 Draft candidate.\n\
\n\
SCHEMA CLASSES:\n{}\n\
SCHEMA LINKS:\n{}\n\
\n\
Respond ONLY with a JSON array of objects:\n\
[{{\"row_label\":\"<Row>\",\"col_label\":\"<Col>\",\"title\":\"<Short title>\",\"candidate_ddl\":\"<Valid Abrial DDL>\",\"note\":\"<Evidence rationale>\",\"source_l1_ids\":[\"m-0001\"]}}]",
        if classes.is_empty() { "(none)".to_string() } else { classes.join("\n") },
        if links.is_empty() { "(none)".to_string() } else { links.join("\n") },
    );

    let user_prompt = format!(
        "Distill candidate Abrial DDL cells from these L1 dialog messages:\n\n{}",
        if selected_msgs.is_empty() {
            "(no messages)".to_string()
        } else {
            selected_msgs.join("\n")
        }
    );

    (system_prompt, user_prompt, selected_ids)
}
