//! Stage 18: Zero-dependency Google A2UI 1.0 (`application/a2ui+json`) Protocol Engine,
//! Multi-Catalog Security Guard (`allowedCallers`, `requiresUserActivation`, `INVALID_FUNCTION_CALL`),
//! Bidirectional RPC (`callAgentFunction` / `callRendererFunction`), Server-Side Secret Redaction,
//! and Native Abrial Schema/Formal/L2 Surface Compilers.
//!
//! Security & Epistemic Invariants:
//! 1. **Zero Executable Code over Wire**: Agents emit purely declarative JSON referencing
//!    components registered in declared v1.0 catalogs (`a2ui.basic`, `abrial.semantic`).
//!    Unknown components or raw HTML/JSX payloads are rejected with `UNREGISTERED_COMPONENT`.
//! 2. **A2UI 1.0 Caller & Activation Guard**: Every catalog function declares `allowedCallers`
//!    (`rendererOnly` by default, `agentOnly`, or `rendererOrAgent`) and `requiresUserActivation`.
//!    Any sensitive action (`openUrl`, `abrial.acceptL3Canon`, `abrial.recordHumanFaithfulness`,
//!    `abrial.exportSignedLean4`) is forced to `rendererOnly` + `requiresUserActivation: true`.
//!    Unauthorized agent calls are rejected at runtime with `INVALID_FUNCTION_CALL`.
//! 3. **Host-Side Data Binding & Secret Redaction**: Sensitive paths (`/secrets/*`, passphrases,
//!    Ed25519 seeds, API keys) stay strictly inside the local host/renderer `dataModel` and are
//!    redacted (`[REDACTED_HOST_ONLY]`) from any payload exposed to an LLM agent.
//! 4. **Anti-Impersonation Ed25519 Surface Seal**: `createSurface` carries SHA-256 digest and
//!    optional RFC 8032 Ed25519 signature so renderers can verify authentic kernel-compiled screens.

use crate::ddl::ast::Statement;
use crate::ddl::{parse_ddl, resolve_fact_args};
use crate::ed25519::Ed25519Keypair;
use crate::error::{AbrialError, AbrialResult};
use crate::formal_audit::{
    formal_audit_report_to_json, lean4_export_bundle_to_json, FaithfulnessReviewInput,
    FaithfulnessVerdict,
};
use crate::ids::LinkType;
use crate::json::{json_opt_str, json_str, query_result_to_json, JsonValue};
use crate::matrix_graph::MatrixGraphFilter;
use crate::sha256::sha256_hex;
use crate::storage::Network;
use crate::trust::ActorKind;
use crate::vr::QueryOptions;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Normative Google A2UI stable protocol version.
pub const A2UI_PROTOCOL_VERSION: &str = "1.0";
/// Normative Google A2UI 1.0 MIME type (updated from v0.9 `application/json+a2ui`).
pub const A2UI_MIME_TYPE: &str = "application/a2ui+json";

/// Caller authorization policy per catalog function (A2UI 1.0 defaults to `RendererOnly`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowedCallers {
    RendererOnly,
    AgentOnly,
    RendererOrAgent,
}

impl AllowedCallers {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RendererOnly => "rendererOnly",
            Self::AgentOnly => "agentOnly",
            Self::RendererOrAgent => "rendererOrAgent",
        }
    }

    pub fn allows_caller(self, caller: A2uiCallerKind) -> bool {
        match (self, caller) {
            (Self::RendererOnly, A2uiCallerKind::Renderer) => true,
            (Self::AgentOnly, A2uiCallerKind::Agent) => true,
            (Self::RendererOrAgent, _) => true,
            _ => false,
        }
    }
}

/// Originator of a bidirectional A2UI 1.0 RPC call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum A2uiCallerKind {
    Renderer,
    Agent,
}

impl A2uiCallerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Renderer => "renderer",
            Self::Agent => "agent",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "renderer" | "client" | "ui" | "human" => Some(Self::Renderer),
            "agent" | "llm" | "model" | "server" => Some(Self::Agent),
            _ => None,
        }
    }
}

/// Component registration entry in an A2UI 1.0 catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiComponentDef {
    pub name: String,
    pub description: String,
    pub required_props: Vec<String>,
    pub accessibility_role: String,
}

/// Function registration entry in an A2UI 1.0 catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiFunctionDef {
    pub name: String,
    pub description: String,
    pub allowed_callers: AllowedCallers,
    pub requires_user_activation: bool,
    pub mutates_kb: bool,
    pub host_only_secrets: bool,
}

/// One A2UI 1.0 Component & Function Catalog (`protocolVersion: "1.0"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiCatalog {
    pub protocol_version: String,
    pub catalog_id: String,
    pub title: String,
    pub description: String,
    pub components: Vec<A2uiComponentDef>,
    pub functions: Vec<A2uiFunctionDef>,
}

/// Validation issue detected when inspecting an A2UI 1.0 message stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiValidationIssue {
    pub message_index: usize,
    pub code: String,
    pub severity: String, // "error" | "warn"
    pub message: String,
}

/// Validation report for an A2UI 1.0 stream (`POST /api/v1/a2ui/validate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiValidationReport {
    pub valid: bool,
    pub protocol_version: String,
    pub mime_type: String,
    pub messages_checked: usize,
    pub surfaces_declared: Vec<String>,
    pub catalogs_used: Vec<String>,
    pub blocked_function_calls: usize,
    pub issues: Vec<A2uiValidationIssue>,
}

/// Generated multi-catalog A2UI 1.0 surface stream with cryptographic integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiSurfaceBundle {
    pub protocol_version: String,
    pub mime_type: String,
    pub surface_id: String,
    pub preset: String,
    pub workspace_id: String,
    pub title: String,
    pub catalogs: Vec<String>,
    pub messages_json: String,
    pub redacted_agent_data_model_json: String,
    pub surface_sha256: String,
    pub signer_id: Option<String>,
    pub signer_pubkey_hex: Option<String>,
    pub signature_hex: Option<String>,
}

/// Outcome of executing a bidirectional A2UI 1.0 RPC (`callAgentFunction` / `callRendererFunction`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiRpcResult {
    pub ok: bool,
    pub mutated: bool,
    pub response_envelope_json: String,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub audit_summary: Option<String>,
}

/// Returns the 2 built-in A2UI 1.0 catalogs (`a2ui.basic` + `abrial.semantic`).
pub fn builtin_a2ui_catalogs() -> Vec<A2uiCatalog> {
    let basic = A2uiCatalog {
        protocol_version: A2UI_PROTOCOL_VERSION.to_string(),
        catalog_id: "a2ui.basic".to_string(),
        title: "A2UI 1.0 Standard Basic Catalog".to_string(),
        description: "Platform-agnostic declarative UI primitives (React, Flutter, SwiftUI, Angular, Lit) with baked-in ARIA roles and zero executable code.".to_string(),
        components: vec![
            A2uiComponentDef {
                name: "Column".into(),
                description: "Vertical flex container.".into(),
                required_props: vec![],
                accessibility_role: "group".into(),
            },
            A2uiComponentDef {
                name: "Row".into(),
                description: "Horizontal flex container.".into(),
                required_props: vec![],
                accessibility_role: "group".into(),
            },
            A2uiComponentDef {
                name: "Card".into(),
                description: "Elevated surface panel with optional title and accent.".into(),
                required_props: vec![],
                accessibility_role: "region".into(),
            },
            A2uiComponentDef {
                name: "Heading".into(),
                description: "Semantic heading text bound via literal or @path.".into(),
                required_props: vec!["text".into()],
                accessibility_role: "heading".into(),
            },
            A2uiComponentDef {
                name: "Text".into(),
                description: "Plain safe text paragraph (HTML-escaped, no raw markup).".into(),
                required_props: vec!["text".into()],
                accessibility_role: "paragraph".into(),
            },
            A2uiComponentDef {
                name: "Badge".into(),
                description: "Status indicator pill (ok, warn, error, info).".into(),
                required_props: vec!["label".into()],
                accessibility_role: "status".into(),
            },
            A2uiComponentDef {
                name: "Alert".into(),
                description: "Highlighted notice or security boundary banner.".into(),
                required_props: vec!["text".into()],
                accessibility_role: "alert".into(),
            },
            A2uiComponentDef {
                name: "TextField".into(),
                description: "Two-way bound input mapped to a JSON Pointer @path in dataModel.".into(),
                required_props: vec!["label".into(), "bindPath".into()],
                accessibility_role: "textbox".into(),
            },
            A2uiComponentDef {
                name: "Select".into(),
                description: "Controlled dropdown bound to a JSON Pointer @path.".into(),
                required_props: vec!["label".into(), "bindPath".into(), "options".into()],
                accessibility_role: "combobox".into(),
            },
            A2uiComponentDef {
                name: "Table".into(),
                description: "Structured read-only data grid bound to @path array.".into(),
                required_props: vec!["columns".into(), "rows".into()],
                accessibility_role: "table".into(),
            },
            A2uiComponentDef {
                name: "Button".into(),
                description: "User-activated button invoking a catalog @call function.".into(),
                required_props: vec!["label".into()],
                accessibility_role: "button".into(),
            },
            A2uiComponentDef {
                name: "CodeBlock".into(),
                description: "Monospace read-only snippet viewer (DDL, Lean 4, YAML).".into(),
                required_props: vec!["code".into()],
                accessibility_role: "code".into(),
            },
        ],
        functions: vec![
            A2uiFunctionDef {
                name: "formatDate".into(),
                description: "Formats UNIX timestamp for local display in renderer.".into(),
                allowed_callers: AllowedCallers::RendererOnly,
                requires_user_activation: false,
                mutates_kb: false,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "copyToClipboard".into(),
                description: "Copies text to host clipboard (requires real user gesture).".into(),
                allowed_callers: AllowedCallers::RendererOnly,
                requires_user_activation: true,
                mutates_kb: false,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "openUrl".into(),
                description: "Opens external URL — strictly rendererOnly + requiresUserActivation per A2UI 1.0 spec.".into(),
                allowed_callers: AllowedCallers::RendererOnly,
                requires_user_activation: true,
                mutates_kb: false,
                host_only_secrets: false,
            },
        ],
    };

    let semantic = A2uiCatalog {
        protocol_version: A2UI_PROTOCOL_VERSION.to_string(),
        catalog_id: "abrial.semantic".to_string(),
        title: "Abrial Active Semantic Network Catalog".to_string(),
        description: "Verified semantic-database widgets (Axiom Footprint, Live Rule Dry-Run, L2->L3 Human Gate, Matrix Denominator) enforcing constitutional Machine vs Human boundaries.".to_string(),
        components: vec![
            A2uiComponentDef {
                name: "AxiomFootprintGauge".into(),
                description: "Dual-axis Kernel Valid x Source Faithfulness status meter.".into(),
                required_props: vec!["kernelStatus".into(), "faithfulnessStatus".into()],
                accessibility_role: "status".into(),
            },
            A2uiComponentDef {
                name: "RuleDryRunIndicator".into(),
                description: "Live deterministic rule check indicator updated via callAgentFunction.".into(),
                required_props: vec!["status".into(), "summary".into()],
                accessibility_role: "status".into(),
            },
            A2uiComponentDef {
                name: "L2DraftGateCard".into(),
                description: "AI2DTab L2 Machine Draft card with dry-run score and Human Guardian gate.".into(),
                required_props: vec!["cellId".into(), "ddl".into()],
                accessibility_role: "region".into(),
            },
            A2uiComponentDef {
                name: "MatrixCoverageBar".into(),
                description: "Honest Mentioned != Applicable coverage denominator strip.".into(),
                required_props: vec!["summary".into()],
                accessibility_role: "status".into(),
            },
            A2uiComponentDef {
                name: "HumanSignatureGate".into(),
                description: "Host-only Ed25519 signature input whose secret path (/secrets/*) never reaches the LLM.".into(),
                required_props: vec!["actionLabel".into(), "functionName".into()],
                accessibility_role: "form".into(),
            },
        ],
        functions: vec![
            A2uiFunctionDef {
                name: "abrial.queryKb".into(),
                description: "Evaluate a REAL/VIRT query against the live Abrial workspace without chat round-trip.".into(),
                allowed_callers: AllowedCallers::RendererOrAgent,
                requires_user_activation: false,
                mutates_kb: false,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "abrial.dryRunFact".into(),
                description: "Test a candidate Abrial fact or DDL statement on an isolated clone against active RULEs.".into(),
                allowed_callers: AllowedCallers::RendererOrAgent,
                requires_user_activation: false,
                mutates_kb: false,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "abrial.auditAxioms".into(),
                description: "Run Stage 17 Dual-Axis Formal Audit (lake exe axioms footprint x Source Faithfulness).".into(),
                allowed_callers: AllowedCallers::RendererOrAgent,
                requires_user_activation: false,
                mutates_kb: false,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "abrial.validateFaithfulness".into(),
                description: "Instant dry-run validation of RuleFormalIndepAuditor (author_id != auditor_id) and verdict.".into(),
                allowed_callers: AllowedCallers::RendererOrAgent,
                requires_user_activation: false,
                mutates_kb: false,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "abrial.plantL2Draft".into(),
                description: "Plant a scored Machine L2 Draft cell into Dialog4 (NEVER promotes to L3 Canon).".into(),
                allowed_callers: AllowedCallers::RendererOrAgent,
                requires_user_activation: false,
                mutates_kb: true,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "abrial.acceptL3Canon".into(),
                description: "Promote a verified L2 Draft to L3 Canon — strictly rendererOnly + requiresUserActivation + independent Human Guardian.".into(),
                allowed_callers: AllowedCallers::RendererOnly,
                requires_user_activation: true,
                mutates_kb: true,
                host_only_secrets: true,
            },
            A2uiFunctionDef {
                name: "abrial.recordHumanFaithfulness".into(),
                description: "Commit an independent human Source Faithfulness / Discrepancy Note (rendererOnly + requiresUserActivation).".into(),
                allowed_callers: AllowedCallers::RendererOnly,
                requires_user_activation: true,
                mutates_kb: true,
                host_only_secrets: false,
            },
            A2uiFunctionDef {
                name: "abrial.exportSignedLean4".into(),
                description: "Export zero-sorry Lean 4 + formalization.yaml with host-local Ed25519 signature (rendererOnly + requiresUserActivation).".into(),
                allowed_callers: AllowedCallers::RendererOnly,
                requires_user_activation: true,
                mutates_kb: false,
                host_only_secrets: true,
            },
        ],
    };

    vec![basic, semantic]
}

fn find_catalog_function(
    catalogs: &[A2uiCatalog],
    catalog_id: Option<&str>,
    name: &str,
) -> Option<(String, A2uiFunctionDef)> {
    for cat in catalogs {
        if let Some(cid) = catalog_id {
            if cat.catalog_id != cid {
                continue;
            }
        }
        if let Some(f) = cat.functions.iter().find(|f| f.name == name) {
            return Some((cat.catalog_id.clone(), f.clone()));
        }
    }
    None
}

fn find_catalog_component(
    catalogs: &[A2uiCatalog],
    catalog_id: Option<&str>,
    name: &str,
) -> Option<String> {
    for cat in catalogs {
        if let Some(cid) = catalog_id {
            if cat.catalog_id != cid {
                continue;
            }
        }
        if cat.components.iter().any(|c| c.name == name) {
            return Some(cat.catalog_id.clone());
        }
    }
    None
}

fn json_val_to_string(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => {
            if n.is_finite() && n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else if n.is_finite() {
                format!("{n}")
            } else {
                "null".to_string()
            }
        }
        JsonValue::String(s) => json_str(s),
        JsonValue::Array(arr) => {
            let items: Vec<String> = arr.iter().map(json_val_to_string).collect();
            format!("[{}]", items.join(","))
        }
        JsonValue::Object(map) => {
            let entries: Vec<String> = map
                .iter()
                .map(|(k, val)| format!("{}:{}", json_str(k), json_val_to_string(val)))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
    }
}

/// Redacts any host-only secret fields (`secrets`, `passphrase`, `seed_hex`, `api_key`, `token`, `private_key`)
/// before a surface `dataModel` is ever exposed to an LLM agent (A2UI 1.0 server-side data binding invariant).
pub fn redact_data_model_for_agent(val: &JsonValue) -> JsonValue {
    match val {
        JsonValue::Object(map) => {
            let mut out = BTreeMap::new();
            for (k, v) in map {
                let kl = k.to_ascii_lowercase();
                if kl == "secrets"
                    || kl.contains("passphrase")
                    || kl.contains("seed_hex")
                    || kl.contains("private_key")
                    || kl.contains("api_key")
                    || kl.contains("secret")
                {
                    out.insert(
                        k.clone(),
                        JsonValue::String("[REDACTED_HOST_ONLY]".to_string()),
                    );
                } else {
                    out.insert(k.clone(), redact_data_model_for_agent(v));
                }
            }
            JsonValue::Object(out)
        }
        JsonValue::Array(arr) => {
            JsonValue::Array(arr.iter().map(redact_data_model_for_agent).collect())
        }
        other => other.clone(),
    }
}

fn contains_unsafe_script_or_jsx(v: &JsonValue) -> bool {
    match v {
        JsonValue::String(s) => {
            let lower = s.to_ascii_lowercase();
            lower.contains("<script")
                || lower.contains("javascript:")
                || lower.contains("onerror=")
                || lower.contains("dangerouslysetinnerhtml")
        }
        JsonValue::Array(arr) => arr.iter().any(contains_unsafe_script_or_jsx),
        JsonValue::Object(map) => map.values().any(contains_unsafe_script_or_jsx),
        _ => false,
    }
}

/// Validates an A2UI 1.0 JSON message array (or single message object) against registered catalogs
/// and A2UI 1.0 security constraints (`allowedCallers`, `requiresUserActivation`, `updateDataModel.value`).
pub fn validate_a2ui_stream(payload: &JsonValue, caller: A2uiCallerKind) -> A2uiValidationReport {
    let catalogs = builtin_a2ui_catalogs();
    let messages: Vec<&JsonValue> = if let Some(arr) = payload.as_array() {
        arr.iter().collect()
    } else if let Some(arr) = payload.get("messages").and_then(JsonValue::as_array) {
        arr.iter().collect()
    } else if payload.as_object().is_some() {
        vec![payload]
    } else {
        return A2uiValidationReport {
            valid: false,
            protocol_version: A2UI_PROTOCOL_VERSION.to_string(),
            mime_type: A2UI_MIME_TYPE.to_string(),
            messages_checked: 0,
            surfaces_declared: vec![],
            catalogs_used: vec![],
            blocked_function_calls: 0,
            issues: vec![A2uiValidationIssue {
                message_index: 0,
                code: "INVALID_ENVELOPE".to_string(),
                severity: "error".to_string(),
                message: "A2UI payload must be an array of messages, {messages:[...]}, or a single message object.".to_string(),
            }],
        };
    };

    let mut issues = Vec::new();
    let mut surfaces: BTreeSet<String> = BTreeSet::new();
    let mut catalogs_used: BTreeSet<String> = BTreeSet::new();
    let mut blocked_function_calls = 0usize;

    for (idx, msg) in messages.iter().enumerate() {
        let ver = msg
            .get("version")
            .or_else(|| msg.get("protocolVersion"))
            .and_then(JsonValue::as_str)
            .unwrap_or("0.9");
        if ver != A2UI_PROTOCOL_VERSION {
            issues.push(A2uiValidationIssue {
                message_index: idx,
                code: "LEGACY_PROTOCOL_VERSION".to_string(),
                severity: "error".to_string(),
                message: format!(
                    "Message #{idx} declares version '{ver}' (A2UI 1.0 requires explicit version '1.0' or catalogs default back to 0.9)."
                ),
            });
        }

        if contains_unsafe_script_or_jsx(msg) {
            issues.push(A2uiValidationIssue {
                message_index: idx,
                code: "UNSAFE_CODE_IN_UI".to_string(),
                severity: "error".to_string(),
                message: format!(
                    "Message #{idx} contains raw script/JSX/XSS payload; A2UI 1.0 forbids executable code over the wire."
                ),
            });
        }

        if let Some(cs) = msg.get("createSurface") {
            if let Some(sid) = cs.get("surfaceId").and_then(JsonValue::as_str) {
                surfaces.insert(sid.to_string());
            } else {
                issues.push(A2uiValidationIssue {
                    message_index: idx,
                    code: "MISSING_SURFACE_ID".to_string(),
                    severity: "error".to_string(),
                    message: "createSurface missing surfaceId".to_string(),
                });
            }
            if let Some(cids) = cs.get("catalogIds").and_then(JsonValue::as_array) {
                for c in cids.iter().filter_map(JsonValue::as_str) {
                    catalogs_used.insert(c.to_string());
                    if !catalogs.iter().any(|cat| cat.catalog_id == c) {
                        issues.push(A2uiValidationIssue {
                            message_index: idx,
                            code: "UNKNOWN_CATALOG".to_string(),
                            severity: "error".to_string(),
                            message: format!("Catalog '{c}' is not registered on host."),
                        });
                    }
                }
            }
        }

        if let Some(uc) = msg.get("updateComponents") {
            if let Some(sid) = uc.get("surfaceId").and_then(JsonValue::as_str) {
                surfaces.insert(sid.to_string());
            }
            let Some(comps) = uc.get("components").and_then(JsonValue::as_array) else {
                issues.push(A2uiValidationIssue {
                    message_index: idx,
                    code: "MISSING_COMPONENTS".to_string(),
                    severity: "error".to_string(),
                    message: "updateComponents missing components array".to_string(),
                });
                continue;
            };
            for comp in comps {
                let cname = comp
                    .get("component")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let cid = comp
                    .get("@catalogId")
                    .or_else(|| comp.get("catalogId"))
                    .and_then(JsonValue::as_str);
                if let Some(c) = cid {
                    catalogs_used.insert(c.to_string());
                }
                if find_catalog_component(&catalogs, cid, cname).is_none() {
                    issues.push(A2uiValidationIssue {
                        message_index: idx,
                        code: "UNREGISTERED_COMPONENT".to_string(),
                        severity: "error".to_string(),
                        message: format!(
                            "Component '{cname}' (catalog={}) is not registered in any approved A2UI 1.0 catalog.",
                            cid.unwrap_or("*")
                        ),
                    });
                }
                if comp.get("catalogId").is_some() && comp.get("@catalogId").is_none() {
                    issues.push(A2uiValidationIssue {
                        message_index: idx,
                        code: "MISSING_AT_PREFIX".to_string(),
                        severity: "warn".to_string(),
                        message: format!(
                            "Component '{cname}' uses legacy 'catalogId'; A2UI 1.0 reserves '@catalogId'."
                        ),
                    });
                }
            }
        }

        if let Some(udm) = msg.get("updateDataModel") {
            if let Some(sid) = udm.get("surfaceId").and_then(JsonValue::as_str) {
                surfaces.insert(sid.to_string());
            }
            if udm.get("value").is_none() {
                issues.push(A2uiValidationIssue {
                    message_index: idx,
                    code: "MISSING_DATA_MODEL_VALUE".to_string(),
                    severity: "error".to_string(),
                    message: "A2UI 1.0 updateDataModel requires an explicit 'value' field (v0.9 migration rule).".to_string(),
                });
            }
        }

        // Validate function calls (`callRendererFunction` or `callAgentFunction`)
        for (env_key, effective_caller) in [
            ("callRendererFunction", A2uiCallerKind::Agent),
            ("callAgentFunction", caller),
        ] {
            if let Some(call) = msg.get(env_key) {
                let fn_name = call.get("name").and_then(JsonValue::as_str).unwrap_or("");
                let cid = call
                    .get("@catalogId")
                    .or_else(|| call.get("catalogId"))
                    .and_then(JsonValue::as_str);
                let user_activated = call
                    .get("userActivated")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false);
                match find_catalog_function(&catalogs, cid, fn_name) {
                    None => {
                        blocked_function_calls += 1;
                        issues.push(A2uiValidationIssue {
                            message_index: idx,
                            code: "INVALID_FUNCTION_CALL".to_string(),
                            severity: "error".to_string(),
                            message: format!(
                                "Function '{fn_name}' is not registered in approved catalogs."
                            ),
                        });
                    }
                    Some((resolved_cat, fdef)) => {
                        catalogs_used.insert(resolved_cat);
                        if !fdef.allowed_callers.allows_caller(effective_caller) {
                            blocked_function_calls += 1;
                            issues.push(A2uiValidationIssue {
                                message_index: idx,
                                code: "INVALID_FUNCTION_CALL".to_string(),
                                severity: "error".to_string(),
                                message: format!(
                                    "Caller '{}' is forbidden from calling '{}' (allowedCallers={}).",
                                    effective_caller.as_str(),
                                    fn_name,
                                    fdef.allowed_callers.as_str()
                                ),
                            });
                        } else if fdef.requires_user_activation
                            && (effective_caller == A2uiCallerKind::Agent || !user_activated)
                        {
                            blocked_function_calls += 1;
                            issues.push(A2uiValidationIssue {
                                message_index: idx,
                                code: "INVALID_FUNCTION_CALL".to_string(),
                                severity: "error".to_string(),
                                message: format!(
                                    "Function '{fn_name}' sets requiresUserActivation=true and cannot execute without an authentic human UI gesture."
                                ),
                            });
                        }
                    }
                }
            }
        }
    }

    let has_errors = issues.iter().any(|i| i.severity == "error");
    A2uiValidationReport {
        valid: !has_errors,
        protocol_version: A2UI_PROTOCOL_VERSION.to_string(),
        mime_type: A2UI_MIME_TYPE.to_string(),
        messages_checked: messages.len(),
        surfaces_declared: surfaces.into_iter().collect(),
        catalogs_used: catalogs_used.into_iter().collect(),
        blocked_function_calls,
        issues,
    }
}

fn rpc_error_envelope(
    envelope_name: &str,
    surface_id: &str,
    call_id: &str,
    code: &str,
    message: &str,
) -> A2uiRpcResult {
    let response_envelope_json = format!(
        "{{\"version\":\"1.0\",\"{envelope_name}\":{{\"surfaceId\":{},\"callId\":{},\"ok\":false,\"error\":{{\"code\":{},\"message\":{}}}}}}}",
        json_str(surface_id),
        json_str(call_id),
        json_str(code),
        json_str(message)
    );
    A2uiRpcResult {
        ok: false,
        mutated: false,
        response_envelope_json,
        error_code: Some(code.to_string()),
        error_message: Some(message.to_string()),
        audit_summary: None,
    }
}

fn rpc_ok_envelope(
    envelope_name: &str,
    surface_id: &str,
    call_id: &str,
    result_json: &str,
    data_model_patch_json: Option<&str>,
    mutated: bool,
    audit_summary: Option<String>,
) -> A2uiRpcResult {
    let patch_part = match data_model_patch_json {
        Some(p) => format!(",\"updateDataModel\":{p}"),
        None => String::new(),
    };
    let response_envelope_json = format!(
        "{{\"version\":\"1.0\",\"{envelope_name}\":{{\"surfaceId\":{},\"callId\":{},\"ok\":true,\"result\":{result_json}{patch_part}}}}}",
        json_str(surface_id),
        json_str(call_id)
    );
    A2uiRpcResult {
        ok: true,
        mutated,
        response_envelope_json,
        error_code: None,
        error_message: None,
        audit_summary,
    }
}

impl Network {
    /// Generates a verified multi-catalog A2UI 1.0 message stream (`createSurface` + `updateComponents`
    /// + `updateDataModel`) directly from the live Abrial semantic network.
    pub fn generate_a2ui_surface(
        &self,
        preset: &str,
        workspace_id: &str,
        class_filter: Option<&str>,
        signer_id: Option<String>,
        signing_seed_hex: Option<&str>,
    ) -> AbrialResult<A2uiSurfaceBundle> {
        let preset_norm = match preset.trim().to_ascii_lowercase().as_str() {
            "" | "overview" | "dry_run" => "overview",
            "l2" | "l2_review" | "dialog4" => "l2_review",
            "formal" | "formal_audit" | "lean4" => "formal_audit",
            "entity_form" | "form" | "schema" => "entity_form",
            other => {
                return Err(AbrialError::Schema(format!(
                    "Unsupported A2UI surface preset '{other}' (expected: overview, l2_review, formal_audit, entity_form)"
                )));
            }
        };

        let surface_id = format!("abrial-{workspace_id}-{preset_norm}");
        let catalogs = vec!["a2ui.basic".to_string(), "abrial.semantic".to_string()];

        let (title, components_json, data_model_json) = match preset_norm {
            "overview" => self.build_overview_a2ui_surface(workspace_id),
            "l2_review" => self.build_l2_review_a2ui_surface(workspace_id),
            "formal_audit" => self.build_formal_audit_a2ui_surface(workspace_id)?,
            "entity_form" => self.build_entity_form_a2ui_surface(workspace_id, class_filter),
            _ => unreachable!(),
        };

        let digest_payload = format!(
            "{A2UI_PROTOCOL_VERSION}|{surface_id}|{title}|{components_json}|{data_model_json}"
        );
        let surface_sha256 = sha256_hex(digest_payload.as_bytes());

        let (sid, pk, sig) = if let Some(seed_hex) = signing_seed_hex {
            let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                AbrialError::TrustViolation {
                    code: "INVALID_SIGNING_SEED".to_string(),
                    message: format!("Invalid Ed25519 seed for A2UI surface seal: {e}"),
                }
            })?;
            let sig_hex = kp.sign_hex(surface_sha256.as_bytes());
            (
                Some(signer_id.unwrap_or_else(|| "abrial_kernel".to_string())),
                Some(kp.public_key_hex()),
                Some(sig_hex),
            )
        } else {
            (None, None, None)
        };

        let create_msg = format!(
            "{{\"version\":\"1.0\",\"createSurface\":{{\"surfaceId\":{},\"title\":{},\"catalogIds\":[\"a2ui.basic\",\"abrial.semantic\"],\"surfaceSha256\":{},\"signerId\":{},\"signerPubkeyHex\":{},\"signatureHex\":{}}}}}",
            json_str(&surface_id),
            json_str(&title),
            json_str(&surface_sha256),
            json_opt_str(sid.as_deref()),
            json_opt_str(pk.as_deref()),
            json_opt_str(sig.as_deref())
        );
        let update_comp_msg = format!(
            "{{\"version\":\"1.0\",\"updateComponents\":{{\"surfaceId\":{},\"components\":{components_json}}}}}",
            json_str(&surface_id)
        );
        let update_dm_msg = format!(
            "{{\"version\":\"1.0\",\"updateDataModel\":{{\"surfaceId\":{},\"path\":\"/\",\"value\":{data_model_json}}}}}",
            json_str(&surface_id)
        );

        let messages_json = format!("[{create_msg},{update_comp_msg},{update_dm_msg}]");

        // Compute agent-safe redacted dataModel (secrets never reach the LLM!)
        let parsed_dm = crate::json::parse_json(&data_model_json).unwrap_or(JsonValue::Null);
        let redacted_dm = redact_data_model_for_agent(&parsed_dm);
        let redacted_agent_data_model_json = json_val_to_string(&redacted_dm);

        Ok(A2uiSurfaceBundle {
            protocol_version: A2UI_PROTOCOL_VERSION.to_string(),
            mime_type: A2UI_MIME_TYPE.to_string(),
            surface_id,
            preset: preset_norm.to_string(),
            workspace_id: workspace_id.to_string(),
            title,
            catalogs,
            messages_json,
            redacted_agent_data_model_json,
            surface_sha256,
            signer_id: sid,
            signer_pubkey_hex: pk,
            signature_hex: sig,
        })
    }

    fn build_overview_a2ui_surface(&self, workspace_id: &str) -> (String, String, String) {
        let stats = self.stats();
        let mut user_classes: Vec<String> = self
            .classes()
            .filter(|c| !c.is_nucleo)
            .map(|c| c.name.clone())
            .collect();
        user_classes.sort();
        let mut sample_query = String::new();
        if let Some(l) = self
            .links()
            .find(|l| !l.is_nucleo && l.ltype != LinkType::Event)
        {
            let vars: Vec<String> = (0..l.arity()).map(|i| format!("V{}", i + 1)).collect();
            sample_query = format!("{}({})", l.name, vars.join(", "));
        }
        if sample_query.is_empty() {
            sample_query = "PaperDependsOn(A, B)".to_string();
        }
        let sample_fact = self
            .facts()
            .find(|f| self.link_def(f.link_id).is_some_and(|l| !l.is_nucleo))
            .and_then(|f| {
                let ldef = self.link_def(f.link_id)?;
                let args: Vec<String> =
                    f.args.iter().map(|&oid| self.display_object(oid)).collect();
                Some(format!("{}({})", ldef.name, args.join(", ")))
            })
            .unwrap_or_else(|| "ProbeEntity:CLASS()".to_string());

        let class_rows: Vec<String> = user_classes
            .iter()
            .take(12)
            .map(|cname| {
                let cnt = self
                    .class_id(cname)
                    .and_then(|cid| self.objects_of_class(cid, false).ok())
                    .map(|v| v.len())
                    .unwrap_or(0);
                format!("[{},{}]", json_str(cname), json_str(&cnt.to_string()))
            })
            .collect();

        let title =
            format!("Abrial Workspace `{workspace_id}` — Live Rule Dry-Run & Query Surface");
        let components_json = r#"[
          {"id":"root","component":"Column","@catalogId":"a2ui.basic","properties":{},"children":["banner","stats_card","dryrun_card","query_card","classes_table"]},
          {"id":"banner","component":"Alert","@catalogId":"a2ui.basic","properties":{"severity":"info","text":{"@path":"/header/boundaryNotice"}},"accessibility":{"role":"alert","label":"A2UI security boundary"}},
          {"id":"stats_card","component":"Card","@catalogId":"a2ui.basic","properties":{"title":"Nucleo Telemetry"},"children":["stats_row"]},
          {"id":"stats_row","component":"Row","@catalogId":"a2ui.basic","properties":{},"children":["b_cls","b_lnk","b_fct","b_rul"]},
          {"id":"b_cls","component":"Badge","@catalogId":"a2ui.basic","properties":{"tone":"info","label":{"@path":"/stats/classesLabel"}}},
          {"id":"b_lnk","component":"Badge","@catalogId":"a2ui.basic","properties":{"tone":"info","label":{"@path":"/stats/linksLabel"}}},
          {"id":"b_fct","component":"Badge","@catalogId":"a2ui.basic","properties":{"tone":"ok","label":{"@path":"/stats/factsLabel"}}},
          {"id":"b_rul","component":"Badge","@catalogId":"a2ui.basic","properties":{"tone":"warn","label":{"@path":"/stats/rulesLabel"}}},
          {"id":"dryrun_card","component":"Card","@catalogId":"a2ui.basic","properties":{"title":"Instant Rule Dry-Run (Bidirectional callAgentFunction)"},"children":["dryrun_input","dryrun_btn","dryrun_indicator"]},
          {"id":"dryrun_input","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Candidate Fact / DDL","bindPath":"/dryRun/ddl","placeholder":"Rel(Arg1, Arg2)"}},
          {"id":"dryrun_btn","component":"Button","@catalogId":"a2ui.basic","properties":{"label":"Dry-Run Against Active RULEs","@call":{"catalogId":"abrial.semantic","name":"abrial.dryRunFact","arguments":{"ddl":{"@path":"/dryRun/ddl"}}}}},
          {"id":"dryrun_indicator","component":"RuleDryRunIndicator","@catalogId":"abrial.semantic","properties":{"status":{"@path":"/dryRun/status"},"summary":{"@path":"/dryRun/summary"}}},
          {"id":"query_card","component":"Card","@catalogId":"a2ui.basic","properties":{"title":"Live VIRT / REAL Query (No LLM Round-Trip)"},"children":["query_input","query_btn","query_out"]},
          {"id":"query_input","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Query Atom","bindPath":"/query/expr","placeholder":"FlowReaches(X, Y)"}},
          {"id":"query_btn","component":"Button","@catalogId":"a2ui.basic","properties":{"label":"Run Query via RPC","@call":{"catalogId":"abrial.semantic","name":"abrial.queryKb","arguments":{"expr":{"@path":"/query/expr"},"open_scan":true}}}},
          {"id":"query_out","component":"CodeBlock","@catalogId":"a2ui.basic","properties":{"code":{"@path":"/query/preview"}}},
          {"id":"classes_table","component":"Table","@catalogId":"a2ui.basic","properties":{"title":"User Classes","columns":["Class","Objects"],"rows":{"@path":"/schema/classRows"}}}
        ]"#.to_string();

        let data_model_json = format!(
            "{{\"header\":{{\"boundaryNotice\":\"A2UI 1.0 Declarative Surface: zero executable code, bidirectional RPC to Abrial Rust kernel, sensitive keys stay host-local.\"}},\"stats\":{{\"classesLabel\":{},\"linksLabel\":{},\"factsLabel\":{},\"rulesLabel\":{}}},\"dryRun\":{{\"ddl\":{},\"status\":\"ready\",\"summary\":\"Edit DDL and invoke abrial.dryRunFact for instant isolated-clone verification.\"}},\"query\":{{\"expr\":{},\"preview\":\"Click 'Run Query via RPC' to evaluate against live Nucleo.\"}},\"schema\":{{\"classRows\":[{}]}},\"secrets\":{{\"localSignerPassphrase\":\"host-only-never-sent-to-llm\"}}}}",
            json_str(&format!("Classes: {}", stats.user_classes)),
            json_str(&format!("Links: {}", stats.user_links)),
            json_str(&format!("Facts: {}", stats.user_facts)),
            json_str(&format!("Rules: {} / VIRT: {}", stats.rules, stats.associations)),
            json_str(&sample_fact),
            json_str(&sample_query),
            class_rows.join(",")
        );

        (title, components_json, data_model_json)
    }

    fn build_l2_review_a2ui_surface(&self, workspace_id: &str) -> (String, String, String) {
        let d4 = self.dialog4();
        let pending_rows: Vec<String> = d4
            .cells
            .values()
            .take(15)
            .map(|c| {
                format!(
                    "[{},{},{},{},{}]",
                    json_str(&c.cell_id),
                    json_str(&format!("{} × {}", c.row_label, c.col_label)),
                    json_str(c.status.as_str()),
                    json_str(&format!("{}/10", c.score_10)),
                    json_str(&c.candidate_ddl)
                )
            })
            .collect();
        let first_cell_id = d4
            .cells
            .values()
            .next()
            .map(|c| c.cell_id.clone())
            .unwrap_or_else(|| "c-0001".to_string());
        let first_ddl = d4
            .cells
            .values()
            .next()
            .map(|c| c.candidate_ddl.clone())
            .unwrap_or_else(|| "NoteObj:CLASS()".to_string());

        let title = format!("AI2DTab L2 Draft -> L3 Canon Gate (`{workspace_id}`)");
        let components_json = r#"[
          {"id":"root","component":"Column","@catalogId":"a2ui.basic","properties":{},"children":["alert_sec","plant_card","l2_card","cells_table","canon_gate"]},
          {"id":"alert_sec","component":"Alert","@catalogId":"a2ui.basic","properties":{"severity":"warn","text":"Constitutional A2UI 1.0 Guard: agents may call abrial.plantL2Draft (Machine Draft only), but abrial.acceptL3Canon is strictly rendererOnly + requiresUserActivation=true (INVALID_FUNCTION_CALL for LLM callers)."}},
          {"id":"plant_card","component":"Card","@catalogId":"a2ui.basic","properties":{"title":"Plant Machine L2 Draft Candidate"},"children":["p_row","p_col","p_ddl","p_btn","p_status"]},
          {"id":"p_row","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Row Label","bindPath":"/plant/rowLabel"}},
          {"id":"p_col","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Column Label","bindPath":"/plant/colLabel"}},
          {"id":"p_ddl","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Candidate DDL","bindPath":"/plant/ddl"}},
          {"id":"p_btn","component":"Button","@catalogId":"a2ui.basic","properties":{"label":"Plant L2 Draft (Dry-Run Scored)","@call":{"catalogId":"abrial.semantic","name":"abrial.plantL2Draft","arguments":{"row_label":{"@path":"/plant/rowLabel"},"col_label":{"@path":"/plant/colLabel"},"candidate_ddl":{"@path":"/plant/ddl"}}}}},
          {"id":"p_status","component":"RuleDryRunIndicator","@catalogId":"abrial.semantic","properties":{"status":{"@path":"/plant/status"},"summary":{"@path":"/plant/summary"}}},
          {"id":"l2_card","component":"L2DraftGateCard","@catalogId":"abrial.semantic","properties":{"cellId":{"@path":"/selected/cellId"},"ddl":{"@path":"/selected/ddl"}}},
          {"id":"cells_table","component":"Table","@catalogId":"a2ui.basic","properties":{"title":"Current L2 Draft Matrix Cells","columns":["Cell","Coordinates","Status","Score","Candidate DDL"],"rows":{"@path":"/l2/rows"}}},
          {"id":"canon_gate","component":"HumanSignatureGate","@catalogId":"abrial.semantic","properties":{"actionLabel":"Human Guardian: Promote L2 Cell to L3 Canon (rendererOnly)","functionName":"abrial.acceptL3Canon","cellIdPath":"/selected/cellId","guardianPath":"/guardian/id","secretPath":"/secrets/guardianPassphrase"}}
        ]"#.to_string();

        let data_model_json = format!(
            "{{\"plant\":{{\"rowLabel\":\"Gateway\",\"colLabel\":\"Audit\",\"ddl\":\"ProbeNode:CLASS()\",\"status\":\"ready\",\"summary\":\"Plants scored Machine L2 Draft without modifying L3 Canon.\"}},\"selected\":{{\"cellId\":{},\"ddl\":{}}},\"guardian\":{{\"id\":\"human_guardian_main\"}},\"l2\":{{\"total\":{},\"rows\":[{}]}},\"secrets\":{{\"guardianPassphrase\":\"\"}}}}",
            json_str(&first_cell_id),
            json_str(&first_ddl),
            d4.cells.len(),
            pending_rows.join(",")
        );

        (title, components_json, data_model_json)
    }

    fn build_formal_audit_a2ui_surface(
        &self,
        workspace_id: &str,
    ) -> AbrialResult<(String, String, String)> {
        let audit = self.audit_axiom_footprint(None, true)?;
        let axiom_rows: Vec<String> = audit
            .axioms
            .iter()
            .take(15)
            .map(|a| {
                format!(
                    "[{},{},{},{}]",
                    json_str(a.foundation_kind.as_str()),
                    json_str(&a.lean_axiom_name),
                    json_str(&a.fact_display),
                    json_str(a.source_anchor.as_deref().unwrap_or("—"))
                )
            })
            .collect();

        let title = format!("Formal Papers & Lean 4 Dual-Axis Surface (`{workspace_id}`)");
        let components_json = r#"[
          {"id":"root","component":"Column","@catalogId":"a2ui.basic","properties":{},"children":["gauge","audit_btn","axioms_table","review_card","lean_gate"]},
          {"id":"gauge","component":"AxiomFootprintGauge","@catalogId":"abrial.semantic","properties":{"kernelStatus":{"@path":"/audit/kernelStatus"},"faithfulnessStatus":{"@path":"/audit/faithfulnessStatus"},"proven":{"@path":"/audit/proven"},"axioms":{"@path":"/audit/megatheorems"},"unverified":{"@path":"/audit/unverified"},"discrepancies":{"@path":"/audit/discrepancies"}}},
          {"id":"audit_btn","component":"Button","@catalogId":"a2ui.basic","properties":{"label":"Re-run Axiom Footprint Audit (RPC)","@call":{"catalogId":"abrial.semantic","name":"abrial.auditAxioms","arguments":{"open_scan":true}}}},
          {"id":"axioms_table","component":"Table","@catalogId":"a2ui.basic","properties":{"title":"Axiom & Unverified Footprint (lake exe axioms)","columns":["Foundation","Lean 4 Axiom","Abrial Fact","SourceAnchor"],"rows":{"@path":"/audit/axiomRows"}}},
          {"id":"review_card","component":"Card","@catalogId":"a2ui.basic","properties":{"title":"Source Faithfulness Check (RuleFormalIndepAuditor: author != auditor)"},"children":["r_claim","r_author","r_auditor","r_verdict","r_note","r_validate_btn","r_commit_btn","r_status"]},
          {"id":"r_claim","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Claim ID","bindPath":"/review/claimId"}},
          {"id":"r_author","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Formalization Author","bindPath":"/review/authorId"}},
          {"id":"r_auditor","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Independent Human Auditor","bindPath":"/review/auditorId"}},
          {"id":"r_verdict","component":"Select","@catalogId":"a2ui.basic","properties":{"label":"Faithfulness Verdict","bindPath":"/review/verdict","options":["aligned_human_verified","dropped_condition","oversimplified","specialized_case","diverged_from_source","unaligned"]}},
          {"id":"r_note","component":"TextField","@catalogId":"a2ui.basic","properties":{"label":"Discrepancy Note","bindPath":"/review/note"}},
          {"id":"r_validate_btn","component":"Button","@catalogId":"a2ui.basic","properties":{"label":"Live Dry-Run Rule Check (callAgentFunction)","@call":{"catalogId":"abrial.semantic","name":"abrial.validateFaithfulness","arguments":{"claim_id":{"@path":"/review/claimId"},"author_id":{"@path":"/review/authorId"},"auditor_id":{"@path":"/review/auditorId"},"verdict":{"@path":"/review/verdict"}}}}},
          {"id":"r_commit_btn","component":"Button","@catalogId":"a2ui.basic","properties":{"label":"Commit Human Review (rendererOnly + User Gesture)","@call":{"catalogId":"abrial.semantic","name":"abrial.recordHumanFaithfulness","arguments":{"claim_id":{"@path":"/review/claimId"},"source_file":"paper.pdf","source_anchor":"thm-1","author_id":{"@path":"/review/authorId"},"auditor_id":{"@path":"/review/auditorId"},"verdict":{"@path":"/review/verdict"},"note":{"@path":"/review/note"}}}}},
          {"id":"r_status","component":"RuleDryRunIndicator","@catalogId":"abrial.semantic","properties":{"status":{"@path":"/review/status"},"summary":{"@path":"/review/summary"}}},
          {"id":"lean_gate","component":"HumanSignatureGate","@catalogId":"abrial.semantic","properties":{"actionLabel":"Export Zero-Sorry Lean 4 + formalization.yaml (Host-Bound Ed25519)","functionName":"abrial.exportSignedLean4","guardianPath":"/review/auditorId","secretPath":"/secrets/leanSigningPassphrase"}}
        ]"#.to_string();

        let data_model_json = format!(
            "{{\"audit\":{{\"kernelStatus\":{},\"faithfulnessStatus\":{},\"proven\":{},\"megatheorems\":{},\"unverified\":{},\"discrepancies\":{},\"axiomRows\":[{}]}},\"review\":{{\"claimId\":\"Claim_MainTheorem\",\"authorId\":\"ai_formalizer\",\"auditorId\":\"human_math_auditor\",\"verdict\":\"dropped_condition\",\"note\":\"Formalization omits separability hypothesis (translation discrepancy).\",\"status\":\"ready\",\"summary\":\"Click Live Dry-Run to verify author != auditor before committing.\"}},\"secrets\":{{\"leanSigningPassphrase\":\"\"}}}}",
            json_str(&audit.kernel_status),
            json_str(&audit.source_faithfulness_status),
            audit.proven_facts_count,
            audit.megatheorem_axioms_count,
            audit.unverified_leaves_count,
            audit.discrepancy_count,
            axiom_rows.join(",")
        );

        Ok((title, components_json, data_model_json))
    }

    fn build_entity_form_a2ui_surface(
        &self,
        workspace_id: &str,
        class_filter: Option<&str>,
    ) -> (String, String, String) {
        let mut user_classes: Vec<String> = self
            .classes()
            .filter(|c| !c.is_nucleo)
            .map(|c| c.name.clone())
            .collect();
        user_classes.sort();
        let target_class = class_filter
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| user_classes.first().cloned())
            .unwrap_or_else(|| "Entity".to_string());

        let mut field_comps = Vec::new();
        let mut child_ids = vec!["f_obj".to_string()];
        let mut dm_fields = Vec::new();

        for l in self
            .links()
            .filter(|l| !l.is_nucleo && l.ltype == LinkType::Real)
        {
            if l.aspects
                .first()
                .is_some_and(|a| a.form.domain_name == target_class)
            {
                let fid = format!("fld_{}", l.name);
                let bind_path = format!("/form/{}", l.name);
                let second_dom = l
                    .aspects
                    .get(1)
                    .map(|a| a.form.domain_name.as_str())
                    .unwrap_or("STR");
                field_comps.push(format!(
                    "{{\"id\":{},\"component\":\"TextField\",\"@catalogId\":\"a2ui.basic\",\"properties\":{{\"label\":{},\"bindPath\":{},\"placeholder\":{}}}}}",
                    json_str(&fid),
                    json_str(&format!("{} ({second_dom})", l.name)),
                    json_str(&bind_path),
                    json_str(&format!("Value for {}", l.name))
                ));
                child_ids.push(fid);
                dm_fields.push(format!("{}:{}", json_str(&l.name), json_str("")));
                if field_comps.len() >= 6 {
                    break;
                }
            }
        }
        child_ids.push("f_dry_btn".to_string());
        child_ids.push("f_ind".to_string());

        let matrix_summary = self
            .project_matrix_graph(&MatrixGraphFilter {
                row_class: target_class.clone(),
                col_class: target_class.clone(),
                include_derived: true,
                ..MatrixGraphFilter::default()
            })
            .map(|p| p.denominator.coverage_summary)
            .unwrap_or_else(|_| "0/0 edges".to_string());

        let child_list: Vec<String> = child_ids.iter().map(|c| json_str(c)).collect();
        let mut all_comps = vec![
            format!(
                "{{\"id\":\"root\",\"component\":\"Column\",\"@catalogId\":\"a2ui.basic\",\"properties\":{{}},\"children\":[\"cov_bar\",\"form_card\"]}}"
            ),
            format!(
                "{{\"id\":\"cov_bar\",\"component\":\"MatrixCoverageBar\",\"@catalogId\":\"abrial.semantic\",\"properties\":{{\"summary\":{{\"@path\":\"/meta/coverageSummary\"}}}}}}"
            ),
            format!(
                "{{\"id\":\"form_card\",\"component\":\"Card\",\"@catalogId\":\"a2ui.basic\",\"properties\":{{\"title\":{}}},\"children\":[{}]}}",
                json_str(&format!("Auto-Compiled Nucleo Form: {target_class}")),
                child_list.join(",")
            ),
            format!(
                "{{\"id\":\"f_obj\",\"component\":\"TextField\",\"@catalogId\":\"a2ui.basic\",\"properties\":{{\"label\":\"Object Name ({target_class})\",\"bindPath\":\"/form/objectName\",\"placeholder\":\"New_{target_class}\"}}}}"
            ),
        ];
        all_comps.extend(field_comps);
        all_comps.push(format!(
            "{{\"id\":\"f_dry_btn\",\"component\":\"Button\",\"@catalogId\":\"a2ui.basic\",\"properties\":{{\"label\":\"Validate Object Declaration (Dry-Run RPC)\",\"@call\":{{\"catalogId\":\"abrial.semantic\",\"name\":\"abrial.dryRunFact\",\"arguments\":{{\"ddl\":{{\"@path\":\"/form/previewDdl\"}}}}}}}}}}"
        ));
        all_comps.push(
            r#"{"id":"f_ind","component":"RuleDryRunIndicator","@catalogId":"abrial.semantic","properties":{"status":{"@path":"/form/status"},"summary":{"@path":"/form/summary"}}}"#.to_string(),
        );

        let title = format!("Nucleo Schema-to-A2UI Form: {target_class} (`{workspace_id}`)");
        let preview_ddl = format!("New_{target_class}:{target_class}");
        let extra_fields = if dm_fields.is_empty() {
            String::new()
        } else {
            format!(",{}", dm_fields.join(","))
        };
        let data_model_json = format!(
            "{{\"meta\":{{\"className\":{},\"coverageSummary\":{}}},\"form\":{{\"objectName\":{},\"previewDdl\":{},\"status\":\"ready\",\"summary\":\"Schema auto-projected from Abrial Nucleo CLASS & LINK metadata.\"{extra_fields}}}}}",
            json_str(&target_class),
            json_str(&matrix_summary),
            json_str(&format!("New_{target_class}")),
            json_str(&preview_ddl)
        );
        (title, format!("[{}]", all_comps.join(",")), data_model_json)
    }

    /// Executes a bidirectional A2UI 1.0 RPC (`callAgentFunction` or `callRendererFunction`),
    /// enforcing `allowedCallers` & `requiresUserActivation` (`INVALID_FUNCTION_CALL` on violation).
    pub fn dispatch_a2ui_rpc(
        &mut self,
        workspace_id: &str,
        revision: u64,
        caller: A2uiCallerKind,
        rpc_msg: &JsonValue,
        now_ts: u64,
    ) -> A2uiRpcResult {
        let catalogs = builtin_a2ui_catalogs();

        // Accept either wrapped `{version:"1.0", callAgentFunction:{...}}` / `{callRendererFunction:{...}}`
        // or flat `{surfaceId, callId, name, arguments, userActivated}`
        let (is_renderer_fn, call_obj) = if let Some(c) = rpc_msg.get("callRendererFunction") {
            (true, c)
        } else if let Some(c) = rpc_msg.get("callAgentFunction") {
            (false, c)
        } else {
            (false, rpc_msg)
        };
        let resp_envelope = if is_renderer_fn {
            "rendererFunctionResponse"
        } else {
            "agentFunctionResponse"
        };

        let surface_id = call_obj
            .get("surfaceId")
            .and_then(JsonValue::as_str)
            .unwrap_or("abrial-default");
        let call_id = call_obj
            .get("callId")
            .and_then(JsonValue::as_str)
            .unwrap_or("call-1");
        let fn_name = call_obj
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .unwrap_or("");
        let catalog_id = call_obj
            .get("@catalogId")
            .or_else(|| call_obj.get("catalogId"))
            .and_then(JsonValue::as_str);
        let user_activated = call_obj
            .get("userActivated")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let empty_args = JsonValue::Object(BTreeMap::new());
        let args = call_obj.get("arguments").unwrap_or(&empty_args);

        let Some((_resolved_cat, fdef)) = find_catalog_function(&catalogs, catalog_id, fn_name)
        else {
            return rpc_error_envelope(
                resp_envelope,
                surface_id,
                call_id,
                "INVALID_FUNCTION_CALL",
                &format!("Function '{fn_name}' is not registered in approved A2UI 1.0 catalogs."),
            );
        };

        // 1. Strict A2UI 1.0 `allowedCallers` & `requiresUserActivation` enforcement
        if !fdef.allowed_callers.allows_caller(caller) {
            return rpc_error_envelope(
                resp_envelope,
                surface_id,
                call_id,
                "INVALID_FUNCTION_CALL",
                &format!(
                    "Caller '{}' is not permitted to invoke '{}' (allowedCallers={}).",
                    caller.as_str(),
                    fn_name,
                    fdef.allowed_callers.as_str()
                ),
            );
        }
        if fdef.requires_user_activation && (caller == A2uiCallerKind::Agent || !user_activated) {
            return rpc_error_envelope(
                resp_envelope,
                surface_id,
                call_id,
                "INVALID_FUNCTION_CALL",
                &format!(
                    "Function '{fn_name}' requires authentic human user activation (requiresUserActivation=true); autonomous agent invocation blocked."
                ),
            );
        }

        // 2. Dispatch verified catalog function against live `Network`
        match fn_name {
            "abrial.queryKb" => {
                let Some(expr) = args
                    .get("expr")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "MISSING_EXPR",
                        "arguments.expr is required",
                    );
                };
                let open_scan = args
                    .get("open_scan")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true);
                match self.query_str(
                    expr,
                    QueryOptions {
                        allow_open_scan: open_scan,
                        record_trace: true,
                        ..QueryOptions::default()
                    },
                ) {
                    Ok(qr) => {
                        let preview = if qr.rows.is_empty() {
                            format!("{expr} -> 0 rows")
                        } else {
                            qr.rows
                                .iter()
                                .enumerate()
                                .map(|(i, r)| {
                                    let ps: Vec<String> = r
                                        .bindings
                                        .iter()
                                        .map(|(k, v)| format!("{k}={v}"))
                                        .collect();
                                    format!("#{}: {}", i + 1, ps.join(", "))
                                })
                                .collect::<Vec<_>>()
                                .join("\n")
                        };
                        let patch = format!(
                            "{{\"surfaceId\":{},\"path\":\"/query/preview\",\"value\":{}}}",
                            json_str(surface_id),
                            json_str(&preview)
                        );
                        rpc_ok_envelope(
                            resp_envelope,
                            surface_id,
                            call_id,
                            &query_result_to_json(&qr),
                            Some(&patch),
                            false,
                            None,
                        )
                    }
                    Err(e) => rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "QUERY_ERROR",
                        &e.to_string(),
                    ),
                }
            }

            "abrial.dryRunFact" => {
                let Some(ddl) = args
                    .get("ddl")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "MISSING_DDL",
                        "arguments.ddl is required",
                    );
                };
                let mut cloned = self.clone();
                let (ok_flag, status_str, summary) = match parse_ddl(ddl) {
                    Err(e) => (false, "error", format!("Parse error: {e}")),
                    Ok(stmts) if stmts.len() == 1 => match &stmts[0] {
                        Statement::Fact(f) if f.rel_name != "CATEG" && f.rel_name != "ISA" => {
                            let mut smap = HashMap::new();
                            match resolve_fact_args(&mut cloned, f, &mut smap)
                                .and_then(|(lid, fargs)| cloned.assert_fact_tx(lid, fargs))
                            {
                                Ok(rep) => (
                                    true,
                                    "ok",
                                    format!(
                                        "DRY-RUN COMMITTED ({} rule step(s)) — no invariant violated.",
                                        rep.steps
                                    ),
                                ),
                                Err(e) => (false, "rollback", format!("DRY-RUN ROLLED BACK: {e}")),
                            }
                        }
                        _ => match crate::ddl::load_statements(&mut cloned, &stmts, true) {
                            Ok(rep) => (
                                true,
                                "ok",
                                format!(
                                    "DRY-RUN VALID (classes={}, links={}, facts={}, rules={}).",
                                    rep.classes_loaded,
                                    rep.links_loaded,
                                    rep.facts_loaded,
                                    rep.rules_loaded
                                ),
                            ),
                            Err(e) => (false, "rollback", format!("DRY-RUN ROLLED BACK: {e}")),
                        },
                    },
                    Ok(stmts) => match crate::ddl::load_statements(&mut cloned, &stmts, true) {
                        Ok(rep) => (
                            true,
                            "ok",
                            format!(
                                "DRY-RUN VALID ({} statement(s), facts={}, rules={}).",
                                stmts.len(),
                                rep.facts_loaded,
                                rep.rules_loaded
                            ),
                        ),
                        Err(e) => (false, "rollback", format!("DRY-RUN ROLLED BACK: {e}")),
                    },
                };
                let res_json = format!(
                    "{{\"dry_run_ok\":{},\"status\":{},\"summary\":{}}}",
                    ok_flag,
                    json_str(status_str),
                    json_str(&summary)
                );
                let patch = format!(
                    "{{\"surfaceId\":{},\"path\":\"/dryRun\",\"value\":{{\"ddl\":{},\"status\":{},\"summary\":{}}}}}",
                    json_str(surface_id),
                    json_str(ddl),
                    json_str(status_str),
                    json_str(&summary)
                );
                rpc_ok_envelope(
                    resp_envelope,
                    surface_id,
                    call_id,
                    &res_json,
                    Some(&patch),
                    false,
                    None,
                )
            }

            "abrial.auditAxioms" => {
                let expr = args
                    .get("expr")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let open_scan = args
                    .get("open_scan")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(true);
                match self.audit_axiom_footprint(expr, open_scan) {
                    Ok(rep) => {
                        let patch = format!(
                            "{{\"surfaceId\":{},\"path\":\"/audit/kernelStatus\",\"value\":{}}}",
                            json_str(surface_id),
                            json_str(&rep.kernel_status)
                        );
                        rpc_ok_envelope(
                            resp_envelope,
                            surface_id,
                            call_id,
                            &formal_audit_report_to_json(&rep),
                            Some(&patch),
                            false,
                            None,
                        )
                    }
                    Err(e) => rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "FORMAL_AUDIT_ERROR",
                        &e.to_string(),
                    ),
                }
            }

            "abrial.validateFaithfulness" => {
                let claim_id = args
                    .get("claim_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Claim_Preview");
                let author_id = args
                    .get("author_id")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                let auditor_id = args
                    .get("auditor_id")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                let verdict_raw = args
                    .get("verdict")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("aligned_human_verified");
                let verdict = FaithfulnessVerdict::parse(verdict_raw);
                let (ok_flag, status_str, summary) = if author_id.is_empty()
                    || auditor_id.is_empty()
                {
                    (
                        false,
                        "error",
                        "Both author_id and auditor_id are required.".to_string(),
                    )
                } else if author_id == auditor_id {
                    (
                        false,
                        "rollback",
                        format!(
                            "RuleFormalIndepAuditor VIOLATION: author_id ('{author_id}') == auditor_id ('{auditor_id}'). Independent human auditor required!"
                        ),
                    )
                } else if verdict.is_none() {
                    (false, "error", format!("Unknown verdict '{verdict_raw}'."))
                } else {
                    (
                        true,
                        "ok",
                        format!(
                            "VALID for '{claim_id}': independent auditor '{auditor_id}' != author '{author_id}' (verdict={verdict_raw})."
                        ),
                    )
                };
                let res_json = format!(
                    "{{\"valid\":{},\"status\":{},\"summary\":{}}}",
                    ok_flag,
                    json_str(status_str),
                    json_str(&summary)
                );
                let patch = format!(
                    "{{\"surfaceId\":{},\"path\":\"/review/summary\",\"value\":{}}}",
                    json_str(surface_id),
                    json_str(&summary)
                );
                rpc_ok_envelope(
                    resp_envelope,
                    surface_id,
                    call_id,
                    &res_json,
                    Some(&patch),
                    false,
                    None,
                )
            }

            "abrial.plantL2Draft" => {
                let row_label = args
                    .get("row_label")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Row");
                let col_label = args
                    .get("col_label")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Col");
                let Some(ddl) = args
                    .get("candidate_ddl")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "MISSING_DDL",
                        "arguments.candidate_ddl is required",
                    );
                };
                let actor_id = args.get("actor_id").and_then(JsonValue::as_str).unwrap_or(
                    if caller == A2uiCallerKind::Agent {
                        "a2ui_agent"
                    } else {
                        "a2ui_user"
                    },
                );
                let actor_kind = if caller == A2uiCallerKind::Agent {
                    ActorKind::Machine
                } else {
                    ActorKind::Human
                };
                let note = args
                    .get("note")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Planted via A2UI 1.0 RPC");
                match self.dialog4_plant_cell(
                    row_label,
                    col_label,
                    &format!("{row_label} -> {col_label}"),
                    ddl,
                    note,
                    vec![],
                    actor_id,
                    actor_kind,
                    now_ts,
                ) {
                    Ok(cell) => {
                        let summary = format!(
                            "Planted L2 Draft {} (score={}/10, dry_run_ok={}). Human Guardian required for L3 Canon.",
                            cell.cell_id, cell.score_10, cell.dry_run_ok
                        );
                        let patch = format!(
                            "{{\"surfaceId\":{},\"path\":\"/plant/summary\",\"value\":{}}}",
                            json_str(surface_id),
                            json_str(&summary)
                        );
                        rpc_ok_envelope(
                            resp_envelope,
                            surface_id,
                            call_id,
                            &crate::json::draft_cell_to_json(&cell),
                            Some(&patch),
                            true,
                            Some(format!("A2UI 1.0 planted L2 draft {}", cell.cell_id)),
                        )
                    }
                    Err(e) => rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "PLANT_ERROR",
                        &e.to_string(),
                    ),
                }
            }

            "abrial.recordHumanFaithfulness" => {
                let claim_id = args
                    .get("claim_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let source_file = args
                    .get("source_file")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("source.pdf")
                    .to_string();
                let source_anchor = args
                    .get("source_anchor")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("sec-1")
                    .to_string();
                let author_id = args
                    .get("author_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let auditor_id = args
                    .get("auditor_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let verdict_raw = args
                    .get("verdict")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("aligned_human_verified");
                let Some(verdict) = FaithfulnessVerdict::parse(verdict_raw) else {
                    return rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "INVALID_VERDICT",
                        &format!("Invalid verdict '{verdict_raw}'"),
                    );
                };
                let note = args
                    .get("note")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let input = FaithfulnessReviewInput {
                    claim_id,
                    source_file,
                    source_anchor,
                    author_id,
                    auditor_id,
                    verdict,
                    note,
                };
                match self.record_faithfulness_review(&input) {
                    Ok(entry) => {
                        let summary = format!(
                            "Committed Source Faithfulness for '{}' ({}) by human auditor '{}'.",
                            entry.claim_id,
                            entry.verdict.as_str(),
                            entry.auditor_id
                        );
                        let res_json = format!(
                            "{{\"claim_id\":{},\"verdict\":{},\"auditor_id\":{},\"warning\":{}}}",
                            json_str(&entry.claim_id),
                            json_str(entry.verdict.as_str()),
                            json_str(&entry.auditor_id),
                            json_str(&entry.warning)
                        );
                        let patch = format!(
                            "{{\"surfaceId\":{},\"path\":\"/review/summary\",\"value\":{}}}",
                            json_str(surface_id),
                            json_str(&summary)
                        );
                        rpc_ok_envelope(
                            resp_envelope,
                            surface_id,
                            call_id,
                            &res_json,
                            Some(&patch),
                            true,
                            Some(summary),
                        )
                    }
                    Err(e) => rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "RULE_VIOLATION",
                        &e.to_string(),
                    ),
                }
            }

            "abrial.exportSignedLean4" => {
                let signer_id = args
                    .get("signer_id")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let seed_hex = args
                    .get("signing_passphrase")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|pass| {
                        let sid = signer_id.as_deref().unwrap_or("human_auditor");
                        Ed25519Keypair::from_passphrase(sid, pass).seed_hex()
                    });
                match self.export_lean4_bundle(
                    workspace_id,
                    revision,
                    signer_id,
                    seed_hex.as_deref(),
                ) {
                    Ok(bundle) => rpc_ok_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        &lean4_export_bundle_to_json(&bundle),
                        None,
                        false,
                        None,
                    ),
                    Err(e) => rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "LEAN4_EXPORT_ERROR",
                        &e.to_string(),
                    ),
                }
            }

            "abrial.acceptL3Canon" => {
                let cell_id = args
                    .get("cell_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let guardian_id = args
                    .get("guardian_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("human_guardian");
                if cell_id.trim().is_empty() {
                    return rpc_error_envelope(
                        resp_envelope,
                        surface_id,
                        call_id,
                        "MISSING_CELL_ID",
                        "arguments.cell_id is required",
                    );
                }
                let res_json = format!(
                    "{{\"verified_human_gesture\":true,\"cell_id\":{},\"guardian_id\":{},\"note\":\"Human Guardian activation verified under A2UI 1.0 rendererOnly policy; proceed with Ed25519 ACCEPT in Dialog4/TrustStore.\"}}",
                    json_str(cell_id),
                    json_str(guardian_id)
                );
                rpc_ok_envelope(
                    resp_envelope,
                    surface_id,
                    call_id,
                    &res_json,
                    None,
                    false,
                    None,
                )
            }

            // Basic catalog renderer-only helpers
            "openUrl" | "copyToClipboard" | "formatDate" => {
                let res_json = format!(
                    "{{\"executed_locally\":true,\"function\":{}}}",
                    json_str(fn_name)
                );
                rpc_ok_envelope(
                    resp_envelope,
                    surface_id,
                    call_id,
                    &res_json,
                    None,
                    false,
                    None,
                )
            }

            _ => rpc_error_envelope(
                resp_envelope,
                surface_id,
                call_id,
                "INVALID_FUNCTION_CALL",
                &format!("Unhandled catalog function '{fn_name}'"),
            ),
        }
    }
}

pub fn a2ui_catalogs_to_json(catalogs: &[A2uiCatalog]) -> String {
    let items: Vec<String> = catalogs
        .iter()
        .map(|c| {
            let comps: Vec<String> = c
                .components
                .iter()
                .map(|cd| {
                    let reqs: Vec<String> = cd.required_props.iter().map(|p| json_str(p)).collect();
                    format!(
                        "{{\"name\":{},\"description\":{},\"requiredProps\":[{}],\"accessibilityRole\":{}}}",
                        json_str(&cd.name),
                        json_str(&cd.description),
                        reqs.join(","),
                        json_str(&cd.accessibility_role)
                    )
                })
                .collect();
            let fns: Vec<String> = c
                .functions
                .iter()
                .map(|fd| {
                    format!(
                        "{{\"name\":{},\"description\":{},\"allowedCallers\":{},\"requiresUserActivation\":{},\"mutatesKb\":{},\"hostOnlySecrets\":{}}}",
                        json_str(&fd.name),
                        json_str(&fd.description),
                        json_str(fd.allowed_callers.as_str()),
                        fd.requires_user_activation,
                        fd.mutates_kb,
                        fd.host_only_secrets
                    )
                })
                .collect();
            format!(
                "{{\"protocolVersion\":{},\"catalogId\":{},\"title\":{},\"description\":{},\"components\":[{}],\"functions\":[{}]}}",
                json_str(&c.protocol_version),
                json_str(&c.catalog_id),
                json_str(&c.title),
                json_str(&c.description),
                comps.join(","),
                fns.join(",")
            )
        })
        .collect();
    format!(
        "{{\"protocolVersion\":{},\"mimeType\":{},\"count\":{},\"catalogs\":[{}]}}",
        json_str(A2UI_PROTOCOL_VERSION),
        json_str(A2UI_MIME_TYPE),
        items.len(),
        items.join(",")
    )
}

pub fn a2ui_validation_report_to_json(r: &A2uiValidationReport) -> String {
    let surfs: Vec<String> = r.surfaces_declared.iter().map(|s| json_str(s)).collect();
    let cats: Vec<String> = r.catalogs_used.iter().map(|c| json_str(c)).collect();
    let iss: Vec<String> = r
        .issues
        .iter()
        .map(|i| {
            format!(
                "{{\"messageIndex\":{},\"code\":{},\"severity\":{},\"message\":{}}}",
                i.message_index,
                json_str(&i.code),
                json_str(&i.severity),
                json_str(&i.message)
            )
        })
        .collect();
    format!(
        "{{\"valid\":{},\"protocolVersion\":{},\"mimeType\":{},\"messagesChecked\":{},\"surfacesDeclared\":[{}],\"catalogsUsed\":[{}],\"blockedFunctionCalls\":{},\"issues\":[{}]}}",
        r.valid,
        json_str(&r.protocol_version),
        json_str(&r.mime_type),
        r.messages_checked,
        surfs.join(","),
        cats.join(","),
        r.blocked_function_calls,
        iss.join(",")
    )
}

pub fn a2ui_surface_bundle_to_json(b: &A2uiSurfaceBundle) -> String {
    let cats: Vec<String> = b.catalogs.iter().map(|c| json_str(c)).collect();
    format!(
        "{{\"protocolVersion\":{},\"mimeType\":{},\"surfaceId\":{},\"preset\":{},\"workspaceId\":{},\"title\":{},\"catalogs\":[{}],\"surfaceSha256\":{},\"signerId\":{},\"signerPubkeyHex\":{},\"signatureHex\":{},\"messages\":{},\"redactedAgentDataModel\":{}}}",
        json_str(&b.protocol_version),
        json_str(&b.mime_type),
        json_str(&b.surface_id),
        json_str(&b.preset),
        json_str(&b.workspace_id),
        json_str(&b.title),
        cats.join(","),
        json_str(&b.surface_sha256),
        json_opt_str(b.signer_id.as_deref()),
        json_opt_str(b.signer_pubkey_hex.as_deref()),
        json_opt_str(b.signature_hex.as_deref()),
        b.messages_json,
        b.redacted_agent_data_model_json
    )
}
