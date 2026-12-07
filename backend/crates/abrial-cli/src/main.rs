mod lsp;
mod mcp_stdio;

use abrial_core::ddl::ast::Statement;
use abrial_core::ddl::resolve_fact_args;
use abrial_core::json::{
    analysis_report_to_json, auditor_bundle_check_to_json, coverage_denominator_to_json,
    dataflow_graph_to_json, impact_report_to_json, json_opt_str, json_str,
    living_doc_report_to_json, load_report_to_json, matrix_verify_report_to_json,
    provenance_levels_report_to_json, query_plan_to_json, query_result_to_json, stats_to_json,
    test_suite_report_to_json, ukif_import_report_to_json,
};
use abrial_core::{
    a2ui_catalogs_to_json, a2ui_surface_bundle_to_json, a2ui_validation_report_to_json,
    builtin_a2ui_catalogs, code_grep_scope, code_grep_scope_report_to_json,
    code_scan_ingest_report_to_json, code_structural_match, document_ingest_report_to_json,
    export_ddl, export_network_sql, export_ukif, formal_audit_report_to_json, import_ukif,
    lean4_export_bundle_to_json, load_ddl, load_statements, parse_ddl, parse_json,
    sql_export_report_to_json, structural_scan_report_to_json, validate_a2ui_stream,
    verify_auditor_bundle_json, verify_signature_hex, A2uiCallerKind, AudienceLevel, CodeFileInput,
    CodeLanguage, CodeScanIngestRequest, DerivationNode, DocumentFormat, DocumentIngestRequest,
    DomainCartridgePack, Ed25519Keypair, FactId, IngestMode, LivingDocOptions, MatrixGraphFilter,
    Network, NucleoConfig, ProvenanceLevelsRequest, QueryOptions, SqlDialect,
    StructuralMatchOptions,
};
use abrial_macro::{
    builtin_pipeline_presets, pipeline_run_report_to_json, run_pipeline, PipelineSpec,
};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
Abrial Semantic Active Database Engine CLI v0.1.0
(n-ary LINKs, reflexive Nucleo, VR associations, backtracking RULEs, v3.5 Engine)

USAGE:
  abrial [--strict-v16] <COMMAND> [OPTIONS]

COMMANDS:
  check <file> [--run-rules] [--json]
      Parse and validate a .AB DDL file against the Nucleo metamodel.
  inspect <file> [--nucleo] [--classes] [--links] [--rules] [--stats] [--json]
      Inspect classes, n-ary links, associations, rules, and statistics.
  query <file> <expr> [--trace] [--open-scan] [--run-rules] [--json]
      Evaluate a query against REAL, VIRT (association), or PRIM relations.
  explain <file> <expr> [--analyze] [--open-scan] [--run-rules] [--json]
      Inspect query execution plan, index strategy, VR schedule, and recommendations.
  analyze <file> [--impact=<rel>] [--json]
      Run static rule/VR stratification, conflict detection, cycle detection, and impact analysis.
  test <file> [--run-rules] [--json]
      Run all embedded declarative Name:TEST(...) verification cases on isolated clones.
  run <file> [--export] [--json]
      Load a .AB file executing all facts through the transactional rule engine.
  export <file>
      Canonicalize and export a .AB file (excluding immutable Nucleo).
  export-sql <file.ab> [--dialect=sqlite|postgres] [--out=<path>] [--json]
      Export a .AB file into a transactional SQLite (WAL mode) or PostgreSQL SQL script.
  ingest <doc_file> [--into=<file.ab>] [--format=auto|md|csv|json|txt] [--mode=l2|direct] [--version=v1] [--out=<out.ab>] [--json]
      Deterministically ingest a document with SourceAnchors and Anchor Impact drift checks.
  cartridge export <file.ab> [--id=<id>] [--name=<name>] [--domain=<d>] [--seed-hex=<hex>] [--passphrase=<secret>] [--signer=<id>] [--out=<pack.cartridge.json>]
      Export a .AB knowledge base as a portable SHA-256 + Ed25519 signed abrial-cartridge-v1 pack.
  cartridge verify <pack.cartridge.json> [--json]
      Verify SHA-256 digest and Ed25519 signature of a Domain Cartridge pack.
  code grep <pattern> <path...> [--ignore-case] [--exclude-comments] [--json]
      Stage 1 wide code search (zero-dep grep-ast) with hierarchical scope tree context.
  code scan <path...> [--into=<file.ab>] [--mode=l2|direct] [--pattern=<dsl>] [--inside=any|function|class] [--service=<name>] [--version=v1] [--out=<out.ab>] [--json]
      Stage 2/3 comment-filtered structural capture ($PATH/$HANDLER/$TOPIC) & KB ingestion.
  pipeline list [--json]
      List built-in executable 4-stage demo pipeline scenarios (abrial-pipeline-v1).
  pipeline run <preset_id|file.pipeline.json> [--into=<file.ab>] [--dry-run] [--out-md=<path>] [--out-html=<path>] [--out-ab=<path>] [--json]
      Run a 4-stage macro pipeline (grep-ast -> ast-grep -> Matrix -> Graph+Drift -> Abris Macro).
  formal audit <file.ab> [--expr=<query>] [--json]
      Run Dual-Axis Formal Audit (lake exe axioms footprint x independent human Source Faithfulness).
  formal export-lean4 <file.ab> [--out-lean=<path>] [--out-yaml=<path>] [--signer=<id>] [--passphrase=<secret>] [--seed-hex=<hex>] [--json]
      Export a .AB KB to zero-sorry Lean 4 (.lean) + formalization.yaml with optional Ed25519 signature.
  a2ui catalogs [--json]
      List registered Google A2UI 1.0 catalogs (a2ui.basic + abrial.semantic) and caller policies.
  a2ui render <file.ab> [--surface=overview|l2_review|formal_audit|entity_form] [--class=<Cls>] [--signer=<id>] [--passphrase=<secret>] [--out=<file.a2ui.json>] [--json]
      Compile a .AB KB into a verified multi-catalog Google A2UI 1.0 (application/a2ui+json) surface.
  a2ui validate <file.a2ui.json> [--caller=agent|renderer] [--json]
      Validate an A2UI 1.0 stream against approved catalogs, allowedCallers, and requiresUserActivation.
  ukif export <file.ab>
      Export a .AB file into UKIF v1.0 JSON format.
  ukif import <file.ukif.json> [--export-ab] [--run-rules] [--json]
      Import and verify a UKIF v1.0 JSON file (optionally exporting canonical .AB DDL).
  matrix check <file.ab> [--row-class=Cls] [--col-class=Cls] [--no-derived] [--json]
      Verify Graph-Matrix reversibility (edges<->cells), anchor uniqueness, paths, and denominators.
  trust keygen [--passphrase=actor:secret] [--seed-hex=<hex>] [--json]
      Generate or derive an RFC 8032 Ed25519 keypair.
  trust sign --seed-hex=<hex> --message=<text> [--json]
      Sign a message with an Ed25519 private seed (RFC 8032).
  trust verify --pubkey=<hex> --message=<text> --sig=<hex> [--json]
      Verify an Ed25519 signature over a message.
  trust verify-bundle <bundle.json> [--json]
      Verify SHA-256 integrity and every Ed25519 signature of an exported Auditor bundle.
  explain-levels <file.ab> [--fact-id=<n> | --query=<expr> | --why-not=<expr>] [--event] [--level=all|executive|manager|analyst|evidence|auditor] [--locale=ru|en] [--run-rules] [--json]
      Generate 5-Level Audience-Projected Provenance (Executive -> Auditor) offline.
  docs <file.ab> [--format=md|html|json] [--locale=ru|en] [--title=<text>] [--out=<path>] [--seed-hex=<hex>] [--signer=<id>] [--no-mermaid] [--no-matrix]
      Generate self-contained Living Documentation (Markdown / zero-CDN HTML5 / signed JSON).
  dataflow <file.ab> [--rule=<name>] [--json]
      Export RULE and VIRT clauses as visual DataflowGraphs with RU/EN narratives and Mermaid.
  lsp
      Start a JSON-RPC 2.0 Language Server Protocol (LSP) server over stdio for .AB files.
  mcp [file.ab]
      Start a zero-dep Model Context Protocol (MCP 2024-11-05) JSON-RPC 2.0 server over stdio.
  macro <file> <template> [--object=Name:Class] [--method=Name] [--allow-mutations] [--json]
      Evaluate an Abris 1 macro template or OOP DB method against a .AB file.
  repl [file]
      Start an interactive Abrial REPL session.

GLOBAL OPTIONS:
  --strict-v16    Enforce strict Abrial 1.6 Nucleo (disables v3.0/v3.5 extensions)
  -h, --help      Print help information
  -V, --version   Print version information";

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.is_empty() {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }

    let mut strict_v16 = false;
    let mut positional: Vec<String> = Vec::new();
    let mut flags: Vec<String> = Vec::new();

    for arg in raw_args {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("abrial {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--strict-v16" => strict_v16 = true,
            s if s.starts_with("--") => flags.push(arg),
            _ => positional.push(arg),
        }
    }

    let Some(cmd) = positional.first().map(String::as_str) else {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    };
    let rest = &positional[1..];
    let has_flag = |f: &str| flags.iter().any(|x| x == f);
    let config = NucleoConfig { strict_v16 };

    let res = match cmd {
        "check" => {
            if rest.len() != 1 {
                Err("usage: abrial check <file> [--run-rules] [--json]".to_string())
            } else {
                cmd_check(
                    config,
                    PathBuf::from(&rest[0]),
                    has_flag("--run-rules"),
                    has_flag("--json"),
                )
            }
        }
        "inspect" => {
            if rest.len() != 1 {
                Err(
                    "usage: abrial inspect <file> [--nucleo] [--classes] [--links] [--rules] [--stats] [--json]"
                        .to_string(),
                )
            } else {
                cmd_inspect(
                    config,
                    PathBuf::from(&rest[0]),
                    has_flag("--nucleo"),
                    has_flag("--classes"),
                    has_flag("--links"),
                    has_flag("--rules"),
                    has_flag("--stats"),
                    has_flag("--json"),
                )
            }
        }
        "query" => {
            if rest.len() != 2 {
                Err(
                    "usage: abrial query <file> <expr> [--trace] [--open-scan] [--run-rules] [--json]"
                        .to_string(),
                )
            } else {
                cmd_query(
                    config,
                    PathBuf::from(&rest[0]),
                    &rest[1],
                    has_flag("--trace"),
                    has_flag("--open-scan"),
                    has_flag("--run-rules"),
                    has_flag("--json"),
                )
            }
        }
        "explain" => {
            if rest.len() != 2 {
                Err(
                    "usage: abrial explain <file> <expr> [--analyze] [--open-scan] [--run-rules] [--json]"
                        .to_string(),
                )
            } else {
                cmd_explain(
                    config,
                    PathBuf::from(&rest[0]),
                    &rest[1],
                    has_flag("--analyze"),
                    has_flag("--open-scan"),
                    has_flag("--run-rules"),
                    has_flag("--json"),
                )
            }
        }
        "analyze" => {
            let impact_flag = flags
                .iter()
                .find_map(|f| f.strip_prefix("--impact="))
                .map(str::to_string);
            if rest.len() != 1 {
                Err("usage: abrial analyze <file> [--impact=<rel>] [--json]".to_string())
            } else {
                cmd_analyze(
                    config,
                    PathBuf::from(&rest[0]),
                    impact_flag,
                    has_flag("--json"),
                )
            }
        }
        "test" => {
            if rest.len() != 1 {
                Err("usage: abrial test <file> [--run-rules] [--json]".to_string())
            } else {
                cmd_test(
                    config,
                    PathBuf::from(&rest[0]),
                    has_flag("--run-rules"),
                    has_flag("--json"),
                )
            }
        }
        "run" => {
            if rest.len() != 1 {
                Err("usage: abrial run <file> [--export] [--json]".to_string())
            } else {
                cmd_run(
                    config,
                    PathBuf::from(&rest[0]),
                    has_flag("--export"),
                    has_flag("--json"),
                )
            }
        }
        "export" => {
            if rest.len() != 1 {
                Err("usage: abrial export <file>".to_string())
            } else {
                cmd_export(config, PathBuf::from(&rest[0]))
            }
        }
        "export-sql" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            if rest.len() != 1 {
                Err("usage: abrial export-sql <file.ab> [--dialect=sqlite|postgres] [--out=<path>] [--json]".to_string())
            } else {
                cmd_export_sql(
                    config,
                    PathBuf::from(&rest[0]),
                    get_flag("--dialect=").unwrap_or_else(|| "sqlite".to_string()),
                    get_flag("--out=").map(PathBuf::from),
                    has_flag("--json"),
                )
            }
        }
        "ukif" => {
            if rest.len() != 2 {
                Err(
                    "usage: abrial ukif export <file.ab> | abrial ukif import <file.ukif.json> [--export-ab] [--run-rules] [--json]"
                        .to_string(),
                )
            } else {
                match rest[0].as_str() {
                    "export" => cmd_ukif_export(config, PathBuf::from(&rest[1])),
                    "import" => cmd_ukif_import(
                        config,
                        PathBuf::from(&rest[1]),
                        has_flag("--export-ab"),
                        has_flag("--run-rules"),
                        has_flag("--json"),
                    ),
                    other => Err(format!(
                        "unknown ukif subcommand '{other}' (expected 'export' or 'import')"
                    )),
                }
            }
        }
        "ingest" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            if rest.len() != 1 {
                Err(
                    "usage: abrial ingest <doc_file> [--into=<file.ab>] [--format=auto|md|csv|json|txt] [--mode=l2|direct] [--version=v1] [--out=<out.ab>] [--json]"
                        .to_string(),
                )
            } else {
                cmd_ingest(
                    config,
                    PathBuf::from(&rest[0]),
                    get_flag("--into=").map(PathBuf::from),
                    get_flag("--format=").unwrap_or_else(|| "auto".to_string()),
                    get_flag("--mode=").unwrap_or_else(|| "l2".to_string()),
                    get_flag("--version=").unwrap_or_else(|| "v1".to_string()),
                    get_flag("--out=").map(PathBuf::from),
                    has_flag("--json"),
                )
            }
        }
        "cartridge" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            if rest.len() != 2 {
                Err(
                    "usage: abrial cartridge export <file.ab> [options] | abrial cartridge verify <pack.cartridge.json> [--json]"
                        .to_string(),
                )
            } else {
                match rest[0].as_str() {
                    "export" => cmd_cartridge_export(
                        config,
                        PathBuf::from(&rest[1]),
                        get_flag("--id="),
                        get_flag("--name="),
                        get_flag("--domain=").unwrap_or_else(|| "custom".to_string()),
                        get_flag("--seed-hex="),
                        get_flag("--passphrase="),
                        get_flag("--signer="),
                        get_flag("--out=").map(PathBuf::from),
                    ),
                    "verify" => cmd_cartridge_verify(PathBuf::from(&rest[1]), has_flag("--json")),
                    other => Err(format!(
                        "unknown cartridge subcommand '{other}' (expected 'export' or 'verify')"
                    )),
                }
            }
        }
        "code" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            match rest.first().map(String::as_str) {
                Some("grep") => {
                    if rest.len() < 3 {
                        Err(
                            "usage: abrial code grep <pattern> <path...> [--ignore-case] [--exclude-comments] [--json]"
                                .to_string(),
                        )
                    } else {
                        let paths: Vec<PathBuf> = rest[2..].iter().map(PathBuf::from).collect();
                        cmd_code_grep(
                            &rest[1],
                            &paths,
                            has_flag("--ignore-case"),
                            has_flag("--exclude-comments"),
                            has_flag("--json"),
                        )
                    }
                }
                Some("scan") => {
                    if rest.len() < 2 {
                        Err(
                            "usage: abrial code scan <path...> [--into=<file.ab>] [--mode=l2|direct] [--pattern=<dsl>] [--inside=any|function|class] [--service=<name>] [--version=v1] [--out=<out.ab>] [--json]"
                                .to_string(),
                        )
                    } else {
                        let paths: Vec<PathBuf> = rest[1..].iter().map(PathBuf::from).collect();
                        cmd_code_scan(
                            config,
                            &paths,
                            get_flag("--into=").map(PathBuf::from),
                            get_flag("--mode="),
                            get_flag("--pattern="),
                            get_flag("--inside="),
                            get_flag("--service="),
                            get_flag("--version=").unwrap_or_else(|| "v1".to_string()),
                            get_flag("--out=").map(PathBuf::from),
                            has_flag("--json"),
                        )
                    }
                }
                _ => Err("usage: abrial code <grep|scan> [args]".to_string()),
            }
        }
        "pipeline" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            match rest.first().map(String::as_str) {
                Some("list") => cmd_pipeline_list(has_flag("--json")),
                Some("run") => {
                    if rest.len() != 2 {
                        Err(
                            "usage: abrial pipeline run <preset_id|file.pipeline.json> [--into=<file.ab>] [--dry-run] [--out-md=<path>] [--out-html=<path>] [--out-ab=<path>] [--json]"
                                .to_string(),
                        )
                    } else {
                        cmd_pipeline_run(
                            config,
                            &rest[1],
                            get_flag("--into=").map(PathBuf::from),
                            has_flag("--dry-run"),
                            get_flag("--out-md=").map(PathBuf::from),
                            get_flag("--out-html=").map(PathBuf::from),
                            get_flag("--out-ab=").map(PathBuf::from),
                            has_flag("--json"),
                        )
                    }
                }
                _ => Err("usage: abrial pipeline <list|run> [args]".to_string()),
            }
        }
        "formal" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            match rest.first().map(String::as_str) {
                Some("audit") => {
                    if rest.len() != 2 {
                        Err(
                            "usage: abrial formal audit <file.ab> [--expr=<query>] [--json]"
                                .to_string(),
                        )
                    } else {
                        cmd_formal_audit(
                            config,
                            PathBuf::from(&rest[1]),
                            get_flag("--expr="),
                            has_flag("--json"),
                        )
                    }
                }
                Some("export-lean4") => {
                    if rest.len() != 2 {
                        Err(
                            "usage: abrial formal export-lean4 <file.ab> [--out-lean=<path>] [--out-yaml=<path>] [--signer=<id>] [--passphrase=<secret>] [--seed-hex=<hex>] [--json]"
                                .to_string(),
                        )
                    } else {
                        cmd_formal_export_lean4(
                            config,
                            PathBuf::from(&rest[1]),
                            get_flag("--out-lean=").map(PathBuf::from),
                            get_flag("--out-yaml=").map(PathBuf::from),
                            get_flag("--signer="),
                            get_flag("--passphrase="),
                            get_flag("--seed-hex="),
                            has_flag("--json"),
                        )
                    }
                }
                _ => {
                    Err("usage: abrial formal <audit|export-lean4> <file.ab> [options]".to_string())
                }
            }
        }
        "a2ui" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            match rest.first().map(String::as_str) {
                Some("catalogs") => cmd_a2ui_catalogs(has_flag("--json")),
                Some("render") => {
                    if rest.len() != 2 {
                        Err("usage: abrial a2ui render <file.ab> [--surface=overview|l2_review|formal_audit|entity_form] [--class=<Cls>] [--signer=<id>] [--passphrase=<secret>] [--out=<file.a2ui.json>] [--json]".to_string())
                    } else {
                        cmd_a2ui_render(
                            config,
                            PathBuf::from(&rest[1]),
                            get_flag("--surface=").unwrap_or_else(|| "overview".to_string()),
                            get_flag("--class="),
                            get_flag("--signer="),
                            get_flag("--passphrase="),
                            get_flag("--out=").map(PathBuf::from),
                            has_flag("--json"),
                        )
                    }
                }
                Some("validate") => {
                    if rest.len() != 2 {
                        Err(
                            "usage: abrial a2ui validate <file.a2ui.json> [--caller=agent|renderer] [--json]"
                                .to_string(),
                        )
                    } else {
                        cmd_a2ui_validate(
                            PathBuf::from(&rest[1]),
                            get_flag("--caller=").unwrap_or_else(|| "agent".to_string()),
                            has_flag("--json"),
                        )
                    }
                }
                _ => Err("usage: abrial a2ui <catalogs|render|validate> [args]".to_string()),
            }
        }
        "matrix" => {
            let row_flag = flags
                .iter()
                .find_map(|f| f.strip_prefix("--row-class="))
                .map(str::to_string);
            let col_flag = flags
                .iter()
                .find_map(|f| f.strip_prefix("--col-class="))
                .map(str::to_string);
            if rest.len() != 2 || rest[0] != "check" {
                Err(
                    "usage: abrial matrix check <file.ab> [--row-class=Cls] [--col-class=Cls] [--no-derived] [--json]"
                        .to_string(),
                )
            } else {
                cmd_matrix_check(
                    config,
                    PathBuf::from(&rest[1]),
                    row_flag,
                    col_flag,
                    !has_flag("--no-derived"),
                    has_flag("--json"),
                )
            }
        }
        "trust" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            match rest.first().map(String::as_str) {
                Some("keygen") => cmd_trust_keygen(
                    get_flag("--passphrase="),
                    get_flag("--seed-hex="),
                    has_flag("--json"),
                ),
                Some("sign") => cmd_trust_sign(
                    get_flag("--seed-hex="),
                    get_flag("--message="),
                    has_flag("--json"),
                ),
                Some("verify") => cmd_trust_verify(
                    get_flag("--pubkey="),
                    get_flag("--message="),
                    get_flag("--sig="),
                    has_flag("--json"),
                ),
                Some("verify-bundle") => {
                    if rest.len() != 2 {
                        Err("usage: abrial trust verify-bundle <bundle.json> [--json]".to_string())
                    } else {
                        cmd_trust_verify_bundle(PathBuf::from(&rest[1]), has_flag("--json"))
                    }
                }
                _ => Err(
                    "usage: abrial trust <keygen|sign|verify|verify-bundle> [options]".to_string(),
                ),
            }
        }
        "explain-levels" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            if rest.len() != 1 {
                Err(
                    "usage: abrial explain-levels <file.ab> [--fact-id=N | --query=EXPR | --why-not=EXPR] [--event] [--level=all] [--locale=ru|en] [--run-rules] [--json]"
                        .to_string(),
                )
            } else {
                cmd_explain_levels(
                    config,
                    PathBuf::from(&rest[0]),
                    get_flag("--fact-id="),
                    get_flag("--query="),
                    get_flag("--why-not="),
                    has_flag("--event"),
                    get_flag("--level="),
                    get_flag("--locale=").unwrap_or_else(|| "ru".to_string()),
                    has_flag("--run-rules"),
                    has_flag("--json"),
                )
            }
        }
        "docs" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            if rest.len() != 1 {
                Err(
                    "usage: abrial docs <file.ab> [--format=md|html|json] [--locale=ru|en] [--title=...] [--out=<path>] [--seed-hex=<hex>] [--signer=<id>]"
                        .to_string(),
                )
            } else {
                cmd_docs(
                    config,
                    PathBuf::from(&rest[0]),
                    get_flag("--format=").unwrap_or_else(|| "md".to_string()),
                    get_flag("--locale=").unwrap_or_else(|| "ru".to_string()),
                    get_flag("--title="),
                    get_flag("--out=").map(PathBuf::from),
                    get_flag("--seed-hex="),
                    get_flag("--signer="),
                    !has_flag("--no-mermaid"),
                    !has_flag("--no-matrix"),
                )
            }
        }
        "dataflow" => {
            let get_flag = |prefix: &str| {
                flags
                    .iter()
                    .find_map(|f| f.strip_prefix(prefix))
                    .map(str::to_string)
            };
            if rest.len() != 1 {
                Err("usage: abrial dataflow <file.ab> [--rule=<name>] [--json]".to_string())
            } else {
                cmd_dataflow(
                    config,
                    PathBuf::from(&rest[0]),
                    get_flag("--rule="),
                    has_flag("--json"),
                )
            }
        }
        "lsp" => lsp::run_stdio_lsp(config),
        "mcp" => {
            if rest.len() > 1 {
                Err("usage: abrial mcp [file.ab]".to_string())
            } else {
                mcp_stdio::run_stdio_mcp(config, rest.first().map(PathBuf::from))
            }
        }
        "macro" => {
            let obj_flag = flags
                .iter()
                .find_map(|f| f.strip_prefix("--object="))
                .map(str::to_string);
            let method_flag = flags
                .iter()
                .find_map(|f| f.strip_prefix("--method="))
                .map(str::to_string);
            if rest.is_empty() || (rest.len() == 1 && method_flag.is_none()) || rest.len() > 2 {
                Err("usage: abrial macro <file> [template] [--object=Name:Class] [--method=Name] [--allow-mutations] [--json]".to_string())
            } else {
                cmd_macro(
                    config,
                    PathBuf::from(&rest[0]),
                    rest.get(1).cloned(),
                    obj_flag,
                    method_flag,
                    has_flag("--allow-mutations"),
                    has_flag("--json"),
                )
            }
        }
        "repl" => {
            if rest.len() > 1 {
                Err("usage: abrial repl [file]".to_string())
            } else {
                cmd_repl(config, rest.first().map(PathBuf::from))
            }
        }
        other => Err(format!("unknown command '{other}' (run `abrial --help`)")),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn load_file_into_network(
    config: NucleoConfig,
    file: &PathBuf,
    run_rules: bool,
) -> Result<(Network, abrial_core::LoadReport), String> {
    let source = fs::read_to_string(file)
        .map_err(|e| format!("failed to read '{}': {e}", file.display()))?;
    let mut net = Network::with_config(config).map_err(|e| e.to_string())?;
    let report = load_ddl(&mut net, &source, run_rules).map_err(|e| e.to_string())?;
    Ok((net, report))
}

fn cmd_check(
    config: NucleoConfig,
    file: PathBuf,
    run_rules: bool,
    json: bool,
) -> Result<(), String> {
    let (net, report) = load_file_into_network(config, &file, run_rules)?;
    let stats = net.stats();
    if json {
        println!(
            "{{\"ok\":true,\"file\":{},\"load_report\":{},\"stats\":{}}}",
            json_str(&file.display().to_string()),
            load_report_to_json(&report),
            stats_to_json(&stats),
        );
    } else {
        println!(
            "OK: '{}' loaded cleanly (classes: {} user / {} total, links: {} user / {} total, facts: {} user, VR: {}, rules: {})",
            file.display(),
            stats.user_classes,
            stats.total_classes,
            stats.user_links,
            stats.total_links,
            stats.user_facts,
            stats.associations,
            stats.rules,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_inspect(
    config: NucleoConfig,
    file: PathBuf,
    nucleo: bool,
    classes: bool,
    links: bool,
    rules: bool,
    stats_only: bool,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let stats = net.stats();
    let show_all = !classes && !links && !rules && !stats_only;

    if json {
        let cls_json: Vec<String> = net
            .classes()
            .filter(|c| nucleo || !c.is_nucleo)
            .map(|c| {
                format!(
                    "{{\"name\":{},\"categ\":{},\"is_nucleo\":{}}}",
                    json_str(&c.name),
                    json_str(c.categ.as_str()),
                    c.is_nucleo
                )
            })
            .collect();
        let lnk_json: Vec<String> = net
            .links()
            .filter(|l| nucleo || !l.is_nucleo)
            .map(|l| {
                format!(
                    "{{\"name\":{},\"ltype\":{},\"arity\":{},\"is_nucleo\":{}}}",
                    json_str(&l.name),
                    json_str(l.ltype.as_str()),
                    l.arity(),
                    l.is_nucleo
                )
            })
            .collect();
        if stats_only {
            println!("{{\"stats\":{}}}", stats_to_json(&stats));
        } else {
            println!(
                "{{\"stats\":{},\"classes\":[{}],\"links\":[{}]}}",
                stats_to_json(&stats),
                cls_json.join(","),
                lnk_json.join(",")
            );
        }
        return Ok(());
    }

    println!("=== Network Statistics ({}) ===", file.display());
    println!(
        "  Classes:      {} user ({} total incl. Nucleo)",
        stats.user_classes, stats.total_classes
    );
    println!(
        "  Links:        {} user ({} total incl. Nucleo)",
        stats.user_links, stats.total_links
    );
    println!(
        "  Objects:      {} user ({} total incl. Nucleo)",
        stats.user_objects, stats.total_objects
    );
    println!(
        "  Facts:        {} user ({} total incl. Nucleo)",
        stats.user_facts, stats.total_facts
    );
    println!("  Associations: {}", stats.associations);
    println!("  Rules:        {}", stats.rules);

    if stats_only {
        return Ok(());
    }

    if show_all || classes {
        println!("\n=== Classes ===");
        for c in net.classes().filter(|c| nucleo || !c.is_nucleo) {
            let parents: Vec<String> = c
                .parents
                .iter()
                .filter_map(|&p| net.class_def(p).map(|pd| pd.name.clone()))
                .collect();
            let genlk = c
                .genlk_name
                .as_deref()
                .map(|g| format!(" GENLK={g}"))
                .unwrap_or_default();
            let isa = if parents.is_empty() {
                String::new()
            } else {
                format!(" ISA [{}]", parents.join(", "))
            };
            let tag = if c.is_nucleo { " [nucleo]" } else { "" };
            println!("  {} ({}){}{}{}", c.name, c.categ, isa, genlk, tag);
        }
    }

    if show_all || links {
        println!("\n=== N-ary Links ===");
        for l in net.links().filter(|l| nucleo || !l.is_nucleo) {
            let aspects: Vec<String> = l
                .aspects
                .iter()
                .map(|a| format!("{}:{}", a.name, a.form.format_ddl()))
                .collect();
            let tag = if l.is_nucleo { " [nucleo]" } else { "" };
            println!("  {} [{}] ({}){}", l.name, l.ltype, aspects.join(", "), tag);
        }
    }

    if show_all || rules {
        println!("\n=== Associations (VR) & Rules ===");
        for a in net.associations() {
            println!("  VR {} ({} clause(s))", a.link_name, a.clauses.len());
        }
        for r in net.rules() {
            println!(
                "  RULE {} ({} LHS cond(s), {} alt(s))",
                r.name,
                r.ast.lhs.len(),
                r.ast.alternatives.len()
            );
        }
    }

    Ok(())
}

fn cmd_query(
    config: NucleoConfig,
    file: PathBuf,
    expr: &str,
    trace: bool,
    open_scan: bool,
    run_rules: bool,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, run_rules)?;
    let opts = QueryOptions {
        allow_open_scan: open_scan,
        record_trace: trace,
        ..Default::default()
    };
    let result = net.query_str(expr, opts).map_err(|e| e.to_string())?;
    if json {
        println!("{}", query_result_to_json(&result));
        return Ok(());
    }

    if result.columns.is_empty() {
        println!(
            "{} -> {} ({} proof row(s))",
            expr,
            if result.is_true() { "TRUE" } else { "FALSE" },
            result.rows.len()
        );
    } else {
        println!("Query: {} ({} row(s))", expr, result.rows.len());
        for (idx, row) in result.rows.iter().enumerate() {
            let cols: Vec<String> = result
                .columns
                .iter()
                .map(|c| {
                    let v = row.bindings.get(c).map(String::as_str).unwrap_or("?");
                    format!("{c} = {v}")
                })
                .collect();
            println!("  [{}] {}", idx + 1, cols.join(", "));
            if let Some(ref tr) = row.trace {
                print_derivation(tr, 4);
            }
        }
    }
    Ok(())
}

fn cmd_run(config: NucleoConfig, file: PathBuf, export: bool, json: bool) -> Result<(), String> {
    let (net, report) = load_file_into_network(config, &file, true)?;
    let stats = net.stats();
    if json {
        let ddl_field = if export {
            json_str(&export_ddl(&net))
        } else {
            "null".to_string()
        };
        println!(
            "{{\"ok\":true,\"load_report\":{},\"stats\":{},\"ddl\":{}}}",
            load_report_to_json(&report),
            stats_to_json(&stats),
            ddl_field
        );
    } else {
        println!(
            "Committed '{}' with rules active ({} facts, {} rules).",
            file.display(),
            stats.user_facts,
            stats.rules
        );
        if export {
            println!("\n{}", export_ddl(&net));
        }
    }
    Ok(())
}

fn cmd_export(config: NucleoConfig, file: PathBuf) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    print!("{}", export_ddl(&net));
    Ok(())
}

fn cmd_ukif_export(config: NucleoConfig, file: PathBuf) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("{}", export_ukif(&net, ts));
    Ok(())
}

fn cmd_ukif_import(
    config: NucleoConfig,
    file: PathBuf,
    export_ab: bool,
    run_rules: bool,
    as_json: bool,
) -> Result<(), String> {
    let src = fs::read_to_string(&file)
        .map_err(|e| format!("failed to read '{}': {e}", file.display()))?;
    let mut net = Network::with_config(config).map_err(|e| e.to_string())?;
    let report = import_ukif(&mut net, &src, run_rules).map_err(|e| e.to_string())?;
    if export_ab {
        print!("{}", export_ddl(&net));
    } else if as_json {
        println!("{}", ukif_import_report_to_json(&report));
    } else {
        println!(
            "UKIF v{} imported: classes={}, links={}, primitives={}, objects={}, facts={}, rules={}, tests={} (checksum_verified={:?})",
            report.ukif_version,
            report.classes_imported,
            report.links_imported,
            report.custom_primitives_imported,
            report.objects_imported,
            report.facts_imported,
            report.rules_imported,
            report.tests_imported,
            report.checksum_verified
        );
    }
    Ok(())
}

fn cmd_repl(config: NucleoConfig, initial_file: Option<PathBuf>) -> Result<(), String> {
    let mut net = Network::with_config(config).map_err(|e| e.to_string())?;
    if let Some(ref path) = initial_file {
        let source = fs::read_to_string(path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        load_ddl(&mut net, &source, true).map_err(|e| e.to_string())?;
        println!("Loaded '{}'.", path.display());
    }

    println!("Abrial Semantic Active Database REPL (type :help for commands, :quit to exit)");
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    loop {
        print!("abrial> ");
        let _ = stdout.flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == ":quit" || trimmed == ":q" || trimmed == ":exit" {
            break;
        }
        if trimmed == ":help" {
            println!("Commands:");
            println!("  :stats              Show network statistics");
            println!("  :classes            List user classes");
            println!("  :links              List user n-ary links");
            println!("  :nucleo             List immutable Nucleo classes");
            println!("  :dump               Export current user DB as canonical .AB DDL");
            println!("  :load <path>        Load a .AB file (with rules active)");
            println!("  :query <Rel(...)>   Evaluate REAL/VIRT query");
            println!("  :trace <Rel(...)>   Evaluate query with derivation provenance trace");
            println!("  :nav <Obj:Class>    Show non-empty aspects of an object");
            println!("  :quit               Exit REPL");
            println!("Or type any .AB DDL statement (CLASS, LINK, Obj:Class, Fact, VR, RULE).");
            continue;
        }
        if trimmed == ":stats" {
            let s = net.stats();
            println!("{s:?}");
            continue;
        }
        if trimmed == ":classes" {
            for c in net.classes().filter(|c| !c.is_nucleo) {
                println!("  {} ({})", c.name, c.categ);
            }
            continue;
        }
        if trimmed == ":links" {
            for l in net.links().filter(|l| !l.is_nucleo) {
                let aspects: Vec<String> = l
                    .aspects
                    .iter()
                    .map(|a| format!("{}:{}", a.name, a.form.format_ddl()))
                    .collect();
                println!("  {} [{}] ({})", l.name, l.ltype, aspects.join(", "));
            }
            continue;
        }
        if trimmed == ":nucleo" {
            for c in net.classes().filter(|c| c.is_nucleo) {
                println!("  {} ({})", c.name, c.categ);
            }
            continue;
        }
        if trimmed == ":dump" {
            print!("{}", export_ddl(&net));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(":load ") {
            let path = PathBuf::from(rest.trim());
            match fs::read_to_string(&path) {
                Ok(src) => match load_ddl(&mut net, &src, true) {
                    Ok(rep) => println!("Loaded '{}': {rep:?}", path.display()),
                    Err(e) => eprintln!("load error: {e}"),
                },
                Err(e) => eprintln!("read error: {e}"),
            }
            continue;
        }
        if let Some(expr) = trimmed.strip_prefix(":query ") {
            run_repl_query(&net, expr.trim(), false);
            continue;
        }
        if let Some(expr) = trimmed.strip_prefix(":trace ") {
            run_repl_query(&net, expr.trim(), true);
            continue;
        }
        if let Some(target) = trimmed.strip_prefix(":nav ") {
            let parts: Vec<&str> = target.trim().splitn(2, ':').collect();
            if parts.len() != 2 {
                eprintln!("usage: :nav ObjName:ClassName");
                continue;
            }
            match net
                .class_id(parts[1])
                .and_then(|cid| net.find_item(cid, parts[0]))
            {
                Some(oid) => match net.nav_non_empty_aspects(oid, false) {
                    Ok(asps) => {
                        for a in asps {
                            println!(
                                "  {}\\{} [{}] ({} fact(s))",
                                a.link_name, a.aspect_name, a.aspect_type, a.count
                            );
                        }
                    }
                    Err(e) => eprintln!("nav error: {e}"),
                },
                None => eprintln!("object '{}' not found", target.trim()),
            }
            continue;
        }

        match parse_ddl(trimmed) {
            Ok(stmts) => {
                if stmts.len() == 1 {
                    if let Statement::Fact(ref f) = stmts[0] {
                        if f.rel_name != "CATEG" && f.rel_name != "ISA" {
                            let mut smap = HashMap::new();
                            match resolve_fact_args(&mut net, f, &mut smap)
                                .and_then(|(lid, args)| net.assert_fact_tx(lid, args))
                            {
                                Ok(rep) => {
                                    println!("committed ({} step(s))", rep.steps);
                                    for step in &rep.trace {
                                        println!("  {step}");
                                    }
                                }
                                Err(e) => eprintln!("transaction failed: {e}"),
                            }
                            continue;
                        }
                    }
                }
                match load_statements(&mut net, &stmts, true) {
                    Ok(rep) => println!("ok: {rep:?}"),
                    Err(e) => eprintln!("error: {e}"),
                }
            }
            Err(e) => eprintln!("parse error: {e}"),
        }
    }

    Ok(())
}

fn run_repl_query(net: &Network, expr: &str, trace: bool) {
    let opts = QueryOptions {
        record_trace: trace,
        ..Default::default()
    };
    match net.query_str(expr, opts) {
        Ok(res) => {
            if res.columns.is_empty() {
                println!(
                    "{} ({} proof row(s))",
                    if res.is_true() { "TRUE" } else { "FALSE" },
                    res.rows.len()
                );
            } else {
                for (i, row) in res.rows.iter().enumerate() {
                    let cols: Vec<String> = res
                        .columns
                        .iter()
                        .map(|c| {
                            format!(
                                "{c}={}",
                                row.bindings.get(c).map(String::as_str).unwrap_or("?")
                            )
                        })
                        .collect();
                    println!("  [{}] {}", i + 1, cols.join(", "));
                    if let Some(ref tr) = row.trace {
                        print_derivation(tr, 4);
                    }
                }
            }
        }
        Err(e) => eprintln!("query error: {e}"),
    }
}

fn print_derivation(node: &DerivationNode, indent: usize) {
    let pad = " ".repeat(indent);
    println!("{pad}├─ [{}] {}", node.kind, node.atom);
    for child in &node.children {
        print_derivation(child, indent + 3);
    }
}

fn cmd_macro(
    config: NucleoConfig,
    file: PathBuf,
    template: Option<String>,
    object_spec: Option<String>,
    method_name: Option<String>,
    allow_mutations: bool,
    json: bool,
) -> Result<(), String> {
    let (mut net, _) = load_file_into_network(config, &file, false)?;
    let initial_object = if let Some(spec) = object_spec {
        let (name, cls) = spec
            .split_once(':')
            .ok_or_else(|| format!("invalid --object='{spec}' (expected Name:Class)"))?;
        let n = name.trim();
        let c = cls.trim();
        let oid = if c == "CLASS" {
            net.class_id(n)
        } else if c == "LINK" {
            net.link_id(n)
        } else {
            net.class_id(c).and_then(|cid| net.find_item(cid, n))
        };
        Some(oid.ok_or_else(|| format!("object '{n}:{c}' not found in '{}'", file.display()))?)
    } else {
        None
    };

    let opts = abrial_macro::MacroOptions {
        allow_mutations,
        initial_object,
        ..Default::default()
    };

    let rep = if let Some(ref m) = method_name {
        abrial_macro::eval_method(&mut net, m, opts).map_err(|e| e.to_string())?
    } else if let Some(ref tpl) = template {
        abrial_macro::eval_template(&mut net, tpl, opts).map_err(|e| e.to_string())?
    } else {
        return Err("provide a macro template or --method=<Name>".to_string());
    };

    if json {
        let resolved = match rep.resolved_method {
            Some(ref r) => json_str(r),
            None => "null".to_string(),
        };
        println!(
            "{{\"ok\":true,\"output\":{},\"mutated\":{},\"steps\":{},\"resolved_method\":{}}}",
            json_str(&rep.output),
            rep.mutated,
            rep.steps,
            resolved
        );
    } else {
        print!("{}", rep.output);
        if !rep.output.ends_with('\n') {
            println!();
        }
    }
    Ok(())
}

fn cmd_explain(
    config: NucleoConfig,
    file: PathBuf,
    expr: &str,
    analyze: bool,
    open_scan: bool,
    run_rules: bool,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, run_rules)?;
    let opts = QueryOptions {
        allow_open_scan: open_scan,
        ..Default::default()
    };
    let plan = net
        .explain_query(expr, opts, analyze)
        .map_err(|e| e.to_string())?;
    if json {
        println!("{}", query_plan_to_json(&plan));
        return Ok(());
    }
    println!(
        "EXPLAIN{} {} [{}]",
        if analyze { " ANALYZE" } else { "" },
        plan.expr,
        plan.relation_type
    );
    println!("  Strategy:       {}", plan.strategy);
    if let Some(ref slot) = plan.selected_slot {
        println!("  Selected Slot:  {slot}");
    }
    println!("  Estimated Rows: {}", plan.estimated_rows);
    if plan.uses_tabling {
        println!("  Tabling:        enabled (recursive fixpoint)");
    }
    for clause in &plan.clauses {
        println!(
            "  Clause #{}: {} {}",
            clause.clause_index + 1,
            clause.head,
            if clause.recursive { "[recursive]" } else { "" }
        );
        for st in &clause.steps {
            println!(
                "    {}. [{} prio={}] {} -> {}",
                st.order, st.kind, st.priority, st.atom, st.strategy
            );
        }
    }
    if analyze {
        println!(
            "  Actual:         {} row(s), {} step(s), {} us",
            plan.actual_rows.unwrap_or(0),
            plan.actual_steps.unwrap_or(0),
            plan.elapsed_us.unwrap_or(0)
        );
    }
    for rec in &plan.recommendations {
        println!("  Hint: {rec}");
    }
    Ok(())
}

fn cmd_analyze(
    config: NucleoConfig,
    file: PathBuf,
    impact_rel: Option<String>,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let report = net.analyze_rules();
    let impact = match impact_rel {
        Some(ref rel) => Some(net.impact_analysis(rel).map_err(|e| e.to_string())?),
        None => None,
    };
    if json {
        let base = analysis_report_to_json(&report);
        if let Some(ref imp) = impact {
            let trimmed = base.trim_end_matches('}');
            println!("{trimmed},\"impact\":{}}}", impact_report_to_json(imp));
        } else {
            println!("{base}");
        }
        return Ok(());
    }
    println!("=== Static Analysis ({}) ===", file.display());
    println!("  Stratified:      {}", report.stratified);
    println!("  Dependency Edges: {}", report.edges.len());
    println!("  Conflicts:       {}", report.conflicts.len());
    println!("  Rule Cycles:     {}", report.rule_cycles.len());
    if !report.strata.is_empty() {
        println!("  Strata:");
        for (pred, st) in &report.strata {
            println!("    stratum {st}: {pred}");
        }
    }
    for c in &report.conflicts {
        println!(
            "  CONFLICT ({} vs {} on {}): {}",
            c.rule_a, c.rule_b, c.target_relation, c.reason
        );
    }
    for w in &report.warnings {
        println!("  WARNING: {w}");
    }
    if let Some(ref imp) = impact {
        println!("\n=== Impact Analysis for '{}' ===", imp.relation);
        println!("  Direct VRs:       {:?}", imp.direct_vrs);
        println!("  Transitive VRs:   {:?}", imp.transitive_vrs);
        println!("  Direct Rules:     {:?}", imp.direct_rules);
        println!("  Transitive Rules: {:?}", imp.transitive_rules);
        println!("  Affected Rels:    {:?}", imp.affected_relations);
    }
    Ok(())
}

fn cmd_test(
    config: NucleoConfig,
    file: PathBuf,
    run_rules: bool,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, run_rules)?;
    let suite = net.run_tests();
    if json {
        println!("{}", test_suite_report_to_json(&suite));
    } else {
        println!(
            "Running {} embedded TEST(s) from '{}': {} passed, {} failed",
            suite.total,
            file.display(),
            suite.passed,
            suite.failed
        );
        for r in &suite.results {
            let tag = if r.passed { "PASS" } else { "FAIL" };
            println!("  [{tag}] {} ({} step(s)): {}", r.name, r.steps, r.message);
        }
    }
    if suite.failed > 0 {
        Err(format!("{} embedded test(s) failed", suite.failed))
    } else {
        Ok(())
    }
}

fn cmd_matrix_check(
    config: NucleoConfig,
    file: PathBuf,
    row_class: Option<String>,
    col_class: Option<String>,
    include_derived: bool,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let mut user_classes: Vec<String> = net
        .classes()
        .filter(|c| !c.is_nucleo)
        .map(|c| c.name.clone())
        .collect();
    user_classes.sort();

    let rc = row_class
        .or_else(|| user_classes.first().cloned())
        .ok_or_else(|| "no user classes found in .AB file".to_string())?;
    let cc = col_class.unwrap_or_else(|| rc.clone());

    let proj = net
        .project_matrix_graph(&MatrixGraphFilter {
            row_class: rc,
            col_class: cc,
            include_derived,
            ..MatrixGraphFilter::default()
        })
        .map_err(|e| e.to_string())?;
    let verify = net.verify_matrix_graph(&proj);

    if json {
        println!(
            "{{\"file\":{},\"row_class\":{},\"col_class\":{},\"denominator\":{},\"verify\":{}}}",
            json_str(&file.display().to_string()),
            json_str(&proj.row_class),
            json_str(&proj.col_class),
            coverage_denominator_to_json(&proj.denominator),
            matrix_verify_report_to_json(&verify)
        );
    } else {
        println!(
            "Graph-Matrix check for '{}' ({} x {}): {}",
            file.display(),
            proj.row_class,
            proj.col_class,
            if verify.all_ok { "PASS" } else { "FAIL" }
        );
        println!(
            "  Edges: {} total ({} direct, {} derived) | Coverage: {}",
            proj.denominator.discovered,
            proj.denominator.direct_count,
            proj.denominator.derived_count,
            proj.denominator.coverage_summary
        );
        println!(
            "  Gates: reversible={} unique_ids={} unique_anchors={} paths_ok={} indep_review={}",
            verify.reversible_ok,
            verify.unique_ids_ok,
            verify.unique_anchors_ok,
            verify.paths_compatible_ok,
            verify.independent_review_ok
        );
        for w in &verify.warnings {
            println!("  [WARN] {w}");
        }
        for e in &verify.errors {
            println!("  [ERR]  {e}");
        }
    }

    if verify.all_ok {
        Ok(())
    } else {
        Err(format!(
            "Graph-Matrix verification failed ({} error(s))",
            verify.errors.len()
        ))
    }
}

fn cmd_trust_keygen(
    passphrase: Option<String>,
    seed_hex: Option<String>,
    json: bool,
) -> Result<(), String> {
    let kp = if let Some(seed) = seed_hex {
        Ed25519Keypair::from_seed_hex(&seed)?
    } else if let Some(pass) = passphrase {
        let (actor, secret) = pass.split_once(':').unwrap_or(("actor", pass.as_str()));
        Ed25519Keypair::from_passphrase(actor, secret)
    } else {
        Ed25519Keypair::generate()
    };
    if json {
        println!(
            "{{\"algorithm\":\"Ed25519-RFC8032\",\"public_key_hex\":{},\"seed_hex\":{}}}",
            json_str(&kp.public_key_hex()),
            json_str(&kp.seed_hex())
        );
    } else {
        println!("Ed25519 (RFC 8032) Keypair:");
        println!("  public_key_hex: {}", kp.public_key_hex());
        println!("  seed_hex:       {}", kp.seed_hex());
    }
    Ok(())
}

fn cmd_trust_sign(
    seed_hex: Option<String>,
    message: Option<String>,
    json: bool,
) -> Result<(), String> {
    let seed = seed_hex.ok_or("missing --seed-hex=<64-hex-chars>")?;
    let msg = message.ok_or("missing --message=<text>")?;
    let kp = Ed25519Keypair::from_seed_hex(&seed)?;
    let sig = kp.sign_hex(msg.as_bytes());
    if json {
        println!(
            "{{\"public_key_hex\":{},\"signature_hex\":{}}}",
            json_str(&kp.public_key_hex()),
            json_str(&sig)
        );
    } else {
        println!("public_key_hex: {}", kp.public_key_hex());
        println!("signature_hex:  {sig}");
    }
    Ok(())
}

fn cmd_trust_verify(
    pubkey: Option<String>,
    message: Option<String>,
    sig: Option<String>,
    json: bool,
) -> Result<(), String> {
    let pk = pubkey.ok_or("missing --pubkey=<64-hex-chars>")?;
    let msg = message.ok_or("missing --message=<text>")?;
    let sig_hex = sig.ok_or("missing --sig=<128-hex-chars>")?;
    let res = verify_signature_hex(&pk, msg.as_bytes(), &sig_hex);
    if json {
        match &res {
            Ok(()) => println!("{{\"valid\":true}}"),
            Err(e) => println!("{{\"valid\":false,\"error\":{}}}", json_str(e)),
        }
    } else {
        match &res {
            Ok(()) => println!("Ed25519 verification: VALID"),
            Err(e) => println!("Ed25519 verification: INVALID ({e})"),
        }
    }
    res
}

fn cmd_trust_verify_bundle(file: PathBuf, json: bool) -> Result<(), String> {
    let raw = fs::read_to_string(&file)
        .map_err(|e| format!("failed to read '{}': {e}", file.display()))?;
    let parsed = parse_json(&raw).map_err(|e| format!("invalid JSON: {e}"))?;
    let check = verify_auditor_bundle_json(&parsed);
    if json {
        println!("{}", auditor_bundle_check_to_json(&check));
    } else {
        println!(
            "Auditor bundle '{}' verification: {}",
            file.display(),
            if check.valid { "VALID" } else { "INVALID" }
        );
        println!(
            "  bundle_sha256_valid={} events_checked={} valid_event_sigs={} bundle_sig_valid={:?}",
            check.bundle_sha256_valid,
            check.checked_events,
            check.valid_event_signatures,
            check.bundle_signature_valid
        );
        for err in &check.errors {
            println!("  [ERR] {err}");
        }
    }
    if check.valid {
        Ok(())
    } else {
        Err(format!(
            "Auditor bundle verification failed ({} error(s))",
            check.errors.len()
        ))
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_explain_levels(
    config: NucleoConfig,
    file: PathBuf,
    fact_id: Option<String>,
    query: Option<String>,
    why_not: Option<String>,
    is_event: bool,
    level: Option<String>,
    locale: String,
    run_rules: bool,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, run_rules)?;
    let fid = match fact_id {
        Some(s) => {
            let n = s
                .parse::<u64>()
                .map_err(|_| format!("invalid --fact-id '{s}'"))?;
            Some(FactId::new(n).ok_or("fact_id must be > 0")?)
        }
        None => None,
    };
    let parsed_level = match level.as_deref() {
        None | Some("all") | Some("") => None,
        Some(raw) => Some(AudienceLevel::parse(raw).ok_or_else(|| {
            format!("unknown --level '{raw}' (executive|manager|analyst|evidence|auditor|all)")
        })?),
    };
    let rep = net
        .project_provenance_levels(&ProvenanceLevelsRequest {
            fact_id: fid,
            query,
            why_not_expr: why_not,
            is_event,
            level: parsed_level,
            locale,
            ..Default::default()
        })
        .map_err(|e| e.to_string())?;
    if json {
        println!("{}", provenance_levels_report_to_json(&rep));
    } else {
        println!(
            "5-Level Provenance ({}) — Verdict: {}",
            rep.target_summary, rep.verdict
        );
        if let Some(ref e) = rep.executive {
            println!(
                "[1. Executive] {} (conf {:.0}%, {})",
                e.summary,
                e.confidence_score * 100.0,
                e.escalation_decision
            );
        }
        if let Some(ref m) = rep.manager {
            println!("[2. Manager]   {}", m.operational_summary);
        }
        if let Some(ref a) = rep.analyst {
            println!(
                "[3. Analyst]   rows={} traces={} trees={}",
                a.matched_rows.len(),
                a.execution_trace.len(),
                a.derivation_trees.len()
            );
        }
        if let Some(ref ev) = rep.evidence {
            println!(
                "[4. Evidence]  facts={} anchors={}",
                ev.supporting_facts.len(),
                ev.source_anchors.len()
            );
        }
        if let Some(ref aud) = rep.auditor {
            println!(
                "[5. Auditor]   sha256={} ledger_valid={} sigs={}",
                aud.bundle_sha256, aud.trust_ledger_valid, aud.checked_signatures
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_docs(
    config: NucleoConfig,
    file: PathBuf,
    format: String,
    locale: String,
    title: Option<String>,
    out_path: Option<PathBuf>,
    signing_seed_hex: Option<String>,
    signer_id: Option<String>,
    include_mermaid: bool,
    include_matrix_graph: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let opts = LivingDocOptions {
        title: title.or_else(|| Some(format!("Living Spec — {}", file.display()))),
        locale,
        include_matrix_graph,
        include_trust_appendix: true,
        include_mermaid,
        signing_seed_hex,
        signer_id,
        ..LivingDocOptions::default()
    };
    let rep = net
        .generate_living_documentation(&opts)
        .map_err(|e| e.to_string())?;
    let payload = match format.trim().to_ascii_lowercase().as_str() {
        "html" => rep.html,
        "json" => living_doc_report_to_json(&rep),
        "md" | "markdown" => rep.markdown,
        other => {
            return Err(format!(
                "unsupported --format='{other}' (expected md, html, or json)"
            ));
        }
    };
    if let Some(path) = out_path {
        fs::write(&path, &payload)
            .map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
        println!(
            "Wrote Living Documentation ({}, {} bytes, sha256={}) to '{}'",
            format,
            payload.len(),
            rep.doc_sha256,
            path.display()
        );
    } else {
        print!("{payload}");
        if !payload.ends_with('\n') {
            println!();
        }
    }
    Ok(())
}

fn cmd_dataflow(
    config: NucleoConfig,
    file: PathBuf,
    rule_filter: Option<String>,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let mut graphs = net.list_dataflow_graphs();
    if let Some(ref wanted) = rule_filter {
        graphs.retain(|g| {
            g.name.eq_ignore_ascii_case(wanted)
                || g.name
                    .split('#')
                    .next()
                    .is_some_and(|base| base.eq_ignore_ascii_case(wanted))
        });
    }
    if json {
        let items: Vec<String> = graphs.iter().map(dataflow_graph_to_json).collect();
        println!(
            "{{\"file\":{},\"count\":{},\"graphs\":[{}]}}",
            json_str(&file.display().to_string()),
            items.len(),
            items.join(",")
        );
    } else {
        println!(
            "=== Visual Dataflow Graphs in '{}' ({} total) ===",
            file.display(),
            graphs.len()
        );
        for g in &graphs {
            println!(
                "\n[{}] {} (priority={}, enabled={}, nodes={}, edges={})",
                g.kind.as_str().to_uppercase(),
                g.name,
                g.priority,
                g.enabled,
                g.nodes.len(),
                g.edges.len()
            );
            println!("  RU:  {}", g.narrative_ru);
            println!("  DDL: {}", g.canonical_ddl);
        }
    }
    Ok(())
}

fn cmd_export_sql(
    config: NucleoConfig,
    file: PathBuf,
    dialect_raw: String,
    out_path: Option<PathBuf>,
    json: bool,
) -> Result<(), String> {
    let dialect = SqlDialect::parse(&dialect_raw).ok_or_else(|| {
        format!("unsupported --dialect='{dialect_raw}' (expected 'sqlite' or 'postgres')")
    })?;
    let (net, _) = load_file_into_network(config, &file, false)?;
    let ws_id = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("workspace");
    let rep = export_network_sql(&net, ws_id, ws_id, 1, dialect);
    let payload = if json {
        sql_export_report_to_json(&rep)
    } else {
        rep.sql
    };
    if let Some(path) = out_path {
        fs::write(&path, &payload)
            .map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
        println!(
            "Wrote {} SQL dump ({} bytes, sha256={}) to '{}'",
            dialect.as_str(),
            payload.len(),
            rep.sql_sha256,
            path.display()
        );
    } else {
        print!("{payload}");
        if !payload.ends_with('\n') {
            println!();
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_ingest(
    config: NucleoConfig,
    doc_file: PathBuf,
    into_ab: Option<PathBuf>,
    format_raw: String,
    mode_raw: String,
    version: String,
    out_ab: Option<PathBuf>,
    json: bool,
) -> Result<(), String> {
    let format = DocumentFormat::parse(&format_raw)
        .ok_or_else(|| format!("unsupported --format='{format_raw}' (auto|md|csv|json|txt)"))?;
    let mode = IngestMode::parse(&mode_raw)
        .ok_or_else(|| format!("unsupported --mode='{mode_raw}' (l2|direct)"))?;
    let content = fs::read_to_string(&doc_file)
        .map_err(|e| format!("failed to read '{}': {e}", doc_file.display()))?;
    let filename = doc_file
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.md")
        .to_string();

    let mut net = match into_ab {
        Some(ref path) => load_file_into_network(config, path, false)?.0,
        None => Network::with_config(config).map_err(|e| e.to_string())?,
    };
    let req = DocumentIngestRequest {
        filename,
        format,
        content,
        version,
        mode,
        ..DocumentIngestRequest::default()
    };
    let rep = net.ingest_document(&req).map_err(|e| e.to_string())?;
    if let Some(out_path) = out_ab {
        let ddl = export_ddl(&net);
        fs::write(&out_path, ddl)
            .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;
    }
    if json {
        println!("{}", document_ingest_report_to_json(&rep));
    } else {
        println!(
            "Ingested '{}' ({}, {}, mode={}): {} section(s), {} candidate(s), {} L2 planted, {} direct facts, {} drifted anchor(s) ({} stale)",
            rep.filename,
            rep.detected_format.as_str(),
            rep.version,
            rep.mode.as_str(),
            rep.sections.len(),
            rep.candidates.len(),
            rep.planted_l2_cell_ids.len(),
            rep.asserted_facts_count,
            rep.changed_anchors.len(),
            rep.total_marked_stale
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_cartridge_export(
    config: NucleoConfig,
    file: PathBuf,
    cartridge_id: Option<String>,
    name: Option<String>,
    domain: String,
    seed_hex: Option<String>,
    passphrase: Option<String>,
    signer: Option<String>,
    out_path: Option<PathBuf>,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("custom-cartridge")
        .to_string();
    let cid = cartridge_id.unwrap_or_else(|| stem.clone());
    let cname = name.unwrap_or(stem);
    let derived_seed = seed_hex.or_else(|| {
        passphrase.map(|p| {
            let who = signer.as_deref().unwrap_or("cartridge_author");
            Ed25519Keypair::from_passphrase(who, &p).seed_hex()
        })
    });
    let author = signer.clone().unwrap_or_else(|| "abrial-cli".to_string());
    let pack = DomainCartridgePack::export_from_network(
        &net,
        &cid,
        &cname,
        "1.0.0",
        &domain,
        &format!("Exported from {}", file.display()),
        &author,
        0,
        signer,
        derived_seed.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    let payload = pack.to_json();
    if let Some(path) = out_path {
        fs::write(&path, &payload)
            .map_err(|e| format!("failed to write '{}': {e}", path.display()))?;
        println!(
            "Exported cartridge '{}' (sha256={}, signed={}) to '{}'",
            pack.cartridge_id,
            pack.pack_sha256,
            pack.signature_hex.is_some(),
            path.display()
        );
    } else {
        println!("{payload}");
    }
    Ok(())
}

fn cmd_cartridge_verify(pack_file: PathBuf, json: bool) -> Result<(), String> {
    let raw = fs::read_to_string(&pack_file)
        .map_err(|e| format!("failed to read '{}': {e}", pack_file.display()))?;
    let val = parse_json(&raw).map_err(|e| format!("invalid JSON: {e}"))?;
    let pack = DomainCartridgePack::parse_and_verify(&val)?;
    if json {
        println!(
            "{{\"valid\":true,\"cartridge_id\":{},\"name\":{},\"version\":{},\"domain\":{},\"pack_sha256\":{},\"ed25519_verified\":{},\"signer_id\":{}}}",
            json_str(&pack.cartridge_id),
            json_str(&pack.name),
            json_str(&pack.version),
            json_str(&pack.domain),
            json_str(&pack.pack_sha256),
            pack.signature_hex.is_some(),
            json_opt_str(pack.signer_id.as_deref())
        );
    } else {
        println!(
            "OK cartridge '{}' v{} ({}) — sha256={}, ed25519_verified={}",
            pack.cartridge_id,
            pack.version,
            pack.domain,
            pack.pack_sha256,
            pack.signature_hex.is_some()
        );
    }
    Ok(())
}

fn collect_code_inputs(paths: &[PathBuf]) -> Result<Vec<CodeFileInput>, String> {
    fn walk(p: &PathBuf, out: &mut Vec<CodeFileInput>) -> Result<(), String> {
        if p.is_file() {
            let content = fs::read_to_string(p)
                .map_err(|e| format!("failed to read '{}': {e}", p.display()))?;
            out.push(CodeFileInput {
                path: p.display().to_string(),
                content,
                language: CodeLanguage::Auto,
            });
            return Ok(());
        }
        if p.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(p)
                .map_err(|e| format!("failed to list '{}': {e}", p.display()))?
                .filter_map(|e| e.ok().map(|d| d.path()))
                .collect();
            entries.sort();
            for entry in entries {
                let name = entry.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name.starts_with('.')
                    || matches!(name, "node_modules" | "target" | "dist" | "vendor")
                {
                    continue;
                }
                if entry.is_dir() {
                    walk(&entry, out)?;
                } else if entry.is_file() {
                    let lower = name.to_ascii_lowercase();
                    if lower.ends_with(".go")
                        || lower.ends_with(".kt")
                        || lower.ends_with(".kts")
                        || lower.ends_with(".php")
                        || lower.ends_with(".rb")
                        || lower.ends_with(".ex")
                        || lower.ends_with(".exs")
                        || lower.ends_with(".rs")
                        || lower.ends_with(".ts")
                        || lower.ends_with(".tsx")
                        || lower.ends_with(".js")
                        || lower.ends_with(".py")
                    {
                        if let Ok(content) = fs::read_to_string(&entry) {
                            out.push(CodeFileInput {
                                path: entry.display().to_string(),
                                content,
                                language: CodeLanguage::Auto,
                            });
                        }
                    }
                }
            }
            return Ok(());
        }
        Err(format!("path '{}' does not exist", p.display()))
    }
    let mut files = Vec::new();
    for p in paths {
        walk(p, &mut files)?;
    }
    if files.is_empty() {
        return Err("no supported source files found under given path(s)".to_string());
    }
    Ok(files)
}

fn cmd_code_grep(
    pattern: &str,
    paths: &[PathBuf],
    ignore_case: bool,
    exclude_comments: bool,
    json: bool,
) -> Result<(), String> {
    let files = collect_code_inputs(paths)?;
    let rep = code_grep_scope(&files, pattern, ignore_case, exclude_comments)
        .map_err(|e| e.to_string())?;
    if json {
        println!("{}", code_grep_scope_report_to_json(&rep));
    } else {
        println!(
            "=== Stage 1 Scope-Grep '{}' ({}/{} files, {} hits, {} comment/string hits) ===",
            rep.pattern,
            rep.files_matched,
            rep.files_scanned,
            rep.total_hit_lines,
            rep.false_positive_comment_hits
        );
        for m in &rep.matches {
            println!("\n--- {} ({}) ---", m.path, m.language.as_str());
            print!("{}", m.rendered_context);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_code_scan(
    config: NucleoConfig,
    paths: &[PathBuf],
    into_ab: Option<PathBuf>,
    mode_flag: Option<String>,
    custom_pattern: Option<String>,
    inside_scope: Option<String>,
    service_name: Option<String>,
    version: String,
    out_ab: Option<PathBuf>,
    json: bool,
) -> Result<(), String> {
    let files = collect_code_inputs(paths)?;
    if into_ab.is_none() && out_ab.is_none() && mode_flag.is_none() {
        let rep = code_structural_match(
            &files,
            &StructuralMatchOptions {
                custom_pattern,
                inside_scope,
                service_name,
            },
        )
        .map_err(|e| e.to_string())?;
        if json {
            println!("{}", structural_scan_report_to_json(&rep));
        } else {
            println!(
                "=== Stage 2 Structural Scan ({} files): raw={} -> confirmed={} (rejected {} FPs, {}%) ===",
                rep.files_scanned,
                rep.stage1_raw_candidates,
                rep.stage2_confirmed_matches,
                rep.rejected_false_positives,
                rep.false_positive_reduction_pct
            );
            for m in &rep.matches {
                println!(
                    "  [{}] {}:L{} ({}) caps={:?}",
                    m.rule_id, m.file, m.line, m.enclosing_scope, m.captures
                );
            }
            for w in &rep.macro_or_dynamic_warnings {
                println!("  WARN: {w}");
            }
        }
        return Ok(());
    }

    let mode_raw = mode_flag.unwrap_or_else(|| "l2".to_string());
    let mode = IngestMode::parse(&mode_raw)
        .ok_or_else(|| format!("unsupported --mode='{mode_raw}' (expected l2|direct)"))?;
    let mut net = match into_ab {
        Some(ref p) => load_file_into_network(config, p, false)?.0,
        None => Network::with_config(config).map_err(|e| e.to_string())?,
    };
    let req = CodeScanIngestRequest {
        files,
        service_name,
        version,
        mode,
        custom_pattern,
        inside_scope,
        ..CodeScanIngestRequest::default()
    };
    let rep = net.ingest_code_scan(&req).map_err(|e| e.to_string())?;
    if let Some(out_path) = out_ab {
        fs::write(&out_path, export_ddl(&net))
            .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;
    }
    if json {
        println!("{}", code_scan_ingest_report_to_json(&rep));
    } else {
        println!(
            "CodeScan ingested ({}): confirmed={} (rejected {} FPs), L2={}, direct_facts={}, drifted={}",
            rep.mode.as_str(),
            rep.scan.stage2_confirmed_matches,
            rep.scan.rejected_false_positives,
            rep.planted_l2_cell_ids.len(),
            rep.asserted_facts_count,
            rep.changed_anchors.len()
        );
    }
    Ok(())
}

fn cmd_pipeline_list(json: bool) -> Result<(), String> {
    let presets = builtin_pipeline_presets();
    if json {
        let items: Vec<String> = presets.iter().map(PipelineSpec::to_json).collect();
        println!(
            "{{\"count\":{},\"pipelines\":[{}]}}",
            items.len(),
            items.join(",")
        );
    } else {
        println!(
            "=== Built-in 4-Stage Pipeline Macros ({}) ===",
            presets.len()
        );
        for p in &presets {
            println!(
                "  - {} ({} steps, domain={}): {}",
                p.pipeline_id,
                p.steps.len(),
                p.domain,
                p.title
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_pipeline_run(
    config: NucleoConfig,
    target: &str,
    into_ab: Option<PathBuf>,
    dry_run: bool,
    out_md: Option<PathBuf>,
    out_html: Option<PathBuf>,
    out_ab: Option<PathBuf>,
    json: bool,
) -> Result<(), String> {
    let spec = if let Some(preset) = builtin_pipeline_presets()
        .into_iter()
        .find(|p| p.pipeline_id == target)
    {
        preset
    } else {
        let raw = fs::read_to_string(target)
            .map_err(|e| format!("failed to read pipeline '{target}': {e}"))?;
        let val = parse_json(&raw).map_err(|e| format!("invalid pipeline JSON: {e}"))?;
        PipelineSpec::parse_json(&val)?
    };
    let mut net = match into_ab {
        Some(ref path) => load_file_into_network(config, path, false)?.0,
        None => Network::with_config(config).map_err(|e| e.to_string())?,
    };
    let rep = run_pipeline(&mut net, &spec, dry_run, 0);
    if let Some(p) = out_md {
        fs::write(&p, &rep.compiled_markdown)
            .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
    }
    if let Some(p) = out_html {
        fs::write(&p, &rep.compiled_html)
            .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
    }
    if let Some(p) = out_ab {
        fs::write(&p, export_ddl(&net))
            .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
    }
    if json {
        println!("{}", pipeline_run_report_to_json(&rep));
    } else {
        println!(
            "=== Pipeline '{}' ({}) — {}/{} ok, {} warn, {} err, sha256={} ===",
            rep.pipeline_id,
            if rep.dry_run { "dry-run" } else { "applied" },
            rep.steps_ok,
            rep.steps_total,
            rep.steps_warn,
            rep.steps_error,
            &rep.report_sha256[..16]
        );
        for s in &rep.steps {
            println!(
                "  [{} | {}] {} -> {}",
                s.status.to_uppercase(),
                s.stage_label,
                s.title,
                s.summary
            );
        }
    }
    if !rep.all_ok {
        return Err(format!(
            "pipeline '{}' completed with {} error step(s)",
            rep.pipeline_id, rep.steps_error
        ));
    }
    Ok(())
}

fn cmd_formal_audit(
    config: NucleoConfig,
    file: PathBuf,
    expr: Option<String>,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let rep = net
        .audit_axiom_footprint(expr.as_deref(), true)
        .map_err(|e| e.to_string())?;
    if json {
        println!("{}", formal_audit_report_to_json(&rep));
    } else {
        println!(
            "=== Stage 17 Formal Audit (Dual-Axis) ===\n  Verdict:        {}\n  Axis 1 Kernel:  {} (tests={}/{}, stratified={})\n  Axis 2 Source:  {} (aligned={}, discrepancies={})\n  Footprint:      proven={}, @[megatheorem]={}, unverified={}, stale={}, refuted={}",
            rep.overall_verdict,
            rep.kernel_status,
            rep.tests_passed,
            rep.tests_total,
            rep.stratified,
            rep.source_faithfulness_status,
            rep.aligned_claims_count,
            rep.discrepancy_count,
            rep.proven_facts_count,
            rep.megatheorem_axioms_count,
            rep.unverified_leaves_count,
            rep.stale_leaves_count,
            rep.refuted_leaves_count
        );
        for ax in &rep.axioms {
            println!(
                "  AXIOM [{}] {} :: {}",
                ax.foundation_kind.as_str(),
                ax.lean_axiom_name,
                ax.fact_display
            );
        }
        for d in &rep.discrepancies {
            println!(
                "  DISCREPANCY [{}] {} ({}#{}) auditor={}: {}",
                d.verdict.as_str(),
                d.claim_id,
                d.source_file,
                d.source_anchor,
                d.auditor_id,
                d.note
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_formal_export_lean4(
    config: NucleoConfig,
    file: PathBuf,
    out_lean: Option<PathBuf>,
    out_yaml: Option<PathBuf>,
    signer: Option<String>,
    passphrase: Option<String>,
    seed_hex: Option<String>,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let ws_name = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("abrial_kb");
    let resolved_seed = if seed_hex.is_some() {
        seed_hex
    } else if let Some(pass) = passphrase {
        let sid = signer.as_deref().unwrap_or("formal_auditor");
        Some(Ed25519Keypair::from_passphrase(sid, &pass).seed_hex())
    } else {
        None
    };
    let bundle = net
        .export_lean4_bundle(ws_name, 0, signer, resolved_seed.as_deref())
        .map_err(|e| e.to_string())?;
    if let Some(ref p) = out_lean {
        fs::write(p, &bundle.lean_code)
            .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
    }
    if let Some(ref p) = out_yaml {
        fs::write(p, &bundle.formalization_yaml)
            .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
    }
    if json {
        println!("{}", lean4_export_bundle_to_json(&bundle));
    } else if out_lean.is_none() && out_yaml.is_none() {
        print!("{}", bundle.lean_code);
    } else {
        println!(
            "Exported Lean 4 module '{}' (no_sorry={}, classes={}, links={}, facts={}, axioms={}, sha256={})",
            bundle.module_name,
            bundle.no_sorry,
            bundle.classes_exported,
            bundle.links_exported,
            bundle.facts_exported,
            bundle.megatheorem_axioms_count,
            &bundle.lean_sha256[..16]
        );
    }
    Ok(())
}

fn cmd_a2ui_catalogs(json: bool) -> Result<(), String> {
    let cats = builtin_a2ui_catalogs();
    if json {
        println!("{}", a2ui_catalogs_to_json(&cats));
    } else {
        println!(
            "=== Google A2UI 1.0 Registered Catalogs ({}) ===",
            cats.len()
        );
        for c in &cats {
            println!(
                "  - {} (v{}, {} components, {} functions): {}",
                c.catalog_id,
                c.protocol_version,
                c.components.len(),
                c.functions.len(),
                c.title
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_a2ui_render(
    config: NucleoConfig,
    file: PathBuf,
    surface: String,
    class_name: Option<String>,
    signer: Option<String>,
    passphrase: Option<String>,
    out: Option<PathBuf>,
    json: bool,
) -> Result<(), String> {
    let (net, _) = load_file_into_network(config, &file, false)?;
    let ws_name = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("abrial_kb");
    let seed = passphrase.map(|p| {
        let sid = signer.as_deref().unwrap_or("abrial_kernel");
        Ed25519Keypair::from_passphrase(sid, &p).seed_hex()
    });
    let bundle = net
        .generate_a2ui_surface(
            &surface,
            ws_name,
            class_name.as_deref(),
            signer,
            seed.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    if let Some(ref p) = out {
        fs::write(p, &bundle.messages_json)
            .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
    }
    if json {
        println!("{}", a2ui_surface_bundle_to_json(&bundle));
    } else if out.is_none() {
        println!("{}", bundle.messages_json);
    } else {
        println!(
            "Rendered A2UI {} surface '{}' ({}, catalogs={}, sha256={})",
            bundle.protocol_version,
            bundle.surface_id,
            bundle.mime_type,
            bundle.catalogs.join("+"),
            &bundle.surface_sha256[..16]
        );
    }
    Ok(())
}

fn cmd_a2ui_validate(file: PathBuf, caller_raw: String, json: bool) -> Result<(), String> {
    let caller = A2uiCallerKind::parse(&caller_raw)
        .ok_or_else(|| format!("invalid --caller='{caller_raw}' (expected agent|renderer)"))?;
    let raw = fs::read_to_string(&file)
        .map_err(|e| format!("failed to read '{}': {e}", file.display()))?;
    let val = parse_json(&raw).map_err(|e| format!("invalid JSON: {e}"))?;
    let rep = validate_a2ui_stream(&val, caller);
    if json {
        println!("{}", a2ui_validation_report_to_json(&rep));
    } else {
        println!(
            "A2UI 1.0 Validation: valid={} (messages={}, blocked_calls={}, issues={})",
            rep.valid,
            rep.messages_checked,
            rep.blocked_function_calls,
            rep.issues.len()
        );
        for i in &rep.issues {
            println!(
                "  [{} #{}: {}] {}",
                i.severity.to_uppercase(),
                i.message_index,
                i.code,
                i.message
            );
        }
    }
    if !rep.valid {
        return Err(format!(
            "A2UI 1.0 stream '{}' failed validation ({} issue(s))",
            file.display(),
            rep.issues.len()
        ));
    }
    Ok(())
}
