import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  abrialApi,
  DataflowGraph,
  DataflowNode,
  DataflowPreviewReport,
  DataflowQuantifier,
  DataflowSchemaRelation,
  LivingDocReport,
} from '../api/client';

interface RuleStudioDocsWorkbenchProps {
  kbId: string;
  workspaceName?: string;
  revision?: number;
  refreshKey?: number;
  onWorkspaceMutated?: () => void;
}

const BUILTIN_PRIMITIVES = [
  'EQ', 'NE', 'LT', 'LE', 'GT', 'GE',
  'INT', 'NUM', 'STR', 'ADD', 'SUB', 'MUL', 'DIV', 'MOD', 'LET', 'NAME', 'STRLEN',
];

const QUANTIFIER_OPTIONS: Array<{ value: DataflowQuantifier; label: string; badge: string }> = [
  { value: 'none', label: 'Обычный', badge: '' },
  { value: 'neg', label: '~ Отрицание / Retract', badge: '~' },
  { value: 'once', label: '^ Однократно (Once)', badge: '^' },
  { value: 'rep', label: '@ Для всех (ForAll)', badge: '@' },
];

function laneMeta(lane: string): { title: string; color: string; bg: string } {
  if (lane === 'require') return { title: 'REQUIRE', color: '#f59e0b', bg: 'rgba(245,158,11,0.14)' };
  if (lane === 'lhs') return { title: 'LHS (Когда)', color: '#38bdf8', bg: 'rgba(56,189,248,0.14)' };
  if (lane === 'ensure') return { title: 'ENSURE', color: '#c084fc', bg: 'rgba(192,132,252,0.14)' };
  if (lane === 'virt_head') return { title: 'VIRT HEAD', color: '#818cf8', bg: 'rgba(129,140,248,0.16)' };
  if (lane === 'virt_body') return { title: 'VIRT BODY (:-)', color: '#2dd4bf', bg: 'rgba(45,212,191,0.14)' };
  if (lane.startsWith('alt:')) {
    const idx = Number(lane.slice(4)) || 0;
    return {
      title: idx === 0 ? 'RHS (=>)' : `OR Alt #${idx}`,
      color: '#4ade80',
      bg: 'rgba(74,222,128,0.14)',
    };
  }
  return { title: lane, color: '#94a3b8', bg: 'rgba(148,163,184,0.12)' };
}

function quantPrefix(q: DataflowQuantifier): string {
  if (q === 'neg') return '~';
  if (q === 'once') return '^';
  if (q === 'rep') return '@';
  return '';
}

function createStarterRule(relations: DataflowSchemaRelation[]): DataflowGraph {
  const firstRel = relations[0]?.name ?? 'Balance';
  const arity = Math.max(1, relations[0]?.arity ?? 2);
  const args = Array.from({ length: arity }, (_, i) => (i === 0 ? 'X' : `V${i}`));
  return {
    kind: 'rule',
    name: 'NewVisualRule',
    priority: 10,
    enabled: true,
    head_args: [],
    nodes: [
      {
        id: 'n1',
        lane: 'lhs',
        quantifier: 'none',
        relation: firstRel,
        args,
        arg_roles: [],
        x: 260,
        y: 40,
      },
      {
        id: 'n2',
        lane: 'alt:0',
        quantifier: 'none',
        relation: 'GE',
        args: [args[args.length - 1], '0'],
        arg_roles: [],
        x: 510,
        y: 40,
      },
    ],
    edges: [],
    canonical_ddl: `NewVisualRule:RULE(PRIORITY=10; ${firstRel}(${args.join(', ')}) => GE(${args[args.length - 1]}, 0))`,
    narrative_ru: 'Черновик нового правила (нажмите «Скомпилировать и проверить»).',
    narrative_en: 'Draft new rule (click Compile & Dry-Run).',
    mermaid_flowchart: 'flowchart LR\n',
  };
}

function createStarterVirt(relations: DataflowSchemaRelation[]): DataflowGraph {
  const rel = relations.find((r) => r.arity >= 2)?.name ?? relations[0]?.name ?? 'StepFlow';
  return {
    kind: 'virt',
    name: 'DerivedLink',
    priority: 0,
    enabled: true,
    head_args: ['X', 'Y'],
    nodes: [
      {
        id: 'n1',
        lane: 'virt_head',
        quantifier: 'none',
        relation: 'DerivedLink',
        args: ['X', 'Y'],
        arg_roles: [],
        x: 40,
        y: 60,
      },
      {
        id: 'n2',
        lane: 'virt_body',
        quantifier: 'none',
        relation: rel,
        args: ['X', 'Y'],
        arg_roles: [],
        x: 300,
        y: 60,
      },
    ],
    edges: [],
    canonical_ddl: `DerivedLink(X, Y) :- ${rel}(X, Y).`,
    narrative_ru: 'Черновик виртуальной ассоциации (VIRT).',
    narrative_en: 'Draft virtual association (VIRT).',
    mermaid_flowchart: 'flowchart LR\n',
  };
}

function triggerDownload(filename: string, content: string, mime: string) {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

const RuleStudioDocsWorkbench: React.FC<RuleStudioDocsWorkbenchProps> = ({
  kbId,
  workspaceName,
  revision,
  refreshKey,
  onWorkspaceMutated,
}) => {
  const [activeTab, setActiveTab] = useState<'builder' | 'docs'>('builder');

  // --- Visual Dataflow Builder State ---
  const [graphs, setGraphs] = useState<DataflowGraph[]>([]);
  const [schemaRelations, setSchemaRelations] = useState<DataflowSchemaRelation[]>([]);
  const [selectedGraphKey, setSelectedGraphKey] = useState<string>('');
  const [draftGraph, setDraftGraph] = useState<DataflowGraph | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string>('');
  const [ddlText, setDdlText] = useState<string>('');
  const [triggerExpr, setTriggerExpr] = useState<string>('');
  const [triggerIsEvent, setTriggerIsEvent] = useState<boolean>(true);
  const [preview, setPreview] = useState<DataflowPreviewReport | null>(null);
  const [showMermaid, setShowMermaid] = useState<boolean>(false);
  const [narrativeLocale, setNarrativeLocale] = useState<'ru' | 'en'>('ru');
  const [draftActorId, setDraftActorId] = useState<string>('analyst_alice');
  const [draftPassphrase, setDraftPassphrase] = useState<string>('');
  const [builderBusy, setBuilderBusy] = useState<boolean>(false);
  const [builderStatus, setBuilderStatus] = useState<string | null>(null);
  const [builderError, setBuilderError] = useState<string | null>(null);

  // --- Living Documentation State ---
  const [docTitle, setDocTitle] = useState<string>('');
  const [docLocale, setDocLocale] = useState<'ru' | 'en'>('ru');
  const [docIncludeMatrix, setDocIncludeMatrix] = useState<boolean>(true);
  const [docIncludeTrust, setDocIncludeTrust] = useState<boolean>(true);
  const [docIncludeMermaid, setDocIncludeMermaid] = useState<boolean>(true);
  const [docSignerId, setDocSignerId] = useState<string>('');
  const [docSigningPassphrase, setDocSigningPassphrase] = useState<string>('');
  const [docViewMode, setDocViewMode] = useState<'html' | 'md'>('html');
  const [docReport, setDocReport] = useState<LivingDocReport | null>(null);
  const [docBusy, setDocBusy] = useState<boolean>(false);
  const [docError, setDocError] = useState<string | null>(null);
  const [copiedMd, setCopiedMd] = useState<boolean>(false);

  const loadDataflowList = useCallback(async () => {
    if (!kbId) return;
    setBuilderBusy(true);
    setBuilderError(null);
    try {
      const res = await abrialApi.listDataflowGraphs(kbId);
      setGraphs(res.graphs);
      setSchemaRelations(res.schema_relations);
      if (res.graphs.length > 0) {
        const currentStillPresent = res.graphs.find(
          (g) => `${g.kind}:${g.name}` === selectedGraphKey,
        );
        const chosen = currentStillPresent ?? res.graphs[0];
        setSelectedGraphKey(`${chosen.kind}:${chosen.name}`);
        setDraftGraph(chosen);
        setDdlText(chosen.canonical_ddl);
        setSelectedNodeId(chosen.nodes[0]?.id ?? '');
      } else {
        const starter = createStarterRule(res.schema_relations);
        setSelectedGraphKey('');
        setDraftGraph(starter);
        setDdlText(starter.canonical_ddl);
        setSelectedNodeId(starter.nodes[0]?.id ?? '');
      }
    } catch (err) {
      setBuilderError(err instanceof Error ? err.message : 'Failed to load dataflow graphs');
    } finally {
      setBuilderBusy(false);
    }
  }, [kbId, selectedGraphKey]);

  useEffect(() => {
    void loadDataflowList();
  }, [kbId, refreshKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const handleSelectExistingGraph = (key: string) => {
    setSelectedGraphKey(key);
    const found = graphs.find((g) => `${g.kind}:${g.name}` === key);
    if (found) {
      setDraftGraph(found);
      setDdlText(found.canonical_ddl);
      setSelectedNodeId(found.nodes[0]?.id ?? '');
      setPreview(null);
      setBuilderStatus(null);
      setBuilderError(null);
    }
  };

  const handleNewGraph = (kind: 'rule' | 'virt') => {
    const g = kind === 'rule' ? createStarterRule(schemaRelations) : createStarterVirt(schemaRelations);
    setSelectedGraphKey('');
    setDraftGraph(g);
    setDdlText(g.canonical_ddl);
    setSelectedNodeId(g.nodes[0]?.id ?? '');
    setPreview(null);
    setBuilderStatus(`Создан черновик ${kind === 'rule' ? 'RULE' : 'VIRT'}`);
    setBuilderError(null);
  };

  const handleParseDdlToBlocks = async () => {
    if (!kbId || !ddlText.trim()) return;
    setBuilderBusy(true);
    setBuilderError(null);
    setBuilderStatus(null);
    try {
      const res = await abrialApi.parseDataflowDdl(kbId, ddlText);
      if (res.graphs.length === 0) {
        setBuilderError('Введённый DDL не содержит ни одного RULE или VIRT-выражения.');
      } else {
        const g = res.graphs[0];
        setDraftGraph(g);
        setDdlText(g.canonical_ddl);
        setSelectedNodeId(g.nodes[0]?.id ?? '');
        setBuilderStatus(`Синхронизировано из DDL → ${g.nodes.length} блок(ов), ${g.edges.length} связей`);
      }
    } catch (err) {
      setBuilderError(err instanceof Error ? err.message : 'DDL parse error');
    } finally {
      setBuilderBusy(false);
    }
  };

  const handleCompileAndPreview = async (graphOverride?: DataflowGraph) => {
    const target = graphOverride ?? draftGraph;
    if (!kbId || !target) return;
    setBuilderBusy(true);
    setBuilderError(null);
    setBuilderStatus(null);
    try {
      const res = await abrialApi.compileDataflowGraph(kbId, target, {
        trigger_expr: triggerExpr,
        is_event: triggerIsEvent,
      });
      setDraftGraph(res.graph);
      setDdlText(res.graph.canonical_ddl);
      setPreview(res.preview);
      if (!res.preview.valid) {
        setBuilderError(res.preview.parse_error ?? 'Ошибка компиляции');
      } else if (res.preview.committed === true) {
        setBuilderStatus(`Dry-Run COMMITTED за ${res.preview.steps} шаг(ов) (оригинальная KB не изменена)`);
      } else if (res.preview.committed === false) {
        setBuilderStatus(`Dry-Run ROLLBACK: ${res.preview.trigger_error ?? 'нарушен инвариант'}`);
      } else {
        setBuilderStatus('Компиляция успешна: синтаксис и схема валидны.');
      }
    } catch (err) {
      setBuilderError(err instanceof Error ? err.message : 'Compile failed');
    } finally {
      setBuilderBusy(false);
    }
  };

  const handleApplyGraph = async (asDraft: boolean) => {
    if (!kbId || !draftGraph) return;
    setBuilderBusy(true);
    setBuilderError(null);
    setBuilderStatus(null);
    try {
      const res = await abrialApi.applyDataflowGraph(
        kbId,
        {
          graph: draftGraph,
          replace_existing: true,
          as_draft: asDraft,
          actor_id: asDraft ? draftActorId.trim() || 'analyst_alice' : undefined,
          author_passphrase: asDraft ? draftPassphrase : undefined,
        },
        revision,
      );
      setDraftGraph(res.graph);
      setDdlText(res.compiled_ddl);
      if (res.mode === 'trust_draft') {
        setBuilderStatus(
          `Отправлено в Trust Governance как Draft ${res.proposal?.id ?? ''} (ожидает подписи Human Guardian).`,
        );
      } else {
        setBuilderStatus(`Применено в базу знаний (rev #${res.revision}): ${res.graph.name}`);
      }
      onWorkspaceMutated?.();
      await loadDataflowList();
    } catch (err) {
      setBuilderError(err instanceof Error ? err.message : 'Apply failed');
    } finally {
      setBuilderBusy(false);
    }
  };

  const updateSelectedNode = (patch: Partial<DataflowNode>) => {
    if (!draftGraph || !selectedNodeId) return;
    setDraftGraph({
      ...draftGraph,
      nodes: draftGraph.nodes.map((n) => (n.id === selectedNodeId ? { ...n, ...patch } : n)),
    });
  };

  const addBlockToLane = (lane: string) => {
    if (!draftGraph) return;
    const nextNum = draftGraph.nodes.length + 1;
    const id = `n${nextNum}_${Date.now() % 1000}`;
    const laneCount = draftGraph.nodes.filter((n) => n.lane === lane).length;
    const colX =
      lane === 'require' || lane === 'virt_head'
        ? 40
        : lane === 'lhs' || lane === 'virt_body'
          ? 270
          : lane === 'ensure'
            ? 760
            : 515;
    const defaultRel = schemaRelations[0]?.name ?? 'GE';
    const newNode: DataflowNode = {
      id,
      lane,
      quantifier: 'none',
      relation: defaultRel,
      args: ['X', 'Y'],
      arg_roles: [],
      x: colX,
      y: 40 + laneCount * 78,
    };
    setDraftGraph({ ...draftGraph, nodes: [...draftGraph.nodes, newNode] });
    setSelectedNodeId(id);
  };

  const addNewAlternativeBranch = () => {
    if (!draftGraph) return;
    const existingAlts = draftGraph.nodes
      .filter((n) => n.lane.startsWith('alt:'))
      .map((n) => Number(n.lane.slice(4)) || 0);
    const nextAlt = existingAlts.length === 0 ? 0 : Math.max(...existingAlts) + 1;
    addBlockToLane(`alt:${nextAlt}`);
  };

  const deleteSelectedNode = () => {
    if (!draftGraph || !selectedNodeId) return;
    const remaining = draftGraph.nodes.filter((n) => n.id !== selectedNodeId);
    setDraftGraph({
      ...draftGraph,
      nodes: remaining,
      edges: draftGraph.edges.filter(
        (e) => e.from_node !== selectedNodeId && e.to_node !== selectedNodeId,
      ),
    });
    setSelectedNodeId(remaining[0]?.id ?? '');
  };

  const handleGenerateLivingDocs = useCallback(async () => {
    if (!kbId) return;
    setDocBusy(true);
    setDocError(null);
    try {
      const rep = await abrialApi.generateLivingDocs(kbId, {
        title: docTitle.trim() || undefined,
        locale: docLocale,
        include_matrix_graph: docIncludeMatrix,
        include_trust_appendix: docIncludeTrust,
        include_mermaid: docIncludeMermaid,
        signer_id: docSignerId.trim() || undefined,
        signing_passphrase: docSigningPassphrase.trim() || undefined,
      });
      setDocReport(rep);
    } catch (err) {
      setDocError(err instanceof Error ? err.message : 'Living documentation generation failed');
    } finally {
      setDocBusy(false);
    }
  }, [
    kbId,
    docTitle,
    docLocale,
    docIncludeMatrix,
    docIncludeTrust,
    docIncludeMermaid,
    docSignerId,
    docSigningPassphrase,
  ]);

  useEffect(() => {
    if (activeTab === 'docs' && !docReport && kbId) {
      void handleGenerateLivingDocs();
    }
  }, [activeTab, docReport, kbId, handleGenerateLivingDocs]);

  const selectedNode = useMemo(
    () => draftGraph?.nodes.find((n) => n.id === selectedNodeId) ?? null,
    [draftGraph, selectedNodeId],
  );

  // Auto-compute clean SVG coordinates per lane so edited graphs always look structured
  const layoutNodes = useMemo(() => {
    if (!draftGraph) return new Map<string, { x: number; y: number; w: number; h: number }>();
    const map = new Map<string, { x: number; y: number; w: number; h: number }>();
    const laneOrder =
      draftGraph.kind === 'rule'
        ? [
            'require',
            'lhs',
            ...Array.from(
              new Set(draftGraph.nodes.map((n) => n.lane).filter((l) => l.startsWith('alt:'))),
            ).sort(),
            'ensure',
          ]
        : ['virt_head', 'virt_body'];

    const nonEmptyLanes = laneOrder.filter((l) => draftGraph.nodes.some((n) => n.lane === l));
    const colWidth = 228;
    const cardW = 196;
    const cardH = 56;

    nonEmptyLanes.forEach((lane, colIdx) => {
      const items = draftGraph.nodes.filter((n) => n.lane === lane);
      items.forEach((node, rowIdx) => {
        map.set(node.id, {
          x: 24 + colIdx * colWidth,
          y: 44 + rowIdx * 76,
          w: cardW,
          h: cardH,
        });
      });
    });
    return map;
  }, [draftGraph]);

  const activeLanes = useMemo(() => {
    if (!draftGraph) return [] as string[];
    const base =
      draftGraph.kind === 'rule'
        ? [
            'require',
            'lhs',
            ...Array.from(
              new Set(draftGraph.nodes.map((n) => n.lane).filter((l) => l.startsWith('alt:'))),
            ).sort(),
            'ensure',
          ]
        : ['virt_head', 'virt_body'];
    return base.filter((l) => draftGraph.nodes.some((n) => n.lane === l));
  }, [draftGraph]);

  const svgWidth = Math.max(680, activeLanes.length * 228 + 40);
  const maxLaneRows = Math.max(
    1,
    ...activeLanes.map((l) => draftGraph?.nodes.filter((n) => n.lane === l).length ?? 0),
  );
  const svgHeight = Math.max(240, maxLaneRows * 76 + 86);

  const relationDatalistOptions = useMemo(() => {
    const names = new Set<string>(BUILTIN_PRIMITIVES);
    schemaRelations.forEach((r) => names.add(r.name));
    return Array.from(names).sort();
  }, [schemaRelations]);

  return (
    <div style={{ padding: '16px', display: 'flex', flexDirection: 'column', gap: '16px' }}>
      {/* Header & Mode Switcher */}
      <div
        style={{
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          flexWrap: 'wrap',
          gap: '12px',
          background: 'rgba(15, 23, 42, 0.72)',
          border: '1px solid #334155',
          borderRadius: '10px',
          padding: '12px 16px',
        }}
      >
        <div>
          <h2 style={{ margin: 0, fontSize: '1.15rem', color: '#f8fafc' }}>
            Rule Studio &amp; Living Documentation (Stage 13)
          </h2>
          <div style={{ fontSize: '0.84rem', color: '#94a3b8', marginTop: '2px' }}>
            {workspaceName ?? kbId} · Визуальный Dataflow-конструктор <code>AST ↔ Блоки</code> и
            портал живой спецификации <code>Код = Документация</code>
          </div>
        </div>
        <div role="tablist" aria-label="Rule Studio and Living Docs tabs" style={{ display: 'flex', gap: '8px' }}>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'builder'}
            onClick={() => setActiveTab('builder')}
            style={{
              padding: '8px 14px',
              borderRadius: '8px',
              border: '1px solid #475569',
              background: activeTab === 'builder' ? '#0284c7' : '#1e293b',
              color: '#f8fafc',
              fontWeight: 600,
              cursor: 'pointer',
            }}
          >
            Visual Rule Builder ({graphs.length})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'docs'}
            onClick={() => setActiveTab('docs')}
            style={{
              padding: '8px 14px',
              borderRadius: '8px',
              border: '1px solid #475569',
              background: activeTab === 'docs' ? '#0284c7' : '#1e293b',
              color: '#f8fafc',
              fontWeight: 600,
              cursor: 'pointer',
            }}
          >
            Living Documentation Portal
          </button>
        </div>
      </div>

      {/* =====================================================================
          SUB-TAB 1: BIDIRECTIONAL VISUAL DATAFLOW RULE & VR BUILDER
         ===================================================================== */}
      {activeTab === 'builder' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '14px' }}>
          {/* Selector & Creation Bar */}
          <div
            style={{
              display: 'flex',
              gap: '10px',
              alignItems: 'center',
              flexWrap: 'wrap',
              background: '#1e293b',
              border: '1px solid #334155',
              borderRadius: '10px',
              padding: '10px 14px',
            }}
          >
            <label style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '0.86rem' }}>
              <span>Правило / VR:</span>
              <select
                aria-label="Select rule or virtual relation"
                value={selectedGraphKey}
                onChange={(e) => handleSelectExistingGraph(e.target.value)}
                style={{
                  background: '#0f172a',
                  color: '#f8fafc',
                  border: '1px solid #475569',
                  borderRadius: '6px',
                  padding: '6px 10px',
                }}
              >
                {graphs.length === 0 && <option value="">(нет правил в KB)</option>}
                {graphs.map((g) => (
                  <option key={`${g.kind}:${g.name}`} value={`${g.kind}:${g.name}`}>
                    [{g.kind.toUpperCase()}] {g.name}
                    {g.kind === 'rule' ? ` (prio=${g.priority})` : ''}
                  </option>
                ))}
              </select>
            </label>
            <button type="button" onClick={() => handleNewGraph('rule')} className="btn-secondary">
              + Новое RULE
            </button>
            <button type="button" onClick={() => handleNewGraph('virt')} className="btn-secondary">
              + Новое VIRT
            </button>
            <button
              type="button"
              onClick={() => void loadDataflowList()}
              disabled={builderBusy}
              className="btn-secondary"
            >
              Обновить из KB
            </button>
            {builderStatus && (
              <span style={{ color: '#4ade80', fontSize: '0.85rem', marginLeft: 'auto' }}>
                {builderStatus}
              </span>
            )}
            {builderError && (
              <span
                role="alert"
                style={{ color: '#f87171', fontSize: '0.85rem', marginLeft: 'auto' }}
              >
                {builderError}
              </span>
            )}
          </div>

          {draftGraph && (
            <>
              {/* SVG Visual Dataflow Canvas */}
              <div
                style={{
                  background: '#0b1120',
                  border: '1px solid #334155',
                  borderRadius: '10px',
                  padding: '12px',
                  overflowX: 'auto',
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    marginBottom: '8px',
                    flexWrap: 'wrap',
                    gap: '8px',
                  }}
                >
                  <div style={{ fontSize: '0.84rem', color: '#cbd5e1' }}>
                    <strong>Dataflow Canvas:</strong> сплошные стрелки = поток управления (
                    <code>REQUIRE → LHS → RHS/OR → ENSURE</code>), пунктир = передача логических
                    переменных (<code>VarBinding</code>)
                  </div>
                  <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap' }}>
                    {draftGraph.kind === 'rule' ? (
                      <>
                        <button
                          type="button"
                          onClick={() => addBlockToLane('require')}
                          className="btn-secondary"
                        >
                          + REQUIRE
                        </button>
                        <button
                          type="button"
                          onClick={() => addBlockToLane('lhs')}
                          className="btn-secondary"
                        >
                          + LHS
                        </button>
                        <button
                          type="button"
                          onClick={() => addBlockToLane('alt:0')}
                          className="btn-secondary"
                        >
                          + RHS
                        </button>
                        <button
                          type="button"
                          onClick={addNewAlternativeBranch}
                          className="btn-secondary"
                        >
                          + OR (|)
                        </button>
                        <button
                          type="button"
                          onClick={() => addBlockToLane('ensure')}
                          className="btn-secondary"
                        >
                          + ENSURE
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        onClick={() => addBlockToLane('virt_body')}
                        className="btn-secondary"
                      >
                        + VIRT Body Atom
                      </button>
                    )}
                  </div>
                </div>

                <svg
                  aria-label="Visual Rule Dataflow Canvas"
                  width={svgWidth}
                  height={svgHeight}
                  style={{ display: 'block', background: '#020617', borderRadius: '8px' }}
                >
                  <defs>
                    <marker
                      id="df-arrow"
                      viewBox="0 0 10 10"
                      refX="9"
                      refY="5"
                      markerWidth="6"
                      markerHeight="6"
                      orient="auto-start-reverse"
                    >
                      <path d="M 0 0 L 10 5 L 0 10 z" fill="#94a3b8" />
                    </marker>
                    <marker
                      id="df-var-arrow"
                      viewBox="0 0 10 10"
                      refX="9"
                      refY="5"
                      markerWidth="6"
                      markerHeight="6"
                      orient="auto-start-reverse"
                    >
                      <path d="M 0 0 L 10 5 L 0 10 z" fill="#22d3ee" />
                    </marker>
                  </defs>

                  {/* Swimlane Columns */}
                  {activeLanes.map((lane, colIdx) => {
                    const meta = laneMeta(lane);
                    const lx = 14 + colIdx * 228;
                    return (
                      <g key={lane}>
                        <rect
                          x={lx}
                          y={10}
                          width={216}
                          height={svgHeight - 20}
                          rx={8}
                          fill={meta.bg}
                          stroke={meta.color}
                          strokeOpacity={0.35}
                        />
                        <text
                          x={lx + 10}
                          y={28}
                          fill={meta.color}
                          fontSize="11"
                          fontWeight="700"
                          fontFamily="ui-monospace, monospace"
                        >
                          {meta.title}
                        </text>
                      </g>
                    );
                  })}

                  {/* Edges (Control Flow + Variable Binding Wires) */}
                  {draftGraph.edges.map((edge) => {
                    const from = layoutNodes.get(edge.from_node);
                    const to = layoutNodes.get(edge.to_node);
                    if (!from || !to) return null;
                    const x1 = from.x + from.w;
                    const y1 = from.y + from.h / 2;
                    const x2 = to.x;
                    const y2 = to.y + to.h / 2;
                    const isVar = edge.kind === 'var_binding';
                    const sameCol = Math.abs(from.x - to.x) < 10;
                    const pathD = sameCol
                      ? `M ${from.x + from.w / 2} ${from.y + from.h} C ${from.x + from.w / 2 + (isVar ? 45 : 0)} ${(from.y + to.y) / 2 + 28}, ${to.x + to.w / 2 + (isVar ? 45 : 0)} ${(from.y + to.y) / 2 + 28}, ${to.x + to.w / 2} ${to.y}`
                      : `M ${x1} ${y1} C ${(x1 + x2) / 2} ${y1 + (isVar ? -18 : 0)}, ${(x1 + x2) / 2} ${y2 + (isVar ? -18 : 0)}, ${x2} ${y2}`;
                    const midX = sameCol ? from.x + from.w / 2 + (isVar ? 28 : 10) : (x1 + x2) / 2;
                    const midY = (y1 + y2) / 2 + (isVar ? -8 : -4);
                    return (
                      <g key={edge.id}>
                        <path
                          d={pathD}
                          fill="none"
                          stroke={isVar ? '#22d3ee' : '#94a3b8'}
                          strokeWidth={isVar ? 1.4 : 1.8}
                          strokeDasharray={isVar ? '5,4' : undefined}
                          markerEnd={isVar ? 'url(#df-var-arrow)' : 'url(#df-arrow)'}
                          opacity={isVar ? 0.78 : 0.9}
                        />
                        {edge.label && (
                          <text
                            x={midX}
                            y={midY}
                            textAnchor="middle"
                            fill={isVar ? '#67e8f9' : '#cbd5e1'}
                            fontSize="10"
                            fontFamily="ui-monospace, monospace"
                          >
                            {edge.label}
                          </text>
                        )}
                      </g>
                    );
                  })}

                  {/* Atom Nodes */}
                  {draftGraph.nodes.map((node) => {
                    const box = layoutNodes.get(node.id);
                    if (!box) return null;
                    const meta = laneMeta(node.lane);
                    const isSelected = node.id === selectedNodeId;
                    const label = `${quantPrefix(node.quantifier)}${node.relation}`;
                    const argsStr = `(${node.args.join(', ')})`;
                    return (
                      <g
                        key={node.id}
                        onClick={() => setSelectedNodeId(node.id)}
                        style={{ cursor: 'pointer' }}
                      >
                        <rect
                          x={box.x}
                          y={box.y}
                          width={box.w}
                          height={box.h}
                          rx={8}
                          fill={isSelected ? '#1e3a5f' : '#1e293b'}
                          stroke={isSelected ? '#38bdf8' : meta.color}
                          strokeWidth={isSelected ? 2.4 : 1.3}
                        />
                        <text
                          x={box.x + 10}
                          y={box.y + 22}
                          fill="#f8fafc"
                          fontSize="12"
                          fontWeight="700"
                          fontFamily="ui-monospace, monospace"
                        >
                          {label.slice(0, 22)}
                        </text>
                        <text
                          x={box.x + 10}
                          y={box.y + 42}
                          fill="#93c5fd"
                          fontSize="11"
                          fontFamily="ui-monospace, monospace"
                        >
                          {argsStr.length > 26 ? `${argsStr.slice(0, 25)}…` : argsStr}
                        </text>
                      </g>
                    );
                  })}
                </svg>
              </div>

              {/* Two-Column Inspector + Bidirectional DDL & Dry-Run */}
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(340px, 1fr))',
                  gap: '14px',
                }}
              >
                {/* Left Column: Rule Metadata & Selected Block Inspector */}
                <div
                  style={{
                    background: '#1e293b',
                    border: '1px solid #334155',
                    borderRadius: '10px',
                    padding: '14px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: '12px',
                  }}
                >
                  <h3 style={{ margin: 0, fontSize: '0.98rem', color: '#f8fafc' }}>
                    Параметры правила и выбранного блока
                  </h3>

                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 90px 110px', gap: '8px' }}>
                    <label style={{ display: 'flex', flexDirection: 'column', gap: '4px', fontSize: '0.82rem' }}>
                      <span>Имя</span>
                      <input
                        aria-label="Rule or VR name"
                        value={draftGraph.name}
                        onChange={(e) => setDraftGraph({ ...draftGraph, name: e.target.value })}
                        style={{
                          background: '#0f172a',
                          color: '#f8fafc',
                          border: '1px solid #475569',
                          borderRadius: '6px',
                          padding: '6px 8px',
                        }}
                      />
                    </label>
                    <label style={{ display: 'flex', flexDirection: 'column', gap: '4px', fontSize: '0.82rem' }}>
                      <span>Priority</span>
                      <input
                        aria-label="Rule priority"
                        type="number"
                        disabled={draftGraph.kind !== 'rule'}
                        value={draftGraph.priority}
                        onChange={(e) =>
                          setDraftGraph({ ...draftGraph, priority: Number(e.target.value) || 0 })
                        }
                        style={{
                          background: '#0f172a',
                          color: '#f8fafc',
                          border: '1px solid #475569',
                          borderRadius: '6px',
                          padding: '6px 8px',
                        }}
                      />
                    </label>
                    <label
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: '6px',
                        fontSize: '0.84rem',
                        marginTop: '18px',
                      }}
                    >
                      <input
                        type="checkbox"
                        checked={draftGraph.enabled}
                        disabled={draftGraph.kind !== 'rule'}
                        onChange={(e) =>
                          setDraftGraph({ ...draftGraph, enabled: e.target.checked })
                        }
                      />
                      <span>Enabled</span>
                    </label>
                  </div>

                  {selectedNode ? (
                    <div
                      style={{
                        background: '#0f172a',
                        border: '1px solid #334155',
                        borderRadius: '8px',
                        padding: '10px',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: '8px',
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                        <strong style={{ fontSize: '0.86rem', color: '#38bdf8' }}>
                          Блок {selectedNode.id} ({laneMeta(selectedNode.lane).title})
                        </strong>
                        <button
                          type="button"
                          onClick={deleteSelectedNode}
                          style={{
                            background: '#7f1d1d',
                            color: '#fecaca',
                            border: 'none',
                            borderRadius: '6px',
                            padding: '4px 8px',
                            fontSize: '0.78rem',
                            cursor: 'pointer',
                          }}
                        >
                          Удалить блок
                        </button>
                      </div>

                      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '8px' }}>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: '3px', fontSize: '0.8rem' }}>
                          <span>Дорожка (Lane)</span>
                          <select
                            aria-label="Block lane"
                            value={selectedNode.lane}
                            onChange={(e) => updateSelectedNode({ lane: e.target.value })}
                            style={{
                              background: '#1e293b',
                              color: '#f8fafc',
                              border: '1px solid #475569',
                              borderRadius: '6px',
                              padding: '5px 8px',
                            }}
                          >
                            {draftGraph.kind === 'rule' ? (
                              <>
                                <option value="require">REQUIRE</option>
                                <option value="lhs">LHS</option>
                                <option value="alt:0">RHS Alt #0</option>
                                <option value="alt:1">RHS OR Alt #1</option>
                                <option value="alt:2">RHS OR Alt #2</option>
                                <option value="ensure">ENSURE</option>
                              </>
                            ) : (
                              <>
                                <option value="virt_head">VIRT HEAD</option>
                                <option value="virt_body">VIRT BODY</option>
                              </>
                            )}
                          </select>
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: '3px', fontSize: '0.8rem' }}>
                          <span>Квантор</span>
                          <select
                            aria-label="Block quantifier"
                            value={selectedNode.quantifier}
                            onChange={(e) =>
                              updateSelectedNode({
                                quantifier: e.target.value as DataflowQuantifier,
                              })
                            }
                            style={{
                              background: '#1e293b',
                              color: '#f8fafc',
                              border: '1px solid #475569',
                              borderRadius: '6px',
                              padding: '5px 8px',
                            }}
                          >
                            {QUANTIFIER_OPTIONS.map((q) => (
                              <option key={q.value} value={q.value}>
                                {q.label}
                              </option>
                            ))}
                          </select>
                        </label>
                      </div>

                      <label style={{ display: 'flex', flexDirection: 'column', gap: '3px', fontSize: '0.8rem' }}>
                        <span>Связь / Примитив</span>
                        <input
                          aria-label="Block relation"
                          list="abrial-dataflow-relations"
                          value={selectedNode.relation}
                          onChange={(e) => updateSelectedNode({ relation: e.target.value })}
                          style={{
                            background: '#1e293b',
                            color: '#f8fafc',
                            border: '1px solid #475569',
                            borderRadius: '6px',
                            padding: '6px 8px',
                          }}
                        />
                        <datalist id="abrial-dataflow-relations">
                          {relationDatalistOptions.map((r) => (
                            <option key={r} value={r} />
                          ))}
                        </datalist>
                      </label>

                      <label style={{ display: 'flex', flexDirection: 'column', gap: '3px', fontSize: '0.8rem' }}>
                        <span>Аргументы (через запятую)</span>
                        <input
                          aria-label="Block arguments"
                          value={selectedNode.args.join(', ')}
                          onChange={(e) =>
                            updateSelectedNode({
                              args: e.target.value
                                .split(',')
                                .map((s) => s.trim())
                                .filter((s) => s.length > 0),
                            })
                          }
                          style={{
                            background: '#1e293b',
                            color: '#f8fafc',
                            border: '1px solid #475569',
                            borderRadius: '6px',
                            padding: '6px 8px',
                          }}
                        />
                      </label>
                    </div>
                  ) : (
                    <div style={{ color: '#94a3b8', fontSize: '0.85rem' }}>
                      Кликните любой блок на холсте выше, чтобы отредактировать его.
                    </div>
                  )}

                  {/* Natural Language Narrative */}
                  <div
                    style={{
                      background: '#0f172a',
                      border: '1px solid #334155',
                      borderRadius: '8px',
                      padding: '10px',
                    }}
                  >
                    <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: '6px' }}>
                      <strong style={{ fontSize: '0.82rem', color: '#94a3b8' }}>
                        Человекочитаемое объяснение (Narrative)
                      </strong>
                      <div style={{ display: 'flex', gap: '4px' }}>
                        <button
                          type="button"
                          onClick={() => setNarrativeLocale('ru')}
                          style={{
                            padding: '2px 7px',
                            fontSize: '0.74rem',
                            borderRadius: '4px',
                            border: '1px solid #475569',
                            background: narrativeLocale === 'ru' ? '#0284c7' : '#1e293b',
                            color: '#fff',
                            cursor: 'pointer',
                          }}
                        >
                          RU
                        </button>
                        <button
                          type="button"
                          onClick={() => setNarrativeLocale('en')}
                          style={{
                            padding: '2px 7px',
                            fontSize: '0.74rem',
                            borderRadius: '4px',
                            border: '1px solid #475569',
                            background: narrativeLocale === 'en' ? '#0284c7' : '#1e293b',
                            color: '#fff',
                            cursor: 'pointer',
                          }}
                        >
                          EN
                        </button>
                      </div>
                    </div>
                    <div style={{ fontSize: '0.86rem', color: '#e2e8f0', lineHeight: 1.45 }}>
                      {narrativeLocale === 'ru' ? draftGraph.narrative_ru : draftGraph.narrative_en}
                    </div>
                  </div>
                </div>

                {/* Right Column: Bidirectional DDL, Dry-Run Simulator, Apply / Trust Draft */}
                <div
                  style={{
                    background: '#1e293b',
                    border: '1px solid #334155',
                    borderRadius: '10px',
                    padding: '14px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: '10px',
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <h3 style={{ margin: 0, fontSize: '0.98rem', color: '#f8fafc' }}>
                      Двунаправленный DDL &amp; Live Dry-Run
                    </h3>
                    <button
                      type="button"
                      onClick={() => setShowMermaid((v) => !v)}
                      className="btn-secondary"
                      style={{ fontSize: '0.78rem' }}
                    >
                      {showMermaid ? 'Скрыть Mermaid' : 'Показать Mermaid'}
                    </button>
                  </div>

                  <textarea
                    aria-label="Canonical Abrial rule DDL"
                    rows={4}
                    value={ddlText}
                    onChange={(e) => setDdlText(e.target.value)}
                    style={{
                      width: '100%',
                      fontFamily: 'ui-monospace, Consolas, monospace',
                      fontSize: '0.84rem',
                      background: '#020617',
                      color: '#93c5fd',
                      border: '1px solid #334155',
                      borderRadius: '8px',
                      padding: '8px',
                      boxSizing: 'border-box',
                    }}
                  />

                  <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                    <button
                      type="button"
                      onClick={() => void handleParseDdlToBlocks()}
                      disabled={builderBusy}
                      className="btn-secondary"
                    >
                      DDL → Блоки (Parse)
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleCompileAndPreview()}
                      disabled={builderBusy}
                      style={{
                        background: '#0284c7',
                        color: '#fff',
                        border: 'none',
                        borderRadius: '6px',
                        padding: '6px 12px',
                        fontWeight: 600,
                        cursor: 'pointer',
                      }}
                    >
                      Блоки → DDL + Dry-Run
                    </button>
                  </div>

                  {showMermaid && (
                    <pre
                      style={{
                        margin: 0,
                        padding: '8px',
                        background: '#020617',
                        border: '1px solid #334155',
                        borderRadius: '6px',
                        fontSize: '0.78rem',
                        color: '#a5f3fc',
                        overflowX: 'auto',
                      }}
                    >
                      {draftGraph.mermaid_flowchart}
                    </pre>
                  )}

                  {/* Dry-Run Trigger Input */}
                  <div
                    style={{
                      background: '#0f172a',
                      border: '1px solid #334155',
                      borderRadius: '8px',
                      padding: '10px',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: '8px',
                    }}
                  >
                    <div style={{ fontSize: '0.82rem', color: '#94a3b8', fontWeight: 600 }}>
                      Песочница Dry-Run (на изолированном клоне, без изменения KB)
                    </div>
                    <div style={{ display: 'flex', gap: '8px', alignItems: 'center', flexWrap: 'wrap' }}>
                      <input
                        aria-label="Dry-run trigger expression"
                        placeholder="Напр.: Transfer(Alice, Bob, 20)"
                        value={triggerExpr}
                        onChange={(e) => setTriggerExpr(e.target.value)}
                        style={{
                          flex: 1,
                          minWidth: '180px',
                          background: '#1e293b',
                          color: '#f8fafc',
                          border: '1px solid #475569',
                          borderRadius: '6px',
                          padding: '6px 8px',
                          fontFamily: 'ui-monospace, monospace',
                          fontSize: '0.82rem',
                        }}
                      />
                      <label style={{ display: 'flex', alignItems: 'center', gap: '4px', fontSize: '0.82rem' }}>
                        <input
                          type="checkbox"
                          checked={triggerIsEvent}
                          onChange={(e) => setTriggerIsEvent(e.target.checked)}
                        />
                        <span>EVENT</span>
                      </label>
                    </div>

                    {preview && (
                      <div style={{ fontSize: '0.82rem', display: 'flex', flexDirection: 'column', gap: '4px' }}>
                        <div>
                          Статус:{' '}
                          <strong
                            style={{
                              color: !preview.valid
                                ? '#f87171'
                                : preview.committed === false
                                  ? '#fb923c'
                                  : '#4ade80',
                            }}
                          >
                            {!preview.valid
                              ? 'SYNTAX ERROR'
                              : preview.committed === true
                                ? `COMMITTED (${preview.steps} steps)`
                                : preview.committed === false
                                  ? 'ROLLBACK'
                                  : 'VALID (no trigger)'}
                          </strong>
                        </div>
                        {preview.trigger_error && (
                          <div style={{ color: '#fca5a5' }}>Причина: {preview.trigger_error}</div>
                        )}
                        {preview.analysis_warnings.map((w, i) => (
                          <div key={i} style={{ color: '#fcd34d' }}>
                            ⚠ {w}
                          </div>
                        ))}
                        {preview.trace.length > 0 && (
                          <pre
                            style={{
                              margin: '4px 0 0',
                              padding: '6px',
                              background: '#020617',
                              borderRadius: '6px',
                              maxHeight: '110px',
                              overflowY: 'auto',
                              fontSize: '0.76rem',
                              color: '#cbd5e1',
                            }}
                          >
                            {preview.trace.join('\n')}
                          </pre>
                        )}
                      </div>
                    )}
                  </div>

                  {/* Apply to KB or Submit as Stage 11 Trust Draft */}
                  <div
                    style={{
                      display: 'flex',
                      flexDirection: 'column',
                      gap: '8px',
                      borderTop: '1px solid #334155',
                      paddingTop: '10px',
                    }}
                  >
                    <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                      <button
                        type="button"
                        onClick={() => void handleApplyGraph(false)}
                        disabled={builderBusy}
                        style={{
                          background: '#16a34a',
                          color: '#fff',
                          border: 'none',
                          borderRadius: '6px',
                          padding: '7px 14px',
                          fontWeight: 600,
                          cursor: 'pointer',
                        }}
                      >
                        Применить в KB
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleApplyGraph(true)}
                        disabled={builderBusy || !draftPassphrase.trim()}
                        title="Отправить как подписанный Ed25519 Draft в очередь утверждения Human Guardian (Stage 11)"
                        style={{
                          background: '#7c3aed',
                          color: '#fff',
                          border: 'none',
                          borderRadius: '6px',
                          padding: '7px 14px',
                          fontWeight: 600,
                          cursor: builderBusy || !draftPassphrase.trim() ? 'not-allowed' : 'pointer',
                          opacity: builderBusy || !draftPassphrase.trim() ? 0.6 : 1,
                        }}
                      >
                        Отправить в Trust Draft (Ed25519)
                      </button>
                    </div>
                    <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                      <input
                        aria-label="Trust draft actor ID"
                        placeholder="Actor ID (напр. analyst_alice)"
                        value={draftActorId}
                        onChange={(e) => setDraftActorId(e.target.value)}
                        style={{
                          flex: 1,
                          minWidth: '140px',
                          background: '#0f172a',
                          color: '#f8fafc',
                          border: '1px solid #475569',
                          borderRadius: '6px',
                          padding: '5px 8px',
                          fontSize: '0.8rem',
                        }}
                      />
                      <input
                        aria-label="Trust draft signing passphrase"
                        type="password"
                        placeholder="Ed25519 passphrase для Trust Draft"
                        value={draftPassphrase}
                        onChange={(e) => setDraftPassphrase(e.target.value)}
                        style={{
                          flex: 1,
                          minWidth: '160px',
                          background: '#0f172a',
                          color: '#f8fafc',
                          border: '1px solid #475569',
                          borderRadius: '6px',
                          padding: '5px 8px',
                          fontSize: '0.8rem',
                        }}
                      />
                    </div>
                  </div>
                </div>
              </div>
            </>
          )}
        </div>
      )}

      {/* =====================================================================
          SUB-TAB 2: LIVING DOCUMENTATION PORTAL (CODE = DOCS)
         ===================================================================== */}
      {activeTab === 'docs' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '14px' }}>
          <div
            style={{
              background: '#1e293b',
              border: '1px solid #334155',
              borderRadius: '10px',
              padding: '14px',
              display: 'flex',
              flexDirection: 'column',
              gap: '10px',
            }}
          >
            <div style={{ display: 'flex', gap: '10px', flexWrap: 'wrap', alignItems: 'center' }}>
              <input
                aria-label="Living documentation title"
                placeholder="Заголовок спецификации (необязательно)"
                value={docTitle}
                onChange={(e) => setDocTitle(e.target.value)}
                style={{
                  flex: 1,
                  minWidth: '210px',
                  background: '#0f172a',
                  color: '#f8fafc',
                  border: '1px solid #475569',
                  borderRadius: '6px',
                  padding: '6px 10px',
                }}
              />
              <select
                aria-label="Living documentation locale"
                value={docLocale}
                onChange={(e) => setDocLocale(e.target.value as 'ru' | 'en')}
                style={{
                  background: '#0f172a',
                  color: '#f8fafc',
                  border: '1px solid #475569',
                  borderRadius: '6px',
                  padding: '6px 10px',
                }}
              >
                <option value="ru">Русский (RU)</option>
                <option value="en">English (EN)</option>
              </select>
              <label style={{ display: 'flex', alignItems: 'center', gap: '4px', fontSize: '0.84rem' }}>
                <input
                  type="checkbox"
                  checked={docIncludeMatrix}
                  onChange={(e) => setDocIncludeMatrix(e.target.checked)}
                />
                <span>Matrix ↔ Graph</span>
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '4px', fontSize: '0.84rem' }}>
                <input
                  type="checkbox"
                  checked={docIncludeTrust}
                  onChange={(e) => setDocIncludeTrust(e.target.checked)}
                />
                <span>Ed25519 Trust</span>
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '4px', fontSize: '0.84rem' }}>
                <input
                  type="checkbox"
                  checked={docIncludeMermaid}
                  onChange={(e) => setDocIncludeMermaid(e.target.checked)}
                />
                <span>Mermaid</span>
              </label>
            </div>

            <div style={{ display: 'flex', gap: '10px', flexWrap: 'wrap', alignItems: 'center' }}>
              <input
                aria-label="Living docs signer ID"
                placeholder="Подписант Ed25519 (необязательно)"
                value={docSignerId}
                onChange={(e) => setDocSignerId(e.target.value)}
                style={{
                  width: '210px',
                  background: '#0f172a',
                  color: '#f8fafc',
                  border: '1px solid #475569',
                  borderRadius: '6px',
                  padding: '6px 10px',
                  fontSize: '0.84rem',
                }}
              />
              <input
                aria-label="Living docs signing passphrase"
                type="password"
                placeholder="Passphrase для подписи doc_sha256"
                value={docSigningPassphrase}
                onChange={(e) => setDocSigningPassphrase(e.target.value)}
                style={{
                  width: '240px',
                  background: '#0f172a',
                  color: '#f8fafc',
                  border: '1px solid #475569',
                  borderRadius: '6px',
                  padding: '6px 10px',
                  fontSize: '0.84rem',
                }}
              />
              <button
                type="button"
                onClick={() => void handleGenerateLivingDocs()}
                disabled={docBusy}
                style={{
                  background: '#0284c7',
                  color: '#fff',
                  border: 'none',
                  borderRadius: '6px',
                  padding: '7px 14px',
                  fontWeight: 600,
                  cursor: 'pointer',
                }}
              >
                {docBusy ? 'Генерация…' : 'Сгенерировать спецификацию'}
              </button>

              {docReport && (
                <>
                  <button
                    type="button"
                    onClick={() =>
                      triggerDownload(
                        `${kbId}-living-spec-${docReport.locale}.html`,
                        docReport.html,
                        'text/html;charset=utf-8',
                      )
                    }
                    className="btn-secondary"
                  >
                    Скачать .html
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      triggerDownload(
                        `${kbId}-living-spec-${docReport.locale}.md`,
                        docReport.markdown,
                        'text/markdown;charset=utf-8',
                      )
                    }
                    className="btn-secondary"
                  >
                    Скачать .md
                  </button>
                  <a
                    href={abrialApi.livingDocsUrl(kbId, 'html', docLocale)}
                    target="_blank"
                    rel="noopener noreferrer"
                    style={{ color: '#38bdf8', fontSize: '0.84rem', marginLeft: 'auto' }}
                  >
                    Открыть live HTML ↗
                  </a>
                </>
              )}
            </div>

            {docError && (
              <div role="alert" style={{ color: '#f87171', fontSize: '0.85rem' }}>
                {docError}
              </div>
            )}
          </div>

          {docReport && (
            <>
              {/* KPI & Cryptographic Integrity Strip */}
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
                  gap: '10px',
                }}
              >
                <div style={{ background: '#1e293b', border: '1px solid #334155', borderRadius: '8px', padding: '10px' }}>
                  <div style={{ fontSize: '0.76rem', color: '#94a3b8' }}>Schema (CLASS / LINK)</div>
                  <div style={{ fontSize: '1.1rem', fontWeight: 700 }}>
                    {docReport.classes_count} / {docReport.links_count}
                  </div>
                </div>
                <div style={{ background: '#1e293b', border: '1px solid #334155', borderRadius: '8px', padding: '10px' }}>
                  <div style={{ fontSize: '0.76rem', color: '#94a3b8' }}>Rules / VR</div>
                  <div style={{ fontSize: '1.1rem', fontWeight: 700 }}>
                    {docReport.rules_count} / {docReport.associations_count}
                  </div>
                </div>
                <div style={{ background: '#1e293b', border: '1px solid #334155', borderRadius: '8px', padding: '10px' }}>
                  <div style={{ fontSize: '0.76rem', color: '#94a3b8' }}>:TEST &amp; Stratification</div>
                  <div style={{ fontSize: '1.1rem', fontWeight: 700 }}>
                    {docReport.tests_passed}/{docReport.tests_total} ·{' '}
                    {docReport.stratified ? '✓ Strat' : '⚠ Cycle'}
                  </div>
                </div>
                <div style={{ background: '#1e293b', border: '1px solid #334155', borderRadius: '8px', padding: '10px' }}>
                  <div style={{ fontSize: '0.76rem', color: '#94a3b8' }}>TrustLedger (Ed25519)</div>
                  <div
                    style={{
                      fontSize: '1.05rem',
                      fontWeight: 700,
                      color: docReport.trust_valid ? '#4ade80' : '#f87171',
                    }}
                  >
                    {docReport.trust_valid ? '✓ VALID' : '✗ TAMPERED'} ({docReport.trust_signatures})
                  </div>
                </div>
                <div
                  style={{
                    background: '#1e293b',
                    border: '1px solid #334155',
                    borderRadius: '8px',
                    padding: '10px',
                    gridColumn: 'span 2',
                  }}
                >
                  <div style={{ fontSize: '0.76rem', color: '#94a3b8' }}>
                    Document SHA-256 {docReport.signature_hex ? '· ✓ Ed25519 Signed' : ''}
                  </div>
                  <div
                    title={docReport.doc_sha256}
                    style={{
                      fontSize: '0.82rem',
                      fontFamily: 'ui-monospace, monospace',
                      color: '#7dd3fc',
                      wordBreak: 'break-all',
                    }}
                  >
                    {docReport.doc_sha256.slice(0, 32)}…
                  </div>
                </div>
              </div>

              {/* Preview Mode Toggle */}
              <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
                <button
                  type="button"
                  onClick={() => setDocViewMode('html')}
                  style={{
                    padding: '6px 12px',
                    borderRadius: '6px',
                    border: '1px solid #475569',
                    background: docViewMode === 'html' ? '#0284c7' : '#1e293b',
                    color: '#fff',
                    cursor: 'pointer',
                  }}
                >
                  HTML5 Портал (Sandboxed Preview)
                </button>
                <button
                  type="button"
                  onClick={() => setDocViewMode('md')}
                  style={{
                    padding: '6px 12px',
                    borderRadius: '6px',
                    border: '1px solid #475569',
                    background: docViewMode === 'md' ? '#0284c7' : '#1e293b',
                    color: '#fff',
                    cursor: 'pointer',
                  }}
                >
                  Markdown + Mermaid Source
                </button>
                {docViewMode === 'md' && (
                  <button
                    type="button"
                    onClick={() => {
                      void navigator.clipboard?.writeText(docReport.markdown);
                      setCopiedMd(true);
                      setTimeout(() => setCopiedMd(false), 1800);
                    }}
                    className="btn-secondary"
                  >
                    {copiedMd ? '✓ Скопировано' : 'Копировать Markdown'}
                  </button>
                )}
              </div>

              {docViewMode === 'html' ? (
                <iframe
                  title="Living Documentation HTML5 Portal Preview"
                  sandbox=""
                  srcDoc={docReport.html}
                  style={{
                    width: '100%',
                    height: '620px',
                    border: '1px solid #334155',
                    borderRadius: '10px',
                    background: '#0f172a',
                  }}
                />
              ) : (
                <pre
                  style={{
                    margin: 0,
                    padding: '14px',
                    background: '#020617',
                    border: '1px solid #334155',
                    borderRadius: '10px',
                    maxHeight: '620px',
                    overflow: 'auto',
                    fontSize: '0.83rem',
                    color: '#e2e8f0',
                    whiteSpace: 'pre-wrap',
                  }}
                >
                  {docReport.markdown}
                </pre>
              )}
            </>
          )}
        </div>
      )}
    </div>
  );
};

export default RuleStudioDocsWorkbench;
