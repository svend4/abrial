import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ApiError,
  FactRecord,
  LinkDef,
  TxReport,
  TxTraceEvent,
  WhyFactResponse,
  WhyNotReport,
} from '../api/client';
import RuleDebugger from './RuleDebugger';

interface FactListProps {
  kbId: string;
  preset: string;
  currentRevision?: number;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

interface QuickAction {
  label: string;
  expr: string;
  isEvent: boolean;
}

const PRESET_QUICK_ACTIONS: Record<string, QuickAction[]> = {
  calendar: [
    { label: 'Cascade shift: Beg(W1, 10)', expr: 'Beg(W1, 10)', isEvent: false },
    { label: 'Backtrack: End(W3, 12)', expr: 'End(W3, 12)', isEvent: false },
    { label: 'Trigger Rollback: Beg(W1, 0)', expr: 'Beg(W1, 0)', isEvent: false },
  ],
  banking: [
    { label: 'Event: Transfer(Alice, Bob, 30)', expr: 'Transfer(Alice, Bob, 30)', isEvent: true },
    {
      label: 'Overdraft Rollback: Transfer(Alice, Bob, 999)',
      expr: 'Transfer(Alice, Bob, 999)',
      isEvent: true,
    },
  ],
  family: [
    { label: 'Assert: Пол(Папа, Муж)', expr: 'Пол(Папа, Муж)', isEvent: false },
    { label: 'Assert: Родитель(Ольга, Папа)', expr: 'Родитель(Ольга, Папа)', isEvent: false },
  ],
};

interface TxOutcome {
  kind: 'committed' | 'rollback' | 'error';
  expr: string;
  isEvent: boolean;
  message: string;
  tx?: TxReport;
  trace: string[];
  events: TxTraceEvent[];
}

const PAGE_SIZE = 50;

const FactList: React.FC<FactListProps> = ({
  kbId,
  preset,
  currentRevision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const [facts, setFacts] = useState<FactRecord[]>([]);
  const [total, setTotal] = useState(0);
  const [offset, setOffset] = useState(0);
  const [relationFilter, setRelationFilter] = useState('');
  const [includeNucleo, setIncludeNucleo] = useState(false);
  const [links, setLinks] = useState<LinkDef[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [listError, setListError] = useState<string | null>(null);

  const [exprInput, setExprInput] = useState('');
  const [isEventMode, setIsEventMode] = useState(preset === 'banking');
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [txOutcome, setTxOutcome] = useState<TxOutcome | null>(null);
  const [whyNot, setWhyNot] = useState<WhyNotReport | null>(null);
  const [whyNotLoading, setWhyNotLoading] = useState(false);
  const [factWhyMap, setFactWhyMap] = useState<Record<number, WhyFactResponse>>({});
  const [factWhyLoadingId, setFactWhyLoadingId] = useState<number | null>(null);

  const quickActions = PRESET_QUICK_ACTIONS[preset] ?? [];

  useEffect(() => {
    setOffset(0);
    setRelationFilter('');
    setTxOutcome(null);
    setWhyNot(null);
    setFactWhyMap({});
    setIsEventMode(preset === 'banking');
    setExprInput(PRESET_QUICK_ACTIONS[preset]?.[0]?.expr ?? '');
  }, [kbId, preset]);

  const fetchFactsAndLinks = useCallback(async () => {
    if (!kbId) return;
    setIsLoading(true);
    setListError(null);
    try {
      const [factResp, wsDetail] = await Promise.all([
        abrialApi.listFacts(kbId, {
          relation: relationFilter || undefined,
          includeNucleo,
          limit: PAGE_SIZE,
          offset,
        }),
        abrialApi.getWorkspace(kbId, includeNucleo),
      ]);
      setFacts(factResp.facts);
      setTotal(factResp.total);
      setLinks(wsDetail.links);
    } catch (err) {
      setListError(err instanceof Error ? err.message : 'Failed to load facts');
    } finally {
      setIsLoading(false);
    }
  }, [kbId, relationFilter, includeNucleo, offset]);

  useEffect(() => {
    void fetchFactsAndLinks();
  }, [fetchFactsAndLinks, refreshKey]);

  const executeAssertion = async (expr: string, asEvent: boolean) => {
    const trimmed = expr.trim();
    if (!trimmed || !kbId) return;
    setIsSubmitting(true);
    setTxOutcome(null);
    setWhyNot(null);
    try {
      const res = asEvent
        ? await abrialApi.assertEvent(kbId, trimmed, currentRevision)
        : await abrialApi.assertFact(kbId, trimmed, currentRevision);
      setTxOutcome({
        kind: 'committed',
        expr: trimmed,
        isEvent: asEvent,
        message: asEvent
          ? `Transient event processed and committed in ${res.tx.steps} step(s).`
          : `Fact committed (root_fact #${res.tx.root_fact ?? '—'}) in ${res.tx.steps} step(s).`,
        tx: res.tx,
        trace: res.tx.trace,
        events: res.tx.events ?? [],
      });
      onWorkspaceMutated();
      await fetchFactsAndLinks();
    } catch (err) {
      if (err instanceof ApiError && err.code === 'TRANSACTION_ROLLBACK') {
        setTxOutcome({
          kind: 'rollback',
          expr: trimmed,
          isEvent: asEvent,
          message: err.message,
          trace: err.trace,
          events: err.events,
        });
      } else if (err instanceof ApiError) {
        setTxOutcome({
          kind: 'error',
          expr: trimmed,
          isEvent: asEvent,
          message: `${err.code}: ${err.message}`,
          trace: err.trace,
          events: err.events,
        });
      } else {
        setTxOutcome({
          kind: 'error',
          expr: trimmed,
          isEvent: asEvent,
          message: err instanceof Error ? err.message : 'Transaction failed',
          trace: [],
          events: [],
        });
      }
    } finally {
      setIsSubmitting(false);
    }
  };

  const handleAnalyzeWhyNot = async (expr: string, isEvent: boolean) => {
    if (!kbId) return;
    setWhyNotLoading(true);
    try {
      const rep = await abrialApi.explainWhyNot(kbId, expr, isEvent);
      setWhyNot(rep);
    } catch (err) {
      setListError(err instanceof Error ? err.message : 'Why-Not analysis failed');
    } finally {
      setWhyNotLoading(false);
    }
  };

  const handleWhyFact = async (factId: number) => {
    if (!kbId) return;
    if (factWhyMap[factId]) {
      setFactWhyMap((prev) => {
        const next = { ...prev };
        delete next[factId];
        return next;
      });
      return;
    }
    setFactWhyLoadingId(factId);
    try {
      const res = await abrialApi.whyFact(kbId, factId);
      setFactWhyMap((prev) => ({ ...prev, [factId]: res }));
    } catch (err) {
      setListError(err instanceof Error ? err.message : 'Failed to load fact provenance');
    } finally {
      setFactWhyLoadingId(null);
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    void executeAssertion(exprInput, isEventMode);
  };

  const handleDeleteFact = async (factId: number) => {
    if (!kbId) return;
    setListError(null);
    try {
      await abrialApi.deleteFact(kbId, factId, currentRevision);
      onWorkspaceMutated();
      await fetchFactsAndLinks();
    } catch (err) {
      setListError(err instanceof Error ? err.message : 'Delete failed');
    }
  };

  if (!kbId) {
    return <div className="empty-state">Select a workspace to manage facts and transactions.</div>;
  }

  return (
    <div className="fact-list-page">
      <section className="card">
        <div className="panel-header">
          <div>
            <h2>Transactional Fact &amp; Event Console</h2>
            <p className="subtitle">
              Assert materialized n-ary facts or fire transient events. Active production rules run
              atomically with full backtracking, step-by-step debugging, and undo-log rollback.
            </p>
          </div>
        </div>

        {quickActions.length > 0 && (
          <div className="preset-pills" aria-label="Transactional quick actions">
            <span className="pill-label">Try scenario:</span>
            {quickActions.map((act) => (
              <button
                key={act.label}
                type="button"
                className="btn-ghost"
                onClick={() => {
                  setExprInput(act.expr);
                  setIsEventMode(act.isEvent);
                  void executeAssertion(act.expr, act.isEvent);
                }}
              >
                {act.label}
              </button>
            ))}
          </div>
        )}

        <form onSubmit={handleSubmit} className="tx-form">
          <div className="mode-toggle" role="group" aria-label="Assertion mode">
            <button
              type="button"
              className={!isEventMode ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setIsEventMode(false)}
            >
              Materialized Fact
            </button>
            <button
              type="button"
              className={isEventMode ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setIsEventMode(true)}
            >
              Transient Event
            </button>
          </div>

          <div className="search-form">
            <input
              type="text"
              aria-label="Fact or event expression"
              value={exprInput}
              onChange={(e) => setExprInput(e.target.value)}
              placeholder={
                isEventMode
                  ? 'e.g. Transfer(Alice, Bob, 30)'
                  : 'e.g. Beg(W1, 10) or Пол(Папа, Муж)'
              }
              className="search-input"
            />
            <button type="submit" disabled={isSubmitting || !exprInput.trim()}>
              {isSubmitting
                ? 'Running Tx...'
                : isEventMode
                  ? 'Fire Event'
                  : 'Assert Fact'}
            </button>
          </div>
        </form>

        {txOutcome && (
          <div
            className={
              txOutcome.kind === 'committed'
                ? 'tx-card tx-committed'
                : txOutcome.kind === 'rollback'
                  ? 'tx-card tx-rollback'
                  : 'tx-card tx-error'
            }
            role={txOutcome.kind === 'committed' ? 'status' : 'alert'}
          >
            <div className="tx-card-header">
              <strong>
                {txOutcome.kind === 'committed'
                  ? 'COMMITTED'
                  : txOutcome.kind === 'rollback'
                    ? 'TRANSACTION ROLLBACK (409)'
                    : 'REJECTED'}
              </strong>
              <code>{txOutcome.expr}</code>
            </div>
            <p>{txOutcome.message}</p>
            {txOutcome.kind === 'rollback' && (
              <div className="pill-actions" style={{ marginBottom: 8 }}>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={whyNotLoading}
                  onClick={() => void handleAnalyzeWhyNot(txOutcome.expr, txOutcome.isEvent)}
                >
                  {whyNotLoading ? 'Analyzing Why-Not...' : 'Analyze Why-Not (What-If)'}
                </button>
              </div>
            )}
            {whyNot && txOutcome.kind === 'rollback' && (
              <div className="provenance-panel" aria-label="Counterfactual Why-Not analysis">
                <strong>Counterfactual What-If Suggestions</strong>
                {whyNot.failed_rule && (
                  <p className="hint-inline">
                    Failed rule: <code>{whyNot.failed_rule}</code>
                    {whyNot.failed_contract ? ` · ${whyNot.failed_contract}` : ''}
                  </p>
                )}
                <ul className="compact-list">
                  {whyNot.suggestions.map((sug, i) => (
                    <li key={i} className="schema-list-row">
                      <span>
                        <span className={sug.verified ? 'tag user-tag' : 'tag'}>
                          {sug.verified ? 'Verified Fix' : 'Hint'}
                        </span>{' '}
                        <strong>{sug.target}:</strong> {sug.description}
                      </span>
                      {sug.candidate_expr && (
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={() => {
                            setExprInput(sug.candidate_expr ?? '');
                            setIsEventMode(
                              sug.candidate_expr?.startsWith(
                                `${txOutcome.expr.split('(')[0]}(`,
                              )
                                ? txOutcome.isEvent
                                : false,
                            );
                          }}
                        >
                          Use <code>{sug.candidate_expr}</code>
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <RuleDebugger events={txOutcome.events} rawTrace={txOutcome.trace} />
          </div>
        )}
      </section>

      <section className="card">
        <div className="section-toolbar">
          <div>
            <h3>Materialized Facts</h3>
            <p className="hint-inline">
              Showing {facts.length} of {total} facts
            </p>
          </div>
          <div className="filter-bar">
            <label className="select-label">
              Relation:
              <select
                aria-label="Filter facts by relation"
                value={relationFilter}
                onChange={(e) => {
                  setOffset(0);
                  setRelationFilter(e.target.value);
                }}
              >
                <option value="">All relations</option>
                {links.map((l) => (
                  <option key={l.id} value={l.name}>
                    {l.name} ({l.arity}-ary)
                  </option>
                ))}
              </select>
            </label>
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={includeNucleo}
                onChange={(e) => {
                  setOffset(0);
                  setIncludeNucleo(e.target.checked);
                }}
              />
              Include Nucleo / reflexive facts
            </label>
          </div>
        </div>

        {listError && <div className="error inline-alert">{listError}</div>}

        {isLoading ? (
          <div className="loading">Loading facts...</div>
        ) : facts.length === 0 ? (
          <div className="empty-state">No materialized facts match the current filter.</div>
        ) : (
          <>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>ID</th>
                    <th>Relation</th>
                    <th>Arity</th>
                    <th>Aspect Arguments</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {facts.map((fact) => {
                    const whyInfo = factWhyMap[fact.id];
                    return (
                      <React.Fragment key={fact.id}>
                        <tr>
                          <td>#{fact.id}</td>
                          <td>
                            <code>{fact.relation}</code>
                          </td>
                          <td>{fact.arity}-ary</td>
                          <td>
                            <div className="aspect-pill-list">
                              {fact.args.map((arg, idx) => (
                                <span key={`${fact.id}-${idx}`} className="aspect-pill">
                                  <strong>{arg.aspect}:</strong> <code>{arg.display}</code>{' '}
                                  <span className="muted">({arg.class_name})</span>
                                </span>
                              ))}
                            </div>
                          </td>
                          <td>
                            <div className="pill-actions">
                              <button
                                type="button"
                                className="btn-ghost"
                                disabled={factWhyLoadingId === fact.id}
                                onClick={() => void handleWhyFact(fact.id)}
                              >
                                {factWhyLoadingId === fact.id
                                  ? '...'
                                  : whyInfo
                                    ? 'Hide Why'
                                    : 'Why?'}
                              </button>
                              <button
                                type="button"
                                className="btn-danger-sm"
                                disabled={fact.is_nucleo}
                                title={
                                  fact.is_nucleo
                                    ? 'Nucleo facts are immutable'
                                    : `Retract fact #${fact.id}`
                                }
                                onClick={() => void handleDeleteFact(fact.id)}
                              >
                                Retract
                              </button>
                            </div>
                          </td>
                        </tr>
                        {whyInfo && (
                          <tr className="trace-row">
                            <td colSpan={5}>
                              <div className="provenance-panel">
                                <strong>
                                  Fact #{fact.id} Provenance:{' '}
                                  <span className="tag">
                                    {whyInfo.origin === 'rule_tx' ? 'Rule Transaction' : 'Direct Fact'}
                                  </span>
                                </strong>
                                {whyInfo.provenance ? (
                                  <div style={{ marginTop: 6 }}>
                                    <div className="badge-row">
                                      <span className="pill">
                                        Trigger: <code>{whyInfo.provenance.root_trigger}</code>
                                      </span>
                                      {whyInfo.provenance.derived_by_rule && (
                                        <span className="pill">
                                          Derived by:{' '}
                                          <code>{whyInfo.provenance.derived_by_rule}</code>
                                        </span>
                                      )}
                                      <span className="pill">
                                        SHA-256:{' '}
                                        <code>{whyInfo.provenance.tx_hash.slice(0, 12)}…</code>
                                      </span>
                                    </div>
                                    {whyInfo.provenance.rejected_alternatives.length > 0 && (
                                      <p className="hint-inline">
                                        Rejected branches:{' '}
                                        {whyInfo.provenance.rejected_alternatives.join(' | ')}
                                      </p>
                                    )}
                                  </div>
                                ) : (
                                  <p className="hint-inline">
                                    Loaded directly via DDL or manual assertion (no rule derivation
                                    provenance recorded).
                                  </p>
                                )}
                              </div>
                            </td>
                          </tr>
                        )}
                      </React.Fragment>
                    );
                  })}
                </tbody>
              </table>
            </div>

            <div className="pagination">
              <button
                type="button"
                className="btn-secondary"
                disabled={offset === 0}
                onClick={() => setOffset((prev) => Math.max(0, prev - PAGE_SIZE))}
              >
                Previous
              </button>
              <span className="muted">
                {offset + 1}–{Math.min(offset + facts.length, total)} of {total}
              </span>
              <button
                type="button"
                className="btn-secondary"
                disabled={offset + PAGE_SIZE >= total}
                onClick={() => setOffset((prev) => prev + PAGE_SIZE)}
              >
                Next
              </button>
            </div>
          </>
        )}
      </section>
    </div>
  );
};

export default FactList;
