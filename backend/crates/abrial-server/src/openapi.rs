//! OpenAPI 3.1.0 specification (`GET /api/v1/openapi.json`) and self-contained offline
//! interactive API docs (`GET /api/v1/docs`) with zero external dependencies or CDN calls.

/// Returns a complete, valid OpenAPI 3.1.0 JSON specification of the Abrial HTTP API.
pub fn openapi_spec_json() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    format!(
        r#"{{
  "openapi": "3.1.0",
  "info": {{
    "title": "Abrial Semantic Active Database API",
    "version": "{ver}",
    "description": "Zero-dependency Rust semantic active database engine (Abrial v3.5): n-ary LINKs, reflexive Nucleo, VR associations, backtracking RULEs, CQRS Hypertables/Forms, DB-stored CUSTOM_PRIMITIVE plugins, UKIF v1.0, SHA-256 provenance, branches, and Prometheus metrics."
  }},
  "servers": [{{"url": "/api/v1", "description": "Default API v1 base"}}],
  "components": {{
    "securitySchemes": {{
      "bearerAuth": {{"type": "http", "scheme": "bearer"}},
      "apiKeyAuth": {{"type": "apiKey", "in": "header", "name": "X-API-Key"}}
    }}
  }},
  "paths": {{
    "/health": {{"get": {{"tags": ["System"], "summary": "Server health & workspace count", "responses": {{"200": {{"description": "Healthy"}}}}}}}},
    "/metrics": {{"get": {{"tags": ["System"], "summary": "Prometheus text exposition metrics (also at /metrics)", "responses": {{"200": {{"description": "Prometheus metrics"}}}}}}}},
    "/openapi.json": {{"get": {{"tags": ["System"], "summary": "OpenAPI 3.1.0 specification", "responses": {{"200": {{"description": "OpenAPI JSON"}}}}}}}},
    "/docs": {{"get": {{"tags": ["System"], "summary": "Offline interactive API documentation", "responses": {{"200": {{"description": "HTML docs"}}}}}}}},
    "/kb": {{
      "get": {{"tags": ["Knowledge Bases"], "summary": "List all knowledge bases", "responses": {{"200": {{"description": "Workspace list"}}}}}},
      "post": {{"tags": ["Knowledge Bases"], "summary": "Create a new knowledge base (Admin)", "responses": {{"201": {{"description": "Created"}}}}}}
    }},
    "/kb/{{id}}": {{
      "get": {{"tags": ["Knowledge Bases"], "summary": "Inspect workspace schema, rules, stats", "responses": {{"200": {{"description": "Workspace detail"}}}}}},
      "delete": {{"tags": ["Knowledge Bases"], "summary": "Delete workspace (Admin)", "responses": {{"200": {{"description": "Deleted"}}}}}}
    }},
    "/kb/{{id}}/ddl": {{
      "get": {{"tags": ["DDL & UKIF"], "summary": "Export canonical .AB DDL (optional ?scope=all|struct|data|classes|links)", "responses": {{"200": {{"description": "DDL text"}}}}}},
      "post": {{"tags": ["DDL & UKIF"], "summary": "Load .AB DDL statements into workspace", "responses": {{"200": {{"description": "Load report"}}}}}}
    }},
    "/kb/{{id}}/ukif": {{
      "get": {{"tags": ["DDL & UKIF"], "summary": "Export workspace as UKIF v1.0 JSON", "responses": {{"200": {{"description": "UKIF v1.0 JSON"}}}}}},
      "post": {{"tags": ["DDL & UKIF"], "summary": "Import UKIF v1.0 JSON (merge or replace)", "responses": {{"200": {{"description": "Import report"}}}}}}
    }},
    "/kb/{{id}}/views/class/{{class_name}}": {{
      "get": {{"tags": ["CQRS Views"], "summary": "Paginated CQRS hypertable driven by CLASS/LINK + 8 Nucleo UI links", "responses": {{"200": {{"description": "HypertablePage"}}}}}}
    }},
    "/kb/{{id}}/views/object/{{oid}}/form": {{
      "get": {{"tags": ["CQRS Views"], "summary": "Auto-generated editable object form grouped by ROOTATR/BODYATR", "responses": {{"200": {{"description": "ObjectFormSpec"}}}}}}
    }},
    "/kb/{{id}}/primitives": {{
      "get": {{"tags": ["Plugins"], "summary": "List built-in and DB-stored CUSTOM_PRIMITIVE plugins", "responses": {{"200": {{"description": "Primitives list"}}}}}},
      "post": {{"tags": ["Plugins"], "summary": "Register or update a DB-stored CUSTOM_PRIMITIVE", "responses": {{"201": {{"description": "Primitive saved"}}}}}}
    }},
    "/kb/{{id}}/primitives/{{name}}": {{
      "delete": {{"tags": ["Plugins"], "summary": "Delete a DB-stored CUSTOM_PRIMITIVE", "responses": {{"200": {{"description": "Deleted"}}}}}}
    }},
    "/kb/{{id}}/graph": {{"get": {{"tags": ["Graph & Data"], "summary": "Filtered hypergraph projection (ego-graph, hops, search)", "responses": {{"200": {{"description": "Graph payload"}}}}}}}},
    "/kb/{{id}}/facts": {{
      "get": {{"tags": ["Graph & Data"], "summary": "List ground facts", "responses": {{"200": {{"description": "Facts list"}}}}}},
      "post": {{"tags": ["Graph & Data"], "summary": "Assert ground fact through transactional rule engine", "responses": {{"201": {{"description": "TxReport"}}}}}}
    }},
    "/kb/{{id}}/facts/{{fid}}": {{"delete": {{"tags": ["Graph & Data"], "summary": "Retract fact (with HOLD cascade & rule checks)", "responses": {{"200": {{"description": "Retracted"}}}}}}}},
    "/kb/{{id}}/facts/{{fid}}/why": {{"get": {{"tags": ["Explainability"], "summary": "Persistent rule provenance for a derived fact", "responses": {{"200": {{"description": "FactProvenance"}}}}}}}},
    "/kb/{{id}}/events": {{"post": {{"tags": ["Graph & Data"], "summary": "Emit transient production rule event", "responses": {{"201": {{"description": "TxReport"}}}}}}}},
    "/kb/{{id}}/objects": {{
      "get": {{"tags": ["Graph & Data"], "summary": "List objects", "responses": {{"200": {{"description": "Objects list"}}}}}},
      "post": {{"tags": ["Graph & Data"], "summary": "Create named or anonymous object", "responses": {{"201": {{"description": "Created"}}}}}}
    }},
    "/kb/{{id}}/objects/{{oid}}": {{
      "patch": {{"tags": ["Graph & Data"], "summary": "Rename or update scalar value of an object", "responses": {{"200": {{"description": "Updated"}}}}}},
      "delete": {{"tags": ["Graph & Data"], "summary": "Delete object and cascading links", "responses": {{"200": {{"description": "Deleted"}}}}}}
    }},
    "/kb/{{id}}/query": {{"post": {{"tags": ["Query & Logic"], "summary": "Evaluate REAL / VIRT / PRIM / CUSTOM_PRIM query with optional derivation trace", "responses": {{"200": {{"description": "QueryResult"}}}}}}}},
    "/kb/{{id}}/explain": {{"post": {{"tags": ["Explainability"], "summary": "EXPLAIN / EXPLAIN ANALYZE query planner diagnostics", "responses": {{"200": {{"description": "QueryPlan"}}}}}}}},
    "/kb/{{id}}/why-not": {{"post": {{"tags": ["Explainability"], "summary": "Counterfactual Why-Not / What-If rollback analysis", "responses": {{"200": {{"description": "WhyNotReport"}}}}}}}},
    "/kb/{{id}}/analysis": {{"get": {{"tags": ["Static Analysis"], "summary": "Stratification, conflict detection, rule cycles, optional ?impact=<rel>", "responses": {{"200": {{"description": "AnalysisReport"}}}}}}}},
    "/kb/{{id}}/tests/run": {{"post": {{"tags": ["Static Analysis"], "summary": "Run all embedded Name:TEST(...) verification cases on clones", "responses": {{"200": {{"description": "TestSuiteReport"}}}}}}}},
    "/kb/{{id}}/rules/{{name}}": {{"patch": {{"tags": ["Query & Logic"], "summary": "Update rule priority or enabled state", "responses": {{"200": {{"description": "Updated rule"}}}}}}}},
    "/kb/{{id}}/provenance/verify": {{"get": {{"tags": ["Explainability"], "summary": "Verify SHA-256 hash-chain integrity of workspace journal", "responses": {{"200": {{"description": "ChainVerification"}}}}}}}},
    "/kb/{{id}}/branches": {{
      "get": {{"tags": ["Branches & Merge"], "summary": "List logical branches", "responses": {{"200": {{"description": "Branches"}}}}}},
      "post": {{"tags": ["Branches & Merge"], "summary": "Create new logical branch", "responses": {{"201": {{"description": "Created"}}}}}}
    }},
    "/kb/{{id}}/branches/merge": {{"post": {{"tags": ["Branches & Merge"], "summary": "Semantic 3-way merge of a branch into active KB", "responses": {{"200": {{"description": "MergeReport"}}}}}}}},
    "/kb/{{id}}/branches/{{name}}/checkout": {{"post": {{"tags": ["Branches & Merge"], "summary": "Switch active branch", "responses": {{"200": {{"description": "Checked out"}}}}}}}},
    "/kb/{{id}}/branches/{{name}}": {{"delete": {{"tags": ["Branches & Merge"], "summary": "Delete branch", "responses": {{"200": {{"description": "Deleted"}}}}}}}},
    "/kb/{{id}}/macro/eval": {{"post": {{"tags": ["Macros"], "summary": "Evaluate Abris 1 macro template or OOP method", "responses": {{"200": {{"description": "Macro output"}}}}}}}},
    "/kb/{{id}}/macros": {{"get": {{"tags": ["Macros"], "summary": "List DB-stored macros", "responses": {{"200": {{"description": "Macros"}}}}}}}},
    "/kb/{{id}}/history": {{"get": {{"tags": ["History"], "summary": "List workspace revision journal", "responses": {{"200": {{"description": "Journal entries"}}}}}}}},
    "/kb/{{id}}/undo": {{"post": {{"tags": ["History"], "summary": "Undo last revision (Admin)", "responses": {{"200": {{"description": "Reverted"}}}}}}}},
    "/kb/{{id}}/redo": {{"post": {{"tags": ["History"], "summary": "Redo reverted revision (Admin)", "responses": {{"200": {{"description": "Restored"}}}}}}}},
    "/kb/{{id}}/temporal/query": {{"post": {{"tags": ["Stage 9D: Temporal & LTL"], "summary": "Point-in-time query (at_ts) or historical past_not_present diff", "responses": {{"200": {{"description": "Temporal query result"}}}}}}}},
    "/kb/{{id}}/temporal/sweep": {{"post": {{"tags": ["Stage 9D: Temporal & LTL"], "summary": "Expire TTL/valid_to facts and optionally fire expiration events", "responses": {{"200": {{"description": "SweepReport"}}}}}}}},
    "/kb/{{id}}/temporal/ltl": {{"post": {{"tags": ["Stage 9D: Temporal & LTL"], "summary": "Verify discrete-time LTL formula (ALWAYS/EVENTUALLY/NEVER/UNTIL/IMPLIES_EVENTUALLY)", "responses": {{"200": {{"description": "LtlReport"}}}}}}}},
    "/kb/{{id}}/facts/{{fid}}/meta": {{"put": {{"tags": ["Stage 9D: Confidence & Causal"], "summary": "Attach or update @VALID/@TTL and 5-factor @CONF metadata on a fact", "responses": {{"200": {{"description": "Updated metadata"}}}}}}}},
    "/kb/{{id}}/facts/{{fid}}/confidence": {{"get": {{"tags": ["Stage 9D: Confidence & Causal"], "summary": "Evaluate calibrated 5-factor confidence and APPROVE/MANUAL_REVIEW/DECLINE policy", "responses": {{"200": {{"description": "ConfidenceEvalReport"}}}}}}}},
    "/kb/{{id}}/causal/intervene": {{"post": {{"tags": ["Stage 9D: Confidence & Causal"], "summary": "Counterfactual do-calculus intervention simulation on isolated snapshot", "responses": {{"200": {{"description": "InterventionReport"}}}}}}}},
    "/kb/{{id}}/causal/rca": {{"post": {{"tags": ["Stage 9D: Confidence & Causal"], "summary": "Automated Root-Cause Analysis fusing provenance, rule graph, and confidence", "responses": {{"200": {{"description": "RcaReport"}}}}}}}},
    "/kb/{{id}}/embeddings/{{oid}}": {{"put": {{"tags": ["Stage 9D: Neuro-Symbolic"], "summary": "Attach external vector embedding to an object for COSINE primitive", "responses": {{"200": {{"description": "Stored embedding"}}}}}}}},
    "/kb/{{id}}/neuro/search": {{"post": {{"tags": ["Stage 9D: Neuro-Symbolic"], "summary": "Hybrid semantic nearest-neighbor search over embedded objects", "responses": {{"200": {{"description": "Semantic hits"}}}}}}}},
    "/kb/{{id}}/neuro/compile-rule": {{"post": {{"tags": ["Stage 9D: Neuro-Symbolic"], "summary": "Offline schema-aware RU/EN NL->DDL rule compiler with 4-step verification gate", "responses": {{"200": {{"description": "NlCompileReport"}}}}}}}},
    "/kb/{{id}}/matrix2d": {{"get": {{"tags": ["Stage 9D: AI2DTab"], "summary": "Project KB into AI2DTab 2D Card-Matrix with 0..10 scoring and rule impact preview", "responses": {{"200": {{"description": "Matrix2D"}}}}}}}},
    "/kb/{{id}}/matrix2d/combine": {{"post": {{"tags": ["Stage 9D: AI2DTab"], "summary": "Confidence-weighted composition of two entity cards with rule validation", "responses": {{"200": {{"description": "CombineCardsReport"}}}}}}}},
    "/kb/{{id}}/crdt/state": {{"get": {{"tags": ["Stage 9D: CRDT & Realtime"], "summary": "Inspect workspace Lamport-clock CRDT operation log", "responses": {{"200": {{"description": "CRDT state"}}}}}}}},
    "/kb/{{id}}/crdt/sync": {{"post": {{"tags": ["Stage 9D: CRDT & Realtime"], "summary": "Bidirectional Lamport-clock CRDT sync with rule-validated conflict detection", "responses": {{"200": {{"description": "CrdtSyncReport"}}}}}}}},
    "/kb/{{id}}/events/stream": {{"get": {{"tags": ["Stage 9D: CRDT & Realtime"], "summary": "Server-Sent Events (SSE) live workspace revision & CRDT push stream", "responses": {{"200": {{"description": "text/event-stream"}}}}}}}},
    "/kb/{{id}}/matrix-graph/project": {{"post": {{"tags": ["Stage 10: Matrix <-> Graph"], "summary": "Build lossless reversible Graph-Matrix projection (REAL + VIRT derived paths + honest denominators)", "responses": {{"200": {{"description": "MatrixGraphProjection"}}}}}}}},
    "/kb/{{id}}/matrix-graph/verify": {{"post": {{"tags": ["Stage 10: Matrix <-> Graph"], "summary": "Verify edges<->cells reversibility, anchor uniqueness, path compatibility, and independent reviewer rule", "responses": {{"200": {{"description": "MatrixVerifyReport"}}}}}}}},
    "/kb/{{id}}/matrix-graph/impact": {{"post": {{"tags": ["Stage 10: Matrix <-> Graph"], "summary": "Reverse impact analysis on source file/anchor change with optional transactional stale marking", "responses": {{"200": {{"description": "AnchorImpactReport"}}}}}}}},
    "/kb/{{id}}/matrix-graph/drift": {{"post": {{"tags": ["Pilot Stage 0"], "summary": "Hash-based drift check over any *Anchor link: client sends {{anchor: sha256}} for one file; optional stale marking", "responses": {{"200": {{"description": "AnchorDriftReport"}}}}}}}},
    "/kb/{{id}}/policy": {{"post": {{"tags": ["Pilot Stage 0"], "summary": "Set rules_enforced workspace policy (Admin, authenticated)", "responses": {{"200": {{"description": "Updated workspace summary"}}}}}}}},
    "/auth/whoami": {{"get": {{"tags": ["Pilot Stage 0"], "summary": "Authenticated caller: actor name and RBAC role", "responses": {{"200": {{"description": "Auth context"}}}}}}}},
    "/kb/{{id}}/matrix-graph/compare": {{"post": {{"tags": ["Stage 10: Matrix <-> Graph"], "summary": "Pairwise comparison matrix between two branches or timestamps (Match/Improved/Regression/Unmeasured)", "responses": {{"200": {{"description": "PairwiseCompareReport"}}}}}}}},
    "/kb/{{id}}/trust/actors": {{
      "get": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "List registered Human/Machine actors and Ed25519 public keys", "responses": {{"200": {{"description": "Actor list"}}}}}},
      "post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Register Human/Machine actor with Ed25519 key (rejects Machine as Guardian/Steward)", "responses": {{"201": {{"description": "Registered actor"}}}}}}
    }},
    "/kb/{{id}}/trust/actors/{{actor_id}}/revoke": {{"post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Revoke an actor Ed25519 key with signed Human Guardian/Steward attestation (Admin)", "responses": {{"200": {{"description": "Revoked actor"}}}}}}}},
    "/kb/{{id}}/trust/proposals": {{
      "get": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "List Draft/Canon/Rejected/Appealed governance proposals", "responses": {{"200": {{"description": "Proposal list"}}}}}},
      "post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Submit an Ed25519-signed Draft proposal (allowed for Human and Machine; does not mutate Canon)", "responses": {{"201": {{"description": "Draft proposal"}}}}}}
    }},
    "/kb/{{id}}/trust/proposals/{{pid}}/review": {{"post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Independent Human Guardian Ed25519-signed review (Approve atomically promotes Draft -> Canon with active rules)", "responses": {{"200": {{"description": "Reviewed proposal"}}}}}}}},
    "/kb/{{id}}/trust/proposals/{{pid}}/appeal": {{"post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "File a signed Human appeal against a Canon or Rejected proposal", "responses": {{"200": {{"description": "Appealed proposal"}}}}}}}},
    "/kb/{{id}}/trust/proposals/{{pid}}/appeal/resolve": {{"post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Adjudicate an appeal (uphold/dismiss) with independent Human Guardian/Steward Ed25519 signature", "responses": {{"200": {{"description": "Resolved appeal"}}}}}}}},
    "/kb/{{id}}/trust/audit": {{"get": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Filterable compliance audit log (?performed_by, ?actor_kind, ?action, ?proposal_id) with live SHA-256 + Ed25519 verification", "responses": {{"200": {{"description": "Audit log & cryptographic verification"}}}}}}}},
    "/kb/{{id}}/trust/demo-seed": {{"post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "Seed 4 RFC 8032 Ed25519 demo actors (Human Analyst, Machine Bot, Guardian, Steward) & sample proposals", "responses": {{"200": {{"description": "Seeded trust demo"}}}}}}}},
    "/kb/{{id}}/provenance/levels": {{"post": {{"tags": ["Stage 11: Trust & Provenance"], "summary": "5-Level Audience-Projected Provenance (Executive -> Manager -> Analyst -> Evidence -> Auditor Ed25519 bundle)", "responses": {{"200": {{"description": "ProvenanceLevelsReport"}}}}}}}},
    "/kb/{{id}}/dialog4": {{"get": {{"tags": ["Stage 12: AI2DTab Dialog L1-L4"], "summary": "Inspect 4-layer AI2DTab dialog state (L1 stream, L2 draft grid, L4 action log)", "responses": {{"200": {{"description": "Dialog4State"}}}}}}}},
    "/kb/{{id}}/dialog4/command": {{"post": {{"tags": ["Stage 12: AI2DTab Dialog L1-L4"], "summary": "Execute safe command-bar instruction (SAY/PLANT/LOOK/GRID/COUNTIF/ACCEPT/RUN/FETCH)", "responses": {{"200": {{"description": "Dialog4CommandResult"}}}}}}}},
    "/kb/{{id}}/dialog4/distill": {{"post": {{"tags": ["Stage 12: AI2DTab Dialog L1-L4"], "summary": "Offline schema-aware L1 -> L2 distillation (always Machine Draft with dry-run 0..10 score)", "responses": {{"200": {{"description": "DistillReport"}}}}}}}},
    "/kb/{{id}}/dialog4/cells/{{cell_id}}/accept": {{"post": {{"tags": ["Stage 12: AI2DTab Dialog L1-L4"], "summary": "Promote L2 cell via Stage 11 Ed25519 Trust Gate (Draft or independent Human Guardian Canon)", "responses": {{"200": {{"description": "Updated DraftCell"}}}}}}}},
    "/kb/{{id}}/dialog4/run": {{"post": {{"tags": ["Stage 12: AI2DTab Dialog L1-L4"], "summary": "Execute L4 action (query/event/fetch) against L3 canon with optional FETCH back to L1", "responses": {{"200": {{"description": "ActionLogEntry"}}}}}}}},
    "/kb/{{id}}/dialog4/demo-seed": {{"post": {{"tags": ["Stage 12: AI2DTab Dialog L1-L4"], "summary": "Seed 4-beat AI2DTab L1-L4 demo session with Ed25519 actors", "responses": {{"200": {{"description": "Seeded dialog4 session"}}}}}}}},
    "/kb/{{id}}/dataflow": {{"get": {{"tags": ["Stage 13: Visual Rule Studio & Living Docs"], "summary": "List all RULE and VIRT clauses as visual DataflowGraphs with schema catalog", "responses": {{"200": {{"description": "Dataflow graphs"}}}}}}}},
    "/kb/{{id}}/dataflow/parse": {{"post": {{"tags": ["Stage 13: Visual Rule Studio & Living Docs"], "summary": "Parse Abrial DDL RULE/VIRT snippet into visual DataflowGraphs", "responses": {{"200": {{"description": "Parsed DataflowGraphs"}}}}}}}},
    "/kb/{{id}}/dataflow/compile": {{"post": {{"tags": ["Stage 13: Visual Rule Studio & Living Docs"], "summary": "Compile visual DataflowGraph to canonical DDL and run isolated-clone Dry-Run simulation", "responses": {{"200": {{"description": "Compiled graph and dry-run preview"}}}}}}}},
    "/kb/{{id}}/dataflow/apply": {{"post": {{"tags": ["Stage 13: Visual Rule Studio & Living Docs"], "summary": "Apply compiled DataflowGraph to KB or submit as Stage 11 signed Trust Draft", "responses": {{"200": {{"description": "Applied or submitted as Trust Draft"}}}}}}}},
    "/kb/{{id}}/docs/generate": {{"post": {{"tags": ["Stage 13: Visual Rule Studio & Living Docs"], "summary": "Generate Living Documentation (Markdown + HTML5 + Mermaid + SHA-256 + optional Ed25519 signature)", "responses": {{"200": {{"description": "Living documentation report"}}}}}}}},
    "/kb/{{id}}/docs/living": {{"get": {{"tags": ["Stage 13: Visual Rule Studio & Living Docs"], "summary": "Serve or download live zero-CDN HTML5 / Markdown / JSON Living Documentation portal", "responses": {{"200": {{"description": "Living documentation output"}}}}}}}},
    "/mcp/config": {{"get": {{"tags": ["Stage 14A: MCP Server & LLM Bridge"], "summary": "Get Abrial MCP stdio/HTTP setup snippet, 10 tools, and 7 resources catalog", "responses": {{"200": {{"description": "MCP configuration"}}}}}}}},
    "/mcp": {{"post": {{"tags": ["Stage 14A: MCP Server & LLM Bridge"], "summary": "Streamable HTTP MCP JSON-RPC 2.0 endpoint (default or params.arguments.workspace_id)", "responses": {{"200": {{"description": "JSON-RPC 2.0 response"}}}}}}}},
    "/kb/{{id}}/mcp": {{"post": {{"tags": ["Stage 14A: MCP Server & LLM Bridge"], "summary": "Workspace-scoped Streamable HTTP MCP JSON-RPC 2.0 endpoint (Machine Drafts only)", "responses": {{"200": {{"description": "JSON-RPC 2.0 response"}}}}}}}},
    "/kb/{{id}}/llm/status": {{"get": {{"tags": ["Stage 14A: MCP Server & LLM Bridge"], "summary": "Inspect configured external LLM defaults and local presets without exposing secrets", "responses": {{"200": {{"description": "LLM connector status"}}}}}}}},
    "/kb/{{id}}/dialog4/distill-llm": {{"post": {{"tags": ["Stage 14A: MCP Server & LLM Bridge"], "summary": "Distill L1 dialog messages into scored L2 Machine Drafts via OpenAI-compatible LLM or offline fallback", "responses": {{"200": {{"description": "Planted L2 draft cells"}}}}}}}},
    "/kb/{{id}}/storage/status": {{"get": {{"tags": ["Stage 14B: WAL Storage & SQL Backups"], "summary": "Inspect live SHA-256 WAL frames, LSN, checkpoint status, and disk usage", "responses": {{"200": {{"description": "Storage telemetry"}}}}}}}},
    "/kb/{{id}}/storage/checkpoint": {{"post": {{"tags": ["Stage 14B: WAL Storage & SQL Backups"], "summary": "Force atomic WAL checkpoint and log compaction", "responses": {{"200": {{"description": "Checkpoint metadata"}}}}}}}},
    "/kb/{{id}}/storage/export-sql": {{"get": {{"tags": ["Stage 14B: WAL Storage & SQL Backups"], "summary": "Export full workspace to transactional SQLite (WAL mode) or PostgreSQL SQL script", "responses": {{"200": {{"description": "Transactional SQL dump"}}}}}}}},
    "/kb/{{id}}/storage/backup": {{"post": {{"tags": ["Stage 14B: WAL Storage & SQL Backups"], "summary": "Export tamper-evident abrial-backup-v1 archive with SHA-256 and optional Ed25519 signature", "responses": {{"200": {{"description": "Backup archive JSON"}}}}}}}},
    "/kb/{{id}}/storage/restore-backup": {{"post": {{"tags": ["Stage 14B: WAL Storage & SQL Backups"], "summary": "Cryptographically verify and atomically restore a workspace from abrial-backup-v1 (Admin)", "responses": {{"200": {{"description": "Restored workspace revision"}}}}}}}},
    "/kb/{{id}}/ingest/document": {{"post": {{"tags": ["Stage 14C: Document Ingest & Domain Cartridges"], "summary": "Ingest .md/.txt/.csv/.json documents with deterministic SourceAnchors, Anchor Impact drift detection, and L2/mentioned epistemic isolation", "responses": {{"200": {{"description": "DocumentIngestReport"}}}}}}}},
    "/cartridges/catalog": {{"get": {{"tags": ["Stage 14C: Document Ingest & Domain Cartridges"], "summary": "List built-in Ed25519-signed reference Domain Cartridge packs", "responses": {{"200": {{"description": "Cartridge catalog"}}}}}}}},
    "/cartridges/verify": {{"post": {{"tags": ["Stage 14C: Document Ingest & Domain Cartridges"], "summary": "Cryptographically verify SHA-256 integrity and Ed25519 signature of an abrial-cartridge-v1 pack", "responses": {{"200": {{"description": "Verification status"}}}}}}}},
    "/kb/{{id}}/cartridges/export": {{"post": {{"tags": ["Stage 14C: Document Ingest & Domain Cartridges"], "summary": "Export live workspace as portable SHA-256 + Ed25519 signed abrial-cartridge-v1 pack", "responses": {{"200": {{"description": "DomainCartridgePack JSON"}}}}}}}},
    "/kb/{{id}}/cartridges/install": {{"post": {{"tags": ["Stage 14C: Document Ingest & Domain Cartridges"], "summary": "Verify and install a catalog or custom Domain Cartridge pack with automatic :TEST verification (supports dry_run)", "responses": {{"200": {{"description": "CartridgeInstallReport"}}}}}}}},
    "/code/grep-scope": {{"post": {{"tags": ["Stage 15: Two-Stage Code Reverse-Engineering"], "summary": "Stage 1 wide code search (zero-dep grep-ast) with hierarchical scope tree context and comment false-positive diagnostics", "responses": {{"200": {{"description": "CodeGrepScopeReport"}}}}}}}},
    "/code/structural-match": {{"post": {{"tags": ["Stage 15: Two-Stage Code Reverse-Engineering"], "summary": "Stage 2 comment/string-filtered structural capture (zero-dep ast-grep) extracting REST/Kafka or custom $VAR patterns with macro warnings", "responses": {{"200": {{"description": "StructuralScanReport"}}}}}}}},
    "/kb/{{id}}/ingest/code": {{"post": {{"tags": ["Stage 15: Two-Stage Code Reverse-Engineering"], "summary": "Stage 3 code-to-KB ingestion into L2 Machine Drafts or extracted_code facts with CodeSourceAnchor drift checks and CodeEventFlow VIRT", "responses": {{"200": {{"description": "CodeScanIngestReport"}}}}}}}},
    "/pipelines/presets": {{"get": {{"tags": ["Stage 16: 4-Stage Pipeline Macro Engine"], "summary": "List built-in executable 4-stage abrial-pipeline-v1 demo scenarios", "responses": {{"200": {{"description": "Pipeline presets catalog"}}}}}}}},
    "/kb/{{id}}/pipeline/run": {{"post": {{"tags": ["Stage 16: 4-Stage Pipeline Macro Engine"], "summary": "Execute a preset or custom abrial-pipeline-v1 4-stage macro pipeline (supports dry_run and Abris 1 macro report generation)", "responses": {{"200": {{"description": "PipelineRunReport"}}}}}}}},
    "/kb/{{id}}/formal/audit": {{"post": {{"tags": ["Stage 17: Formal Papers & Lean 4 Audit"], "summary": "Run DeepMind-style Dual-Axis Formal Audit (lake exe axioms footprint x independent human Source Faithfulness)", "responses": {{"200": {{"description": "FormalAuditReport"}}}}}}}},
    "/kb/{{id}}/formal/faithfulness": {{"post": {{"tags": ["Stage 17: Formal Papers & Lean 4 Audit"], "summary": "Record an independent human Source Faithfulness verdict or Discrepancy Note (RuleFormalIndepAuditor rolls back if author == auditor)", "responses": {{"201": {{"description": "Recorded discrepancy/alignment and updated FormalAuditReport"}}}}}}}},
    "/kb/{{id}}/formal/export-lean4": {{"get": {{"tags": ["Stage 17: Formal Papers & Lean 4 Audit"], "summary": "Export workspace to zero-sorry Lean 4 (.lean) + formalization.yaml with explicit @[megatheorem] axioms and optional Ed25519 signature", "responses": {{"200": {{"description": "Lean4ExportBundle JSON or downloadable .lean / .yaml"}}}}}}}},
    "/a2ui/catalogs": {{"get": {{"tags": ["Stage 18: Google A2UI 1.0 (Agent-to-UI)"], "summary": "List registered A2UI 1.0 catalogs (a2ui.basic + abrial.semantic) with allowedCallers and requiresUserActivation policies", "responses": {{"200": {{"description": "A2UI 1.0 catalogs"}}}}}}}},
    "/a2ui/validate": {{"post": {{"tags": ["Stage 18: Google A2UI 1.0 (Agent-to-UI)"], "summary": "Validate an application/a2ui+json v1.0 message stream against approved catalogs and security boundaries (rejects INVALID_FUNCTION_CALL & raw code)", "responses": {{"200": {{"description": "A2uiValidationReport"}}}}}}}},
    "/kb/{{id}}/a2ui/surface": {{"post": {{"tags": ["Stage 18: Google A2UI 1.0 (Agent-to-UI)"], "summary": "Compile a live workspace screen (overview, l2_review, formal_audit, entity_form) into an Ed25519-sealed multi-catalog A2UI 1.0 surface with host secret redaction", "responses": {{"200": {{"description": "A2uiSurfaceBundle or raw application/a2ui+json stream"}}}}}}}},
    "/kb/{{id}}/a2ui/rpc": {{"post": {{"tags": ["Stage 18: Google A2UI 1.0 (Agent-to-UI)"], "summary": "Execute bidirectional A2UI 1.0 RPC (callAgentFunction / callRendererFunction) with strict allowedCallers & requiresUserActivation enforcement", "responses": {{"200": {{"description": "Correlated agentFunctionResponse / rendererFunctionResponse with optional updateDataModel patch"}}}}}}}}
  }}
}}"#
    )
}

/// Self-contained zero-CDN HTML interactive OpenAPI explorer (`GET /api/v1/docs`).
pub const DOCS_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>Abrial Semantic API Docs (OpenAPI 3.1)</title>
  <style>
    body{font-family:system-ui,-apple-system,sans-serif;background:#0f172a;color:#e2e8f0;margin:0;padding:24px;line-height:1.5}
    .wrap{max-width:1040px;margin:0 auto}
    h1{margin:0 0 8px;font-size:1.6rem;color:#f8fafc}
    .sub{color:#94a3b8;margin-bottom:20px;font-size:.95rem}
    .bar{display:flex;gap:10px;margin-bottom:20px;flex-wrap:wrap}
    input{background:#1e293b;color:#f8fafc;border:1px solid #334155;border-radius:6px;padding:8px 12px;font-size:.9rem}
    .ep{background:#1e293b;border:1px solid #334155;border-radius:8px;margin-bottom:10px;padding:12px 14px}
    .ep-head{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
    .m{font-weight:700;font-size:.78rem;padding:3px 8px;border-radius:4px;min-width:56px;text-align:center}
    .GET{background:#0284c7;color:#fff}.POST{background:#16a34a;color:#fff}.PATCH{background:#d97706;color:#fff}.PUT{background:#7c3aed;color:#fff}.DELETE{background:#dc2626;color:#fff}
    .p{font-family:ui-monospace,monospace;font-size:.92rem;color:#f8fafc}
    .tag{font-size:.74rem;background:#334155;color:#cbd5e1;padding:2px 7px;border-radius:99px;margin-left:auto}
    .sum{color:#94a3b8;font-size:.86rem;margin-top:4px}
    a{color:#38bdf8}
  </style>
</head>
<body>
  <div class="wrap">
    <h1>Abrial Semantic Active Database API</h1>
    <div class="sub">OpenAPI 3.1.0 offline explorer &mdash; raw spec: <a href="/api/v1/openapi.json">/api/v1/openapi.json</a> &middot; metrics: <a href="/metrics">/metrics</a></div>
    <div class="bar">
      <input id="filter" placeholder="Filter endpoints..." style="flex:1;min-width:220px" />
    </div>
    <div id="list">Loading OpenAPI 3.1 specification...</div>
  </div>
  <script>
    fetch('/api/v1/openapi.json').then(r=>r.json()).then(spec=>{
      const items=[];
      for(const [path,methods] of Object.entries(spec.paths||{})){
        for(const [m,op] of Object.entries(methods)){
          items.push({method:m.toUpperCase(),path,summary:op.summary||'',tag:(op.tags&&op.tags[0])||'General'});
        }
      }
      const list=document.getElementById('list');
      const render=(q)=>{
        const needle=(q||'').toLowerCase();
        const filtered=items.filter(x=>!needle||x.path.toLowerCase().includes(needle)||x.summary.toLowerCase().includes(needle)||x.tag.toLowerCase().includes(needle));
        list.innerHTML=filtered.map(x=>`<div class="ep"><div class="ep-head"><span class="m ${x.method}">${x.method}</span><span class="p">/api/v1${x.path}</span><span class="tag">${x.tag}</span></div><div class="sum">${x.summary}</div></div>`).join('');
      };
      render('');
      document.getElementById('filter').addEventListener('input',e=>render(e.target.value));
    }).catch(err=>{document.getElementById('list').textContent='Failed to load spec: '+err;});
  </script>
</body>
</html>
"#;
