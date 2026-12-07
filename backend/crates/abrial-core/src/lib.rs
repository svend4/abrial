pub mod a2ui;
pub mod actor_context;
pub mod ai2dtab;
pub mod analysis;
pub mod cartridge;
pub mod code_scan;
pub mod crdt;
pub mod custom_prim;
pub mod dataflow;
pub mod ddl;
pub mod dialog4;
pub mod ed25519;
pub mod error;
pub mod explain;
pub mod explain_levels;
pub mod formal_audit;
pub mod graph;
pub mod ids;
pub mod json;
pub mod living_docs;
pub mod matrix_graph;
pub mod mcp;
pub mod merge;
pub mod nav;
pub mod neuro;
pub mod nucleo;
pub mod primitives;
pub mod prob_causal;
pub mod provenance;
pub mod rules;
pub mod schema;
pub mod sha256;
pub mod sql_export;
pub mod storage;
pub mod temporal;
pub mod trust;
pub mod tx;
pub mod ukif;
pub mod views;
pub mod vr;

pub use a2ui::{
    a2ui_catalogs_to_json, a2ui_surface_bundle_to_json, a2ui_validation_report_to_json,
    builtin_a2ui_catalogs, redact_data_model_for_agent, validate_a2ui_stream, A2uiCallerKind,
    A2uiCatalog, A2uiComponentDef, A2uiFunctionDef, A2uiRpcResult, A2uiSurfaceBundle,
    A2uiValidationIssue, A2uiValidationReport, AllowedCallers, A2UI_MIME_TYPE,
    A2UI_PROTOCOL_VERSION,
};
pub use ai2dtab::{CombineCardsReport, Matrix2D, MatrixAxisItem, MatrixCard};
pub use analysis::{AnalysisReport, DependencyEdge, ImpactReport, RuleConflict};
pub use cartridge::{
    builtin_cartridge_catalog, cartridge_install_report_to_json, doc_ingest_schema_ddl,
    document_ingest_report_to_json, CartridgeInstallReport, ChangedAnchorInfo, DocumentFormat,
    DocumentIngestReport, DocumentIngestRequest, DomainCartridgePack, ExtractedCandidate,
    IngestMode, IngestedSection,
};
pub use code_scan::{
    code_grep_scope, code_grep_scope_report_to_json, code_scan_ingest_report_to_json,
    code_scan_schema_ddl, code_scan_supported_languages_json, code_structural_match,
    parse_code_files_json, structural_scan_report_to_json, CodeFileInput, CodeGrepFileMatch,
    CodeGrepScopeReport, CodeLanguage, CodeScanIngestReport, CodeScanIngestRequest, ScopeSpan,
    SourceFileIndex, StructuralMatch, StructuralMatchOptions, StructuralScanReport,
};
pub use crdt::{CrdtConflict, CrdtOp, CrdtOpKind, CrdtReplica, CrdtSyncReport};
pub use custom_prim::{
    eval_custom_primitive, validate_custom_primitive, CustomPrimitiveDef, PrimParamSpec,
};
pub use dataflow::{
    association_clause_to_dataflow, compile_dataflow_to_ddl, parse_ddl_to_dataflow,
    parse_quantifier, quantifier_to_str, refresh_dataflow_graph, rule_ast_to_dataflow,
    DataflowEdge, DataflowEdgeKind, DataflowGraph, DataflowKind, DataflowLane, DataflowNode,
    DataflowPreviewReport,
};
pub use ddl::{
    export_ddl, export_ddl_scoped, load_ddl, load_statements, parse_ddl, parse_query_atom,
    ExportScope, LoadReport,
};
pub use dialog4::{
    ActionLogEntry, Dialog4AcceptContext, Dialog4CommandResult, Dialog4State, DistillReport,
    DraftCell, DraftCellStatus, StreamMessage,
};
pub use ed25519::{
    bytes_to_hex, hex_to_bytes_32, hex_to_bytes_64, sha512_bytes, sha512_hex,
    validate_public_key_bytes, validate_public_key_hex, verify_signature, verify_signature_hex,
    Ed25519Keypair,
};
pub use error::{AbrialError, AbrialResult};
pub use explain::{ExplainClausePlan, ExplainStep, QueryPlan};
pub use explain_levels::{
    compute_auditor_bundle_sha256, verify_auditor_bundle_json, AnalystProjection, AudienceLevel,
    AuditorBundleCheck, AuditorProjection, EvidenceFactItem, EvidenceProjection,
    ExecutiveProjection, GovernanceLineage, ManagerProjection, ProvenanceLevelsReport,
    ProvenanceLevelsRequest,
};
pub use formal_audit::{
    formal_audit_report_to_json, lean4_export_bundle_to_json, AxiomDependency, ClaimAuditItem,
    DiscrepancyEntry, FaithfulnessReviewInput, FaithfulnessVerdict, FormalAuditReport,
    LeafFoundationKind, Lean4ExportBundle,
};
pub use graph::{GraphEdge, GraphMode, GraphNode, GraphPayload, GraphQuery};
pub use ids::{AspectType, Categ, FactId, LinkType, NucleoConfig, ObjectId, Value};
pub use json::{parse_json, JsonValue};
pub use living_docs::{html_escape, LivingDocOptions, LivingDocReport};
pub use matrix_graph::{
    cells_to_edges, compare_matrix_graphs, compute_denominator, edges_to_cells, AnchorImpactReport,
    CoverageDenominator, EdgeKind, EpistemicStatus, MatrixGraphEdge, MatrixGraphFilter,
    MatrixGraphProjection, MatrixVerifyReport, PairwiseCellDiff, PairwiseCompareReport,
    PairwiseVerdict, SourceAnchor,
};
pub use matrix_graph::{AnchorDriftItem, AnchorDriftReport, AnchorMatch};
pub use mcp::{
    build_llm_distill_prompt, handle_mcp_jsonrpc, mcp_resources_catalog_json,
    mcp_tools_catalog_json, McpDispatchResult, MCP_PROTOCOL_VERSION,
};
pub use merge::{
    three_way_merge, MergeConflict, MergeConflictKind, MergeReport, MergeStats, MergeStrategy,
};
pub use nav::{AspectSummary, CursorPosition, NavVirtualArg, NavVirtualTuple};
pub use neuro::{
    compute_local_embedding, cosine_similarity, EitherObjOrVal, EmbeddingRecord, NlCompileReport,
    NlExampleOutcome, NlRuleExample, SemanticHit,
};
pub use nucleo::NucleoIds;
pub use primitives::PrimitiveOp;
pub use prob_causal::{
    ConfidenceEvalReport, ConfidenceFactors, EscalationDecision, FactConfidence,
    InterventionReport, RcaCandidate, RcaReport,
};
pub use provenance::{FactProvenance, WhyNotReport, WhyNotSuggestion};
pub use rules::{RuleExecOptions, TestCaseReport, TestSuiteReport, TxReport};
pub use schema::{
    AspectDef, AspectForm, AssociationDef, ClassColumnSpec, ClassDef, FactRecord, LinkDef,
    ObjectRecord, RuleDef,
};
pub use sha256::{sha256_bytes, sha256_hex};
pub use sql_export::{
    export_network_sql, sql_export_report_to_json, sql_quote, SqlDialect, SqlExportReport,
};
pub use storage::{AspectInput, Network, NetworkStats};
pub use temporal::{
    LtlFormula, LtlReport, LtlStepEval, PastNotPresentReport, SweepReport, TemporalMeta,
};
pub use trust::{
    canonical_trust_message, compute_trust_event_hash, verify_trust_store, ActorKind, ActorRecord,
    AppealOutcome, AppealRecord, AuditLedgerFilter, GovernanceProposal, InvalidTrustEvent,
    ProposalStatus, SignedTrustEvent, SigningProof, TrustRole, TrustStore, TrustVerificationReport,
    TRUST_GENESIS_HASH,
};
pub use tx::{Savepoint, TxTraceEvent};
pub use ukif::{export_ukif, import_ukif, UkifImportReport};
pub use views::{
    CellValue, ColumnViewSpec, FormFieldSpec, HypertablePage, HypertableQuery, HypertableRow,
    ObjectFormSpec, RefCandidate,
};
pub use vr::{DerivationNode, QueryArg, QueryOptions, QueryResult, QueryRow};
