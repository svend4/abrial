/**
 * Zero-dependency browser & Node.js bridge for `abrial_wasm.wasm` (Stage 9C / C4).
 * Uses standard `WebAssembly.instantiate` + linear memory UTF-8 JSON exchange.
 */

export interface AbrialWasmExports {
  memory: WebAssembly.Memory;
  abrial_alloc(len: number): number;
  abrial_dealloc(ptr: number, len: number): void;
  abrial_version(): bigint;
  abrial_exec_json(ptr: number, len: number): bigint;
}

export class AbrialWasmEngine {
  private readonly exports: AbrialWasmExports;
  private readonly encoder = new TextEncoder();
  private readonly decoder = new TextDecoder("utf-8");

  private constructor(exports: AbrialWasmExports) {
    this.exports = exports;
  }

  /** Instantiates the compiled `abrial_wasm.wasm` binary from raw bytes or ArrayBuffer. */
  static async fromBytes(bytes: BufferSource): Promise<AbrialWasmEngine> {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new AbrialWasmEngine(instance.exports as unknown as AbrialWasmExports);
  }

  /** Fetches and instantiates `abrial_wasm.wasm` from a URL (browser local-first mode). */
  static async fromUrl(url: string): Promise<AbrialWasmEngine> {
    const resp = await fetch(url);
    if (!resp.ok) {
      throw new Error(`Failed to fetch WASM module from ${url}: HTTP ${resp.status}`);
    }
    const buf = await resp.arrayBuffer();
    return AbrialWasmEngine.fromBytes(buf);
  }

  private readAndFree(packed: bigint): string {
    const ptr = Number(packed >> 32n);
    const len = Number(packed & 0xffffffffn);
    if (ptr === 0 || len === 0) return "";
    const view = new Uint8Array(this.exports.memory.buffer, ptr, len);
    const text = this.decoder.decode(view);
    this.exports.abrial_dealloc(ptr, len);
    return text;
  }

  version(): Record<string, unknown> {
    return JSON.parse(this.readAndFree(this.exports.abrial_version()));
  }

  exec<T = Record<string, unknown>>(payload: Record<string, unknown>): T {
    const encoded = this.encoder.encode(JSON.stringify(payload));
    const ptr = this.exports.abrial_alloc(encoded.length);
    try {
      new Uint8Array(this.exports.memory.buffer, ptr, encoded.length).set(encoded);
      const packed = this.exports.abrial_exec_json(ptr, encoded.length);
      return JSON.parse(this.readAndFree(packed)) as T;
    } finally {
      this.exports.abrial_dealloc(ptr, encoded.length);
    }
  }

  /** Stage 11: Generates or derives an RFC 8032 Ed25519 keypair locally in WASM. */
  ed25519Keygen(opts: { seed_hex?: string; actor_id?: string; passphrase?: string } = {}) {
    return this.exec<{
      ok: boolean;
      algorithm?: string;
      public_key_hex?: string;
      seed_hex?: string;
      error?: { code: string; message: string };
    }>({ op: "ed25519_keygen", ...opts });
  }

  /** Stage 11: Signs a message locally in browser/Node WASM using RFC 8032 Ed25519. */
  ed25519Sign(opts: { message: string; seed_hex?: string; actor_id?: string; passphrase?: string }) {
    return this.exec<{
      ok: boolean;
      public_key_hex?: string;
      signature_hex?: string;
      error?: { code: string; message: string };
    }>({ op: "ed25519_sign", ...opts });
  }

  /** Stage 11: Verifies an RFC 8032 Ed25519 signature locally in WASM. */
  ed25519Verify(public_key_hex: string, message: string, signature_hex: string) {
    return this.exec<{ ok: boolean; valid?: boolean; reason?: string }>({
      op: "ed25519_verify",
      public_key_hex,
      message,
      signature_hex,
    });
  }

  /** Stage 11: Offline verification of an exported Auditor bundle JSON inside WASM. */
  verifyAuditorBundle(bundle: Record<string, unknown>) {
    return this.exec<{
      ok: boolean;
      check?: {
        valid: boolean;
        bundle_sha256_valid: boolean;
        bundle_signature_present: boolean;
        bundle_signature_valid: boolean | null;
        checked_events: number;
        valid_event_signatures: number;
        errors: string[];
      };
    }>({ op: "verify_auditor_bundle", bundle });
  }

  /** Stage 12: Create a stateful local-first WASM session with embedded Lamport CRDT. */
  sessionCreate(peerId = "browser-wasm", strictV16 = false) {
    return this.exec<{ ok: boolean; session_id?: number; error?: { code: string; message: string } }>({
      op: "session_create",
      peer_id: peerId,
      strict_v16: strictV16,
    });
  }

  sessionLoadDdl(sessionId: number, ddl: string, runRules = true, recordCrdt = false) {
    return this.exec<{
      ok: boolean;
      stats?: Record<string, number>;
      crdt_op?: Record<string, unknown> | null;
      error?: { code: string; message: string };
    }>({
      op: "session_load_ddl",
      session_id: sessionId,
      ddl,
      run_rules: runRules,
      record_crdt: recordCrdt,
    });
  }

  sessionQuery(sessionId: number, expr: string, openScan = true, trace = true) {
    return this.exec<{
      ok: boolean;
      result?: { relation: string; columns: string[]; rows: Array<{ bindings: Record<string, string> }> };
      error?: { code: string; message: string };
    }>({
      op: "session_query",
      session_id: sessionId,
      expr,
      open_scan: openScan,
      trace,
    });
  }

  sessionAssertFact(sessionId: number, expr: string) {
    return this.exec<{
      ok: boolean;
      tx?: { committed: boolean; steps: number; trace: string[] };
      crdt_op?: { op_id: string; peer_id: string; lamport_clock: number; kind: 'assert_fact'; expr: string };
      stats?: Record<string, number>;
      ddl?: string;
      error?: { code: string; message: string };
    }>({
      op: "session_assert_fact",
      session_id: sessionId,
      expr,
    });
  }

  sessionCrdtSync(sessionId: number, ops: unknown[], sinceClock = 0, runRules = true) {
    return this.exec<{
      ok: boolean;
      report?: {
        local_peer: string;
        server_clock: number;
        applied_count: number;
        skipped_duplicates: number;
        conflicts: Array<{ op_id: string; peer_id: string; lamport_clock: number; reason: string }>;
        delta_for_peer: unknown[];
      };
      ddl?: string;
      error?: { code: string; message: string };
    }>({
      op: "session_crdt_sync",
      session_id: sessionId,
      ops,
      since_clock: sinceClock,
      run_rules: runRules,
    });
  }

  sessionDialog4Command(
    sessionId: number,
    command: string,
    actorId = "local_user",
    actorKind: "human" | "machine" = "human",
  ) {
    return this.exec<{
      ok: boolean;
      result?: Record<string, unknown>;
      dialog4?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "session_dialog4_command",
      session_id: sessionId,
      command,
      actor_id: actorId,
      actor_kind: actorKind,
      timestamp: Math.floor(Date.now() / 1000),
    });
  }

  sessionDialog4Distill(sessionId: number, actorId = "ai_extractor") {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      dialog4?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "session_dialog4_distill",
      session_id: sessionId,
      actor_id: actorId,
      timestamp: Math.floor(Date.now() / 1000),
    });
  }

  sessionExportDdl(sessionId: number) {
    return this.exec<{ ok: boolean; ddl?: string }>({
      op: "session_export_ddl",
      session_id: sessionId,
    });
  }

  sessionDrop(sessionId: number) {
    return this.exec<{ ok: boolean; dropped?: boolean }>({
      op: "session_drop",
      session_id: sessionId,
    });
  }

  dataflowParse(ddl: string) {
    return this.exec<{ ok: boolean; graphs?: unknown[]; error?: { code: string; message: string } }>({
      op: "dataflow_parse",
      ddl,
    });
  }

  dataflowCompile(payload: {
    ddl?: string;
    session_id?: number;
    graph: unknown;
    trigger_expr?: string;
    is_event?: boolean;
  }) {
    return this.exec<{
      ok: boolean;
      graph?: unknown;
      preview?: unknown;
      error?: { code: string; message: string };
    }>({
      op: "dataflow_compile",
      ...payload,
    });
  }

  livingDocsGenerate(payload: {
    ddl?: string;
    session_id?: number;
    title?: string;
    locale?: "ru" | "en";
    include_matrix_graph?: boolean;
    include_trust_appendix?: boolean;
    include_mermaid?: boolean;
    signer_id?: string;
    signing_passphrase?: string;
  }) {
    return this.exec<{
      ok: boolean;
      report?: unknown;
      error?: { code: string; message: string };
    }>({
      op: "living_docs_generate",
      timestamp: Math.floor(Date.now() / 1000),
      ...payload,
    });
  }

  mcpRpc(payload: {
    ddl?: string;
    session_id?: number;
    request: Record<string, unknown>;
  }) {
    return this.exec<{
      ok: boolean;
      mutated?: boolean;
      response?: Record<string, unknown> | null;
      error?: { code: string; message: string };
    }>({
      op: "mcp_rpc",
      timestamp: Math.floor(Date.now() / 1000),
      ...payload,
    });
  }

  sqlExport(payload: {
    ddl?: string;
    session_id?: number;
    dialect?: "sqlite" | "postgres";
    workspace_id?: string;
  }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "sql_export",
      ...payload,
    });
  }

  ingestDocument(payload: {
    ddl?: string;
    filename?: string;
    format?: "auto" | "md" | "txt" | "csv" | "json";
    content: string;
    version?: string;
    mode?: "draft_l2" | "assert_direct";
    actor_id?: string;
    check_anchor_impact?: boolean;
  }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      exported_ddl?: string;
      error?: { code: string; message: string };
    }>({
      op: "ingest_document",
      timestamp: Math.floor(Date.now() / 1000),
      ...payload,
    });
  }

  cartridgeCatalog() {
    return this.exec<{
      ok: boolean;
      count?: number;
      cartridges?: Record<string, unknown>[];
      error?: { code: string; message: string };
    }>({
      op: "cartridge_catalog",
    });
  }

  cartridgeVerify(pack: unknown) {
    return this.exec<{
      ok: boolean;
      valid?: boolean;
      cartridge_id?: string;
      name?: string;
      version?: string;
      domain?: string;
      pack_sha256?: string;
      ed25519_verified?: boolean;
      signer_id?: string | null;
      error?: { code: string; message: string };
    }>({
      op: "cartridge_verify",
      pack,
    });
  }

  codeGrepScope(payload: {
    pattern: string;
    files: Array<{ path: string; content: string; language?: string }>;
    ignore_case?: boolean;
    exclude_comments?: boolean;
  }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "code_grep_scope",
      ...payload,
    });
  }

  codeStructuralMatch(payload: {
    files: Array<{ path: string; content: string; language?: string }>;
    custom_pattern?: string;
    inside_scope?: "any" | "function" | "class";
    service_name?: string;
  }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "code_structural_match",
      ...payload,
    });
  }

  ingestCode(payload: {
    ddl?: string;
    files: Array<{ path: string; content: string; language?: string }>;
    mode?: "draft_l2" | "assert_direct";
    version?: string;
    service_name?: string;
    custom_pattern?: string;
    inside_scope?: "any" | "function" | "class";
  }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      exported_ddl?: string;
      error?: { code: string; message: string };
    }>({
      op: "ingest_code",
      timestamp: Math.floor(Date.now() / 1000),
      ...payload,
    });
  }

  pipelinePresets() {
    return this.exec<{
      ok: boolean;
      count?: number;
      pipelines?: Record<string, unknown>[];
      error?: { code: string; message: string };
    }>({
      op: "pipeline_presets",
    });
  }

  pipelineRun(payload: {
    ddl?: string;
    pipeline_id?: string;
    pipeline?: unknown;
    dry_run?: boolean;
  }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      exported_ddl?: string;
      error?: { code: string; message: string };
    }>({
      op: "pipeline_run",
      timestamp: Math.floor(Date.now() / 1000),
      ...payload,
    });
  }

  formalAudit(payload: { ddl: string; expr?: string; open_scan?: boolean }) {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "formal_audit",
      ...payload,
    });
  }

  exportLean4(payload: {
    ddl: string;
    workspace_id?: string;
    signer_id?: string;
    signing_passphrase?: string;
    signing_seed_hex?: string;
  }) {
    return this.exec<{
      ok: boolean;
      bundle?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "export_lean4",
      ...payload,
    });
  }

  a2uiCatalogs() {
    return this.exec<{
      ok: boolean;
      data?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({ op: "a2ui_catalogs" });
  }

  a2uiSurface(payload: {
    ddl: string;
    preset?: string;
    workspace_id?: string;
    class_name?: string;
    signer_id?: string;
    signing_passphrase?: string;
  }) {
    return this.exec<{
      ok: boolean;
      bundle?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "a2ui_surface",
      ...payload,
    });
  }

  a2uiValidate(messages: unknown, caller: "agent" | "renderer" = "agent") {
    return this.exec<{
      ok: boolean;
      report?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "a2ui_validate",
      caller,
      messages,
    });
  }

  a2uiRpc(payload: Record<string, unknown>) {
    return this.exec<{
      ok: boolean;
      mutated?: boolean;
      error_code?: string | null;
      envelope?: Record<string, unknown>;
      error?: { code: string; message: string };
    }>({
      op: "a2ui_rpc",
      timestamp: Math.floor(Date.now() / 1000),
      ...payload,
    });
  }
}
