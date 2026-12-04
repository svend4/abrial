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
