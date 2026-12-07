import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ClassDef,
  CombineCardsReport,
  ConfidenceEvalReport,
  CrdtOpInput,
  CrdtStateResponse,
  CrdtSyncReport,
  FactRecord,
  InterventionReport,
  LinkDef,
  LtlKind,
  LtlReport,
  Matrix2D,
  NlCompileReport,
  PastNotPresentReport,
  QueryResult,
  RcaReport,
  SemanticHit,
  SweepReport,
} from '../api/client';

interface InnovationLabProps {
  kbId: string;
  currentRevision?: number;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

type LabTab = 'matrix2d' | 'temporal' | 'causal' | 'neuro' | 'crdt';

function scoreBadgeColor(score10: number): string {
  if (score10 >= 7.5) return '#15803d';
  if (score10 >= 4.5) return '#b45309';
  return '#b91c1c';
}

function decisionBadgeColor(decision: string): string {
  if (decision === 'APPROVE') return '#15803d';
  if (decision === 'MANUAL_REVIEW') return '#b45309';
  return '#b91c1c';
}

const InnovationLab: React.FC<InnovationLabProps> = ({
  kbId,
  currentRevision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const [activeTab, setActiveTab] = useState<LabTab>('matrix2d');
  const [classes, setClasses] = useState<ClassDef[]>([]);
  const [links, setLinks] = useState<LinkDef[]>([]);
  const [facts, setFacts] = useState<FactRecord[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // --- AI2DTab 2D-Matrix state ---
  const [rowClass, setRowClass] = useState('');
  const [colClass, setColClass] = useState('');
  const [cellLink, setCellLink] = useState('');
  const [matrix, setMatrix] = useState<Matrix2D | null>(null);
  const [matrixLoading, setMatrixLoading] = useState(false);
  const [combineA, setCombineA] = useState('');
  const [combineB, setCombineB] = useState('');
  const [combineTarget, setCombineTarget] = useState('MergedCard');
  const [combineResult, setCombineResult] = useState<CombineCardsReport | null>(null);

  // --- Temporal & LTL state ---
  const [tempExpr, setTempExpr] = useState('');
  const [atTs, setAtTs] = useState('150');
  const [tempQueryRes, setTempQueryRes] = useState<QueryResult | null>(null);
  const [pnpRel, setPnpRel] = useState('');
  const [pnpPast, setPnpPast] = useState('150');
  const [pnpNow, setPnpNow] = useState('250');
  const [pnpRes, setPnpRes] = useState<PastNotPresentReport | null>(null);
  const [sweepTs, setSweepTs] = useState('200');
  const [sweepRes, setSweepRes] = useState<SweepReport | null>(null);
  const [ltlKind, setLtlKind] = useState<LtlKind>('EVENTUALLY');
  const [ltlP, setLtlP] = useState('');
  const [ltlQ, setLtlQ] = useState('');
  const [ltlTimes, setLtlTimes] = useState('100,150,200,250');
  const [ltlRes, setLtlRes] = useState<LtlReport | null>(null);

  // --- Confidence & Causal / RCA state ---
  const [selectedFactId, setSelectedFactId] = useState('');
  const [confScoreInput, setConfScoreInput] = useState('0.88');
  const [confEval, setConfEval] = useState<ConfidenceEvalReport | null>(null);
  const [doExpr, setDoExpr] = useState('');
  const [doTarget, setDoTarget] = useState('');
  const [doIsEvent, setDoIsEvent] = useState(false);
  const [doReport, setDoReport] = useState<InterventionReport | null>(null);
  const [rcaExpr, setRcaExpr] = useState('');
  const [rcaReport, setRcaReport] = useState<RcaReport | null>(null);

  // --- Neuro-Symbolic & NL Compiler state ---
  const [neuroQuery, setNeuroQuery] = useState('');
  const [neuroClass, setNeuroClass] = useState('');
  const [neuroHits, setNeuroHits] = useState<SemanticHit[]>([]);
  const [nlPrompt, setNlPrompt] = useState('Если Balance < 100 то добавить Alert');
  const [nlRuleName, setNlRuleName] = useState('RuleGeneratedNL');
  const [nlReport, setNlReport] = useState<NlCompileReport | null>(null);

  // --- CRDT & Live SSE state ---
  const [crdtState, setCrdtState] = useState<CrdtStateResponse | null>(null);
  const [peerId, setPeerId] = useState('browser-peer');
  const [crdtKind, setCrdtKind] = useState<CrdtOpInput['kind']>('assert_fact');
  const [crdtExpr, setCrdtExpr] = useState('');
  const [crdtObjName, setCrdtObjName] = useState('');
  const [crdtObjClass, setCrdtObjClass] = useState('');
  const [crdtSyncRes, setCrdtSyncRes] = useState<CrdtSyncReport | null>(null);
  const [sseStatus, setSseStatus] = useState<'connecting' | 'live' | 'offline'>('offline');
  const [sseLastEvent, setSseLastEvent] = useState<string | null>(null);

  // Load workspace schema + sample facts whenever KB changes.
  useEffect(() => {
    if (!kbId) return;
    let cancelled = false;
    setError(null);
    Promise.all([
      abrialApi.getWorkspace(kbId, false),
      abrialApi.listFacts(kbId, { limit: 100 }),
      abrialApi.getCrdtState(kbId).catch(() => null),
    ])
      .then(([ws, factRes, crdt]) => {
        if (cancelled) return;
        const userClasses = (ws.classes ?? []).filter((c) => !c.is_nucleo);
        const userLinks = (ws.links ?? []).filter((l) => !l.is_nucleo);
        setClasses(userClasses);
        setLinks(userLinks);
        setFacts(factRes.facts ?? []);
        if (crdt) setCrdtState(crdt);

        setRowClass((prev) =>
          prev && userClasses.some((c) => c.name === prev) ? prev : (userClasses[0]?.name ?? ''),
        );
        setColClass((prev) =>
          prev && userClasses.some((c) => c.name === prev)
            ? prev
            : (userClasses[1]?.name ?? userClasses[0]?.name ?? ''),
        );
        if (factRes.facts?.length && !selectedFactId) {
          setSelectedFactId(String(factRes.facts[0].id));
        }
        if (userLinks.length && !pnpRel) {
          setPnpRel(userLinks[0].name);
        }
        if (userClasses.length && !crdtObjClass) {
          setCrdtObjClass(userClasses[0].name);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Failed to load workspace metadata');
        }
      });
    return () => {
      cancelled = true;
    };
  }, [kbId, refreshKey]); // eslint-disable-line react-hooks/exhaustive-deps

  // Subscribe to Server-Sent Events (SSE) when browser EventSource is available.
  useEffect(() => {
    if (!kbId || typeof window === 'undefined' || typeof EventSource === 'undefined') {
      setSseStatus('offline');
      return;
    }
    setSseStatus('connecting');
    const es = new EventSource(abrialApi.eventsStreamUrl(kbId));
    const onState = (ev: MessageEvent) => {
      setSseStatus('live');
      setSseLastEvent(typeof ev.data === 'string' ? ev.data : null);
    };
    const onUpdate = (ev: MessageEvent) => {
      setSseStatus('live');
      setSseLastEvent(typeof ev.data === 'string' ? ev.data : null);
      onWorkspaceMutated();
    };
    es.addEventListener('state', onState as EventListener);
    es.addEventListener('update', onUpdate as EventListener);
    es.onerror = () => {
      setSseStatus('offline');
    };
    return () => {
      es.close();
    };
  }, [kbId, onWorkspaceMutated]);

  const loadMatrix = useCallback(async () => {
    if (!kbId || !rowClass || !colClass) return;
    setMatrixLoading(true);
    setError(null);
    try {
      const data = await abrialApi.getMatrix2d(kbId, {
        rowClass,
        colClass,
        cellLink: cellLink || undefined,
      });
      setMatrix(data);
      if (data.rows.length >= 2) {
        setCombineA((prev) => prev || String(data.rows[0].object_id));
        setCombineB((prev) => prev || String(data.rows[1].object_id));
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to project 2D card matrix');
      setMatrix(null);
    } finally {
      setMatrixLoading(false);
    }
  }, [kbId, rowClass, colClass, cellLink]);

  useEffect(() => {
    if (activeTab === 'matrix2d' && rowClass && colClass) {
      void loadMatrix();
    }
  }, [activeTab, rowClass, colClass, loadMatrix]);

  const handleCombineCards = async (e: React.FormEvent) => {
    e.preventDefault();
    const a = Number(combineA);
    const b = Number(combineB);
    if (!a || !b || !combineTarget.trim()) return;
    setError(null);
    setNotice(null);
    try {
      const res = await abrialApi.combineCards(
        kbId,
        a,
        b,
        combineTarget.trim(),
        true,
        currentRevision,
      );
      setCombineResult(res.report);
      setNotice(
        `Combined '${res.report.source_a}' + '${res.report.source_b}' -> '${res.report.target_name}' (score ${res.report.combined_score_10.toFixed(1)}/10)`,
      );
      onWorkspaceMutated();
      void loadMatrix();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Card composition failed');
    }
  };

  const handleTemporalQuery = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!tempExpr.trim()) return;
    setError(null);
    try {
      const res = await abrialApi.temporalQuery(kbId, tempExpr.trim(), Number(atTs) || 0, {
        openScan: true,
      });
      setTempQueryRes(res.result);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Temporal query failed');
    }
  };

  const handlePastNotPresent = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!pnpRel.trim()) return;
    setError(null);
    try {
      const rep = await abrialApi.pastNotPresent(
        kbId,
        pnpRel.trim(),
        Number(pnpPast) || 0,
        Number(pnpNow) || 0,
      );
      setPnpRes(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Historical diff failed');
    }
  };

  const handleSweepExpired = async () => {
    setError(null);
    setNotice(null);
    try {
      const res = await abrialApi.sweepExpired(kbId, Number(sweepTs) || 0, true, currentRevision);
      setSweepRes(res.report);
      setNotice(
        `Sweep at ts=${res.report.now_ts}: expired ${res.report.expired_fact_ids.length} fact(s), fired ${res.report.triggered_events.length} event(s).`,
      );
      if (res.report.expired_fact_ids.length > 0) {
        onWorkspaceMutated();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Sweep expired failed');
    }
  };

  const handleVerifyLtl = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ltlP.trim()) return;
    setError(null);
    const timestamps = ltlTimes
      .split(/[,\s]+/)
      .map((s) => Number(s.trim()))
      .filter((n) => Number.isFinite(n));
    try {
      const rep = await abrialApi.verifyLtl(kbId, {
        kind: ltlKind,
        p: ltlP.trim(),
        q: ltlQ.trim() || undefined,
        timestamps: timestamps.length ? timestamps : undefined,
      });
      setLtlRes(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'LTL verification failed');
    }
  };

  const handleEvaluateConfidence = async () => {
    const fid = Number(selectedFactId);
    if (!fid) return;
    setError(null);
    try {
      const rep = await abrialApi.getFactConfidence(kbId, fid);
      setConfEval(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to evaluate fact confidence');
    }
  };

  const handleSetConfidence = async (e: React.FormEvent) => {
    e.preventDefault();
    const fid = Number(selectedFactId);
    const score = Number(confScoreInput);
    if (!fid || !Number.isFinite(score)) return;
    setError(null);
    setNotice(null);
    try {
      const res = await abrialApi.setFactMeta(kbId, fid, { confidence: score }, currentRevision);
      if (res.evaluation) setConfEval(res.evaluation);
      setNotice(`Updated @CONF(${score.toFixed(2)}) on fact #${fid}`);
      onWorkspaceMutated();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to update fact metadata');
    }
  };

  const handleCausalIntervene = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!doExpr.trim() || !doTarget.trim()) return;
    setError(null);
    try {
      const rep = await abrialApi.causalIntervene(kbId, doExpr.trim(), doTarget.trim(), doIsEvent);
      setDoReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Causal intervention failed');
    }
  };

  const handleRunRca = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      const payload = rcaExpr.trim()
        ? { expr: rcaExpr.trim() }
        : selectedFactId
          ? { fact_id: Number(selectedFactId) }
          : null;
      if (!payload) return;
      const rep = await abrialApi.causalRca(kbId, payload);
      setRcaReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Root-cause analysis failed');
    }
  };

  const handleNeuroSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!neuroQuery.trim()) return;
    setError(null);
    try {
      const res = await abrialApi.neuroSearch(kbId, neuroQuery.trim(), {
        className: neuroClass || undefined,
        topK: 10,
      });
      setNeuroHits(res.hits);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Semantic search failed');
    }
  };

  const handleCompileNl = async (apply: boolean) => {
    if (!nlPrompt.trim()) return;
    setError(null);
    setNotice(null);
    try {
      const res = await abrialApi.compileNlRule(
        kbId,
        {
          prompt: nlPrompt.trim(),
          rule_name: nlRuleName.trim() || undefined,
          apply,
        },
        currentRevision,
      );
      setNlReport(res.report);
      if (res.applied) {
        setNotice(`Compiled & applied verified rule '${res.report.rule_name}'`);
        onWorkspaceMutated();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'NL->DDL compilation failed');
    }
  };

  const handleCrdtSync = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);
    const nextClock = (crdtState?.clock ?? 0) + 1;
    const op: CrdtOpInput =
      crdtKind === 'upsert_object'
        ? {
            op_id: `${peerId}#${nextClock}`,
            peer_id: peerId || 'browser-peer',
            lamport_clock: nextClock,
            kind: 'upsert_object',
            name: crdtObjName.trim(),
            class_name: crdtObjClass.trim(),
          }
        : crdtKind === 'load_ddl'
          ? {
              op_id: `${peerId}#${nextClock}`,
              peer_id: peerId || 'browser-peer',
              lamport_clock: nextClock,
              kind: 'load_ddl',
              ddl: crdtExpr.trim(),
            }
          : {
              op_id: `${peerId}#${nextClock}`,
              peer_id: peerId || 'browser-peer',
              lamport_clock: nextClock,
              kind: crdtKind,
              expr: crdtExpr.trim(),
            };

    try {
      const res = await abrialApi.crdtSync(kbId, [op], 0, true);
      setCrdtSyncRes(res.report);
      const freshState = await abrialApi.getCrdtState(kbId);
      setCrdtState(freshState);
      setNotice(
        `CRDT sync complete: applied ${res.report.applied_count}, conflicts ${res.report.conflicts.length}, server clock=${res.report.server_clock}`,
      );
      if (res.report.applied_count > 0) {
        onWorkspaceMutated();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'CRDT sync failed');
    }
  };

  return (
    <section className="panel" aria-label="Stage 9D Innovation Lab">
      <div
        style={{
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          flexWrap: 'wrap',
          gap: '0.75rem',
          marginBottom: '1rem',
        }}
      >
        <div>
          <h2 style={{ margin: 0 }}>Innovation Lab &amp; AI2DTab Workbench</h2>
          <p style={{ margin: '0.25rem 0 0', opacity: 0.8, fontSize: '0.9rem' }}>
            2D Card-Matrix · Temporal &amp; LTL · 5-Factor Confidence &amp; Causal RCA ·
            Neuro-Symbolic &amp; NL Compiler · Lamport CRDT + SSE
          </p>
        </div>
        <span
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            gap: '0.4rem',
            padding: '0.3rem 0.7rem',
            borderRadius: '999px',
            fontSize: '0.8rem',
            fontWeight: 600,
            background:
              sseStatus === 'live'
                ? 'rgba(21,128,61,0.16)'
                : sseStatus === 'connecting'
                  ? 'rgba(180,83,9,0.16)'
                  : 'rgba(100,116,139,0.18)',
            color:
              sseStatus === 'live'
                ? '#15803d'
                : sseStatus === 'connecting'
                  ? '#b45309'
                  : '#64748b',
          }}
        >
          SSE: {sseStatus.toUpperCase()}
          {crdtState ? ` · clock #${crdtState.clock}` : ''}
        </span>
      </div>

      <div
        role="tablist"
        aria-label="Innovation Lab sections"
        style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap', marginBottom: '1rem' }}
      >
        {(
          [
            ['matrix2d', 'AI2DTab 2D-Matrix'],
            ['temporal', 'Temporal & LTL'],
            ['causal', 'Confidence & Causal RCA'],
            ['neuro', 'Neuro-Symbolic & NL Compiler'],
            ['crdt', 'CRDT & Live Sync'],
          ] as [LabTab, string][]
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={activeTab === key}
            className={activeTab === key ? 'btn-primary' : 'btn-secondary'}
            onClick={() => {
              setActiveTab(key);
              setError(null);
            }}
          >
            {label}
          </button>
        ))}
      </div>

      {error && (
        <div className="error-banner" role="alert" style={{ marginBottom: '1rem' }}>
          {error}
        </div>
      )}
      {notice && (
        <div
          role="status"
          style={{
            marginBottom: '1rem',
            padding: '0.65rem 0.9rem',
            borderRadius: '8px',
            background: 'rgba(21,128,61,0.12)',
            border: '1px solid rgba(21,128,61,0.35)',
          }}
        >
          {notice}
        </div>
      )}

      {/* ==================== TAB 1: AI2DTab 2D Card-Matrix ==================== */}
      {activeTab === 'matrix2d' && (
        <div style={{ display: 'grid', gap: '1rem' }}>
          <div
            style={{
              display: 'flex',
              gap: '0.75rem',
              flexWrap: 'wrap',
              alignItems: 'flex-end',
            }}
          >
            <label>
              Row Class
              <select
                aria-label="Matrix row class"
                value={rowClass}
                onChange={(e) => setRowClass(e.target.value)}
              >
                {classes.map((c) => (
                  <option key={c.name} value={c.name}>
                    {c.name}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Column Class
              <select
                aria-label="Matrix column class"
                value={colClass}
                onChange={(e) => setColClass(e.target.value)}
              >
                {classes.map((c) => (
                  <option key={c.name} value={c.name}>
                    {c.name}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Cell Link (optional)
              <select
                aria-label="Matrix cell link"
                value={cellLink}
                onChange={(e) => setCellLink(e.target.value)}
              >
                <option value="">Auto-detect</option>
                {links.map((l) => (
                  <option key={l.name} value={l.name}>
                    {l.name}
                  </option>
                ))}
              </select>
            </label>
            <button
              type="button"
              className="btn-primary"
              disabled={matrixLoading}
              onClick={() => void loadMatrix()}
            >
              {matrixLoading ? 'Projecting...' : 'Refresh Matrix'}
            </button>
          </div>

          {matrix && (
            <>
              <div style={{ fontSize: '0.9rem', opacity: 0.85 }}>
                <strong>
                  {matrix.row_class} × {matrix.col_class}
                </strong>{' '}
                via <code>{matrix.cell_link}</code> · {matrix.total_cards} card(s) · Avg Score:{' '}
                <strong>{matrix.avg_score_10.toFixed(2)}/10</strong>
              </div>
              <div style={{ overflowX: 'auto' }}>
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>
                        {matrix.row_class} \ {matrix.col_class}
                      </th>
                      {matrix.cols.map((col) => (
                        <th key={col.object_id}>{col.label}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {matrix.rows.map((row) => (
                      <tr key={row.object_id}>
                        <td>
                          <strong>{row.label}</strong>
                        </td>
                        {matrix.cols.map((col) => {
                          const cellCards = matrix.cells[`${row.object_id}:${col.object_id}`] ?? [];
                          return (
                            <td key={col.object_id} style={{ verticalAlign: 'top' }}>
                              {cellCards.length === 0 ? (
                                <span style={{ opacity: 0.4 }}>—</span>
                              ) : (
                                cellCards.map((card) => (
                                  <div
                                    key={card.card_id}
                                    style={{
                                      border: '1px solid rgba(148,163,184,0.35)',
                                      borderRadius: '8px',
                                      padding: '0.45rem 0.6rem',
                                      marginBottom: '0.4rem',
                                      fontSize: '0.82rem',
                                    }}
                                  >
                                    <div
                                      style={{
                                        display: 'flex',
                                        justifyContent: 'space-between',
                                        gap: '0.4rem',
                                        alignItems: 'center',
                                      }}
                                    >
                                      <strong>{card.title}</strong>
                                      <span
                                        style={{
                                          background: scoreBadgeColor(card.score_10),
                                          color: '#fff',
                                          borderRadius: '6px',
                                          padding: '0.1rem 0.4rem',
                                          fontWeight: 700,
                                        }}
                                      >
                                        {card.score_10.toFixed(1)}/10
                                      </span>
                                    </div>
                                    <div style={{ opacity: 0.8, marginTop: '0.2rem' }}>
                                      {card.summary} · conf {(card.confidence * 100).toFixed(0)}%
                                    </div>
                                    {card.impacted_rules.length > 0 && (
                                      <div style={{ marginTop: '0.25rem', fontSize: '0.76rem' }}>
                                        Rules: {card.impacted_rules.join(', ')}
                                      </div>
                                    )}
                                  </div>
                                ))
                              )}
                            </td>
                          );
                        })}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              {matrix.rows.length >= 2 && (
                <form
                  onSubmit={handleCombineCards}
                  style={{
                    display: 'flex',
                    gap: '0.75rem',
                    flexWrap: 'wrap',
                    alignItems: 'flex-end',
                    padding: '0.85rem',
                    borderRadius: '8px',
                    border: '1px solid rgba(148,163,184,0.3)',
                  }}
                >
                  <label>
                    Source Card A
                    <select value={combineA} onChange={(e) => setCombineA(e.target.value)}>
                      {matrix.rows.map((r) => (
                        <option key={r.object_id} value={String(r.object_id)}>
                          {r.label} (#{r.object_id})
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Source Card B
                    <select value={combineB} onChange={(e) => setCombineB(e.target.value)}>
                      {matrix.rows.map((r) => (
                        <option key={r.object_id} value={String(r.object_id)}>
                          {r.label} (#{r.object_id})
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Combined Name
                    <input
                      type="text"
                      value={combineTarget}
                      onChange={(e) => setCombineTarget(e.target.value)}
                    />
                  </label>
                  <button type="submit" className="btn-primary">
                    Combine Cards
                  </button>
                </form>
              )}

              {combineResult && (
                <div style={{ fontSize: '0.85rem' }}>
                  <strong>Combined Card:</strong> {combineResult.target_name} (score{' '}
                  {combineResult.combined_score_10.toFixed(2)}/10, confidence{' '}
                  {(combineResult.combined_confidence * 100).toFixed(0)}%, written{' '}
                  {combineResult.facts_written} fact(s))
                  {combineResult.resolved_conflicts.length > 0 && (
                    <ul>
                      {combineResult.resolved_conflicts.map((c, idx) => (
                        <li key={idx}>{c}</li>
                      ))}
                    </ul>
                  )}
                </div>
              )}
            </>
          )}
        </div>
      )}

      {/* ==================== TAB 2: Temporal & LTL ==================== */}
      {activeTab === 'temporal' && (
        <div style={{ display: 'grid', gap: '1.25rem' }}>
          <form
            onSubmit={handleTemporalQuery}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label style={{ flex: 2, minWidth: '220px' }}>
              Point-in-Time Query Atom
              <input
                aria-label="Temporal query atom"
                type="text"
                value={tempExpr}
                onChange={(e) => setTempExpr(e.target.value)}
                placeholder="e.g. State(Alpha, S)"
              />
            </label>
            <label>
              Timestamp (at_ts)
              <input
                aria-label="Temporal query timestamp"
                type="number"
                value={atTs}
                onChange={(e) => setAtTs(e.target.value)}
              />
            </label>
            <button type="submit" className="btn-primary">
              Query at Time
            </button>
          </form>

          {tempQueryRes && (
            <div>
              <strong>
                {tempQueryRes.relation} ({tempQueryRes.rows.length} row(s))
              </strong>
              <pre style={{ marginTop: '0.4rem', fontSize: '0.82rem' }}>
                {JSON.stringify(
                  tempQueryRes.rows.map((r) => r.bindings),
                  null,
                  2,
                )}
              </pre>
            </div>
          )}

          <form
            onSubmit={handlePastNotPresent}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label>
              Relation (past_not_present)
              <input
                type="text"
                value={pnpRel}
                onChange={(e) => setPnpRel(e.target.value)}
                placeholder="State"
              />
            </label>
            <label>
              Past ts
              <input type="number" value={pnpPast} onChange={(e) => setPnpPast(e.target.value)} />
            </label>
            <label>
              Now ts
              <input type="number" value={pnpNow} onChange={(e) => setPnpNow(e.target.value)} />
            </label>
            <button type="submit" className="btn-secondary">
              Diff Past vs Present
            </button>
            <label>
              Sweep ts
              <input type="number" value={sweepTs} onChange={(e) => setSweepTs(e.target.value)} />
            </label>
            <button type="button" className="btn-secondary" onClick={() => void handleSweepExpired()}>
              Sweep Expired TTL
            </button>
          </form>

          {pnpRes && (
            <div style={{ fontSize: '0.88rem' }}>
              <strong>Disappeared from {pnpRes.relation}:</strong>{' '}
              {pnpRes.disappeared_facts.length
                ? pnpRes.disappeared_facts.join(', ')
                : 'None'}
            </div>
          )}
          {sweepRes && (
            <div style={{ fontSize: '0.88rem' }}>
              <strong>Swept {sweepRes.expired_fact_ids.length} fact(s):</strong>{' '}
              {sweepRes.expired_facts.join(', ') || 'None'}
              {sweepRes.triggered_events.length > 0 && (
                <div>Triggered events: {sweepRes.triggered_events.join(', ')}</div>
              )}
            </div>
          )}

          <form
            onSubmit={handleVerifyLtl}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label>
              LTL Formula
              <select
                aria-label="LTL operator"
                value={ltlKind}
                onChange={(e) => setLtlKind(e.target.value as LtlKind)}
              >
                <option value="ALWAYS">ALWAYS (G p)</option>
                <option value="EVENTUALLY">EVENTUALLY (F p)</option>
                <option value="NEVER">NEVER (G !p)</option>
                <option value="UNTIL">UNTIL (p U q)</option>
                <option value="IMPLIES_EVENTUALLY">IMPLIES_EVENTUALLY (G (p -&gt; F q))</option>
              </select>
            </label>
            <label style={{ flex: 1, minWidth: '180px' }}>
              Predicate P
              <input
                aria-label="LTL predicate P"
                type="text"
                value={ltlP}
                onChange={(e) => setLtlP(e.target.value)}
                placeholder="State(Alpha, Active)"
              />
            </label>
            {(ltlKind === 'UNTIL' || ltlKind === 'IMPLIES_EVENTUALLY') && (
              <label style={{ flex: 1, minWidth: '180px' }}>
                Predicate Q
                <input
                  aria-label="LTL predicate Q"
                  type="text"
                  value={ltlQ}
                  onChange={(e) => setLtlQ(e.target.value)}
                  placeholder="State(Alpha, Archived)"
                />
              </label>
            )}
            <label>
              Timestamps
              <input
                type="text"
                value={ltlTimes}
                onChange={(e) => setLtlTimes(e.target.value)}
              />
            </label>
            <button type="submit" className="btn-primary">
              Verify LTL
            </button>
          </form>

          {ltlRes && (
            <div
              style={{
                padding: '0.75rem',
                borderRadius: '8px',
                border: '1px solid rgba(148,163,184,0.35)',
              }}
            >
              <strong>
                {ltlRes.kind}: {ltlRes.satisfied ? 'SATISFIED' : 'VIOLATED'}
              </strong>{' '}
              — {ltlRes.detail}
              <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap', marginTop: '0.5rem' }}>
                {ltlRes.trace.map((st) => (
                  <span
                    key={st.timestamp}
                    style={{
                      padding: '0.2rem 0.5rem',
                      borderRadius: '6px',
                      fontSize: '0.78rem',
                      background: st.p_holds ? 'rgba(21,128,61,0.18)' : 'rgba(148,163,184,0.18)',
                    }}
                  >
                    t={st.timestamp}: P={st.p_holds ? '✓' : '✗'}
                    {st.q_holds !== null ? `, Q=${st.q_holds ? '✓' : '✗'}` : ''}
                  </span>
                ))}
              </div>
            </div>
          )}
        </div>
      )}

      {/* ==================== TAB 3: Confidence & Causal RCA ==================== */}
      {activeTab === 'causal' && (
        <div style={{ display: 'grid', gap: '1.25rem' }}>
          <form
            onSubmit={handleSetConfidence}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label style={{ flex: 2, minWidth: '220px' }}>
              Fact for 5-Factor Confidence
              <select
                aria-label="Select fact for confidence"
                value={selectedFactId}
                onChange={(e) => setSelectedFactId(e.target.value)}
              >
                {facts.map((f) => (
                  <option key={f.id} value={String(f.id)}>
                    #{f.id} {f.relation}({f.args.map((a) => a.display).join(', ')})
                  </option>
                ))}
              </select>
            </label>
            <label>
              @CONF Score (0..1)
              <input
                type="number"
                step="0.05"
                min="0"
                max="1"
                value={confScoreInput}
                onChange={(e) => setConfScoreInput(e.target.value)}
              />
            </label>
            <button type="button" className="btn-secondary" onClick={() => void handleEvaluateConfidence()}>
              Evaluate 5-Factor
            </button>
            <button type="submit" className="btn-primary">
              Set @CONF
            </button>
          </form>

          {confEval && (
            <div
              style={{
                padding: '0.8rem',
                borderRadius: '8px',
                border: '1px solid rgba(148,163,184,0.35)',
              }}
            >
              <div style={{ display: 'flex', gap: '0.75rem', alignItems: 'center', flexWrap: 'wrap' }}>
                <strong>{confEval.fact}</strong>
                <span
                  style={{
                    background: decisionBadgeColor(confEval.decision),
                    color: '#fff',
                    padding: '0.15rem 0.55rem',
                    borderRadius: '6px',
                    fontSize: '0.8rem',
                    fontWeight: 700,
                  }}
                >
                  {confEval.decision}
                </span>
                <span>
                  Score: <strong>{(confEval.score * 100).toFixed(1)}%</strong> (95% CI:{' '}
                  {(confEval.ci_low * 100).toFixed(0)}%–{(confEval.ci_high * 100).toFixed(0)}%)
                </span>
              </div>
              <div style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', marginTop: '0.5rem', fontSize: '0.82rem' }}>
                <span>Quality: {(confEval.factors.data_quality * 100).toFixed(0)}%</span>
                <span>Rule Validity: {(confEval.factors.rule_validity * 100).toFixed(0)}%</span>
                <span>Model Agreement: {(confEval.factors.model_agreement * 100).toFixed(0)}%</span>
                <span>Freshness: {(confEval.factors.data_freshness * 100).toFixed(0)}%</span>
                <span>Coverage: {(confEval.factors.semantic_coverage * 100).toFixed(0)}%</span>
              </div>
            </div>
          )}

          <form
            onSubmit={handleCausalIntervene}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label style={{ flex: 1, minWidth: '200px' }}>
              do(Intervention) Fact / Event
              <input
                aria-label="Causal intervention expression"
                type="text"
                value={doExpr}
                onChange={(e) => setDoExpr(e.target.value)}
                placeholder="e.g. Transfer(Alice, Bob, 80)"
              />
            </label>
            <label style={{ flex: 1, minWidth: '200px' }}>
              Target Effect Query
              <input
                aria-label="Causal target query"
                type="text"
                value={doTarget}
                onChange={(e) => setDoTarget(e.target.value)}
                placeholder="e.g. Balance(Alice, V)"
              />
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: '0.35rem' }}>
              <input
                type="checkbox"
                checked={doIsEvent}
                onChange={(e) => setDoIsEvent(e.target.checked)}
              />
              Transient Event
            </label>
            <button type="submit" className="btn-primary">
              Simulate do(X)
            </button>
          </form>

          {doReport && (
            <div style={{ fontSize: '0.88rem' }}>
              <strong>{doReport.committed ? 'COMMITTED' : 'ROLLED BACK'}</strong> · Causal Effect:{' '}
              <strong>{doReport.causal_effect_detected ? 'YES' : 'NO'}</strong> ({doReport.rule_steps}{' '}
              rule steps)
              {doReport.rollback_reason && <div>Rollback: {doReport.rollback_reason}</div>}
              <div>Added: {doReport.added_rows.join(', ') || 'none'}</div>
              <div>Removed: {doReport.removed_rows.join(', ') || 'none'}</div>
            </div>
          )}

          <form
            onSubmit={handleRunRca}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label style={{ flex: 2, minWidth: '220px' }}>
              Automated Root-Cause Analysis (Target Fact or Relation)
              <input
                aria-label="RCA target expression"
                type="text"
                value={rcaExpr}
                onChange={(e) => setRcaExpr(e.target.value)}
                placeholder="Leave blank to analyze selected fact above, or enter e.g. Alert"
              />
            </label>
            <button type="submit" className="btn-primary">
              Run Root-Cause Analysis
            </button>
          </form>

          {rcaReport && (
            <div>
              <strong>RCA Target:</strong> {rcaReport.target}
              {rcaReport.derived_by_rule && ` (derived by ${rcaReport.derived_by_rule})`}
              <ul style={{ marginTop: '0.4rem' }}>
                {rcaReport.candidates.map((c, idx) => (
                  <li key={idx}>
                    <strong>{c.entity_or_fact}</strong> [{c.kind}] — score{' '}
                    {(c.attribution_score * 100).toFixed(0)}%, conf {(c.confidence * 100).toFixed(0)}%:{' '}
                    {c.detail}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}

      {/* ==================== TAB 4: Neuro-Symbolic & NL Compiler ==================== */}
      {activeTab === 'neuro' && (
        <div style={{ display: 'grid', gap: '1.25rem' }}>
          <form
            onSubmit={handleNeuroSearch}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label style={{ flex: 2, minWidth: '220px' }}>
              Hybrid Semantic Query (EMBED / COSINE)
              <input
                aria-label="Semantic search text"
                type="text"
                value={neuroQuery}
                onChange={(e) => setNeuroQuery(e.target.value)}
                placeholder="e.g. semantic graph reasoning engine"
              />
            </label>
            <label>
              Class Filter
              <select value={neuroClass} onChange={(e) => setNeuroClass(e.target.value)}>
                <option value="">All classes</option>
                {classes.map((c) => (
                  <option key={c.name} value={c.name}>
                    {c.name}
                  </option>
                ))}
              </select>
            </label>
            <button type="submit" className="btn-primary">
              Semantic Search
            </button>
          </form>

          {neuroHits.length > 0 && (
            <table className="data-table">
              <thead>
                <tr>
                  <th>Object</th>
                  <th>Class</th>
                  <th>Cosine Sim</th>
                  <th>Model</th>
                  <th>Context</th>
                </tr>
              </thead>
              <tbody>
                {neuroHits.map((h) => (
                  <tr key={h.object_id}>
                    <td>
                      <strong>{h.name}</strong>
                    </td>
                    <td>{h.class_name}</td>
                    <td>{h.similarity.toFixed(3)}</td>
                    <td>{h.model}</td>
                    <td>{h.snippet}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}

          <div
            style={{
              padding: '0.9rem',
              borderRadius: '8px',
              border: '1px solid rgba(148,163,184,0.35)',
              display: 'grid',
              gap: '0.75rem',
            }}
          >
            <h3 style={{ margin: 0 }}>Offline Schema-Aware NL → DDL Rule Compiler (4-Step Gate)</h3>
            <div style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap' }}>
              <label style={{ flex: 3, minWidth: '240px' }}>
                Natural Language Rule (RU / EN)
                <input
                  aria-label="Natural language rule prompt"
                  type="text"
                  value={nlPrompt}
                  onChange={(e) => setNlPrompt(e.target.value)}
                />
              </label>
              <label style={{ flex: 1, minWidth: '160px' }}>
                Rule Name
                <input
                  type="text"
                  value={nlRuleName}
                  onChange={(e) => setNlRuleName(e.target.value)}
                />
              </label>
            </div>
            <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap' }}>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => void handleCompileNl(false)}
              >
                Compile &amp; Verify (Dry Run)
              </button>
              <button
                type="button"
                className="btn-primary"
                onClick={() => void handleCompileNl(true)}
              >
                Compile &amp; Apply Verified Rule
              </button>
            </div>

            {nlReport && (
              <div>
                <div style={{ display: 'flex', gap: '0.6rem', flexWrap: 'wrap', fontSize: '0.84rem' }}>
                  <span>Syntax: {nlReport.syntax_ok ? '✓' : '✗'}</span>
                  <span>Schema: {nlReport.schema_ok ? '✓' : '✗'}</span>
                  <span>Stratified: {nlReport.stratified ? '✓' : '✗'}</span>
                  <span>Conflicts: {nlReport.conflicts_count}</span>
                  <strong>
                    Gate: {nlReport.all_verified ? 'ALL VERIFIED' : 'BLOCKED'}
                  </strong>
                </div>
                <pre style={{ marginTop: '0.5rem', fontSize: '0.84rem' }}>
                  {nlReport.generated_ddl}
                </pre>
              </div>
            )}
          </div>
        </div>
      )}

      {/* ==================== TAB 5: CRDT & Live Sync ==================== */}
      {activeTab === 'crdt' && (
        <div style={{ display: 'grid', gap: '1rem' }}>
          <div style={{ fontSize: '0.9rem' }}>
            <strong>Replica:</strong> <code>{crdtState?.peer_id ?? `server-${kbId}`}</code> ·{' '}
            <strong>Lamport Clock:</strong> {crdtState?.clock ?? 0} ·{' '}
            <strong>Recorded Ops:</strong> {crdtState?.ops.length ?? 0}
            {sseLastEvent && (
              <div style={{ fontSize: '0.8rem', opacity: 0.75, marginTop: '0.25rem' }}>
                Last SSE frame: <code>{sseLastEvent}</code>
              </div>
            )}
          </div>

          <form
            onSubmit={handleCrdtSync}
            style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label>
              Peer ID
              <input type="text" value={peerId} onChange={(e) => setPeerId(e.target.value)} />
            </label>
            <label>
              Op Kind
              <select
                value={crdtKind}
                onChange={(e) => setCrdtKind(e.target.value as CrdtOpInput['kind'])}
              >
                <option value="assert_fact">assert_fact</option>
                <option value="retract_fact">retract_fact</option>
                <option value="upsert_object">upsert_object</option>
                <option value="load_ddl">load_ddl</option>
              </select>
            </label>
            {crdtKind === 'upsert_object' ? (
              <>
                <label>
                  Object Name
                  <input
                    type="text"
                    value={crdtObjName}
                    onChange={(e) => setCrdtObjName(e.target.value)}
                    placeholder="NewEntity"
                  />
                </label>
                <label>
                  Class
                  <input
                    type="text"
                    value={crdtObjClass}
                    onChange={(e) => setCrdtObjClass(e.target.value)}
                  />
                </label>
              </>
            ) : (
              <label style={{ flex: 2, minWidth: '220px' }}>
                Expression / DDL
                <input
                  aria-label="CRDT expression"
                  type="text"
                  value={crdtExpr}
                  onChange={(e) => setCrdtExpr(e.target.value)}
                  placeholder="e.g. Balance(Alice, 120)"
                />
              </label>
            )}
            <button type="submit" className="btn-primary">
              Sync CRDT Op
            </button>
          </form>

          {crdtSyncRes && (
            <div style={{ fontSize: '0.86rem' }}>
              <strong>Sync Result:</strong> applied {crdtSyncRes.applied_count}, skipped duplicates{' '}
              {crdtSyncRes.skipped_duplicates}, conflicts {crdtSyncRes.conflicts.length}
              {crdtSyncRes.conflicts.length > 0 && (
                <ul>
                  {crdtSyncRes.conflicts.map((c) => (
                    <li key={c.op_id}>
                      <strong>{c.op_id}</strong> ({c.peer_id}@{c.lamport_clock}): {c.reason}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          {crdtState && crdtState.ops.length > 0 && (
            <table className="data-table">
              <thead>
                <tr>
                  <th>Clock</th>
                  <th>Op ID</th>
                  <th>Peer</th>
                  <th>Kind</th>
                  <th>Payload</th>
                </tr>
              </thead>
              <tbody>
                {crdtState.ops.map((op) => (
                  <tr key={op.op_id}>
                    <td>{op.lamport_clock}</td>
                    <td>
                      <code>{op.op_id}</code>
                    </td>
                    <td>{op.peer_id}</td>
                    <td>{op.kind}</td>
                    <td>
                      <code>{op.expr ?? op.ddl ?? `${op.name}:${op.class_name}`}</code>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}
    </section>
  );
};

export default InnovationLab;
