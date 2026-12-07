const API_BASE = (import.meta.env.VITE_API_BASE_URL ?? '/api/v1').replace(/\/$/, '');

export interface HealthResponse {
  status: string;
  version: string;
  engine: string;
  workspaces: number;
  persistent?: boolean;
  timestamp: number;
}

export interface NetworkStats {
  total_classes: number;
  user_classes: number;
  total_links: number;
  user_links: number;
  total_objects: number;
  user_objects: number;
  total_facts: number;
  user_facts: number;
  associations: number;
  rules: number;
}

export interface WorkspaceSummary {
  id: string;
  name: string;
  description: string;
  preset: string;
  strict_v16: boolean;
  revision?: number;
  updated_at?: number;
  active_branch?: string;
  branches_count?: number;
  tests_count?: number;
  can_undo?: boolean;
  can_redo?: boolean;
  undo_label?: string | null;
  redo_label?: string | null;
  stats: NetworkStats;
}

export interface WorkspaceListResponse {
  knowledge_bases: WorkspaceSummary[];
  count: number;
}

export interface ClassDef {
  id: number;
  name: string;
  categ: string;
  parents: string[];
  genlk: string | null;
  is_nucleo: boolean;
}

export interface AspectDef {
  id: number;
  index: number;
  name: string;
  aspect_type: string;
  form: string;
  domain: string;
  hold: boolean;
  is_ref: boolean;
  is_source: boolean;
  is_poly: boolean;
  is_local: boolean;
}

export interface LinkDef {
  id: number;
  name: string;
  ltype: string;
  arity: number;
  aspects: AspectDef[];
  keys: string[][];
  is_nucleo: boolean;
}

export interface AssociationDef {
  link_id: number;
  link_name: string;
  clause_count: number;
}

export interface RuleDef {
  id: number;
  name: string;
  priority?: number;
  enabled?: boolean;
  require_count?: number;
  ensure_count?: number;
  lhs_count: number;
  alternatives_count: number;
  is_nucleo: boolean;
}

export interface WorkspaceMetadataItem {
  relation: string;
  target: string;
  text: string;
}

export interface WorkspaceDetail extends WorkspaceSummary {
  revisions?: number[];
  metadata?: WorkspaceMetadataItem[];
  classes: ClassDef[];
  links: LinkDef[];
  associations: AssociationDef[];
  rules: RuleDef[];
}

export interface CreateWorkspaceInput {
  name: string;
  description?: string;
  preset?: string;
  strict_v16?: boolean;
  ddl?: string;
}

export interface LoadReport {
  classes_loaded: number;
  links_loaded: number;
  objects_loaded: number;
  facts_loaded: number;
  associations_loaded: number;
  rules_loaded: number;
}

export interface LoadDdlResponse {
  ok: boolean;
  revision?: number;
  load_report: LoadReport;
  stats: NetworkStats;
}

export type ExportScope = 'all' | 'struct' | 'data' | 'classes' | 'links';

export type SchemaKind = 'class' | 'link' | 'rule' | 'association';

export interface ExportDdlResponse {
  id: string;
  revision?: number;
  scope?: ExportScope;
  ddl: string;
}

export interface ObjectSummary {
  object_id: number;
  display: string;
  name: string | null;
  class_name: string;
  categ: string;
  value: string | number | null;
  is_nucleo: boolean;
}

export interface ObjectListResponse {
  objects: ObjectSummary[];
  count: number;
  total: number;
  offset: number;
  limit: number;
}

export interface CreateObjectInput {
  class: string;
  name?: string;
  path?: string | string[];
  anonymous?: boolean;
}

export interface CreateObjectResponse {
  ok: boolean;
  revision: number;
  object_id: number;
  object: ObjectSummary;
  stats: NetworkStats;
}

export interface PatchObjectInput {
  name?: string;
  value?: string | number;
}

export interface PatchObjectResponse {
  ok: boolean;
  revision: number;
  object: ObjectSummary;
  tx?: TxReport;
  stats: NetworkStats;
}

export interface ClearAspectResponse {
  ok: boolean;
  deleted: number;
  revision: number;
  stats: NetworkStats;
}

export interface ToggleUnaryResponse {
  ok: boolean;
  present: boolean;
  revision: number;
  stats: NetworkStats;
}

export interface DeleteSchemaResponse {
  ok: boolean;
  kind: SchemaKind;
  name: string;
  revision: number;
  stats: NetworkStats;
}

export interface MacroRecord {
  name: string;
  object_id: number;
  body: string;
  length: number;
}

export interface MacroListResponse {
  macros: MacroRecord[];
  count: number;
}

export interface MacroEvalRequest {
  template?: string;
  macro_name?: string;
  object_id?: number;
  object_name?: string;
  class_name?: string;
  aspect?: string;
  env?: Record<string, string>;
  args?: string[];
  allow_mutations?: boolean;
  max_steps?: number;
}

export interface MacroEvalResponse {
  ok: boolean;
  output: string;
  mutated: boolean;
  revision: number;
  steps: number;
  resolved_method: string | null;
  globals: Record<string, string>;
  result: string;
  errors: string[];
  warnings: string[];
  stats: NetworkStats;
}

export interface SaveMacroResponse {
  ok: boolean;
  revision: number;
  macro: MacroRecord;
  stats: NetworkStats;
}

export interface DeleteMacroResponse {
  ok: boolean;
  deleted: string;
  revision: number;
  stats: NetworkStats;
}

export interface ExplainStep {
  order: number;
  atom: string;
  kind: string;
  strategy: string;
  priority: number;
  estimated_rows: number | null;
  bound_vars: string[];
}

export interface ExplainClausePlan {
  clause_index: number;
  head: string;
  recursive: boolean;
  steps: ExplainStep[];
}

export interface QueryPlan {
  expr: string;
  relation: string;
  relation_type: string;
  strategy: string;
  selected_slot: string | null;
  estimated_rows: number;
  uses_tabling: boolean;
  clauses: ExplainClausePlan[];
  recommendations: string[];
  analyzed: boolean;
  actual_rows: number | null;
  actual_steps: number | null;
  elapsed_us: number | null;
}

export interface FactProvenance {
  fact_id: number;
  root_trigger: string;
  derived_by_rule: string | null;
  steps_summary: string[];
  rejected_alternatives: string[];
  tx_hash: string;
}

export interface WhyFactResponse {
  fact_id: number;
  origin: 'rule_tx' | 'direct';
  fact: FactRecord;
  provenance: FactProvenance | null;
}

export interface WhyNotSuggestion {
  target: string;
  description: string;
  candidate_expr: string | null;
  verified: boolean;
}

export interface WhyNotReport {
  expr: string;
  is_event: boolean;
  succeeded: boolean;
  rollback_reason: string | null;
  failed_rule: string | null;
  failed_contract: string | null;
  trace: string[];
  suggestions: WhyNotSuggestion[];
}

export interface ChainVerification {
  valid: boolean;
  checked_entries: number;
  legacy_entries: number;
  head_hash: string | null;
  broken_at_seq: number | null;
  reason: string | null;
}

export interface DependencyEdge {
  from: string;
  from_kind: string;
  to: string;
  edge_kind: string;
  negative: boolean;
}

export interface RuleConflict {
  rule_a: string;
  rule_b: string;
  trigger_relation: string;
  target_relation: string;
  reason: string;
}

export interface ImpactReport {
  relation: string;
  direct_vrs: string[];
  transitive_vrs: string[];
  direct_rules: string[];
  transitive_rules: string[];
  affected_relations: string[];
}

export interface AnalysisReport {
  stratified: boolean;
  strata: Record<string, number>;
  negative_cycles: string[][];
  rule_cycles: string[][];
  conflicts: RuleConflict[];
  edges: DependencyEdge[];
  warnings: string[];
  impact?: ImpactReport;
}

export interface TestCaseReport {
  name: string;
  passed: boolean;
  message: string;
  steps: number;
}

export interface TestSuiteReport {
  total: number;
  passed: number;
  failed: number;
  results: TestCaseReport[];
}

export interface BranchRecord {
  name: string;
  parent_branch: string | null;
  base_revision: number;
  head_revision: number;
  updated_at: number;
  active: boolean;
}

export interface BranchListResponse {
  active_branch: string;
  count: number;
  branches: BranchRecord[];
}

export type MergeStrategy = 'strict' | 'ours' | 'theirs';

export interface MergeConflict {
  kind: string;
  entity: string;
  detail: string;
  ours_value: string | null;
  theirs_value: string | null;
  resolved_by: string | null;
}

export interface MergeReport {
  ok: boolean;
  dry_run: boolean;
  strategy: MergeStrategy;
  conflicts: MergeConflict[];
  stats: {
    classes_merged: number;
    links_merged: number;
    objects_merged: number;
    facts_merged: number;
    associations_merged: number;
    rules_merged: number;
    tests_merged: number;
  };
  merged_ddl: string | null;
  active_branch?: string;
  source?: string;
  revision?: number;
}

export interface PatchRuleResponse {
  ok: boolean;
  revision: number;
  rule: RuleDef | null;
}

export type GraphMode = 'data' | 'schema' | 'both';

export interface GraphNode {
  id: string;
  object_id: number | null;
  kind: string;
  label: string;
  class_name: string;
  categ: string | null;
  is_nucleo: boolean;
}

export interface GraphEdge {
  id: string;
  source: string;
  target: string;
  relation: string;
  aspect_name: string;
  aspect_form: string;
  fact_id: number | null;
}

export interface GraphPayload {
  mode: string;
  truncated: boolean;
  total_nodes?: number;
  total_edges?: number;
  focus_object_id?: number | null;
  hops?: number | null;
  nodes: GraphNode[];
  edges: GraphEdge[];
}

export interface FactArg {
  aspect: string;
  object_id: number;
  display: string;
  class_name: string;
}

export interface FactRecord {
  id: number;
  link_id: number;
  relation: string;
  arity: number;
  args: FactArg[];
  is_nucleo: boolean;
  is_event: boolean;
  is_virtual?: boolean;
}

export interface FactListResponse {
  facts: FactRecord[];
  count: number;
  total: number;
  offset: number;
  limit: number;
}

export interface TxTraceEvent {
  step: number;
  depth: number;
  kind: string;
  rule_name: string | null;
  alt_index: number | null;
  alt_total: number | null;
  bindings: Record<string, string>;
  detail: string;
}

export interface TxReport {
  root_fact: number | null;
  committed: boolean;
  steps: number;
  trace: string[];
  events?: TxTraceEvent[];
}

export interface AssertTxResponse {
  ok: boolean;
  revision?: number;
  tx: TxReport;
  stats: NetworkStats;
}

export interface JournalEntry {
  seq: number;
  revision: number;
  timestamp: number;
  op: string;
  summary: string;
  steps: number;
  events_count: number;
}

export interface HistoryResponse {
  id: string;
  revision: number;
  can_undo: boolean;
  can_redo: boolean;
  undo_label: string | null;
  redo_label: string | null;
  total: number;
  entries: JournalEntry[];
}

export interface HistoryMutationResponse {
  ok: boolean;
  workspace: WorkspaceSummary;
}

export interface RevisionsResponse {
  id: string;
  current_revision: number;
  revisions: number[];
}

export interface DiffLine {
  kind: 'same' | 'add' | 'remove';
  old_line: number | null;
  new_line: number | null;
  text: string;
}

export interface DiffResponse {
  from_rev: number;
  to_rev: number;
  added: number;
  removed: number;
  unchanged: number;
  lines: DiffLine[];
}

export interface RestoreRevisionResponse {
  ok: boolean;
  restored_from: number;
  workspace: WorkspaceSummary;
}

export interface MoveListFactInput {
  link_name: string;
  aspect_name: string;
  object_id: number;
  fact_id: number;
  new_pos: number;
}

export interface MoveListFactResponse {
  ok: boolean;
  revision: number;
  workspace: WorkspaceSummary;
}

export interface DerivationNode {
  atom: string;
  kind: string;
  fact_id?: number | null;
  object_ids?: number[];
  bindings: Record<string, string>;
  children: DerivationNode[];
}

export interface QueryRow {
  bindings: Record<string, string>;
  values: Record<string, string | number | null>;
  trace: DerivationNode | null;
}

export interface QueryResult {
  relation: string;
  columns: string[];
  rows: QueryRow[];
}

export interface AspectSummary {
  link_id: number;
  link_name: string;
  aspect_idx: number;
  aspect_name: string;
  aspect_type: string;
  count: number;
  is_virtual?: boolean;
}

export interface NavAspectGroup {
  summary: AspectSummary;
  facts: FactRecord[];
}

export interface NavObjectResponse {
  object_id: number;
  display: string;
  name?: string | null;
  class_name: string;
  categ?: string;
  value?: string | number | null;
  is_nucleo: boolean;
  aspects: NavAspectGroup[];
}

interface ErrorEnvelope {
  error?: {
    code?: string;
    message?: string;
    trace?: string[];
    events?: TxTraceEvent[];
  };
}

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly trace: string[];
  readonly events: TxTraceEvent[];

  constructor(
    status: number,
    code: string,
    message: string,
    trace: string[] = [],
    events: TxTraceEvent[] = [],
  ) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
    this.trace = trace;
    this.events = events;
  }
}

async function requestJson<T>(path: string, init?: RequestInit): Promise<T> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
  };
  if (init?.body !== undefined) {
    headers['Content-Type'] = 'application/json';
  }
  const response = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: {
      ...headers,
      ...(init?.headers as Record<string, string> | undefined),
    },
  });

  if (response.status === 204) {
    return undefined as T;
  }

  const text = await response.text();
  let parsed: unknown = null;
  if (text.length > 0) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = null;
    }
  }

  if (!response.ok) {
    const env = (parsed ?? {}) as ErrorEnvelope;
    const code = env.error?.code ?? `HTTP_${response.status}`;
    const message = env.error?.message ?? (text || response.statusText || 'Request failed');
    const trace = Array.isArray(env.error?.trace) ? env.error.trace : [];
    const events = Array.isArray(env.error?.events) ? env.error.events : [];
    throw new ApiError(response.status, code, message, trace, events);
  }

  return parsed as T;
}

function encodeId(id: string): string {
  return encodeURIComponent(id);
}

function revisionHeaders(expectedRevision?: number): Record<string, string> | undefined {
  if (expectedRevision === undefined) {
    return undefined;
  }
  return { 'If-Match': `"${expectedRevision}"` };
}

export const abrialApi = {
  getHealth(): Promise<HealthResponse> {
    return requestJson<HealthResponse>('/health');
  },

  listWorkspaces(): Promise<WorkspaceListResponse> {
    return requestJson<WorkspaceListResponse>('/kb');
  },

  createWorkspace(input: CreateWorkspaceInput): Promise<WorkspaceSummary> {
    return requestJson<WorkspaceSummary>('/kb', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  },

  deleteWorkspace(kbId: string): Promise<void> {
    return requestJson<void>(`/kb/${encodeId(kbId)}`, {
      method: 'DELETE',
    });
  },

  getWorkspace(kbId: string, includeNucleo = false): Promise<WorkspaceDetail> {
    return requestJson<WorkspaceDetail>(
      `/kb/${encodeId(kbId)}?include_nucleo=${includeNucleo ? 'true' : 'false'}`,
    );
  },

  getHistory(kbId: string, limit = 50): Promise<HistoryResponse> {
    return requestJson<HistoryResponse>(`/kb/${encodeId(kbId)}/history?limit=${limit}`);
  },

  undo(kbId: string, expectedRevision?: number): Promise<HistoryMutationResponse> {
    return requestJson<HistoryMutationResponse>(`/kb/${encodeId(kbId)}/undo`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: '{}',
    });
  },

  redo(kbId: string, expectedRevision?: number): Promise<HistoryMutationResponse> {
    return requestJson<HistoryMutationResponse>(`/kb/${encodeId(kbId)}/redo`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: '{}',
    });
  },

  resetWorkspace(kbId: string, expectedRevision?: number): Promise<HistoryMutationResponse> {
    return requestJson<HistoryMutationResponse>(`/kb/${encodeId(kbId)}/reset`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: '{}',
    });
  },

  listRevisions(kbId: string): Promise<RevisionsResponse> {
    return requestJson<RevisionsResponse>(`/kb/${encodeId(kbId)}/revisions`);
  },

  diffRevisions(kbId: string, fromRev: number, toRev: number): Promise<DiffResponse> {
    return requestJson<DiffResponse>(
      `/kb/${encodeId(kbId)}/diff?from=${fromRev}&to=${toRev}`,
    );
  },

  restoreRevision(
    kbId: string,
    targetRev: number,
    expectedRevision?: number,
  ): Promise<RestoreRevisionResponse> {
    return requestJson<RestoreRevisionResponse>(
      `/kb/${encodeId(kbId)}/revisions/${targetRev}/restore`,
      {
        method: 'POST',
        headers: revisionHeaders(expectedRevision),
        body: '{}',
      },
    );
  },

  moveListFact(
    kbId: string,
    input: MoveListFactInput,
    expectedRevision?: number,
  ): Promise<MoveListFactResponse> {
    return requestJson<MoveListFactResponse>(`/kb/${encodeId(kbId)}/list/move`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(input),
    });
  },

  loadDdl(
    kbId: string,
    ddl: string,
    runRules = true,
    expectedRevision?: number,
  ): Promise<LoadDdlResponse> {
    return requestJson<LoadDdlResponse>(`/kb/${encodeId(kbId)}/ddl`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ ddl, run_rules: runRules }),
    });
  },

  exportDdl(kbId: string, scope: ExportScope = 'all'): Promise<ExportDdlResponse> {
    return requestJson<ExportDdlResponse>(
      `/kb/${encodeId(kbId)}/export?format=json&scope=${encodeId(scope)}`,
    );
  },

  listObjects(
    kbId: string,
    options: {
      className?: string;
      search?: string;
      includeSubclasses?: boolean;
      includeNucleo?: boolean;
      limit?: number;
      offset?: number;
    } = {},
  ): Promise<ObjectListResponse> {
    const params = new URLSearchParams();
    if (options.className?.trim()) {
      params.set('class', options.className.trim());
    }
    if (options.search?.trim()) {
      params.set('search', options.search.trim());
    }
    if (options.includeSubclasses !== undefined) {
      params.set('include_subclasses', options.includeSubclasses ? 'true' : 'false');
    }
    if (options.includeNucleo !== undefined) {
      params.set('include_nucleo', options.includeNucleo ? 'true' : 'false');
    }
    params.set('limit', String(options.limit ?? 100));
    params.set('offset', String(options.offset ?? 0));
    return requestJson<ObjectListResponse>(`/kb/${encodeId(kbId)}/objects?${params.toString()}`);
  },

  createObject(
    kbId: string,
    input: CreateObjectInput,
    expectedRevision?: number,
  ): Promise<CreateObjectResponse> {
    return requestJson<CreateObjectResponse>(`/kb/${encodeId(kbId)}/objects`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(input),
    });
  },

  updateObject(
    kbId: string,
    objectId: number,
    input: PatchObjectInput,
    expectedRevision?: number,
  ): Promise<PatchObjectResponse> {
    return requestJson<PatchObjectResponse>(`/kb/${encodeId(kbId)}/objects/${objectId}`, {
      method: 'PATCH',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(input),
    });
  },

  deleteObject(kbId: string, objectId: number, expectedRevision?: number): Promise<void> {
    return requestJson<void>(`/kb/${encodeId(kbId)}/objects/${objectId}`, {
      method: 'DELETE',
      headers: revisionHeaders(expectedRevision),
    });
  },

  clearAspectLinks(
    kbId: string,
    objectId: number,
    linkName: string,
    aspectName: string,
    expectedRevision?: number,
  ): Promise<ClearAspectResponse> {
    return requestJson<ClearAspectResponse>(
      `/kb/${encodeId(kbId)}/nav/${objectId}/aspects/${encodeId(linkName)}/${encodeId(aspectName)}`,
      {
        method: 'DELETE',
        headers: revisionHeaders(expectedRevision),
      },
    );
  },

  toggleUnary(
    kbId: string,
    linkName: string,
    objectId: number,
    expectedRevision?: number,
  ): Promise<ToggleUnaryResponse> {
    return requestJson<ToggleUnaryResponse>(`/kb/${encodeId(kbId)}/unary/toggle`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ link_name: linkName, object_id: objectId }),
    });
  },

  deleteSchemaItem(
    kbId: string,
    kind: SchemaKind,
    name: string,
    expectedRevision?: number,
  ): Promise<DeleteSchemaResponse> {
    return requestJson<DeleteSchemaResponse>(
      `/kb/${encodeId(kbId)}/schema/${encodeId(kind)}/${encodeId(name)}`,
      {
        method: 'DELETE',
        headers: revisionHeaders(expectedRevision),
      },
    );
  },

  getGraph(
    kbId: string,
    options: {
      mode?: GraphMode;
      includeNucleo?: boolean;
      limit?: number;
      search?: string;
      relation?: string;
      classFilter?: string;
      focus?: number | null;
      hops?: number;
    } = {},
  ): Promise<GraphPayload> {
    const params = new URLSearchParams();
    params.set('mode', options.mode ?? 'data');
    params.set('include_nucleo', options.includeNucleo ? 'true' : 'false');
    params.set('limit', String(options.limit ?? 300));
    if (options.search?.trim()) {
      params.set('search', options.search.trim());
    }
    if (options.relation?.trim()) {
      params.set('relation', options.relation.trim());
    }
    if (options.classFilter?.trim()) {
      params.set('class', options.classFilter.trim());
    }
    if (options.focus !== undefined && options.focus !== null) {
      params.set('focus', String(options.focus));
      params.set('hops', String(options.hops ?? 1));
    }
    return requestJson<GraphPayload>(`/kb/${encodeId(kbId)}/graph?${params.toString()}`);
  },

  listFacts(
    kbId: string,
    options: {
      relation?: string;
      includeNucleo?: boolean;
      limit?: number;
      offset?: number;
    } = {},
  ): Promise<FactListResponse> {
    const params = new URLSearchParams();
    if (options.relation) {
      params.set('relation', options.relation);
    }
    params.set('include_nucleo', options.includeNucleo ? 'true' : 'false');
    params.set('limit', String(options.limit ?? 50));
    params.set('offset', String(options.offset ?? 0));
    return requestJson<FactListResponse>(`/kb/${encodeId(kbId)}/facts?${params.toString()}`);
  },

  assertFact(kbId: string, expr: string, expectedRevision?: number): Promise<AssertTxResponse> {
    return requestJson<AssertTxResponse>(`/kb/${encodeId(kbId)}/facts`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ expr }),
    });
  },

  deleteFact(kbId: string, factId: number, expectedRevision?: number): Promise<void> {
    return requestJson<void>(`/kb/${encodeId(kbId)}/facts/${factId}`, {
      method: 'DELETE',
      headers: revisionHeaders(expectedRevision),
    });
  },

  assertEvent(kbId: string, expr: string, expectedRevision?: number): Promise<AssertTxResponse> {
    return requestJson<AssertTxResponse>(`/kb/${encodeId(kbId)}/events`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ expr }),
    });
  },

  query(
    kbId: string,
    expr: string,
    options: { trace?: boolean; openScan?: boolean } = {},
  ): Promise<QueryResult> {
    return requestJson<QueryResult>(`/kb/${encodeId(kbId)}/query`, {
      method: 'POST',
      body: JSON.stringify({
        expr,
        trace: options.trace ?? true,
        open_scan: options.openScan ?? false,
      }),
    });
  },

  navigateObject(
    kbId: string,
    objectId: number,
    includeNucleo = false,
    includeEmpty = false,
  ): Promise<NavObjectResponse> {
    const emptyParam = includeEmpty ? '&include_empty=true' : '';
    return requestJson<NavObjectResponse>(
      `/kb/${encodeId(kbId)}/nav/${objectId}?include_nucleo=${includeNucleo ? 'true' : 'false'}${emptyParam}`,
    );
  },

  evalMacro(
    kbId: string,
    payload: MacroEvalRequest,
    expectedRevision?: number,
  ): Promise<MacroEvalResponse> {
    return requestJson<MacroEvalResponse>(`/kb/${encodeId(kbId)}/macro/eval`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  listMacros(kbId: string): Promise<MacroListResponse> {
    return requestJson<MacroListResponse>(`/kb/${encodeId(kbId)}/macros`);
  },

  saveMacro(
    kbId: string,
    name: string,
    body: string,
    expectedRevision?: number,
  ): Promise<SaveMacroResponse> {
    return requestJson<SaveMacroResponse>(
      `/kb/${encodeId(kbId)}/macros/${encodeId(name)}`,
      {
        method: 'PUT',
        headers: revisionHeaders(expectedRevision),
        body: JSON.stringify({ body }),
      },
    );
  },

  deleteMacro(
    kbId: string,
    name: string,
    expectedRevision?: number,
  ): Promise<DeleteMacroResponse> {
    return requestJson<DeleteMacroResponse>(
      `/kb/${encodeId(kbId)}/macros/${encodeId(name)}`,
      {
        method: 'DELETE',
        headers: revisionHeaders(expectedRevision),
      },
    );
  },

  patchRule(
    kbId: string,
    ruleName: string,
    patch: { priority?: number; enabled?: boolean },
    expectedRevision?: number,
  ): Promise<PatchRuleResponse> {
    return requestJson<PatchRuleResponse>(`/kb/${encodeId(kbId)}/rules/${encodeId(ruleName)}`, {
      method: 'PATCH',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(patch),
    });
  },

  getAnalysis(kbId: string, impactRelation?: string): Promise<AnalysisReport> {
    const query = impactRelation?.trim()
      ? `?impact=${encodeId(impactRelation.trim())}`
      : '';
    return requestJson<AnalysisReport>(`/kb/${encodeId(kbId)}/analysis${query}`);
  },

  runTests(kbId: string): Promise<TestSuiteReport> {
    return requestJson<TestSuiteReport>(`/kb/${encodeId(kbId)}/tests/run`, {
      method: 'POST',
      body: '{}',
    });
  },

  explainQuery(
    kbId: string,
    expr: string,
    options: { allowOpenScan?: boolean; analyze?: boolean } = {},
  ): Promise<QueryPlan> {
    return requestJson<QueryPlan>(`/kb/${encodeId(kbId)}/explain`, {
      method: 'POST',
      body: JSON.stringify({
        expr,
        allow_open_scan: options.allowOpenScan ?? false,
        analyze: options.analyze ?? false,
      }),
    });
  },

  whyFact(kbId: string, factId: number): Promise<WhyFactResponse> {
    return requestJson<WhyFactResponse>(`/kb/${encodeId(kbId)}/facts/${factId}/why`);
  },

  explainWhyNot(kbId: string, expr: string, isEvent = false): Promise<WhyNotReport> {
    return requestJson<WhyNotReport>(`/kb/${encodeId(kbId)}/why-not`, {
      method: 'POST',
      body: JSON.stringify({ expr, is_event: isEvent }),
    });
  },

  verifyProvenance(kbId: string): Promise<ChainVerification> {
    return requestJson<ChainVerification>(`/kb/${encodeId(kbId)}/provenance/verify`);
  },

  listBranches(kbId: string): Promise<BranchListResponse> {
    return requestJson<BranchListResponse>(`/kb/${encodeId(kbId)}/branches`);
  },

  createBranch(
    kbId: string,
    name: string,
    from?: string,
    expectedRevision?: number,
  ): Promise<{ ok: boolean; active_branch: string; branch: BranchRecord }> {
    return requestJson<{ ok: boolean; active_branch: string; branch: BranchRecord }>(
      `/kb/${encodeId(kbId)}/branches`,
      {
        method: 'POST',
        headers: revisionHeaders(expectedRevision),
        body: JSON.stringify(from ? { name, from } : { name }),
      },
    );
  },

  checkoutBranch(
    kbId: string,
    name: string,
    expectedRevision?: number,
  ): Promise<WorkspaceSummary> {
    return requestJson<WorkspaceSummary>(
      `/kb/${encodeId(kbId)}/branches/${encodeId(name)}/checkout`,
      {
        method: 'POST',
        headers: revisionHeaders(expectedRevision),
        body: '{}',
      },
    );
  },

  async mergeBranch(
    kbId: string,
    source: string,
    strategy: MergeStrategy = 'strict',
    dryRun = false,
    expectedRevision?: number,
  ): Promise<MergeReport> {
    const headers: Record<string, string> = {
      Accept: 'application/json',
      'Content-Type': 'application/json',
      ...(revisionHeaders(expectedRevision) ?? {}),
    };
    const response = await fetch(`${API_BASE}/kb/${encodeId(kbId)}/branches/merge`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ source, strategy, dry_run: dryRun }),
    });
    const text = await response.text();
    const parsed = text.length > 0 ? (JSON.parse(text) as unknown) : {};
    if (response.ok || (response.status === 409 && typeof parsed === 'object' && parsed !== null && 'conflicts' in parsed)) {
      return parsed as MergeReport;
    }
    const env = (parsed ?? {}) as ErrorEnvelope;
    throw new ApiError(
      response.status,
      env.error?.code ?? `HTTP_${response.status}`,
      env.error?.message ?? (text || 'Merge failed'),
    );
  },

  deleteBranch(kbId: string, name: string, expectedRevision?: number): Promise<void> {
    return requestJson<void>(`/kb/${encodeId(kbId)}/branches/${encodeId(name)}`, {
      method: 'DELETE',
      headers: revisionHeaders(expectedRevision),
    });
  },

  // Stage 9C: CQRS Hypertables & Auto-Generated Forms
  getClassHypertable(
    kbId: string,
    className: string,
    options: {
      search?: string;
      sortBy?: string;
      sortDesc?: boolean;
      offset?: number;
      limit?: number;
      includeSubclasses?: boolean;
    } = {},
  ): Promise<HypertablePage> {
    const params = new URLSearchParams();
    if (options.search?.trim()) params.set('search', options.search.trim());
    if (options.sortBy) params.set('sort_by', options.sortBy);
    if (options.sortDesc) params.set('sort_desc', 'true');
    if (options.offset !== undefined) params.set('offset', String(options.offset));
    if (options.limit !== undefined) params.set('limit', String(options.limit));
    if (options.includeSubclasses !== undefined) {
      params.set('include_subclasses', options.includeSubclasses ? 'true' : 'false');
    }
    const qs = params.toString();
    return requestJson<HypertablePage>(
      `/kb/${encodeId(kbId)}/views/class/${encodeId(className)}${qs ? `?${qs}` : ''}`,
    );
  },

  getObjectForm(kbId: string, objectId: number): Promise<ObjectFormSpec> {
    return requestJson<ObjectFormSpec>(`/kb/${encodeId(kbId)}/views/object/${objectId}/form`);
  },

  // Stage 9C: DB-stored CUSTOM_PRIMITIVE plugins
  listPrimitives(kbId: string): Promise<PrimitivesListResponse> {
    return requestJson<PrimitivesListResponse>(`/kb/${encodeId(kbId)}/primitives`);
  },

  upsertPrimitive(
    kbId: string,
    payload: UpsertPrimitiveInput,
    expectedRevision?: number,
  ): Promise<{ ok: boolean; revision: number; primitive: CustomPrimitiveDef }> {
    return requestJson<{ ok: boolean; revision: number; primitive: CustomPrimitiveDef }>(
      `/kb/${encodeId(kbId)}/primitives`,
      {
        method: 'POST',
        headers: revisionHeaders(expectedRevision),
        body: JSON.stringify(payload),
      },
    );
  },

  deletePrimitive(
    kbId: string,
    name: string,
    expectedRevision?: number,
  ): Promise<{ ok: boolean; deleted: string; revision: number }> {
    return requestJson<{ ok: boolean; deleted: string; revision: number }>(
      `/kb/${encodeId(kbId)}/primitives/${encodeId(name)}`,
      {
        method: 'DELETE',
        headers: revisionHeaders(expectedRevision),
      },
    );
  },

  // Stage 9C: UKIF v1.0 Interchange Format
  async exportUkif(kbId: string): Promise<string> {
    const response = await fetch(`${API_BASE}/kb/${encodeId(kbId)}/ukif`, {
      headers: { Accept: 'application/json' },
    });
    const text = await response.text();
    if (!response.ok) {
      throw new ApiError(response.status, `HTTP_${response.status}`, text || 'UKIF export failed');
    }
    return text;
  },

  importUkif(
    kbId: string,
    ukif: string,
    mode: 'merge' | 'replace' = 'merge',
    runRules = false,
    expectedRevision?: number,
  ): Promise<UkifImportResponse> {
    return requestJson<UkifImportResponse>(`/kb/${encodeId(kbId)}/ukif`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ ukif, mode, run_rules: runRules }),
    });
  },

  // Stage 9D: Temporal Core & LTL
  temporalQuery(
    kbId: string,
    expr: string,
    atTs: number,
    options: { openScan?: boolean; trace?: boolean } = {},
  ): Promise<TemporalQueryResponse> {
    return requestJson<TemporalQueryResponse>(`/kb/${encodeId(kbId)}/temporal/query`, {
      method: 'POST',
      body: JSON.stringify({
        mode: 'at_time',
        expr,
        at_ts: atTs,
        open_scan: options.openScan ?? false,
        trace: options.trace ?? false,
      }),
    });
  },

  pastNotPresent(
    kbId: string,
    relation: string,
    pastTs: number,
    nowTs: number,
  ): Promise<PastNotPresentReport> {
    return requestJson<PastNotPresentReport>(`/kb/${encodeId(kbId)}/temporal/query`, {
      method: 'POST',
      body: JSON.stringify({
        mode: 'past_not_present',
        relation,
        past_ts: pastTs,
        now_ts: nowTs,
      }),
    });
  },

  sweepExpired(
    kbId: string,
    nowTs: number,
    fireEvents = true,
    expectedRevision?: number,
  ): Promise<{ ok: boolean; revision: number; report: SweepReport }> {
    return requestJson<{ ok: boolean; revision: number; report: SweepReport }>(
      `/kb/${encodeId(kbId)}/temporal/sweep`,
      {
        method: 'POST',
        headers: revisionHeaders(expectedRevision),
        body: JSON.stringify({ now_ts: nowTs, fire_events: fireEvents }),
      },
    );
  },

  verifyLtl(
    kbId: string,
    payload: { kind: LtlKind; p: string; q?: string; timestamps?: number[] },
  ): Promise<LtlReport> {
    return requestJson<LtlReport>(`/kb/${encodeId(kbId)}/temporal/ltl`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  // Stage 9D: 5-Factor Confidence & Causal Inference / RCA
  setFactMeta(
    kbId: string,
    factId: number,
    payload: {
      temporal?: {
        valid_from?: number | null;
        valid_to?: number | null;
        created_at?: number;
        ttl_seconds?: number | null;
        on_expire_event?: string | null;
      };
      confidence?:
        | number
        | {
            data_quality?: number;
            rule_validity?: number;
            model_agreement?: number;
            data_freshness?: number;
            semantic_coverage?: number;
            source?: string;
            approve_threshold?: number;
            decline_threshold?: number;
          };
    },
    expectedRevision?: number,
  ): Promise<{
    ok: boolean;
    revision: number;
    fact_id: number;
    temporal: TemporalMeta | null;
    confidence: FactConfidence | null;
    evaluation: ConfidenceEvalReport | null;
  }> {
    return requestJson(`/kb/${encodeId(kbId)}/facts/${factId}/meta`, {
      method: 'PUT',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  getFactConfidence(kbId: string, factId: number, nowTs?: number): Promise<ConfidenceEvalReport> {
    const qs = nowTs !== undefined ? `?now_ts=${nowTs}` : '';
    return requestJson<ConfidenceEvalReport>(
      `/kb/${encodeId(kbId)}/facts/${factId}/confidence${qs}`,
    );
  },

  causalIntervene(
    kbId: string,
    intervention: string,
    targetQuery: string,
    isEvent = false,
  ): Promise<InterventionReport> {
    return requestJson<InterventionReport>(`/kb/${encodeId(kbId)}/causal/intervene`, {
      method: 'POST',
      body: JSON.stringify({
        intervention,
        target_query: targetQuery,
        is_event: isEvent,
      }),
    });
  },

  causalRca(
    kbId: string,
    payload: { fact_id?: number; expr?: string },
  ): Promise<RcaReport> {
    return requestJson<RcaReport>(`/kb/${encodeId(kbId)}/causal/rca`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  // Stage 9D: Neuro-Symbolic Embeddings, Search & NL->DDL Rule Compiler
  setEmbedding(
    kbId: string,
    objectId: number,
    model: string,
    vector: number[],
    expectedRevision?: number,
  ): Promise<{ ok: boolean; revision: number; embedding: EmbeddingRecord | null }> {
    return requestJson(`/kb/${encodeId(kbId)}/embeddings/${objectId}`, {
      method: 'PUT',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ model, vector }),
    });
  },

  neuroSearch(
    kbId: string,
    query: string,
    options: { className?: string; topK?: number; minSimilarity?: number } = {},
  ): Promise<NeuroSearchResponse> {
    return requestJson<NeuroSearchResponse>(`/kb/${encodeId(kbId)}/neuro/search`, {
      method: 'POST',
      body: JSON.stringify({
        query,
        class: options.className?.trim() || undefined,
        top_k: options.topK ?? 10,
        min_similarity: options.minSimilarity ?? -1.0,
      }),
    });
  },

  compileNlRule(
    kbId: string,
    payload: {
      prompt: string;
      rule_name?: string;
      priority?: number;
      examples?: NlRuleExampleInput[];
      apply?: boolean;
    },
    expectedRevision?: number,
  ): Promise<NlCompileApiResponse> {
    return requestJson<NlCompileApiResponse>(`/kb/${encodeId(kbId)}/neuro/compile-rule`, {
      method: 'POST',
      headers: payload.apply ? revisionHeaders(expectedRevision) : {},
      body: JSON.stringify(payload),
    });
  },

  // Stage 9D: AI2DTab 2D Card-Matrix & Combine Cards
  getMatrix2d(
    kbId: string,
    options: { rowClass?: string; colClass?: string; cellLink?: string } = {},
  ): Promise<Matrix2D> {
    const params = new URLSearchParams();
    if (options.rowClass?.trim()) params.set('row_class', options.rowClass.trim());
    if (options.colClass?.trim()) params.set('col_class', options.colClass.trim());
    if (options.cellLink?.trim()) params.set('cell_link', options.cellLink.trim());
    const qs = params.toString();
    return requestJson<Matrix2D>(`/kb/${encodeId(kbId)}/matrix2d${qs ? `?${qs}` : ''}`);
  },

  combineCards(
    kbId: string,
    objectA: number,
    objectB: number,
    targetName: string,
    runRules = true,
    expectedRevision?: number,
  ): Promise<{ ok: boolean; revision: number; report: CombineCardsReport }> {
    return requestJson(`/kb/${encodeId(kbId)}/matrix2d/combine`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({
        object_a: objectA,
        object_b: objectB,
        target_name: targetName,
        run_rules: runRules,
      }),
    });
  },

  // Stage 9D: Lamport-Clock CRDT & Live SSE Push URL
  getCrdtState(kbId: string): Promise<CrdtStateResponse> {
    return requestJson<CrdtStateResponse>(`/kb/${encodeId(kbId)}/crdt/state`);
  },

  crdtSync(
    kbId: string,
    ops: CrdtOpInput[],
    sinceClock = 0,
    runRules = true,
  ): Promise<CrdtSyncApiResponse> {
    return requestJson<CrdtSyncApiResponse>(`/kb/${encodeId(kbId)}/crdt/sync`, {
      method: 'POST',
      body: JSON.stringify({ ops, since_clock: sinceClock, run_rules: runRules }),
    });
  },

  eventsStreamUrl(kbId: string): string {
    return `${API_BASE}/kb/${encodeId(kbId)}/events/stream`;
  },

  // Stage 10: Reversible Graph-Matrix Specification & Evidence Workbench
  projectMatrixGraph(
    kbId: string,
    filter: MatrixGraphFilterInput = {},
  ): Promise<MatrixGraphProjection> {
    return requestJson<MatrixGraphProjection>(`/kb/${encodeId(kbId)}/matrix-graph/project`, {
      method: 'POST',
      body: JSON.stringify(filter),
    });
  },

  verifyMatrixGraph(
    kbId: string,
    filter: MatrixGraphFilterInput = {},
  ): Promise<MatrixVerifyReport> {
    return requestJson<MatrixVerifyReport>(`/kb/${encodeId(kbId)}/matrix-graph/verify`, {
      method: 'POST',
      body: JSON.stringify(filter),
    });
  },

  analyzeAnchorImpact(
    kbId: string,
    payload: MatrixGraphFilterInput & {
      file: string;
      anchor?: string;
      new_hash?: string;
      mark_stale?: boolean;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; report: AnchorImpactReport }> {
    return requestJson<{ revision: number; report: AnchorImpactReport }>(
      `/kb/${encodeId(kbId)}/matrix-graph/impact`,
      {
        method: 'POST',
        headers: payload.mark_stale ? revisionHeaders(expectedRevision) : {},
        body: JSON.stringify(payload),
      },
    );
  },

  compareMatrixGraphs(
    kbId: string,
    payload: MatrixGraphFilterInput & {
      left_branch?: string;
      right_branch?: string;
      left_ts?: number;
      right_ts?: number;
    },
  ): Promise<PairwiseCompareReport> {
    return requestJson<PairwiseCompareReport>(`/kb/${encodeId(kbId)}/matrix-graph/compare`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  // Stage 11: Cryptographic Trust (Ed25519 + Human vs Machine) & 5-Level Provenance
  listTrustActors(kbId: string): Promise<TrustActorsResponse> {
    return requestJson<TrustActorsResponse>(`/kb/${encodeId(kbId)}/trust/actors`);
  },

  registerTrustActor(
    kbId: string,
    payload: {
      actor_id: string;
      display_name?: string;
      kind: ActorKind;
      role: TrustRole;
      public_key_hex?: string;
      passphrase?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; actor: TrustActorRecord; generated_seed_hex: string | null }> {
    return requestJson(`/kb/${encodeId(kbId)}/trust/actors`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  revokeTrustActor(
    kbId: string,
    targetActorId: string,
    payload: {
      revoked_by: string;
      reason: string;
      signing_seed_hex?: string;
      passphrase?: string;
      signature_hex?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; actor: TrustActorRecord }> {
    return requestJson(`/kb/${encodeId(kbId)}/trust/actors/${encodeId(targetActorId)}/revoke`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  listTrustProposals(
    kbId: string,
    filters: { status?: string; author_id?: string; author_kind?: string } = {},
  ): Promise<TrustProposalsResponse> {
    const params = new URLSearchParams();
    if (filters.status) params.set('status', filters.status);
    if (filters.author_id) params.set('author_id', filters.author_id);
    if (filters.author_kind) params.set('author_kind', filters.author_kind);
    const qs = params.toString() ? `?${params.toString()}` : '';
    return requestJson<TrustProposalsResponse>(`/kb/${encodeId(kbId)}/trust/proposals${qs}`);
  },

  submitTrustProposal(
    kbId: string,
    payload: {
      author_id: string;
      title: string;
      ddl: string;
      rationale: string;
      source_anchors?: SourceAnchor[];
      signing_seed_hex?: string;
      passphrase?: string;
      signature_hex?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; proposal: GovernanceProposal }> {
    return requestJson(`/kb/${encodeId(kbId)}/trust/proposals`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  reviewTrustProposal(
    kbId: string,
    proposalId: string,
    payload: {
      reviewer_id: string;
      approve: boolean;
      note: string;
      signing_seed_hex?: string;
      passphrase?: string;
      signature_hex?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; proposal: GovernanceProposal }> {
    return requestJson(`/kb/${encodeId(kbId)}/trust/proposals/${encodeId(proposalId)}/review`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  fileTrustAppeal(
    kbId: string,
    proposalId: string,
    payload: {
      appellant_id: string;
      rationale: string;
      signing_seed_hex?: string;
      passphrase?: string;
      signature_hex?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; proposal: GovernanceProposal }> {
    return requestJson(`/kb/${encodeId(kbId)}/trust/proposals/${encodeId(proposalId)}/appeal`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  resolveTrustAppeal(
    kbId: string,
    proposalId: string,
    payload: {
      resolver_id: string;
      uphold: boolean;
      note: string;
      signing_seed_hex?: string;
      passphrase?: string;
      signature_hex?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; proposal: GovernanceProposal }> {
    return requestJson(
      `/kb/${encodeId(kbId)}/trust/proposals/${encodeId(proposalId)}/appeal/resolve`,
      {
        method: 'POST',
        headers: revisionHeaders(expectedRevision),
        body: JSON.stringify(payload),
      },
    );
  },

  getTrustAudit(
    kbId: string,
    filters: {
      performed_by?: string;
      actor_kind?: string;
      action?: string;
      proposal_id?: string;
    } = {},
  ): Promise<TrustAuditResponse> {
    const params = new URLSearchParams();
    if (filters.performed_by?.trim()) params.set('performed_by', filters.performed_by.trim());
    if (filters.actor_kind?.trim()) params.set('actor_kind', filters.actor_kind.trim());
    if (filters.action?.trim()) params.set('action', filters.action.trim());
    if (filters.proposal_id?.trim()) params.set('proposal_id', filters.proposal_id.trim());
    const qs = params.toString() ? `?${params.toString()}` : '';
    return requestJson<TrustAuditResponse>(`/kb/${encodeId(kbId)}/trust/audit${qs}`);
  },

  seedTrustDemo(
    kbId: string,
    expectedRevision?: number,
  ): Promise<TrustDemoSeedResponse> {
    return requestJson<TrustDemoSeedResponse>(`/kb/${encodeId(kbId)}/trust/demo-seed`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: '{}',
    });
  },

  getProvenanceLevels(
    kbId: string,
    payload: ProvenanceLevelsRequestInput,
  ): Promise<ProvenanceLevelsReport> {
    return requestJson<ProvenanceLevelsReport>(`/kb/${encodeId(kbId)}/provenance/levels`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  // Stage 12: 4-Beat AI2DTab Dialog Pipeline (L1 -> PLANT -> L2 -> ACCEPT -> L3 -> RUN -> L4, FETCH)
  getDialog4(kbId: string): Promise<Dialog4ApiResponse> {
    return requestJson<Dialog4ApiResponse>(`/kb/${encodeId(kbId)}/dialog4`);
  },

  execDialog4Command(
    kbId: string,
    payload: {
      command: string;
      actor_id?: string;
      actor_kind?: ActorKind;
      author_seed_hex?: string;
      author_passphrase?: string;
      reviewer_id?: string;
      reviewer_seed_hex?: string;
      reviewer_passphrase?: string;
      review_note?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; result: Dialog4CommandResult; dialog4: Dialog4State }> {
    return requestJson(`/kb/${encodeId(kbId)}/dialog4/command`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  distillDialog4(
    kbId: string,
    payload: { actor_id?: string; message_ids?: string[] } = {},
    expectedRevision?: number,
  ): Promise<{ revision: number; report: DistillReport; dialog4: Dialog4State }> {
    return requestJson(`/kb/${encodeId(kbId)}/dialog4/distill`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  acceptDialog4Cell(
    kbId: string,
    cellId: string,
    payload: {
      author_seed_hex?: string;
      author_passphrase?: string;
      author_signature_hex?: string;
      reviewer_id?: string;
      reviewer_seed_hex?: string;
      reviewer_passphrase?: string;
      reviewer_signature_hex?: string;
      review_note?: string;
    },
    expectedRevision?: number,
  ): Promise<{ revision: number; cell: DraftCell; dialog4: Dialog4State }> {
    return requestJson(`/kb/${encodeId(kbId)}/dialog4/cells/${encodeId(cellId)}/accept`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  runDialog4Action(
    kbId: string,
    payload: { kind?: 'query' | 'event' | 'fetch'; expr: string; actor_id?: string; fetch_to_l1?: boolean },
    expectedRevision?: number,
  ): Promise<{
    revision: number;
    action: ActionLogEntry;
    fetched_message: StreamMessage | null;
    dialog4: Dialog4State;
  }> {
    return requestJson(`/kb/${encodeId(kbId)}/dialog4/run`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  seedDialog4Demo(
    kbId: string,
    expectedRevision?: number,
  ): Promise<{ revision: number; dialog4: Dialog4State; demo_seeds: Record<string, string> }> {
    return requestJson(`/kb/${encodeId(kbId)}/dialog4/demo-seed`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: '{}',
    });
  },

  // Stage 13: Bidirectional Visual Dataflow Rule/VR Builder & Living Documentation Portal
  listDataflowGraphs(kbId: string): Promise<DataflowListResponse> {
    return requestJson<DataflowListResponse>(`/kb/${encodeId(kbId)}/dataflow`);
  },

  parseDataflowDdl(
    kbId: string,
    ddl: string,
  ): Promise<{ workspace_id: string; revision: number; graphs: DataflowGraph[] }> {
    return requestJson(`/kb/${encodeId(kbId)}/dataflow/parse`, {
      method: 'POST',
      body: JSON.stringify({ ddl }),
    });
  },

  compileDataflowGraph(
    kbId: string,
    graph: DataflowGraph,
    options: { trigger_expr?: string; is_event?: boolean } = {},
  ): Promise<DataflowCompileResponse> {
    return requestJson<DataflowCompileResponse>(`/kb/${encodeId(kbId)}/dataflow/compile`, {
      method: 'POST',
      body: JSON.stringify({
        graph,
        trigger_expr: options.trigger_expr?.trim() || undefined,
        is_event: options.is_event ?? false,
      }),
    });
  },

  applyDataflowGraph(
    kbId: string,
    payload: {
      graph: DataflowGraph;
      replace_existing?: boolean;
      as_draft?: boolean;
      actor_id?: string;
      author_passphrase?: string;
      author_seed_hex?: string;
      title?: string;
      rationale?: string;
    },
    expectedRevision?: number,
  ): Promise<DataflowApplyResponse> {
    return requestJson<DataflowApplyResponse>(`/kb/${encodeId(kbId)}/dataflow/apply`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  generateLivingDocs(
    kbId: string,
    payload: LivingDocRequest = {},
  ): Promise<LivingDocReport> {
    return requestJson<LivingDocReport>(`/kb/${encodeId(kbId)}/docs/generate`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  livingDocsUrl(kbId: string, format: 'html' | 'md' | 'json' = 'html', locale: 'ru' | 'en' = 'ru'): string {
    return `${API_BASE}/kb/${encodeId(kbId)}/docs/living?format=${format}&locale=${locale}`;
  },

  // Stage 14A: Zero-dep MCP Server & OpenAI-Compatible LLM Bridge (L1 -> L2 Machine Drafts)
  getMcpConfig(): Promise<McpConfigResponse> {
    return requestJson<McpConfigResponse>('/mcp/config');
  },

  callMcpRpc(
    rpcBody: Record<string, unknown>,
    kbId?: string,
    expectedRevision?: number,
  ): Promise<Record<string, unknown>> {
    const path = kbId ? `/kb/${encodeId(kbId)}/mcp` : '/mcp';
    return requestJson<Record<string, unknown>>(path, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(rpcBody),
    });
  },

  getLlmStatus(kbId: string): Promise<LlmStatusResponse> {
    return requestJson<LlmStatusResponse>(`/kb/${encodeId(kbId)}/llm/status`);
  },

  distillDialog4Llm(
    kbId: string,
    payload: {
      endpoint_url?: string;
      model?: string;
      api_key?: string;
      actor_id?: string;
      fallback_offline?: boolean;
      max_candidates?: number;
      message_ids?: string[];
    } = {},
    expectedRevision?: number,
  ): Promise<LlmDistillResponse> {
    return requestJson<LlmDistillResponse>(`/kb/${encodeId(kbId)}/dialog4/distill-llm`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  // Stage 14B: Crash-Safe WAL Storage, Checkpointing, SQLite/PostgreSQL Export & Signed Backups
  getStorageStatus(kbId: string): Promise<StorageStatusReport> {
    return requestJson<StorageStatusReport>(`/kb/${encodeId(kbId)}/storage/status`);
  },

  checkpointStorage(
    kbId: string,
    expectedRevision?: number,
  ): Promise<{ ok: boolean; checkpoint: CheckpointMeta; status: StorageStatusReport }> {
    return requestJson(`/kb/${encodeId(kbId)}/storage/checkpoint`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: '{}',
    });
  },

  exportSqlUrl(kbId: string, dialect: 'sqlite' | 'postgres' = 'sqlite'): string {
    return `${API_BASE}/kb/${encodeId(kbId)}/storage/export-sql?dialect=${dialect}`;
  },

  exportSqlJson(kbId: string, dialect: 'sqlite' | 'postgres' = 'sqlite'): Promise<SqlExportReport> {
    return requestJson<SqlExportReport>(
      `/kb/${encodeId(kbId)}/storage/export-sql?dialect=${dialect}&format=json`,
    );
  },

  createStorageBackup(
    kbId: string,
    payload: { signer_id?: string; signing_passphrase?: string; signing_seed_hex?: string } = {},
  ): Promise<WorkspaceBackupBundle> {
    return requestJson<WorkspaceBackupBundle>(`/kb/${encodeId(kbId)}/storage/backup`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  restoreStorageBackup(
    kbId: string,
    bundle: unknown,
    expectedRevision?: number,
  ): Promise<{
    ok: boolean;
    revision: number;
    verified_sha256: string;
    ed25519_verified: boolean;
    status: StorageStatusReport;
  }> {
    return requestJson(`/kb/${encodeId(kbId)}/storage/restore-backup`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify({ bundle }),
    });
  },

  // Stage 14C: Real Document Ingestion (SourceAnchor + Drift) & Signed Domain Cartridge Packs
  ingestDocument(
    kbId: string,
    payload: DocumentIngestRequestInput,
    expectedRevision?: number,
  ): Promise<DocumentIngestResponse> {
    return requestJson<DocumentIngestResponse>(`/kb/${encodeId(kbId)}/ingest/document`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  getCartridgeCatalog(): Promise<CartridgeCatalogResponse> {
    return requestJson<CartridgeCatalogResponse>('/cartridges/catalog');
  },

  verifyCartridge(pack: unknown): Promise<CartridgeVerifyResponse> {
    return requestJson<CartridgeVerifyResponse>('/cartridges/verify', {
      method: 'POST',
      body: JSON.stringify({ pack }),
    });
  },

  exportCartridge(
    kbId: string,
    payload: {
      cartridge_id?: string;
      name?: string;
      version?: string;
      domain?: string;
      description?: string;
      author?: string;
      signer_id?: string;
      signing_passphrase?: string;
      signing_seed_hex?: string;
    } = {},
  ): Promise<DomainCartridgePack> {
    return requestJson<DomainCartridgePack>(`/kb/${encodeId(kbId)}/cartridges/export`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  installCartridge(
    kbId: string,
    payload: {
      cartridge_id?: string;
      pack?: unknown;
      run_rules?: boolean;
      dry_run?: boolean;
    },
    expectedRevision?: number,
  ): Promise<CartridgeInstallResponse> {
    return requestJson<CartridgeInstallResponse>(`/kb/${encodeId(kbId)}/cartridges/install`, {
      method: 'POST',
      headers: payload.dry_run ? {} : revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  // Stage 15: Two-Stage Code Reverse-Engineering (Scope-Grep -> Structural Capture -> KB)
  codeGrepScope(payload: {
    pattern: string;
    files: CodeFileInput[];
    ignore_case?: boolean;
    exclude_comments?: boolean;
  }): Promise<CodeGrepScopeReport> {
    return requestJson<CodeGrepScopeReport>('/code/grep-scope', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  codeStructuralMatch(payload: {
    files: CodeFileInput[];
    custom_pattern?: string;
    inside_scope?: 'any' | 'function' | 'class';
    service_name?: string;
  }): Promise<StructuralScanReport> {
    return requestJson<StructuralScanReport>('/code/structural-match', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  ingestCodeScan(
    kbId: string,
    payload: {
      files: CodeFileInput[];
      service_name?: string;
      version?: string;
      mode?: 'draft_l2' | 'assert_direct';
      actor_id?: string;
      check_anchor_impact?: boolean;
      custom_pattern?: string;
      inside_scope?: 'any' | 'function' | 'class';
    },
    expectedRevision?: number,
  ): Promise<CodeScanIngestResponse> {
    return requestJson<CodeScanIngestResponse>(`/kb/${encodeId(kbId)}/ingest/code`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  // Stage 16: Executable 4-Stage Pipeline Macro Engine (`abrial-pipeline-v1`)
  getPipelinePresets(): Promise<PipelinePresetsResponse> {
    return requestJson<PipelinePresetsResponse>('/pipelines/presets');
  },

  runPipeline(
    kbId: string,
    payload: {
      pipeline_id?: string;
      pipeline?: unknown;
      files?: CodeFileInput[];
      dry_run?: boolean;
    },
    expectedRevision?: number,
  ): Promise<PipelineRunResponse> {
    return requestJson<PipelineRunResponse>(`/kb/${encodeId(kbId)}/pipeline/run`, {
      method: 'POST',
      headers: payload.dry_run ? {} : revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  // Stage 17: Formal Verification Kernel Audit (`Axiom Footprint`), Source Faithfulness & Lean 4 Export
  runFormalAudit(
    kbId: string,
    payload: { expr?: string; open_scan?: boolean } = {},
  ): Promise<FormalAuditReport> {
    return requestJson<FormalAuditReport>(`/kb/${encodeId(kbId)}/formal/audit`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  recordFaithfulnessReview(
    kbId: string,
    payload: {
      claim_id: string;
      source_file: string;
      source_anchor: string;
      author_id: string;
      auditor_id: string;
      verdict:
        | 'aligned_human_verified'
        | 'oversimplified'
        | 'dropped_condition'
        | 'specialized_case'
        | 'diverged_from_source'
        | 'unaligned';
      note: string;
    },
    expectedRevision?: number,
  ): Promise<FaithfulnessReviewResponse> {
    return requestJson<FaithfulnessReviewResponse>(`/kb/${encodeId(kbId)}/formal/faithfulness`, {
      method: 'POST',
      headers: revisionHeaders(expectedRevision),
      body: JSON.stringify(payload),
    });
  },

  exportLean4Json(
    kbId: string,
    options: { signer_id?: string; signing_passphrase?: string } = {},
  ): Promise<Lean4ExportBundle> {
    const params = new URLSearchParams({ format: 'json' });
    if (options.signer_id?.trim()) params.set('signer_id', options.signer_id.trim());
    if (options.signing_passphrase?.trim()) {
      params.set('signing_passphrase', options.signing_passphrase.trim());
    }
    return requestJson<Lean4ExportBundle>(
      `/kb/${encodeId(kbId)}/formal/export-lean4?${params.toString()}`,
    );
  },

  exportLean4Url(kbId: string, format: 'lean' | 'yaml' = 'lean'): string {
    return `${API_BASE}/kb/${encodeId(kbId)}/formal/export-lean4?format=${format}`;
  },

  // Stage 18: Google A2UI 1.0 (`application/a2ui+json`) Multi-Catalog Engine & Bidirectional RPC
  getA2uiCatalogs(): Promise<A2uiCatalogsResponse> {
    return requestJson<A2uiCatalogsResponse>('/a2ui/catalogs');
  },

  generateA2uiSurface(
    kbId: string,
    payload: {
      preset?: 'overview' | 'l2_review' | 'formal_audit' | 'entity_form';
      class_name?: string;
      signer_id?: string;
      signing_passphrase?: string;
    } = {},
  ): Promise<A2uiSurfaceBundle> {
    return requestJson<A2uiSurfaceBundle>(`/kb/${encodeId(kbId)}/a2ui/surface`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  validateA2uiStream(
    messages: unknown,
    caller: 'agent' | 'renderer' = 'agent',
  ): Promise<A2uiValidationReport> {
    return requestJson<A2uiValidationReport>('/a2ui/validate', {
      method: 'POST',
      body: JSON.stringify({ caller, messages }),
    });
  },

  async callA2uiRpc(
    kbId: string,
    payload: {
      caller?: 'renderer' | 'agent';
      callAgentFunction?: {
        surfaceId: string;
        callId: string;
        catalogId?: string;
        name: string;
        userActivated?: boolean;
        arguments: Record<string, unknown>;
      };
      callRendererFunction?: {
        surfaceId: string;
        callId: string;
        catalogId?: string;
        name: string;
        userActivated?: boolean;
        arguments: Record<string, unknown>;
      };
    },
    expectedRevision?: number,
  ): Promise<A2uiRpcApiResponse> {
    const res = await fetch(`${API_BASE}/kb/${encodeId(kbId)}/a2ui/rpc`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        ...revisionHeaders(expectedRevision),
      },
      body: JSON.stringify(payload),
    });
    const text = await res.text();
    const parsed = text ? (JSON.parse(text) as A2uiRpcApiResponse) : null;
    if (res.status === 403 && parsed && parsed.error_code === 'INVALID_FUNCTION_CALL') {
      return { ...parsed, http_status: 403 };
    }
    if (!res.ok) {
      const msg =
        (parsed as unknown as { error?: { message?: string } })?.error?.message ??
        `A2UI RPC HTTP ${res.status}`;
      throw new Error(msg);
    }
    return { ...(parsed as A2uiRpcApiResponse), http_status: res.status };
  },
};

export interface ColumnViewSpec {
  key: string;
  link_name: string;
  link_type: string;
  subject_aspect: string;
  subject_index: number;
  target_aspect: string;
  target_index: number;
  aspect_type: string;
  domain_class: string;
  domain_categ: string;
  title: string;
  reverse_title: string | null;
  mask: string | null;
  empty_text: string | null;
  width: number | null;
  wide_detail: number | null;
  is_root_attr: boolean;
  is_body_attr: boolean;
  is_class_column: boolean;
  editable: boolean;
  arity: number;
}

export interface CellValue {
  fact_id: number | null;
  object_id: number | null;
  display: string;
  raw_value: string | number | null;
  is_object_ref: boolean;
}

export interface HypertableRow {
  object_id: number;
  name: string;
  class_name: string;
  value: string | number | null;
  cells: Record<string, CellValue[]>;
}

export interface HypertablePage {
  class_name: string;
  class_categ: string;
  parents: string[];
  subclasses: string[];
  columns: ColumnViewSpec[];
  rows: HypertableRow[];
  total_rows: number;
  offset: number;
  limit: number;
  has_ui_metadata: boolean;
}

export interface RefCandidate {
  object_id: number;
  label: string;
  class_name: string;
}

export interface FormFieldSpec {
  section: string;
  column: ColumnViewSpec;
  values: CellValue[];
  candidates: RefCandidate[];
}

export interface ObjectFormSpec {
  object_id: number;
  name: string;
  class_name: string;
  class_categ: string;
  value: string | number | null;
  root_fields: FormFieldSpec[];
  body_fields: FormFieldSpec[];
  other_fields: FormFieldSpec[];
}

export interface CustomPrimitiveParam {
  name: string;
  domain: string;
}

export interface CustomPrimitiveDef {
  name: string;
  inputs: CustomPrimitiveParam[];
  output: CustomPrimitiveParam;
  multi: boolean;
  expr: string;
  doc: string | null;
  version: number;
  author: string | null;
  ddl: string;
}

export interface UpsertPrimitiveInput {
  name: string;
  inputs: CustomPrimitiveParam[];
  output: CustomPrimitiveParam;
  multi?: boolean;
  expr: string;
  doc?: string;
}

export interface PrimitivesListResponse {
  custom: CustomPrimitiveDef[];
  builtin: string[];
  custom_count: number;
  builtin_count: number;
}

export interface UkifImportReport {
  ukif_version: string;
  classes_imported: number;
  links_imported: number;
  custom_primitives_imported: number;
  objects_imported: number;
  facts_imported: number;
  associations_imported: number;
  rules_imported: number;
  tests_imported: number;
  provenances_restored: number;
  checksum_verified: boolean | null;
  warnings: string[];
}

export interface UkifImportResponse {
  ok: boolean;
  revision: number;
  report: UkifImportReport;
  stats: NetworkStats;
}

// =============================================================================
// Stage 9D: Temporal, Confidence/Causal, Neuro-Symbolic, AI2DTab & CRDT Types
// =============================================================================

export interface TemporalMeta {
  valid_from: number | null;
  valid_to: number | null;
  created_at: number;
  ttl_seconds: number | null;
  effective_end: number | null;
  on_expire_event: string | null;
}

export interface TemporalQueryResponse {
  at_ts: number;
  result: QueryResult;
}

export interface PastNotPresentReport {
  relation: string;
  past_ts: number;
  now_ts: number;
  disappeared_fact_ids: number[];
  disappeared_facts: string[];
}

export interface SweepReport {
  now_ts: number;
  expired_fact_ids: number[];
  expired_facts: string[];
  triggered_events: string[];
  errors: string[];
}

export type LtlKind = 'ALWAYS' | 'EVENTUALLY' | 'NEVER' | 'UNTIL' | 'IMPLIES_EVENTUALLY';

export interface LtlStepEval {
  timestamp: number;
  p_holds: boolean;
  q_holds: boolean | null;
}

export interface LtlReport {
  kind: string;
  satisfied: boolean;
  checked_timestamps: number[];
  witness_or_counterexample_ts: number | null;
  detail: string;
  trace: LtlStepEval[];
}

export interface ConfidenceFactors {
  data_quality: number;
  rule_validity: number;
  model_agreement: number;
  data_freshness: number;
  semantic_coverage: number;
}

export interface FactConfidence {
  factors: ConfidenceFactors;
  source: string | null;
  approve_threshold: number;
  decline_threshold: number;
}

export interface ConfidenceEvalReport {
  fact_id: number;
  fact: string;
  score: number;
  ci_low: number;
  ci_high: number;
  decision: 'APPROVE' | 'MANUAL_REVIEW' | 'DECLINE' | string;
  factors: ConfidenceFactors;
  source: string | null;
  propagated_from_rule: string | null;
}

export interface InterventionReport {
  intervention_expr: string;
  is_event: boolean;
  target_query: string;
  committed: boolean;
  rollback_reason: string | null;
  baseline_rows: string[];
  post_intervention_rows: string[];
  added_rows: string[];
  removed_rows: string[];
  causal_effect_detected: boolean;
  rule_steps: number;
}

export interface RcaCandidate {
  entity_or_fact: string;
  relation: string;
  kind: string;
  causal_path: string[];
  attribution_score: number;
  confidence: number;
  detail: string;
}

export interface RcaReport {
  target: string;
  derived_by_rule: string | null;
  root_trigger: string | null;
  candidates: RcaCandidate[];
  upstream_relations: string[];
}

export interface EmbeddingRecord {
  object_id: number;
  model: string;
  dimensions: number;
}

export interface SemanticHit {
  object_id: number;
  name: string;
  class_name: string;
  similarity: number;
  model: string;
  snippet: string;
}

export interface NeuroSearchResponse {
  query: string;
  count: number;
  hits: SemanticHit[];
}

export interface NlRuleExampleInput {
  label: string;
  setup_facts?: string[];
  trigger_expr: string;
  is_event?: boolean;
  expect_query?: string;
  expect_empty?: string;
  expect_rollback?: boolean;
}

export interface NlExampleOutcome {
  label: string;
  passed: boolean;
  detail: string;
}

export interface NlCompileReport {
  rule_name: string;
  generated_ddl: string;
  inferred_relations: string[];
  syntax_ok: boolean;
  schema_ok: boolean;
  stratified: boolean;
  conflicts_count: number;
  example_results: NlExampleOutcome[];
  all_verified: boolean;
  warnings: string[];
}

export interface NlCompileApiResponse {
  applied: boolean;
  revision?: number;
  report: NlCompileReport;
}

export interface MatrixAxisItem {
  object_id: number;
  label: string;
  class_name: string;
}

export interface MatrixCard {
  card_id: string;
  fact_id: number | null;
  row_id: number;
  col_id: number;
  title: string;
  summary: string;
  score_10: number;
  confidence: number;
  linked_fact_count: number;
  impacted_rules: string[];
  attributes: Record<string, string>;
}

export interface Matrix2D {
  row_class: string;
  col_class: string;
  cell_link: string;
  rows: MatrixAxisItem[];
  cols: MatrixAxisItem[];
  cells: Record<string, MatrixCard[]>;
  total_cards: number;
  avg_score_10: number;
}

export interface CombineCardsReport {
  target_name: string;
  target_object_id: number;
  source_a: string;
  source_b: string;
  combined_score_10: number;
  combined_confidence: number;
  merged_attributes: Record<string, string>;
  resolved_conflicts: string[];
  facts_written: number;
}

export interface CrdtOpInput {
  op_id: string;
  peer_id: string;
  lamport_clock: number;
  kind: 'assert_fact' | 'retract_fact' | 'upsert_object' | 'load_ddl';
  expr?: string;
  name?: string;
  class_name?: string;
  ddl?: string;
}

export interface CrdtConflict {
  op_id: string;
  peer_id: string;
  lamport_clock: number;
  reason: string;
}

export interface CrdtSyncReport {
  local_peer: string;
  server_clock: number;
  applied_count: number;
  skipped_duplicates: number;
  conflicts: CrdtConflict[];
  delta_for_peer: CrdtOpInput[];
}

export interface CrdtStateResponse {
  workspace_id: string;
  peer_id: string;
  clock: number;
  revision: number;
  ops: CrdtOpInput[];
}

export interface CrdtSyncApiResponse {
  ok: boolean;
  revision: number;
  report: CrdtSyncReport;
  stats: NetworkStats;
}

// =============================================================================
// Stage 10: Reversible Graph-Matrix Specification & Evidence Workbench Types
// =============================================================================

export interface SourceAnchor {
  file: string;
  anchor: string;
  version: string;
  content_hash: string | null;
  note: string | null;
}

export interface MatrixGraphEdge {
  id: string;
  fact_id: number | null;
  from_id: number;
  from_label: string;
  to_id: number;
  to_label: string;
  relation: string;
  action: string;
  kind: 'direct' | 'derived';
  status: string;
  scope_edition: string | null;
  scope_version: string | null;
  role: string | null;
  condition: string | null;
  author: string | null;
  reviewer: string | null;
  via: string[];
  via_edges: string[];
  sources: SourceAnchor[];
  observation: string | null;
  confidence: number;
  position: number;
  path_warnings: string[];
}

export interface CoverageDenominator {
  in_scope: number;
  discovered: number;
  direct_count: number;
  derived_count: number;
  planned: number;
  executed: number;
  measured: number;
  passed: number;
  failed: number;
  unmeasured: number;
  stale: number;
  mentioned: number;
  human_verified: number;
  coverage_summary: string;
}

export interface MatrixGraphFilterInput {
  title?: string;
  row_class?: string;
  col_class?: string;
  relations?: string[];
  include_derived?: boolean;
  role?: string;
  edition?: string;
  version?: string;
  status?: string;
  hide_empty_axes?: boolean;
}

export interface MatrixGraphProjection {
  title: string;
  row_class: string;
  col_class: string;
  rows: MatrixAxisItem[];
  cols: MatrixAxisItem[];
  cells: Record<string, MatrixGraphEdge[]>;
  edges: MatrixGraphEdge[];
  empty_meaning: string;
  denominator: CoverageDenominator;
  warnings: string[];
}

export interface MatrixVerifyReport {
  reversible_ok: boolean;
  unique_ids_ok: boolean;
  unique_anchors_ok: boolean;
  paths_compatible_ok: boolean;
  independent_review_ok: boolean;
  all_ok: boolean;
  checked_edges: number;
  checked_anchors: number;
  errors: string[];
  warnings: string[];
}

export interface AnchorImpactReport {
  file: string;
  anchor: string | null;
  new_hash: string | null;
  affected_direct_ids: string[];
  affected_derived_ids: string[];
  affected_fact_ids: number[];
  affected_nodes: string[];
  marked_stale_count: number;
}

export interface PairwiseCellDiff {
  cell_key: string;
  from_label: string;
  to_label: string;
  relation: string;
  left_status: string | null;
  right_status: string | null;
  left_observation: string | null;
  right_observation: string | null;
  verdict:
    | 'match'
    | 'improved'
    | 'regression'
    | 'both_diverged'
    | 'unmeasured'
    | 'only_left'
    | 'only_right';
  detail: string;
}

export interface PairwiseCompareReport {
  left_label: string;
  right_label: string;
  row_class: string;
  col_class: string;
  left_denominator: CoverageDenominator;
  right_denominator: CoverageDenominator;
  match_count: number;
  improved_count: number;
  regression_count: number;
  both_diverged_count: number;
  unmeasured_count: number;
  only_left_count: number;
  only_right_count: number;
  diffs: PairwiseCellDiff[];
}

// =============================================================================
// Stage 11: Cryptographic Trust (Ed25519 + Human vs Machine) & 5-Level Provenance
// =============================================================================

export type ActorKind = 'human' | 'machine';
export type TrustRole = 'reader' | 'author' | 'guardian' | 'steward';
export type ProposalStatus = 'draft' | 'canon' | 'rejected' | 'appealed';
export type AudienceLevel = 'executive' | 'manager' | 'analyst' | 'evidence' | 'auditor' | 'all';

export interface TrustActorRecord {
  actor_id: string;
  display_name: string;
  kind: ActorKind;
  role: TrustRole;
  public_key_hex: string;
  registered_at: number;
  revoked: boolean;
  revoked_at: number | null;
  revoked_reason: string | null;
}

export interface TrustActorsResponse {
  actors: TrustActorRecord[];
  count: number;
  ledger_valid: boolean;
  head_hash: string;
}

export interface AppealRecord {
  appeal_id: string;
  appellant_id: string;
  rationale: string;
  filed_at: number;
  appellant_signature_hex: string;
  outcome: 'pending' | 'upheld' | 'dismissed';
  resolver_id: string | null;
  resolution_note: string | null;
  resolved_at: number | null;
  resolver_signature_hex: string | null;
}

export interface GovernanceProposal {
  id: string;
  title: string;
  ddl: string;
  rationale: string;
  source_anchors: SourceAnchor[];
  author_id: string;
  author_kind: ActorKind;
  status: ProposalStatus;
  prior_status_before_appeal: ProposalStatus | null;
  created_at: number;
  author_signature_hex: string;
  reviewer_id: string | null;
  review_note: string | null;
  reviewed_at: number | null;
  review_signature_hex: string | null;
  applied_fact_ids: number[];
  applied_tx_hash: string | null;
  appeals: AppealRecord[];
}

export interface TrustProposalsResponse {
  proposals: GovernanceProposal[];
  count: number;
}

export interface SignedTrustEvent {
  seq: number;
  timestamp: number;
  action: string;
  actor_id: string;
  actor_kind: ActorKind;
  proposal_id: string | null;
  summary: string;
  payload_hash: string;
  prev_hash: string;
  event_hash: string;
  public_key_hex: string;
  signature_hex: string;
}

export interface InvalidTrustEvent {
  seq: number;
  action: string;
  actor_id: string;
  reason: string;
}

export interface TrustVerificationReport {
  valid: boolean;
  checked_events: number;
  valid_signatures: number;
  invalid_events: InvalidTrustEvent[];
  head_hash: string;
  actors_count: number;
  proposals_count: number;
}

export interface TrustAuditResponse {
  trust_verification: TrustVerificationReport;
  journal_verification: ChainVerification;
  events: SignedTrustEvent[];
  events_count: number;
  journal_entries: JournalEntry[];
  journal_count: number;
}

export interface TrustDemoSeedResponse {
  revision: number;
  verification: TrustVerificationReport;
  demo_seeds: Record<string, string>;
}

export interface ProvenanceLevelsRequestInput {
  fact_id?: number;
  query?: string;
  why_not_expr?: string;
  is_event?: boolean;
  level?: AudienceLevel;
  locale?: 'ru' | 'en';
  now_ts?: number;
  bundle_signing_seed_hex?: string;
  bundle_signer_id?: string;
}

export interface ExecutiveProjection {
  headline: string;
  summary: string;
  verdict: string;
  confidence_score: number;
  escalation_decision: string;
  signed_by_human_guardian: boolean;
  has_active_appeal: boolean;
  recommendations: string[];
}

export interface GovernanceLineage {
  proposal_id: string;
  title: string;
  status: string;
  author_id: string;
  author_kind: string;
  reviewer_id: string | null;
  review_note: string | null;
  appeals_count: number;
  active_appeal: boolean;
  contested: boolean;
}

export interface ManagerProjection {
  root_trigger: string | null;
  derived_by_rule: string | null;
  failed_rule: string | null;
  failed_contract: string | null;
  rollback_reason: string | null;
  rejected_alternatives: string[];
  counterfactual_fixes: WhyNotSuggestion[];
  governance: GovernanceLineage | null;
  operational_summary: string;
}

export interface AnalystProjection {
  confidence_score: number;
  ci_low: number;
  ci_high: number;
  confidence_factors: ConfidenceFactors;
  confidence_source: string | null;
  temporal: TemporalMeta | null;
  derivation_trees: DerivationNode[];
  matched_rows: string[];
  execution_trace: string[];
}

export interface EvidenceFactItem {
  fact_id: number;
  relation: string;
  fact_text: string;
  epistemic_status: string;
  is_applicable_claim: boolean;
  proposal_id: string | null;
}

export interface EvidenceProjection {
  supporting_facts: EvidenceFactItem[];
  source_anchors: SourceAnchor[];
  epistemic_warning: string | null;
  review_rationales: string[];
}

export interface AuditorProjection {
  bundle_version: string;
  target_kind: string;
  target_summary: string;
  verdict: string;
  tx_hash: string | null;
  trust_ledger_head_hash: string;
  trust_ledger_valid: boolean;
  checked_signatures: number;
  ed25519_all_valid: boolean;
  supporting_fact_digests: string[];
  related_trust_events: SignedTrustEvent[];
  bundle_sha256: string;
  bundle_signer_id: string | null;
  bundle_signer_pubkey_hex: string | null;
  bundle_signature_hex: string | null;
  markdown_report: string;
}

export interface ProvenanceLevelsReport {
  target_kind: string;
  target_summary: string;
  locale: string;
  verdict: string;
  executive: ExecutiveProjection | null;
  manager: ManagerProjection | null;
  analyst: AnalystProjection | null;
  evidence: EvidenceProjection | null;
  auditor: AuditorProjection | null;
}

// =============================================================================
// Stage 12: 4-Beat AI2DTab Dialog (`L1 -> L2 -> L3 -> L4`) Types
// =============================================================================

export interface StreamMessage {
  id: string;
  speaker: ActorKind;
  actor_id: string;
  text: string;
  timestamp: number;
  source_query: string | null;
  tags: string[];
}

export type DraftCellStatus = 'planted' | 'submitted_review' | 'accepted_canon' | 'rejected';

export interface DraftCell {
  cell_id: string;
  row_label: string;
  col_label: string;
  title: string;
  candidate_ddl: string;
  note: string;
  source_l1_ids: string[];
  author_id: string;
  author_kind: ActorKind;
  status: DraftCellStatus;
  score_10: number;
  dry_run_ok: boolean;
  dry_run_error: string | null;
  linked_proposal_id: string | null;
  applied_fact_ids: number[];
  created_at: number;
}

export interface ActionLogEntry {
  action_id: string;
  kind: string;
  expr: string;
  ok: boolean;
  summary: string;
  output_preview: string;
  timestamp: number;
}

export interface Dialog4State {
  version: number;
  rows: string[];
  cols: string[];
  avg_score_10: number;
  next_msg_seq: number;
  next_cell_seq: number;
  next_action_seq: number;
  stream: StreamMessage[];
  cells: DraftCell[];
  actions: ActionLogEntry[];
}

export interface Dialog4ApiResponse {
  workspace_id: string;
  revision: number;
  dialog4: Dialog4State;
}

export interface Dialog4CommandResult {
  command: string;
  verb: string;
  ok: boolean;
  summary: string;
  output_lines: string[];
  created_message_id: string | null;
  affected_cell_id: string | null;
  linked_proposal_id: string | null;
  action_id: string | null;
  count_value: number | null;
}

export interface DistillReport {
  scanned_messages: number;
  planted_count: number;
  planted_cells: DraftCell[];
  notes: string[];
}

// =============================================================================
// Stage 13: Visual Dataflow Rule/VR Builder & Living Documentation Portal Types
// =============================================================================

export type DataflowKind = 'rule' | 'virt';
export type DataflowQuantifier = 'none' | 'neg' | 'once' | 'rep';
export type DataflowEdgeKind = 'sequence' | 'branch_or' | 'contract_guard' | 'var_binding';

export interface DataflowNode {
  id: string;
  lane: string;
  quantifier: DataflowQuantifier;
  relation: string;
  args: string[];
  arg_roles: Array<string | null>;
  x: number;
  y: number;
}

export interface DataflowEdge {
  id: string;
  from_node: string;
  to_node: string;
  kind: DataflowEdgeKind;
  label: string;
}

export interface DataflowGraph {
  kind: DataflowKind;
  name: string;
  priority: number;
  enabled: boolean;
  head_args: string[];
  nodes: DataflowNode[];
  edges: DataflowEdge[];
  canonical_ddl: string;
  narrative_ru: string;
  narrative_en: string;
  mermaid_flowchart: string;
}

export interface DataflowPreviewReport {
  compiled_ddl: string;
  valid: boolean;
  parse_error: string | null;
  analysis_warnings: string[];
  trigger_expr: string | null;
  committed: boolean | null;
  steps: number;
  trace: string[];
  trigger_error: string | null;
}

export interface DataflowSchemaRelation {
  name: string;
  ltype: string;
  arity: number;
  aspects: string[];
}

export interface DataflowListResponse {
  workspace_id: string;
  revision: number;
  graphs: DataflowGraph[];
  schema_relations: DataflowSchemaRelation[];
  schema_classes: string[];
}

export interface DataflowCompileResponse {
  workspace_id: string;
  revision: number;
  graph: DataflowGraph;
  preview: DataflowPreviewReport;
}

export interface DataflowApplyResponse {
  revision: number;
  mode: 'applied' | 'trust_draft';
  compiled_ddl: string;
  graph: DataflowGraph;
  proposal?: GovernanceProposal;
}

export interface LivingDocRequest {
  title?: string;
  locale?: 'ru' | 'en';
  include_matrix_graph?: boolean;
  include_trust_appendix?: boolean;
  include_mermaid?: boolean;
  matrix_row_class?: string;
  matrix_col_class?: string;
  signer_id?: string;
  signing_passphrase?: string;
  signing_seed_hex?: string;
}

export interface LivingDocReport {
  title: string;
  locale: string;
  generated_at: number;
  classes_count: number;
  links_count: number;
  facts_count: number;
  rules_count: number;
  associations_count: number;
  tests_passed: number;
  tests_total: number;
  stratified: boolean;
  trust_valid: boolean;
  trust_signatures: number;
  doc_sha256: string;
  signer_id: string | null;
  signer_pubkey_hex: string | null;
  signature_hex: string | null;
  markdown: string;
  html: string;
}

// =============================================================================
// Stage 14A: MCP Server & OpenAI-Compatible LLM Distill Bridge Types
// =============================================================================

export interface McpToolSpec {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
}

export interface McpResourceSpec {
  uri: string;
  name: string;
  description: string;
  mimeType: string;
}

export interface McpConfigResponse {
  protocol_version: string;
  server_name: string;
  http_endpoint: string;
  workspace_http_endpoint_template: string;
  sample_workspace_http_endpoint: string;
  stdio_command: { command: string; args: string[] };
  workspaces: string[];
  security_policy: string;
  tools: McpToolSpec[];
  resources: McpResourceSpec[];
}

export interface LlmPresetSpec {
  id: string;
  label: string;
  endpoint_url: string;
  model: string;
}

export interface LlmStatusResponse {
  workspace_id: string;
  configured: boolean;
  endpoint_hint: string | null;
  default_model: string;
  has_api_key: boolean;
  privacy_mode: string;
  presets: LlmPresetSpec[];
}

export interface LlmDistillResponse {
  revision: number;
  provider: 'llm' | 'offline_fallback' | string;
  model: string;
  fallback_used: boolean;
  planted_count: number;
  planted_cells: DraftCell[];
  warnings: string[];
  dialog4: Dialog4State;
}

// =============================================================================
// Stage 14B: Crash-Safe WAL Storage, SQL Export & Signed Backups Types
// =============================================================================

export interface StorageStatusReport {
  workspace_id: string;
  backend: string;
  persistent: boolean;
  revision: number;
  wal_frames: number;
  wal_bytes: number;
  last_lsn: number;
  last_checkpoint_lsn: number;
  last_checkpoint_rev: number;
  last_checkpoint_ts: number;
  chain_valid: boolean;
  corrupt_frames: number;
  torn_tail_bytes: number;
  total_revisions_saved: number;
  snapshot_sha256: string;
  storage_bytes: number;
}

export interface CheckpointMeta {
  version: number;
  last_checkpoint_lsn: number;
  last_checkpoint_rev: number;
  last_checkpoint_ts: number;
  head_frame_hash: string;
  snapshot_sha256: string;
}

export interface SqlExportReport {
  dialect: 'sqlite' | 'postgres' | string;
  workspace_id: string;
  revision: number;
  classes_rows: number;
  links_rows: number;
  objects_rows: number;
  facts_rows: number;
  rules_rows: number;
  trust_events_rows: number;
  dialog4_cells_rows: number;
  sql_sha256: string;
  sql: string;
}

export interface WorkspaceBackupBundle {
  format: 'abrial-backup-v1';
  workspace_id: string;
  workspace_name: string;
  preset: string;
  strict_v16: boolean;
  revision: number;
  exported_at: number;
  bundle_sha256: string;
  signer_id: string | null;
  signer_pubkey_hex: string | null;
  signature_hex: string | null;
  canonical_ddl: string;
  trust: Record<string, unknown>;
  dialog4: Dialog4State;
  journal: unknown[];
}

// =============================================================================
// Stage 14C: Real Document Ingestion & Signed Domain Cartridge Packs Types
// =============================================================================

export interface DocumentIngestRequestInput {
  filename: string;
  format?: 'auto' | 'md' | 'txt' | 'csv' | 'json';
  content: string;
  version?: string;
  mode?: 'draft_l2' | 'assert_direct';
  actor_id?: string;
  check_anchor_impact?: boolean;
  max_candidates?: number;
}

export interface IngestedSection {
  anchor: string;
  heading: string;
  line_start: number;
  line_end: number;
  content_hash: string;
  excerpt: string;
  mentions: string[];
}

export interface ExtractedCandidate {
  row_label: string;
  col_label: string;
  relation: string;
  anchor: string;
  content_hash: string;
  candidate_ddl: string;
  note: string;
}

export interface ChangedAnchorInfo {
  file: string;
  anchor: string;
  old_hash: string;
  new_hash: string;
  affected_direct_count: number;
  affected_derived_count: number;
  marked_stale_count: number;
}

export interface DocumentIngestReport {
  filename: string;
  detected_format: string;
  version: string;
  mode: string;
  document_sha256: string;
  sections_count: number;
  candidates_count: number;
  planted_l2_count: number;
  asserted_facts_count: number;
  changed_anchors_count: number;
  total_marked_stale: number;
  sections: IngestedSection[];
  candidates: ExtractedCandidate[];
  planted_l2_cell_ids: string[];
  changed_anchors: ChangedAnchorInfo[];
  warnings: string[];
}

export interface DocumentIngestResponse {
  revision: number;
  report: DocumentIngestReport;
  dialog4: Dialog4State;
}

export interface DomainCartridgePack {
  format: 'abrial-cartridge-v1';
  cartridge_id: string;
  name: string;
  version: string;
  domain: string;
  description: string;
  author: string;
  tags: string[];
  default_matrix_row_class: string | null;
  default_matrix_col_class: string | null;
  schema_and_rules_ddl: string;
  sample_queries: string[];
  sample_dialog4_prompts: string[];
  created_at: number;
  pack_sha256: string;
  signer_id: string | null;
  signer_pubkey_hex: string | null;
  signature_hex: string | null;
}

export interface CartridgeCatalogResponse {
  count: number;
  cartridges: DomainCartridgePack[];
}

export interface CartridgeVerifyResponse {
  valid: boolean;
  cartridge_id: string;
  name: string;
  version: string;
  domain: string;
  pack_sha256: string;
  ed25519_verified: boolean;
  signer_id: string | null;
  signer_pubkey_hex: string | null;
}

export interface CartridgeInstallReport {
  cartridge_id: string;
  name: string;
  version: string;
  pack_sha256: string;
  ed25519_verified: boolean;
  classes_loaded: number;
  links_loaded: number;
  rules_loaded: number;
  facts_loaded: number;
  tests: TestSuiteReport;
}

export interface CartridgeInstallResponse {
  revision: number;
  dry_run: boolean;
  report: CartridgeInstallReport;
}

// =============================================================================
// Stage 15: Two-Stage Code Reverse-Engineering Types
// =============================================================================

export interface CodeFileInput {
  path: string;
  content: string;
  language?: string;
}

export interface CodeGrepFileMatch {
  path: string;
  language: string;
  content_sha256: string;
  hit_lines: number[];
  comment_only_lines: number[];
  enclosing_scopes: string[];
  rendered_context: string;
}

export interface CodeGrepScopeReport {
  pattern: string;
  ignore_case: boolean;
  exclude_comments: boolean;
  files_scanned: number;
  files_matched: number;
  total_hit_lines: number;
  false_positive_comment_hits: number;
  matches: CodeGrepFileMatch[];
}

export interface StructuralMatch {
  rule_id: string;
  category: string;
  language: string;
  file: string;
  line: number;
  enclosing_scope: string;
  anchor: string;
  snippet_sha256: string;
  captures: Record<string, string>;
  raw_line: string;
  context_preview: string;
  warnings: string[];
}

export interface StructuralScanReport {
  files_scanned: number;
  stage1_raw_candidates: number;
  stage2_confirmed_matches: number;
  rejected_false_positives: number;
  false_positive_reduction_pct: number;
  rag_fallback_recommended: boolean;
  macro_or_dynamic_warnings: string[];
  matches: StructuralMatch[];
}

export interface CodeScanIngestReport {
  version: string;
  mode: string;
  planted_l2_count: number;
  asserted_facts_count: number;
  changed_anchors_count: number;
  planted_l2_cell_ids: string[];
  changed_anchors: ChangedAnchorInfo[];
  warnings: string[];
  scan: StructuralScanReport;
}

export interface CodeScanIngestResponse {
  revision: number;
  report: CodeScanIngestReport;
  dialog4: Dialog4State;
}

// =============================================================================
// Stage 16: Executable 4-Stage Pipeline Macro Engine Types
// =============================================================================

export interface PipelineStepSpec {
  id: string;
  stage_label: string;
  title: string;
  op: string;
  params: Record<string, unknown>;
}

export interface PipelineSpec {
  format: 'abrial-pipeline-v1';
  pipeline_id: string;
  title: string;
  description: string;
  domain: string;
  tags: string[];
  files: CodeFileInput[];
  steps: PipelineStepSpec[];
}

export interface PipelinePresetsResponse {
  count: number;
  pipelines: PipelineSpec[];
}

export interface PipelineStepResult {
  id: string;
  stage_label: string;
  title: string;
  op: string;
  status: 'ok' | 'warn' | 'error' | string;
  summary: string;
  mutated_kb: boolean;
  metrics: Record<string, string>;
  output: unknown;
  preview_text: string | null;
}

export interface PipelineRunReport {
  pipeline_id: string;
  title: string;
  domain: string;
  dry_run: boolean;
  all_ok: boolean;
  steps_total: number;
  steps_ok: number;
  steps_warn: number;
  steps_error: number;
  mutated_kb: boolean;
  recommended_matrix_row_class: string | null;
  recommended_matrix_col_class: string | null;
  report_sha256: string;
  macro_output: string | null;
  compiled_markdown: string;
  compiled_html: string;
  steps: PipelineStepResult[];
}

export interface PipelineRunResponse {
  revision: number;
  dry_run: boolean;
  report: PipelineRunReport;
}

// =============================================================================
// Stage 17: Formal Papers & Lean 4 Axiom Footprint Audit Types
// =============================================================================

export interface AxiomDependency {
  fact_id: number;
  relation: string;
  fact_display: string;
  foundation_kind:
    | 'kernel_proven'
    | 'megatheorem_axiom'
    | 'unverified_leaf'
    | 'stale_leaf'
    | 'refuted_leaf'
    | string;
  raw_status: string;
  source_anchor: string | null;
  lean_axiom_name: string;
}

export interface DiscrepancyEntry {
  claim_id: string;
  source_file: string;
  source_anchor: string;
  author_id: string;
  auditor_id: string;
  verdict: string;
  note: string;
  warning: string;
}

export interface ClaimAuditItem {
  row_index: number;
  bindings_summary: string;
  leaf_fact_ids: number[];
  proven_leaves: number;
  axiom_leaves: number;
  unverified_leaves: number;
  stale_leaves: number;
  refuted_leaves: number;
  independent_of_axioms: boolean;
}

export interface FormalAuditReport {
  scope_expr: string | null;
  kernel_valid: boolean;
  kernel_status:
    | 'KERNEL_PROVEN_INDEPENDENT'
    | 'KERNEL_VALID_WITH_AXIOMS'
    | 'KERNEL_FAILED'
    | string;
  source_faithfulness_status:
    | 'ALIGNED_HUMAN_VERIFIED'
    | 'PARTIAL_OR_DISCREPANCY'
    | 'UNALIGNED_NEEDS_HUMAN_REVIEW'
    | string;
  overall_verdict: string;
  stratified: boolean;
  tests_passed: number;
  tests_total: number;
  tests_failed: number;
  total_facts_audited: number;
  proven_facts_count: number;
  megatheorem_axioms_count: number;
  unverified_leaves_count: number;
  stale_leaves_count: number;
  refuted_leaves_count: number;
  aligned_claims_count: number;
  discrepancy_count: number;
  audit_sha256: string;
  axioms: AxiomDependency[];
  discrepancies: DiscrepancyEntry[];
  derived_claims: ClaimAuditItem[];
  warnings: string[];
}

export interface FaithfulnessReviewResponse {
  revision: number;
  entry: DiscrepancyEntry;
  audit: FormalAuditReport;
}

export interface Lean4ExportBundle {
  workspace_id: string;
  module_name: string;
  revision: number;
  lean_version: string;
  no_sorry: boolean;
  classes_exported: number;
  links_exported: number;
  facts_exported: number;
  rules_exported: number;
  megatheorem_axioms_count: number;
  discrepancy_count: number;
  lean_sha256: string;
  yaml_sha256: string;
  signer_id: string | null;
  signer_pubkey_hex: string | null;
  signature_hex: string | null;
  lean_code: string;
  formalization_yaml: string;
}

// =============================================================================
// Stage 18: Google A2UI 1.0 (`application/a2ui+json`) Types
// =============================================================================

export interface A2uiComponentDef {
  name: string;
  description: string;
  requiredProps: string[];
  accessibilityRole: string;
}

export interface A2uiFunctionDef {
  name: string;
  description: string;
  allowedCallers: 'rendererOnly' | 'agentOnly' | 'rendererOrAgent' | string;
  requiresUserActivation: boolean;
  mutatesKb: boolean;
  hostOnlySecrets: boolean;
}

export interface A2uiCatalog {
  protocolVersion: string;
  catalogId: string;
  title: string;
  description: string;
  components: A2uiComponentDef[];
  functions: A2uiFunctionDef[];
}

export interface A2uiCatalogsResponse {
  protocolVersion: string;
  mimeType: string;
  count: number;
  catalogs: A2uiCatalog[];
}

export interface A2uiComponentNode {
  id: string;
  component: string;
  '@catalogId'?: string;
  catalogId?: string;
  properties: Record<string, unknown>;
  children?: string[];
  accessibility?: { role?: string; label?: string; live?: string };
}

export interface A2uiMessageEnvelope {
  version: string;
  createSurface?: {
    surfaceId: string;
    title: string;
    catalogIds: string[];
    surfaceSha256?: string;
    signerId?: string | null;
    signerPubkeyHex?: string | null;
    signatureHex?: string | null;
  };
  updateComponents?: {
    surfaceId: string;
    components: A2uiComponentNode[];
  };
  updateDataModel?: {
    surfaceId: string;
    path: string;
    value: unknown;
  };
  deleteSurface?: { surfaceId: string };
}

export interface A2uiSurfaceBundle {
  protocolVersion: string;
  mimeType: string;
  surfaceId: string;
  preset: string;
  workspaceId: string;
  title: string;
  catalogs: string[];
  surfaceSha256: string;
  signerId: string | null;
  signerPubkeyHex: string | null;
  signatureHex: string | null;
  messages: A2uiMessageEnvelope[];
  redactedAgentDataModel: Record<string, unknown>;
}

export interface A2uiValidationIssue {
  messageIndex: number;
  code: string;
  severity: 'error' | 'warn' | string;
  message: string;
}

export interface A2uiValidationReport {
  valid: boolean;
  protocolVersion: string;
  mimeType: string;
  messagesChecked: number;
  surfacesDeclared: string[];
  catalogsUsed: string[];
  blockedFunctionCalls: number;
  issues: A2uiValidationIssue[];
}

export interface A2uiRpcEnvelopeInner {
  surfaceId: string;
  callId: string;
  ok: boolean;
  result?: Record<string, unknown>;
  updateDataModel?: {
    surfaceId: string;
    path: string;
    value: unknown;
  };
  error?: { code: string; message: string };
}

export interface A2uiRpcApiResponse {
  revision: number;
  ok: boolean;
  mutated?: boolean;
  error_code?: string;
  http_status?: number;
  envelope: {
    version: string;
    agentFunctionResponse?: A2uiRpcEnvelopeInner;
    rendererFunctionResponse?: A2uiRpcEnvelopeInner;
  };
}
