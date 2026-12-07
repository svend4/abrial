//! Zero-dependency Abris 1 macro, template, scanner, and OOP method dispatch engine
//! layered cleanly on top of `abrial-core` (`abrisman.htm`, `abrisref.htm`).

pub mod aggregate;
pub mod ast;
mod builtins;
mod db_builtins;
pub mod library;
pub mod parser;
pub mod pipeline;
pub mod runtime;

pub use library::{
    delete_db_macro, ensure_macro_schema, get_db_macro, list_db_macros, upsert_db_macro,
    DbMacroRecord,
};
pub use parser::{parse_expr, parse_template, ParseError};
pub use pipeline::{
    builtin_pipeline_presets, pipeline_run_report_to_json, run_pipeline, PipelineRunReport,
    PipelineSpec, PipelineStep, PipelineStepResult,
};
pub use runtime::{
    eval_method, eval_template, oop_candidates, MacroError, MacroEvalReport, MacroOptions,
    MacroResult, DEFAULT_MAX_DEPTH, DEFAULT_MAX_OUTPUT_BYTES, DEFAULT_MAX_STEPS, HARD_MAX_STEPS,
};
