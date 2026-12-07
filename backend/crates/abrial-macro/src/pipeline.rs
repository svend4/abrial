//! Stage 16: Zero-dependency Executable 4-Stage Pipeline Macro Engine (`abrial-pipeline-v1`).
//!
//! Unifies all 4 stages into a single declarative, portable, reproducible pipeline document:
//! 1. **Stage 1 (`code_grep_scope` / `grep-ast`)**: Wide search + hierarchical `│`/`█`/`⋮` context + comment FP detection.
//! 2. **Stage 2 (`code_structural_match` / `ast-grep`)**: Comment/string-immune `$VAR` capture + macro/loop warnings.
//! 3. **Stage 3 (`ingest_code` / `ingest_document` + `matrix_project_verify`)**: Epistemic-safe KB ingestion
//!    (`draft_l2` or `extracted_code`/`mentioned`) + lossless Matrix projection + 5-gate invariant verification.
//! 4. **Stage 4 (`graph_query_trace` + `anchor_impact_drift`)**: Transitive `VIRT` path tracing + Anchor Impact drift.
//! 5. **Stage 5 (`eval_abris_macro`)**: Generates the unified Markdown & zero-CDN HTML5 audit document directly from
//!    the live KB via the native Abris 1 macro engine (`abrial_macro::eval_template`) with SHA-256 digest.

use crate::library::upsert_db_macro;
use crate::runtime::{eval_template, MacroOptions};
use abrial_core::json::{
    anchor_impact_report_to_json, json_opt_str, json_str, matrix_graph_projection_to_json,
    matrix_verify_report_to_json, query_result_to_json,
};
use abrial_core::{
    builtin_cartridge_catalog, cartridge_install_report_to_json, code_grep_scope,
    code_grep_scope_report_to_json, code_scan_ingest_report_to_json, code_structural_match,
    document_ingest_report_to_json, formal_audit_report_to_json, html_escape,
    lean4_export_bundle_to_json, parse_code_files_json, sha256_hex, structural_scan_report_to_json,
    CodeFileInput, CodeLanguage, CodeScanIngestRequest, DocumentFormat, DocumentIngestRequest,
    IngestMode, JsonValue, MatrixGraphFilter, Network, QueryOptions, StructuralMatchOptions,
};
use std::collections::BTreeMap;

/// Declarative executable pipeline document (`abrial-pipeline-v1`).
#[derive(Debug, Clone)]
pub struct PipelineSpec {
    pub pipeline_id: String,
    pub title: String,
    pub description: String,
    pub domain: String,
    pub tags: Vec<String>,
    pub files: Vec<CodeFileInput>,
    pub steps: Vec<PipelineStep>,
}

/// One step inside a declarative `PipelineSpec`.
#[derive(Debug, Clone)]
pub struct PipelineStep {
    pub id: String,
    pub stage_label: String,
    pub title: String,
    pub op: String,
    pub params: BTreeMap<String, JsonValue>,
}

/// Execution result of a single pipeline step.
#[derive(Debug, Clone)]
pub struct PipelineStepResult {
    pub id: String,
    pub stage_label: String,
    pub title: String,
    pub op: String,
    pub status: String, // "ok" | "warn" | "error"
    pub summary: String,
    pub mutated_kb: bool,
    pub metrics: BTreeMap<String, String>,
    pub output_json: String,
    pub preview_text: Option<String>,
}

/// Complete report produced by `run_pipeline`.
#[derive(Debug, Clone)]
pub struct PipelineRunReport {
    pub pipeline_id: String,
    pub title: String,
    pub domain: String,
    pub dry_run: bool,
    pub all_ok: bool,
    pub steps_total: usize,
    pub steps_ok: usize,
    pub steps_warn: usize,
    pub steps_error: usize,
    pub mutated_kb: bool,
    pub recommended_matrix_row_class: Option<String>,
    pub recommended_matrix_col_class: Option<String>,
    pub steps: Vec<PipelineStepResult>,
    pub macro_output: Option<String>,
    pub compiled_markdown: String,
    pub compiled_html: String,
    pub report_sha256: String,
}

fn param_str<'a>(p: &'a BTreeMap<String, JsonValue>, key: &str) -> Option<&'a str> {
    p.get(key)
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn param_bool(p: &BTreeMap<String, JsonValue>, key: &str, default: bool) -> bool {
    p.get(key).and_then(JsonValue::as_bool).unwrap_or(default)
}

fn json_value_to_json(v: &JsonValue) -> String {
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
            let items: Vec<String> = arr.iter().map(json_value_to_json).collect();
            format!("[{}]", items.join(","))
        }
        JsonValue::Object(map) => {
            let entries: Vec<String> = map
                .iter()
                .map(|(k, val)| format!("{}:{}", json_str(k), json_value_to_json(val)))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
    }
}

impl PipelineSpec {
    pub fn to_json(&self) -> String {
        let tags: Vec<String> = self.tags.iter().map(|t| json_str(t)).collect();
        let files: Vec<String> = self
            .files
            .iter()
            .map(|f| {
                format!(
                    "{{\"path\":{},\"language\":{},\"content\":{}}}",
                    json_str(&f.path),
                    json_str(f.language.as_str()),
                    json_str(&f.content)
                )
            })
            .collect();
        let steps: Vec<String> = self
            .steps
            .iter()
            .map(|s| {
                let ps: Vec<String> = s
                    .params
                    .iter()
                    .map(|(k, v)| format!("{}:{}", json_str(k), json_value_to_json(v)))
                    .collect();
                format!(
                    "{{\"id\":{},\"stage_label\":{},\"title\":{},\"op\":{},\"params\":{{{}}}}}",
                    json_str(&s.id),
                    json_str(&s.stage_label),
                    json_str(&s.title),
                    json_str(&s.op),
                    ps.join(",")
                )
            })
            .collect();
        format!(
            "{{\"format\":\"abrial-pipeline-v1\",\"pipeline_id\":{},\"title\":{},\"description\":{},\"domain\":{},\"tags\":[{}],\"files\":[{}],\"steps\":[{}]}}",
            json_str(&self.pipeline_id),
            json_str(&self.title),
            json_str(&self.description),
            json_str(&self.domain),
            tags.join(","),
            files.join(","),
            steps.join(",")
        )
    }

    pub fn parse_json(v: &JsonValue) -> Result<Self, String> {
        if let Some(fmt) = v.get("format").and_then(JsonValue::as_str) {
            if fmt != "abrial-pipeline-v1" {
                return Err(format!(
                    "Unsupported pipeline format '{fmt}' (expected 'abrial-pipeline-v1')"
                ));
            }
        }
        let pipeline_id = v
            .get("pipeline_id")
            .or_else(|| v.get("id"))
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("custom-pipeline")
            .to_string();
        let title = v
            .get("title")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&pipeline_id)
            .to_string();
        let description = v
            .get("description")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let domain = v
            .get("domain")
            .and_then(JsonValue::as_str)
            .unwrap_or("custom")
            .to_string();
        let tags: Vec<String> = v
            .get("tags")
            .and_then(JsonValue::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(JsonValue::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        let files = if let Some(fv) = v.get("files") {
            if fv.as_array().is_some_and(|a| !a.is_empty()) {
                parse_code_files_json(fv)?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        let raw_steps = v
            .get("steps")
            .and_then(JsonValue::as_array)
            .ok_or_else(|| "Pipeline missing 'steps' array".to_string())?;
        if raw_steps.is_empty() {
            return Err("Pipeline 'steps' array cannot be empty".to_string());
        }
        let mut steps = Vec::with_capacity(raw_steps.len());
        for (i, st) in raw_steps.iter().enumerate() {
            let op = st
                .get("op")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("steps[{i}] missing 'op'"))?
                .to_string();
            let id = st
                .get("id")
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("step-{}", i + 1));
            let stage_label = st
                .get("stage_label")
                .or_else(|| st.get("stage"))
                .and_then(JsonValue::as_str)
                .unwrap_or("Stage")
                .to_string();
            let step_title = st
                .get("title")
                .and_then(JsonValue::as_str)
                .unwrap_or(&op)
                .to_string();
            let mut params = BTreeMap::new();
            if let Some(JsonValue::Object(map)) = st.get("params") {
                for (k, val) in map {
                    params.insert(k.clone(), val.clone());
                }
            } else if let JsonValue::Object(map) = st {
                // Allow flat step objects (`{"op":"code_grep_scope","pattern":"..."}`)
                for (k, val) in map {
                    if !matches!(k.as_str(), "id" | "stage" | "stage_label" | "title" | "op") {
                        params.insert(k.clone(), val.clone());
                    }
                }
            }
            steps.push(PipelineStep {
                id,
                stage_label,
                title: step_title,
                op,
                params,
            });
        }

        Ok(Self {
            pipeline_id,
            title,
            description,
            domain,
            tags,
            files,
            steps,
        })
    }
}

/// Executes a declarative `PipelineSpec` end-to-end against `net` (or on an isolated clone when `dry_run == true`).
pub fn run_pipeline(
    net: &mut Network,
    spec: &PipelineSpec,
    dry_run: bool,
    now_ts: u64,
) -> PipelineRunReport {
    let mut clone_net;
    let target: &mut Network = if dry_run {
        clone_net = net.clone();
        &mut clone_net
    } else {
        net
    };

    let mut working_files = spec.files.clone();
    let mut results: Vec<PipelineStepResult> = Vec::with_capacity(spec.steps.len());
    let mut any_mutated = false;
    let mut macro_output: Option<String> = None;
    let mut rec_row: Option<String> = None;
    let mut rec_col: Option<String> = None;

    for step in &spec.steps {
        let res = execute_step(
            target,
            step,
            &mut working_files,
            &results,
            now_ts,
            &mut rec_row,
            &mut rec_col,
        );
        if res.mutated_kb {
            any_mutated = true;
        }
        if step.op == "eval_abris_macro" && res.status != "error" {
            macro_output = res.preview_text.clone();
        }
        results.push(res);
    }

    let steps_ok = results.iter().filter(|r| r.status == "ok").count();
    let steps_warn = results.iter().filter(|r| r.status == "warn").count();
    let steps_error = results.iter().filter(|r| r.status == "error").count();
    let all_ok = steps_error == 0;

    let (compiled_markdown, compiled_html) =
        compile_pipeline_document(spec, dry_run, &results, macro_output.as_deref());
    let report_sha256 = sha256_hex(compiled_markdown.as_bytes());

    PipelineRunReport {
        pipeline_id: spec.pipeline_id.clone(),
        title: spec.title.clone(),
        domain: spec.domain.clone(),
        dry_run,
        all_ok,
        steps_total: results.len(),
        steps_ok,
        steps_warn,
        steps_error,
        mutated_kb: !dry_run && any_mutated,
        recommended_matrix_row_class: rec_row,
        recommended_matrix_col_class: rec_col,
        steps: results,
        macro_output,
        compiled_markdown,
        compiled_html,
        report_sha256,
    }
}

fn execute_step(
    net: &mut Network,
    step: &PipelineStep,
    working_files: &mut [CodeFileInput],
    prior_results: &[PipelineStepResult],
    now_ts: u64,
    rec_row: &mut Option<String>,
    rec_col: &mut Option<String>,
) -> PipelineStepResult {
    let mut metrics = BTreeMap::new();
    match step.op.as_str() {
        "code_grep_scope" => {
            let pattern = param_str(&step.params, "pattern").unwrap_or("@GetMapping|@PostMapping");
            let ignore_case = param_bool(&step.params, "ignore_case", false);
            let exclude_comments = param_bool(&step.params, "exclude_comments", false);
            match code_grep_scope(working_files, pattern, ignore_case, exclude_comments) {
                Ok(rep) => {
                    metrics.insert(
                        "files_matched".into(),
                        format!("{}/{}", rep.files_matched, rep.files_scanned),
                    );
                    metrics.insert("hit_lines".into(), rep.total_hit_lines.to_string());
                    metrics.insert(
                        "comment_fp_hits".into(),
                        rep.false_positive_comment_hits.to_string(),
                    );
                    let preview = rep
                        .matches
                        .iter()
                        .map(|m| {
                            format!(
                                "--- {} ({}) ---\n{}",
                                m.path,
                                m.language.as_str(),
                                m.rendered_context
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let summary = format!(
                        "Scope-Grep '{}': найдено в {}/{} файлах, {} строк (из них {} попаданий в комментарии/строки).",
                        rep.pattern,
                        rep.files_matched,
                        rep.files_scanned,
                        rep.total_hit_lines,
                        rep.false_positive_comment_hits
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: "ok".to_string(),
                        summary,
                        mutated_kb: false,
                        metrics,
                        output_json: code_grep_scope_report_to_json(&rep),
                        preview_text: Some(preview),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "code_structural_match" => {
            let opts = StructuralMatchOptions {
                custom_pattern: param_str(&step.params, "custom_pattern").map(String::from),
                inside_scope: param_str(&step.params, "inside_scope").map(String::from),
                service_name: param_str(&step.params, "service_name").map(String::from),
            };
            match code_structural_match(working_files, &opts) {
                Ok(rep) => {
                    metrics.insert("stage1_raw".into(), rep.stage1_raw_candidates.to_string());
                    metrics.insert(
                        "stage2_confirmed".into(),
                        rep.stage2_confirmed_matches.to_string(),
                    );
                    metrics.insert(
                        "rejected_fp".into(),
                        format!(
                            "{} ({}%)",
                            rep.rejected_false_positives, rep.false_positive_reduction_pct
                        ),
                    );
                    metrics.insert(
                        "macro_warnings".into(),
                        rep.macro_or_dynamic_warnings.len().to_string(),
                    );
                    let mut lines = Vec::new();
                    for m in &rep.matches {
                        let caps: Vec<String> = m
                            .captures
                            .iter()
                            .map(|(k, v)| format!("${k}={v}"))
                            .collect();
                        lines.push(format!(
                            "[{}] {}:L{} ({}) -> {}",
                            m.rule_id,
                            m.file,
                            m.line,
                            m.enclosing_scope,
                            caps.join(", ")
                        ));
                    }
                    for w in &rep.macro_or_dynamic_warnings {
                        lines.push(format!("WARN: {w}"));
                    }
                    let status = if rep.macro_or_dynamic_warnings.is_empty() {
                        "ok"
                    } else {
                        "warn"
                    };
                    let summary = format!(
                        "Structural Capture: сырых={} → подтверждено={} (отброшено {} FP, {}%), предупреждений о циклах/макросах: {}.",
                        rep.stage1_raw_candidates,
                        rep.stage2_confirmed_matches,
                        rep.rejected_false_positives,
                        rep.false_positive_reduction_pct,
                        rep.macro_or_dynamic_warnings.len()
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: status.to_string(),
                        summary,
                        mutated_kb: false,
                        metrics,
                        output_json: structural_scan_report_to_json(&rep),
                        preview_text: Some(lines.join("\n")),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "ingest_code" => {
            // Optional simulated source edit (`simulate_file`, `simulate_find`, `simulate_replace`)
            if let (Some(f_name), Some(find_s), Some(rep_s)) = (
                param_str(&step.params, "simulate_file"),
                param_str(&step.params, "simulate_find"),
                param_str(&step.params, "simulate_replace"),
            ) {
                for wf in working_files.iter_mut() {
                    if wf.path == f_name {
                        wf.content = wf.content.replace(find_s, rep_s);
                    }
                }
            }
            let mode = param_str(&step.params, "mode")
                .and_then(IngestMode::parse)
                .unwrap_or(IngestMode::AssertDirect);
            let version = param_str(&step.params, "version")
                .unwrap_or("v1")
                .to_string();
            let actor_id = param_str(&step.params, "actor_id")
                .unwrap_or("pipeline_runner")
                .to_string();
            let req = CodeScanIngestRequest {
                files: working_files.to_vec(),
                service_name: param_str(&step.params, "service_name").map(String::from),
                version,
                mode,
                actor_id,
                check_anchor_impact: param_bool(&step.params, "check_anchor_impact", true),
                custom_pattern: param_str(&step.params, "custom_pattern").map(String::from),
                inside_scope: param_str(&step.params, "inside_scope").map(String::from),
                timestamp: now_ts,
            };
            match net.ingest_code_scan(&req) {
                Ok(rep) => {
                    metrics.insert("mode".into(), rep.mode.as_str().to_string());
                    metrics.insert(
                        "asserted_facts".into(),
                        rep.asserted_facts_count.to_string(),
                    );
                    metrics.insert(
                        "planted_l2".into(),
                        rep.planted_l2_cell_ids.len().to_string(),
                    );
                    metrics.insert(
                        "drifted_anchors".into(),
                        rep.changed_anchors.len().to_string(),
                    );
                    let drift_preview = if rep.changed_anchors.is_empty() {
                        None
                    } else {
                        Some(
                            rep.changed_anchors
                                .iter()
                                .map(|ca| {
                                    format!(
                                        "DRIFT {}#{}: {} -> {} (stale: {})",
                                        ca.file,
                                        ca.anchor,
                                        ca.old_hash,
                                        ca.new_hash,
                                        ca.marked_stale_count
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    };
                    let status = if rep.changed_anchors.is_empty() {
                        "ok"
                    } else {
                        "warn"
                    };
                    let summary = format!(
                        "Ингест кода ({}, {}): фактов={}, L2 Drafts={}, дрейф якорей={}.",
                        rep.version,
                        rep.mode.as_str(),
                        rep.asserted_facts_count,
                        rep.planted_l2_cell_ids.len(),
                        rep.changed_anchors.len()
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: status.to_string(),
                        summary,
                        mutated_kb: true,
                        metrics,
                        output_json: code_scan_ingest_report_to_json(&rep),
                        preview_text: drift_preview,
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "ingest_document" => {
            let filename = param_str(&step.params, "filename")
                .or_else(|| working_files.first().map(|f| f.path.as_str()))
                .unwrap_or("document.md")
                .to_string();
            if let (Some(find_s), Some(rep_s)) = (
                param_str(&step.params, "simulate_find"),
                param_str(&step.params, "simulate_replace"),
            ) {
                for wf in working_files.iter_mut() {
                    if wf.path == filename {
                        wf.content = wf.content.replace(find_s, rep_s);
                    }
                }
            }
            let content = param_str(&step.params, "content")
                .map(String::from)
                .or_else(|| {
                    working_files
                        .iter()
                        .find(|f| f.path == filename)
                        .map(|f| f.content.clone())
                })
                .unwrap_or_default();
            let format = param_str(&step.params, "format")
                .and_then(DocumentFormat::parse)
                .unwrap_or(DocumentFormat::Auto);
            let mode = param_str(&step.params, "mode")
                .and_then(IngestMode::parse)
                .unwrap_or(IngestMode::DraftL2);
            let version = param_str(&step.params, "version")
                .unwrap_or("v1")
                .to_string();
            let req = DocumentIngestRequest {
                filename: filename.clone(),
                format,
                content,
                version,
                mode,
                actor_id: param_str(&step.params, "actor_id")
                    .unwrap_or("pipeline_doc_ingestor")
                    .to_string(),
                check_anchor_impact: param_bool(&step.params, "check_anchor_impact", true),
                timestamp: now_ts,
                max_candidates: 40,
            };
            match net.ingest_document(&req) {
                Ok(rep) => {
                    metrics.insert("sections".into(), rep.sections.len().to_string());
                    metrics.insert("candidates".into(), rep.candidates.len().to_string());
                    metrics.insert(
                        "planted_l2".into(),
                        rep.planted_l2_cell_ids.len().to_string(),
                    );
                    metrics.insert(
                        "asserted_facts".into(),
                        rep.asserted_facts_count.to_string(),
                    );
                    metrics.insert(
                        "drifted_anchors".into(),
                        format!(
                            "{} (stale: {})",
                            rep.changed_anchors.len(),
                            rep.total_marked_stale
                        ),
                    );
                    let preview = if rep.changed_anchors.is_empty() {
                        Some(
                            rep.sections
                                .iter()
                                .map(|s| {
                                    format!(
                                        "#{} [{}] mentions: {}",
                                        s.anchor,
                                        s.content_hash,
                                        s.mentions.join(", ")
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    } else {
                        Some(
                            rep.changed_anchors
                                .iter()
                                .map(|ca| {
                                    format!(
                                        "DRIFT {}#{}: {} -> {} (marked_stale={})",
                                        ca.file,
                                        ca.anchor,
                                        ca.old_hash,
                                        ca.new_hash,
                                        ca.marked_stale_count
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    };
                    let status = if rep.changed_anchors.is_empty() {
                        "ok"
                    } else {
                        "warn"
                    };
                    let summary = format!(
                        "Ингест документа '{}' ({}, {}): секций={}, кандидатов={}, L2={}, фактов={}, дрейф={}.",
                        rep.filename,
                        rep.version,
                        rep.mode.as_str(),
                        rep.sections.len(),
                        rep.candidates.len(),
                        rep.planted_l2_cell_ids.len(),
                        rep.asserted_facts_count,
                        rep.changed_anchors.len()
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: status.to_string(),
                        summary,
                        mutated_kb: true,
                        metrics,
                        output_json: document_ingest_report_to_json(&rep),
                        preview_text: preview,
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "install_cartridge" => {
            let Some(cid) = param_str(&step.params, "cartridge_id") else {
                return step_error(step, "Missing params.cartridge_id");
            };
            let Some(pack) = builtin_cartridge_catalog()
                .into_iter()
                .find(|p| p.cartridge_id == cid)
            else {
                return step_error(step, &format!("Built-in cartridge '{cid}' not found"));
            };
            match net.install_cartridge_pack(&pack, true) {
                Ok(rep) => {
                    metrics.insert("cartridge".into(), rep.cartridge_id.clone());
                    metrics.insert("ed25519".into(), rep.ed25519_verified.to_string());
                    metrics.insert("facts_loaded".into(), rep.facts_loaded.to_string());
                    metrics.insert(
                        "tests".into(),
                        format!("{}/{}", rep.tests.passed, rep.tests.total),
                    );
                    let status = if rep.tests.failed == 0 { "ok" } else { "warn" };
                    let summary = format!(
                        "Установлен подписанный картридж '{}' v{}: фактов={}, :TEST {}/{} PASS.",
                        rep.cartridge_id,
                        rep.version,
                        rep.facts_loaded,
                        rep.tests.passed,
                        rep.tests.total
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: status.to_string(),
                        summary,
                        mutated_kb: true,
                        metrics,
                        output_json: cartridge_install_report_to_json(&rep),
                        preview_text: None,
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "matrix_project_verify" => {
            let row_class = param_str(&step.params, "row_class").unwrap_or("CodeService");
            let col_class = param_str(&step.params, "col_class").unwrap_or("CodeKafkaTopic");
            let include_derived = param_bool(&step.params, "include_derived", true);
            *rec_row = Some(row_class.to_string());
            *rec_col = Some(col_class.to_string());
            let filter = MatrixGraphFilter {
                row_class: row_class.to_string(),
                col_class: col_class.to_string(),
                include_derived,
                ..MatrixGraphFilter::default()
            };
            match net.project_matrix_graph(&filter) {
                Ok(proj) => {
                    let ver = net.verify_matrix_graph(&proj);
                    metrics.insert("axes".into(), format!("{row_class} x {col_class}"));
                    metrics.insert(
                        "direct_edges".into(),
                        proj.denominator.direct_count.to_string(),
                    );
                    metrics.insert(
                        "derived_edges".into(),
                        proj.denominator.derived_count.to_string(),
                    );
                    metrics.insert(
                        "denominator".into(),
                        proj.denominator.coverage_summary.clone(),
                    );
                    metrics.insert("verify_all_ok".into(), ver.all_ok.to_string());
                    let summary = format!(
                        "Матрица ({row_class} × {col_class}): {} прямых, {} производных рёбер; знаменатель: «{}»; обратимость & 5 инвариантов: {}.",
                        proj.denominator.direct_count,
                        proj.denominator.derived_count,
                        proj.denominator.coverage_summary,
                        if ver.all_ok { "ALL OK" } else { "WARNINGS" }
                    );
                    let preview = format!(
                        "Rows ({}): {}\nCols ({}): {}\nCoverage: {}\nReversible: {} | UniqueAnchors: {} | PathCompatible: {} | IndepReview: {}",
                        proj.rows.len(),
                        proj.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>().join(", "),
                        proj.cols.len(),
                        proj.cols.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(", "),
                        proj.denominator.coverage_summary,
                        ver.reversible_ok,
                        ver.unique_anchors_ok,
                        ver.paths_compatible_ok,
                        ver.independent_review_ok
                    );
                    let combined_json = format!(
                        "{{\"projection\":{},\"verify\":{}}}",
                        matrix_graph_projection_to_json(&proj),
                        matrix_verify_report_to_json(&ver)
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: if ver.all_ok { "ok" } else { "warn" }.to_string(),
                        summary,
                        mutated_kb: false,
                        metrics,
                        output_json: combined_json,
                        preview_text: Some(preview),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "graph_query_trace" => {
            let Some(expr) = param_str(&step.params, "expr") else {
                return step_error(step, "Missing params.expr");
            };
            let opts = QueryOptions {
                allow_open_scan: param_bool(&step.params, "open_scan", true),
                record_trace: true,
                ..QueryOptions::default()
            };
            match net.query_str(expr, opts) {
                Ok(qr) => {
                    metrics.insert("expr".into(), expr.to_string());
                    metrics.insert("rows".into(), qr.rows.len().to_string());
                    let rows_text: Vec<String> = qr
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(i, row)| {
                            let pairs: Vec<String> = row
                                .bindings
                                .iter()
                                .map(|(k, v)| format!("{k}={v}"))
                                .collect();
                            format!("  #{}: {}", i + 1, pairs.join(" -> "))
                        })
                        .collect();
                    let summary = format!(
                        "Граф / VIRT-запрос `{expr}`: найдено {} сквозных цепочек(ки).",
                        qr.rows.len()
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: if qr.rows.is_empty() { "warn" } else { "ok" }.to_string(),
                        summary,
                        mutated_kb: false,
                        metrics,
                        output_json: query_result_to_json(&qr),
                        preview_text: Some(if rows_text.is_empty() {
                            "(0 строк)".to_string()
                        } else {
                            rows_text.join("\n")
                        }),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "anchor_impact_drift" => {
            let Some(file) = param_str(&step.params, "file") else {
                return step_error(step, "Missing params.file");
            };
            let row_class = param_str(&step.params, "row_class").unwrap_or("SpecComponent");
            let col_class = param_str(&step.params, "col_class").unwrap_or("SpecComponent");
            let anchor = param_str(&step.params, "anchor");
            let new_hash = param_str(&step.params, "new_hash");
            let mark_stale = param_bool(&step.params, "mark_stale", true);
            let filter = MatrixGraphFilter {
                row_class: row_class.to_string(),
                col_class: col_class.to_string(),
                include_derived: true,
                ..MatrixGraphFilter::default()
            };
            match net.analyze_anchor_impact(&filter, file, anchor, new_hash, mark_stale) {
                Ok(imp) => {
                    metrics.insert("file".into(), file.to_string());
                    metrics.insert(
                        "affected_direct".into(),
                        imp.affected_direct_ids.len().to_string(),
                    );
                    metrics.insert(
                        "affected_derived".into(),
                        imp.affected_derived_ids.len().to_string(),
                    );
                    metrics.insert("marked_stale".into(), imp.marked_stale_count.to_string());
                    let summary = format!(
                        "Anchor Impact для '{file}': затронуто {} прямых и {} составных рёбер, помечено stale={}.",
                        imp.affected_direct_ids.len(),
                        imp.affected_derived_ids.len(),
                        imp.marked_stale_count
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: if imp.marked_stale_count > 0 {
                            "warn"
                        } else {
                            "ok"
                        }
                        .to_string(),
                        summary,
                        mutated_kb: mark_stale && imp.marked_stale_count > 0,
                        metrics,
                        output_json: anchor_impact_report_to_json(&imp),
                        preview_text: Some(format!(
                            "Direct affected: {}\nDerived affected: {}\nMarked stale: {}",
                            imp.affected_direct_ids.join(", "),
                            imp.affected_derived_ids.join(", "),
                            imp.marked_stale_count
                        )),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "formal_axiom_audit" => {
            let expr = param_str(&step.params, "expr");
            let open_scan = param_bool(&step.params, "open_scan", true);
            let include_lean4 = param_bool(&step.params, "include_lean4", false);
            match net.audit_axiom_footprint(expr, open_scan) {
                Ok(rep) => {
                    metrics.insert("kernel_status".into(), rep.kernel_status.clone());
                    metrics.insert(
                        "faithfulness_status".into(),
                        rep.source_faithfulness_status.clone(),
                    );
                    metrics.insert("proven_facts".into(), rep.proven_facts_count.to_string());
                    metrics.insert(
                        "megatheorem_axioms".into(),
                        rep.megatheorem_axioms_count.to_string(),
                    );
                    metrics.insert(
                        "unverified_leaves".into(),
                        rep.unverified_leaves_count.to_string(),
                    );
                    metrics.insert("discrepancies".into(), rep.discrepancy_count.to_string());

                    let audit_json = formal_audit_report_to_json(&rep);
                    let mut preview_lines = vec![
                        format!("Axis 1 (Kernel):       {}", rep.kernel_status),
                        format!("Axis 2 (Faithfulness): {}", rep.source_faithfulness_status),
                        format!(
                            "Tests: {}/{} | Proven: {} | @[megatheorem]: {} | Unverified: {} | Stale: {} | Discrepancies: {}",
                            rep.tests_passed,
                            rep.tests_total,
                            rep.proven_facts_count,
                            rep.megatheorem_axioms_count,
                            rep.unverified_leaves_count,
                            rep.stale_leaves_count,
                            rep.discrepancy_count
                        ),
                    ];
                    for ax in &rep.axioms {
                        preview_lines.push(format!(
                            "  AXIOM [{}] {} :: {}",
                            ax.foundation_kind.as_str(),
                            ax.lean_axiom_name,
                            ax.fact_display
                        ));
                    }
                    for d in &rep.discrepancies {
                        preview_lines.push(format!(
                            "  DISCREPANCY [{}] {} ({}#{}) by {}: {}",
                            d.verdict.as_str(),
                            d.claim_id,
                            d.source_file,
                            d.source_anchor,
                            d.auditor_id,
                            d.note
                        ));
                    }

                    let out_json = if include_lean4 {
                        match net.export_lean4_bundle("pipeline_formal_kb", 0, None, None) {
                            Ok(b) => {
                                metrics.insert("lean4_no_sorry".into(), b.no_sorry.to_string());
                                metrics
                                    .insert("lean4_sha256".into(), b.lean_sha256[..12].to_string());
                                preview_lines.push(format!(
                                    "  LEAN 4 EXPORT: module={} (no_sorry={}, classes={}, links={}, facts={}, axioms={})",
                                    b.module_name,
                                    b.no_sorry,
                                    b.classes_exported,
                                    b.links_exported,
                                    b.facts_exported,
                                    b.megatheorem_axioms_count
                                ));
                                format!(
                                    "{{\"audit\":{},\"lean4\":{}}}",
                                    audit_json,
                                    lean4_export_bundle_to_json(&b)
                                )
                            }
                            Err(e) => return step_error(step, &e.to_string()),
                        }
                    } else {
                        audit_json
                    };

                    let status = if !rep.kernel_valid {
                        "error"
                    } else if rep.megatheorem_axioms_count > 0
                        || rep.unverified_leaves_count > 0
                        || rep.stale_leaves_count > 0
                        || rep.discrepancy_count > 0
                    {
                        "warn"
                    } else {
                        "ok"
                    };
                    let summary = format!(
                        "Формальный аудит (2 оси): {} | проверено={}, @[megatheorem]={}, неподтвержд.={}, расхождений перевода={}.",
                        rep.overall_verdict,
                        rep.proven_facts_count,
                        rep.megatheorem_axioms_count,
                        rep.unverified_leaves_count,
                        rep.discrepancy_count
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: status.to_string(),
                        summary,
                        mutated_kb: false,
                        metrics,
                        output_json: out_json,
                        preview_text: Some(preview_lines.join("\n")),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        "eval_abris_macro" => {
            let raw_tpl = param_str(&step.params, "template").unwrap_or(
                "<#MACRO PipelineSummary>Active classes: <#FORCLASSES><#NAME><#BREAK>, <#/><#/><#PipelineSummary>",
            );
            let macro_name = param_str(&step.params, "macro_name");
            let save_to_db = param_bool(&step.params, "save_to_db", false);
            let mut mutated = false;
            if save_to_db {
                if let Some(mname) = macro_name {
                    if upsert_db_macro(net, mname, raw_tpl).is_ok() {
                        mutated = true;
                    }
                }
            }
            // Substitute pipeline-level summary placeholder if requested in the macro template
            let stage_lines: String = prior_results
                .iter()
                .map(|r| format!("- [{}] {}: {}", r.stage_label, r.title, r.summary))
                .collect::<Vec<_>>()
                .join("\n");
            let hydrated_tpl = raw_tpl.replace("{{STAGE_SUMMARIES}}", &stage_lines);

            match eval_template(net, &hydrated_tpl, MacroOptions::default()) {
                Ok(out) => {
                    metrics.insert("macro_steps".into(), out.steps.to_string());
                    metrics.insert("output_bytes".into(), out.output.len().to_string());
                    if let Some(mname) = macro_name {
                        metrics.insert("macro_name".into(), mname.to_string());
                    }
                    let summary =
                        format!(
                        "Abris-макрос выполнен за {} шагов → сгенерировано {} байт документа{}.",
                        out.steps,
                        out.output.len(),
                        if mutated { " (сохранён в БД макросов)" } else { "" }
                    );
                    PipelineStepResult {
                        id: step.id.clone(),
                        stage_label: step.stage_label.clone(),
                        title: step.title.clone(),
                        op: step.op.clone(),
                        status: "ok".to_string(),
                        summary,
                        mutated_kb: mutated,
                        metrics,
                        output_json: format!(
                            "{{\"steps\":{},\"output\":{}}}",
                            out.steps,
                            json_str(&out.output)
                        ),
                        preview_text: Some(out.output),
                    }
                }
                Err(e) => step_error(step, &e.to_string()),
            }
        }

        other => step_error(step, &format!("Unsupported pipeline step op '{other}'")),
    }
}

fn step_error(step: &PipelineStep, msg: &str) -> PipelineStepResult {
    PipelineStepResult {
        id: step.id.clone(),
        stage_label: step.stage_label.clone(),
        title: step.title.clone(),
        op: step.op.clone(),
        status: "error".to_string(),
        summary: format!("Ошибка: {msg}"),
        mutated_kb: false,
        metrics: BTreeMap::new(),
        output_json: format!("{{\"error\":{}}}", json_str(msg)),
        preview_text: Some(msg.to_string()),
    }
}

fn compile_pipeline_document(
    spec: &PipelineSpec,
    dry_run: bool,
    results: &[PipelineStepResult],
    macro_output: Option<&str>,
) -> (String, String) {
    let mut md = String::new();
    md.push_str(&format!("# {}\n\n", spec.title));
    md.push_str(&format!(
        "- **Pipeline ID:** `{}` | **Домен:** `{}` | **Режим:** `{}`\n\n",
        spec.pipeline_id,
        spec.domain,
        if dry_run {
            "dry-run (изолированный клон)"
        } else {
            "apply (записано в KB)"
        }
    ));
    if !spec.description.is_empty() {
        md.push_str(&format!("{}\n\n", spec.description));
    }

    md.push_str("## Ход выполнения конвейера\n\n");
    md.push_str("| # | Стадия | Операция | Статус | Итог |\n|---|---|---|---|---|\n");
    for (i, r) in results.iter().enumerate() {
        md.push_str(&format!(
            "| {} | **{}** — {} | `{}` | `{}` | {} |\n",
            i + 1,
            r.stage_label,
            r.title,
            r.op,
            r.status.to_uppercase(),
            r.summary.replace('|', "\\|")
        ));
    }
    md.push('\n');

    for r in results {
        md.push_str(&format!(
            "### [{}] {}\n\n{}\n\n",
            r.stage_label, r.title, r.summary
        ));
        if let Some(ref preview) = r.preview_text {
            if r.op != "eval_abris_macro" && !preview.trim().is_empty() {
                md.push_str("```text\n");
                md.push_str(preview.trim_end());
                md.push_str("\n```\n\n");
            }
        }
    }

    if let Some(mac) = macro_output {
        md.push_str("## Итоговый блок, сгенерированный Abris-макросом\n\n");
        md.push_str(mac.trim());
        md.push('\n');
    }

    // Zero-CDN standalone HTML5 document
    let mut rows_html = String::new();
    for (i, r) in results.iter().enumerate() {
        let color = match r.status.as_str() {
            "ok" => "#16a34a",
            "warn" => "#d97706",
            _ => "#dc2626",
        };
        rows_html.push_str(&format!(
            "<tr><td>{}</td><td><b>{}</b> — {}</td><td><code>{}</code></td><td><span style=\"background:{color};color:#fff;padding:2px 8px;border-radius:4px;font-size:.8rem\">{}</span></td><td>{}</td></tr>",
            i + 1,
            html_escape(&r.stage_label),
            html_escape(&r.title),
            html_escape(&r.op),
            html_escape(&r.status.to_uppercase()),
            html_escape(&r.summary)
        ));
    }
    let macro_html = macro_output
        .map(|m| {
            format!(
                "<section class=\"card\"><h2>Сгенерированный отчёт (Abris 1 Macro)</h2><pre>{}</pre></section>",
                html_escape(m)
            )
        })
        .unwrap_or_default();

    let html = format!(
        r#"<!doctype html>
<html lang="ru">
<head>
<meta charset="utf-8" />
<title>{title} — Abrial Pipeline Report</title>
<style>
body{{font-family:system-ui,-apple-system,sans-serif;background:#0f172a;color:#e2e8f0;margin:0;padding:24px;line-height:1.5}}
.wrap{{max-width:1040px;margin:0 auto}}
.card{{background:#1e293b;border:1px solid #334155;border-radius:10px;padding:16px 20px;margin-bottom:16px}}
table{{width:100%;border-collapse:collapse;font-size:.9rem}}
th,td{{border:1px solid #334155;padding:8px 10px;text-align:left;vertical-align:top}}
th{{background:#0f172a;color:#94a3b8}}
pre{{background:#020617;color:#cbd5e1;padding:12px;border-radius:6px;overflow-x:auto;font-size:.84rem}}
code{{color:#38bdf8}}
</style>
</head>
<body>
<div class="wrap">
  <div class="card">
    <h1>{title}</h1>
    <p>Pipeline ID: <code>{pid}</code> &middot; Домен: <code>{dom}</code> &middot; Режим: <code>{mode}</code></p>
    <p>{desc}</p>
  </div>
  <div class="card">
    <h2>Стадии конвейера</h2>
    <table><thead><tr><th>#</th><th>Стадия</th><th>Операция</th><th>Статус</th><th>Результат</th></tr></thead><tbody>{rows_html}</tbody></table>
  </div>
  {macro_html}
</div>
</body>
</html>"#,
        title = html_escape(&spec.title),
        pid = html_escape(&spec.pipeline_id),
        dom = html_escape(&spec.domain),
        mode = if dry_run { "dry-run" } else { "apply" },
        desc = html_escape(&spec.description),
        rows_html = rows_html,
        macro_html = macro_html
    );

    (md, html)
}

pub fn pipeline_run_report_to_json(r: &PipelineRunReport) -> String {
    let steps_json: Vec<String> = r
        .steps
        .iter()
        .map(|s| {
            let m_pairs: Vec<String> = s
                .metrics
                .iter()
                .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
                .collect();
            format!(
                "{{\"id\":{},\"stage_label\":{},\"title\":{},\"op\":{},\"status\":{},\"summary\":{},\"mutated_kb\":{},\"metrics\":{{{}}},\"output\":{},\"preview_text\":{}}}",
                json_str(&s.id),
                json_str(&s.stage_label),
                json_str(&s.title),
                json_str(&s.op),
                json_str(&s.status),
                json_str(&s.summary),
                s.mutated_kb,
                m_pairs.join(","),
                s.output_json,
                json_opt_str(s.preview_text.as_deref())
            )
        })
        .collect();
    format!(
        "{{\"pipeline_id\":{},\"title\":{},\"domain\":{},\"dry_run\":{},\"all_ok\":{},\"steps_total\":{},\"steps_ok\":{},\"steps_warn\":{},\"steps_error\":{},\"mutated_kb\":{},\"recommended_matrix_row_class\":{},\"recommended_matrix_col_class\":{},\"report_sha256\":{},\"macro_output\":{},\"compiled_markdown\":{},\"compiled_html\":{},\"steps\":[{}]}}",
        json_str(&r.pipeline_id),
        json_str(&r.title),
        json_str(&r.domain),
        r.dry_run,
        r.all_ok,
        r.steps_total,
        r.steps_ok,
        r.steps_warn,
        r.steps_error,
        r.mutated_kb,
        json_opt_str(r.recommended_matrix_row_class.as_deref()),
        json_opt_str(r.recommended_matrix_col_class.as_deref()),
        json_str(&r.report_sha256),
        json_opt_str(r.macro_output.as_deref()),
        json_str(&r.compiled_markdown),
        json_str(&r.compiled_html),
        steps_json.join(",")
    )
}

fn jstr(s: &str) -> JsonValue {
    JsonValue::String(s.to_string())
}

fn jbool(b: bool) -> JsonValue {
    JsonValue::Bool(b)
}

fn step_def(
    id: &str,
    stage_label: &str,
    title: &str,
    op: &str,
    pairs: Vec<(&str, JsonValue)>,
) -> PipelineStep {
    let mut params = BTreeMap::new();
    for (k, v) in pairs {
        params.insert(k.to_string(), v);
    }
    PipelineStep {
        id: id.to_string(),
        stage_label: stage_label.to_string(),
        title: title.to_string(),
        op: op.to_string(),
        params,
    }
}

/// Returns the 3 built-in executable 4-stage demo pipeline scenarios.
pub fn builtin_pipeline_presets() -> Vec<PipelineSpec> {
    // 1. E-com 4-Stage Polyglot REST -> Kafka Pipeline (grep-ast -> ast-grep -> Matrix -> Graph+Drift -> Abris Macro)
    let ecom = PipelineSpec {
        pipeline_id: "ecom-4stage-rest-kafka".to_string(),
        title: "E-com REST → Kafka: 4-стадийный конвейер (grep-ast → ast-grep → Матрица ↔ Граф + Drift)".to_string(),
        description: "Полный сквозной сценарий: поиск по Kotlin+Go с ложными Javadoc/комментариями → структурный захват $PATH/$TOPIC и предупреждение о динамическом цикле → обратимая Матрица с честным знаменателем → VIRT-трассировка CodeEventFlow + имитация правки v2 (Anchor Drift) → сборка отчёта Abris-макросом.".to_string(),
        domain: "code_reverse_engineering".to_string(),
        tags: vec!["4-stage".into(), "grep-ast".into(), "ast-grep".into(), "matrix-graph".into(), "macro".into()],
        files: vec![
            CodeFileInput {
                path: "OrdersController.kt".to_string(),
                language: CodeLanguage::Kotlin,
                content: r#"package com.ecom.orders
import org.springframework.web.bind.annotation.*
/**
 * Legacy docs: do NOT match @GetMapping("/fake-javadoc")
 * Also ignore kafkaTemplate.send("fake.topic", payload)
 */
@RestController
class OrdersController(private val kafkaTemplate: KafkaTemplate<String, String>) {
    val helpNote = "use @PostMapping(\"/fake-string\") for testing"
    @PostMapping("/api/v1/orders")
    fun createOrder(req: OrderReq): String {
        kafkaTemplate.send("orders.created", req.id)
        return "ok"
    }
}
"#
                .to_string(),
            },
            CodeFileInput {
                path: "billing_worker.go".to_string(),
                language: CodeLanguage::Go,
                content: r#"package billing
import "github.com/gin-gonic/gin"
func RegisterRoutes(router *gin.Engine, cfg Config) {
    // router.GET("/commented-out", FakeHandler)
    router.GET("/api/v1/invoices", HandleListInvoices)
    for _, route := range cfg.Routes {
        router.Handle(route.Method, route.Path, route.Handler)
    }
}
func StartConsumer(consumer Consumer) {
    consumer.Subscribe("orders.created")
}
"#
                .to_string(),
            },
        ],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · grep-ast",
                "Широкий Scope-Grep и диагностика комментариев",
                "code_grep_scope",
                vec![("pattern", jstr("@GetMapping|@PostMapping|router\\.GET|KafkaTemplate|Subscribe"))],
            ),
            step_def(
                "s2",
                "Стадия 2 · ast-grep",
                "Структурный захват $METHOD/$PATH/$TOPIC без ложных срабатываний",
                "code_structural_match",
                vec![("inside_scope", jstr("any"))],
            ),
            step_def(
                "s3a",
                "Стадия 3 · Ингест v1",
                "Загрузка подтверждённых якорей в KB (status=extracted_code)",
                "ingest_code",
                vec![("mode", jstr("assert_direct")), ("version", jstr("v1"))],
            ),
            step_def(
                "s3b",
                "Стадия 3 · Матрица",
                "Проекция Матрицы CodeService × CodeKafkaTopic и 5 инвариантов",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("CodeService")),
                    ("col_class", jstr("CodeKafkaTopic")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s4a",
                "Стадия 4 · Граф (VIRT)",
                "Сквозная трассировка CodeEventFlow (Kotlin Producer → Topic → Go Consumer)",
                "graph_query_trace",
                vec![("expr", jstr("CodeEventFlow(P, T, C)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s4b",
                "Стадия 4 · Drift v2",
                "Имитация правки OrdersController.kt (v2) → дрейф якоря + L2 Draft",
                "ingest_code",
                vec![
                    ("mode", jstr("draft_l2")),
                    ("version", jstr("v2")),
                    ("simulate_file", jstr("OrdersController.kt")),
                    ("simulate_find", jstr("req.id")),
                    ("simulate_replace", jstr("req.orderUuid")),
                ],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Генерация итогового документа-отчёта через движок Abris 1",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("Ecom4StageAuditDoc")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO EcomDoc>=== Abris 1 Macro Report: E-com 4-Stage Pipeline ===\nСервисы в KB: <#FOREACH \"NAME\\ITEMS\" N=\"CodeService\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nТопики Kafka: <#FOREACH \"NAME\\ITEMS\" N=\"CodeKafkaTopic\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nЭндпоинты REST: <#FOREACH \"NAME\\ITEMS\" N=\"CodeEndpoint\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\n\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#EcomDoc>"),
                    ),
                ],
            ),
        ],
    };

    // 2. Spec-Matrix Architecture Pipeline (`matrix-graph-method.ru.md` style)
    let spec_pipe = PipelineSpec {
        pipeline_id: "spec-matrix-4stage-audit".to_string(),
        title: "Spec-Matrix Audit: Картридж → Обратимая Матрица ↔ Граф → Anchor Impact → Abris Macro".to_string(),
        description: "Загружает подписанный картридж tech-spec-audit (ApiGateway → AuthService → PolicyEngine → AuditStore), проверяет 5 инвариантов Матрицы, доказывает транзитивный путь FlowReaches, симулирует правку кода и рендерит паспорт проверки через Abris-макрос.".to_string(),
        domain: "software_architecture".to_string(),
        tags: vec!["spec-matrix".into(), "reversibility".into(), "anchor-impact".into(), "macro".into()],
        files: vec![CodeFileInput {
            path: "gateway.rs".to_string(),
            language: CodeLanguage::Rust,
            content: "// verify_jwt() check\n(\"POST\", [\"api\", \"v1\", \"auth\"]) => verify_jwt(req),\n"
                .to_string(),
        }],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · grep-ast",
                "Scope-Grep по gateway.rs (verify_jwt)",
                "code_grep_scope",
                vec![("pattern", jstr("verify_jwt"))],
            ),
            step_def(
                "s2",
                "Стадия 2 · Картридж",
                "Установка Ed25519-подписанного картриджа tech-spec-audit + :TEST",
                "install_cartridge",
                vec![("cartridge_id", jstr("tech-spec-audit"))],
            ),
            step_def(
                "s3",
                "Стадия 3 · Матрица",
                "Обратимая Матрица SpecComponent × SpecComponent и 5 инвариантов",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("SpecComponent")),
                    ("col_class", jstr("SpecComponent")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s4",
                "Стадия 4 · Граф (VIRT)",
                "Доказательство сквозного маршрута FlowReaches(ApiGateway, Target)",
                "graph_query_trace",
                vec![("expr", jstr("FlowReaches(ApiGateway, Target)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Сборка архитектурного паспорта через Abris 1 Macro",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("SpecMatrixPassport")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO SpecDoc>=== Spec-Matrix Architectural Passport ===\nКомпоненты: <#FOREACH \"NAME\\ITEMS\" N=\"SpecComponent\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#SpecDoc>"),
                    ),
                ],
            ),
        ],
    };

    // 3. Regulatory Document Pipeline (`Mentioned != Applicable` + v1 -> v2 Drift + Abris Macro)
    let reg_pipe = PipelineSpec {
        pipeline_id: "regulatory-doc-4stage-drift".to_string(),
        title: "Нормативные документы: Ингест v1 → Матрица (Mentioned ≠ Applicable) → Дрейф v2 → Abris Macro".to_string(),
        description: "Демонстрирует строгую эпистемику для рабочих документов: извлечение цитат § 78 / § 29 в статусе mentioned → аудит Матрицы и честного знаменателя → правка документа v2 с автоматическим дрейфом SourceAnchor и посадкой L2 Machine Draft → сборка аудиторского отчёта Abris-макросом.".to_string(),
        domain: "legal_compliance".to_string(),
        tags: vec!["documents".into(), "mentioned-ne-applicable".into(), "drift".into(), "macro".into()],
        files: vec![CodeFileInput {
            path: "night_support_policy.md".to_string(),
            language: CodeLanguage::Auto,
            content: "# Night Support Criteria\nService documentation cites § 78 SGB IX and `REQ-01` for awake night supervision.\n\n## Budget Model\nPersonal Budget references § 29 SGB IX and `Employer_Model` checklist.\n".to_string(),
        }],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · Ингест v1",
                "Ингест night_support_policy.md (v1, status=mentioned + SourceAnchor)",
                "ingest_document",
                vec![
                    ("filename", jstr("night_support_policy.md")),
                    ("format", jstr("md")),
                    ("mode", jstr("assert_direct")),
                    ("version", jstr("v1")),
                ],
            ),
            step_def(
                "s2",
                "Стадия 2 · Матрица",
                "Матрица DocSection × DocEntity (проверка честного знаменателя)",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("DocSection")),
                    ("col_class", jstr("DocEntity")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s3",
                "Стадия 3 · Дрейф v2",
                "Правка § 78 в v2 → автоматический Anchor Impact Drift + L2 Machine Drafts",
                "ingest_document",
                vec![
                    ("filename", jstr("night_support_policy.md")),
                    ("format", jstr("md")),
                    ("mode", jstr("draft_l2")),
                    ("version", jstr("v2")),
                    ("simulate_find", jstr("awake night supervision")),
                    ("simulate_replace", jstr("24/7 documented awake night supervision (v2)")),
                ],
            ),
            step_def(
                "s4",
                "Стадия 4 · Граф связей",
                "Запрос всех упоминаний Mentions(S, E, Ctx, V, St)",
                "graph_query_trace",
                vec![("expr", jstr("Mentions(S, E, Ctx, V, St)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Генерация аудиторского отчёта по документам Abris-макросом",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("DocDriftAuditReport")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO DocAudit>=== Regulatory Document Audit (Mentioned != Applicable) ===\nСекции: <#FOREACH \"NAME\\ITEMS\" N=\"DocSection\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nУпомянутые нормы/сущности: <#FOREACH \"NAME\\ITEMS\" N=\"DocEntity\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\n\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#DocAudit>"),
                    ),
                ],
            ),
        ],
    };

    // 4. Stage 17 Formal Papers & Lean 4 Axiom Footprint Audit Pipeline (DeepMind PaperLib style)
    let formal_pipe = PipelineSpec {
        pipeline_id: "formal-paper-lean4-audit".to_string(),
        title: "Formal Papers & Lean 4: Картридж → Аудит аксиом (@[megatheorem]) → Матрица ↔ Граф → Abris Macro".to_string(),
        description: "Демонстрирует разделение 2 осей верификации (Kernel Valid × Source Faithfulness): ставит картридж formal-paper-audit с RuleFormalIndepAuditor, запускает транзитивный аудит аксиом (аналог lake exe axioms) + экспорт в Lean 4 без sorry и formalization.yaml, проверяет 5 инвариантов Матрицы PaperClaim × PaperClaim и собирает паспорт Abris-макросом.".to_string(),
        domain: "formal_verification".to_string(),
        tags: vec![
            "formal-papers".into(),
            "lean4".into(),
            "megatheorem".into(),
            "axiom-audit".into(),
            "macro".into(),
        ],
        files: vec![],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · Картридж",
                "Установка Ed25519-картриджа formal-paper-audit + :TEST (RuleFormalIndepAuditor)",
                "install_cartridge",
                vec![("cartridge_id", jstr("formal-paper-audit"))],
            ),
            step_def(
                "s2",
                "Стадия 2 · Axiom Audit",
                "Аудит аксиом (lake exe axioms) + Source Faithfulness + экспорт Lean 4 (.lean / YAML)",
                "formal_axiom_audit",
                vec![
                    ("expr", jstr("PaperDependsOn(A, B)")),
                    ("open_scan", jbool(true)),
                    ("include_lean4", jbool(true)),
                ],
            ),
            step_def(
                "s3",
                "Стадия 3 · Матрица",
                "Обратимая Матрица зависимостей PaperClaim × PaperClaim (5 инвариантов)",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("PaperClaim")),
                    ("col_class", jstr("PaperClaim")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s4",
                "Стадия 4 · Граф (VIRT)",
                "Транзитивное дерево зависимостей PaperDependsOn(Claim, Base)",
                "graph_query_trace",
                vec![("expr", jstr("PaperDependsOn(Claim, Base)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Сборка паспорта формальной верификации через Abris 1 Macro",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("FormalPaperAuditPassport")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO FormalDoc>=== Formal Paper & Lean 4 Verification Passport ===\nУтверждения/леммы в KB: <#FOREACH \"NAME\\ITEMS\" N=\"PaperClaim\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#FormalDoc>"),
                    ),
                ],
            ),
        ],
    };

    // 5. Stage 19 Legal Advocacy 4-Stage Pipeline
    let legal_pipe = PipelineSpec {
        pipeline_id: "legal-advocacy-4stage-audit".to_string(),
        title: "Адвокатская работа: Контрактные коллизии → Аудит прецедентов (@[megatheorem]/stale) → Матрица ↔ Граф → Abris Macro".to_string(),
        description: "Устанавливает Ed25519-картридж legal-advocacy-audit (RuleLawIndepCounsel), проверяет аксиомы и устаревшие прецеденты (stale) + экспортирует в Lean 4, строит Матрицу LawClause × LawClause, выявляет коллизию LawConflictPair и собирает юридический паспорт проверки Abris-макросом.".to_string(),
        domain: "legal_advocacy".to_string(),
        tags: vec!["legal-advocacy".into(), "contracts".into(), "lean4".into(), "macro".into()],
        files: vec![],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · Картридж",
                "Установка Ed25519-картриджа legal-advocacy-audit + :TEST (RuleLawIndepCounsel)",
                "install_cartridge",
                vec![("cartridge_id", jstr("legal-advocacy-audit"))],
            ),
            step_def(
                "s2",
                "Стадия 2 · Axiom Audit",
                "Аудит правовых аксиом (LawLegalChain, @[megatheorem] и stale-прецеденты) + Lean 4",
                "formal_axiom_audit",
                vec![
                    ("expr", jstr("LawLegalChain(A, B)")),
                    ("open_scan", jbool(true)),
                    ("include_lean4", jbool(true)),
                ],
            ),
            step_def(
                "s3",
                "Стадия 3 · Матрица",
                "Обратимая Матрица пунктов договора LawClause × LawClause (5 инвариантов)",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("LawClause")),
                    ("col_class", jstr("LawClause")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s4",
                "Стадия 4 · Граф коллизий",
                "Выявление противоречий пунктов LawConflictPair(A, B)",
                "graph_query_trace",
                vec![("expr", jstr("LawConflictPair(A, B)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Сборка адвокатского паспорта аудита через Abris 1 Macro",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("LegalAdvocacyPassport")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO LegalDoc>=== Legal Advocacy Audit Passport (ENTWURF / Advisory) ===\nПункты договора: <#FOREACH \"NAME\\ITEMS\" N=\"LawClause\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#LegalDoc>"),
                    ),
                ],
            ),
        ],
    };

    // 6. Stage 19 Social Protection & Social Work 4-Stage Pipeline
    let social_pipe = PipelineSpec {
        pipeline_id: "social-work-4stage-audit".to_string(),
        title: "Социальная работа и защита: Протокол оценки рисков → Цепочка решений → Lean 4 → Abris Macro".to_string(),
        description: "Устанавливает Ed25519-картридж social-work-audit (синтетический кейс без PII, RuleSocIndepCaseReview), проводит аудит аксиом SocDecisionChain + экспорт Lean 4, проверяет обратимую Матрицу критериев SocCriterion × SocCriterion и рендерит паспорт соцзащиты Abris-макросом.".to_string(),
        domain: "social_work".to_string(),
        tags: vec!["social-work".into(), "policy-compliance".into(), "lean4".into(), "macro".into()],
        files: vec![],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · Картридж",
                "Установка Ed25519-картриджа social-work-audit + :TEST (RuleSocIndepCaseReview)",
                "install_cartridge",
                vec![("cartridge_id", jstr("social-work-audit"))],
            ),
            step_def(
                "s2",
                "Стадия 2 · Axiom Audit",
                "Аудит цепочки соцзащиты SocDecisionChain (Mentioned != Applicable, @[megatheorem]) + Lean 4",
                "formal_axiom_audit",
                vec![
                    ("expr", jstr("SocDecisionChain(A, B)")),
                    ("open_scan", jbool(true)),
                    ("include_lean4", jbool(true)),
                ],
            ),
            step_def(
                "s3",
                "Стадия 3 · Матрица",
                "Обратимая Матрица критериев SocCriterion × SocCriterion (5 инвариантов)",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("SocCriterion")),
                    ("col_class", jstr("SocCriterion")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s4",
                "Стадия 4 · Граф решений",
                "Трассировка цепочки критериев SocDecisionChain(Step, Requires)",
                "graph_query_trace",
                vec![("expr", jstr("SocDecisionChain(Step, Requires)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Сборка паспорта протокола социальной защиты через Abris 1 Macro",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("SocialWorkAuditPassport")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO SocDoc>=== Social Protection Decision-Chain Passport (Zero-PII Draft) ===\nКритерии поддержки: <#FOREACH \"NAME\\ITEMS\" N=\"SocCriterion\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#SocDoc>"),
                    ),
                ],
            ),
        ],
    };

    // 7. Stage 19 Clinical Medicine & Evidence-Based Protocols 4-Stage Pipeline
    let med_pipe = PipelineSpec {
        pipeline_id: "clinical-medicine-4stage-audit".to_string(),
        title: "Клиническая медицина: Контроль противопоказаний → Доказательные протоколы (Lean 4) → Матрица ↔ Граф → Abris Macro".to_string(),
        description: "Устанавливает Ed25519-картридж clinical-medicine-audit (RuleMedNoContraindicatedRx + RuleMedIndepClinician, синтетический профиль без PII), проводит аудит доказательной базы MedEvidenceLink + экспорт Lean 4, проверяет Матрицу MedIntervention × MedFinding и собирает клинический паспорт Abris-макросом.".to_string(),
        domain: "clinical_medicine".to_string(),
        tags: vec!["clinical-medicine".into(), "contraindications".into(), "lean4".into(), "macro".into()],
        files: vec![],
        steps: vec![
            step_def(
                "s1",
                "Стадия 1 · Картридж",
                "Установка Ed25519-картриджа clinical-medicine-audit + 3 :TEST (откат противопоказания)",
                "install_cartridge",
                vec![("cartridge_id", jstr("clinical-medicine-audit"))],
            ),
            step_def(
                "s2",
                "Стадия 2 · Axiom Audit",
                "Аудит доказательной опоры MedEvidenceLink (measured_pass vs @[megatheorem]) + Lean 4",
                "formal_axiom_audit",
                vec![
                    ("expr", jstr("MedEvidenceLink(I, F)")),
                    ("open_scan", jbool(true)),
                    ("include_lean4", jbool(true)),
                ],
            ),
            step_def(
                "s3",
                "Стадия 3 · Матрица",
                "Обратимая Матрица назначений и симптомов MedIntervention × MedFinding",
                "matrix_project_verify",
                vec![
                    ("row_class", jstr("MedIntervention")),
                    ("col_class", jstr("MedFinding")),
                    ("include_derived", jbool(true)),
                ],
            ),
            step_def(
                "s4",
                "Стадия 4 · Граф протокола",
                "Трассировка обоснований назначений MedEvidenceLink(I, F)",
                "graph_query_trace",
                vec![("expr", jstr("MedEvidenceLink(I, F)")), ("open_scan", jbool(true))],
            ),
            step_def(
                "s5",
                "Стадия 5 · Abris Macro",
                "Сборка паспорта клинической верификации через Abris 1 Macro",
                "eval_abris_macro",
                vec![
                    ("macro_name", jstr("ClinicalProtocolPassport")),
                    ("save_to_db", jbool(true)),
                    (
                        "template",
                        jstr("<#MACRO MedDoc>=== Clinical Evidence Protocol Passport (Decision Support Only) ===\nНазначения/протоколы: <#FOREACH \"NAME\\ITEMS\" N=\"MedIntervention\" C=\"CLASS\"><#NAME><#BREAK>, <#/>\nСводка стадий:\n{{STAGE_SUMMARIES}}<#/><#MedDoc>"),
                    ),
                ],
            ),
        ],
    };

    vec![
        ecom,
        spec_pipe,
        reg_pipe,
        formal_pipe,
        legal_pipe,
        social_pipe,
        med_pipe,
    ]
}
