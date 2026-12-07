import React, { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  abrialApi,
  ApiError,
  DerivationNode,
  QueryPlan,
  QueryResult,
} from '../api/client';
import {
  extractHighlightFromDerivation,
  extractHighlightFromResult,
} from '../utils/provenance';

interface SemanticSearchProps {
  kbId: string;
  preset: string;
}

const PRESET_QUERIES: Record<string, string[]> = {
  family: [
    'Брат(Анна, B)',
    'Брат(X, Пётр)',
    'Брат(Иван, Пётр)',
    'Брат(Анна, Ольга)',
    'Родитель(Child, Папа)',
  ],
  calendar: ['End(W, E)', 'Beg(W, B)', 'Len(W, L)', 'After(W1, Next)'],
  banking: ['Balance(Acc, Amount)'],
  roget: ['ISA(Sub, List)', 'CATEG(Cls, Cat)'],
};

interface ProvenanceTreeProps {
  node: DerivationNode;
  depth?: number;
}

const ProvenanceTree: React.FC<ProvenanceTreeProps> = ({ node, depth = 0 }) => {
  const [expanded, setExpanded] = useState(true);
  const bindingEntries = Object.entries(node.bindings);
  const hasChildren = node.children.length > 0;

  return (
    <div className="prov-node" style={{ marginLeft: depth > 0 ? 18 : 0 }}>
      <div className="prov-node-row">
        {hasChildren ? (
          <button
            type="button"
            className="prov-toggle"
            onClick={() => setExpanded((prev) => !prev)}
            aria-label={expanded ? 'Collapse derivation branch' : 'Expand derivation branch'}
          >
            {expanded ? '▾' : '▸'}
          </button>
        ) : (
          <span className="prov-leaf-dot">•</span>
        )}
        <span className={`tag prov-kind-${node.kind}`}>{node.kind}</span>
        <code className="prov-atom">{node.atom}</code>
        {bindingEntries.length > 0 && (
          <span className="prov-bindings">
            {bindingEntries.map(([k, v]) => `${k}=${v}`).join(', ')}
          </span>
        )}
      </div>
      {hasChildren && expanded && (
        <div className="prov-children">
          {node.children.map((child, idx) => (
            <ProvenanceTree key={`${child.atom}-${idx}`} node={child} depth={depth + 1} />
          ))}
        </div>
      )}
    </div>
  );
};

const SemanticSearch: React.FC<SemanticSearchProps> = ({ kbId, preset }) => {
  const navigate = useNavigate();
  const suggestions = PRESET_QUERIES[preset] ?? ['ISA(Sub, Super)'];

  const [queryExpr, setQueryExpr] = useState(suggestions[0] ?? '');
  const [recordTrace, setRecordTrace] = useState(true);
  const [openScan, setOpenScan] = useState(false);
  const [result, setResult] = useState<QueryResult | null>(null);
  const [plan, setPlan] = useState<QueryPlan | null>(null);
  const [isExplaining, setIsExplaining] = useState(false);
  const [expandedRows, setExpandedRows] = useState<Record<number, boolean>>({});
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);

  useEffect(() => {
    const nextSuggestions = PRESET_QUERIES[preset] ?? ['ISA(Sub, Super)'];
    setQueryExpr(nextSuggestions[0] ?? '');
    setResult(null);
    setPlan(null);
    setError(null);
    setExpandedRows({});
  }, [kbId, preset]);

  const handleExplain = async (analyze = true) => {
    const trimmed = queryExpr.trim();
    if (!trimmed || !kbId) return;
    setIsExplaining(true);
    setError(null);
    try {
      const p = await abrialApi.explainQuery(kbId, trimmed, {
        allowOpenScan: openScan,
        analyze,
      });
      setPlan(p);
    } catch (err) {
      setPlan(null);
      if (err instanceof ApiError) {
        setError({ code: err.code, message: err.message });
      } else {
        setError({
          code: 'EXPLAIN_ERROR',
          message: err instanceof Error ? err.message : 'Explain failed',
        });
      }
    } finally {
      setIsExplaining(false);
    }
  };

  const executeQuery = async (exprToRun: string, allowOpenScan = openScan) => {
    const trimmed = exprToRun.trim();
    if (!trimmed || !kbId) return;
    setIsLoading(true);
    setError(null);
    try {
      const data = await abrialApi.query(kbId, trimmed, {
        trace: recordTrace,
        openScan: allowOpenScan,
      });
      setResult(data);
      const initialExpanded: Record<number, boolean> = {};
      if (data.rows.length > 0 && data.rows.length <= 3) {
        data.rows.forEach((_, idx) => {
          initialExpanded[idx] = true;
        });
      }
      setExpandedRows(initialExpanded);
    } catch (err) {
      setResult(null);
      if (err instanceof ApiError) {
        setError({ code: err.code, message: err.message });
      } else {
        setError({
          code: 'QUERY_ERROR',
          message: err instanceof Error ? err.message : 'Query failed',
        });
      }
    } finally {
      setIsLoading(false);
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    void executeQuery(queryExpr);
  };

  const toggleRowTrace = (rowIndex: number) => {
    setExpandedRows((prev) => ({
      ...prev,
      [rowIndex]: !prev[rowIndex],
    }));
  };

  if (!kbId) {
    return <div className="empty-state">Select a workspace to query virtual associations.</div>;
  }

  return (
    <div className="semantic-search card">
      <div className="panel-header">
        <div>
          <h2>VR Query &amp; Provenance Explorer</h2>
          <p className="subtitle">
            Query base n-ary links, Nucleo relations, or bidirectional Virtual Associations (VR)
            with full Horn-clause derivation trees.
          </p>
        </div>
      </div>

      <div className="preset-pills" aria-label="Example queries">
        <span className="pill-label">Examples:</span>
        {suggestions.map((expr) => (
          <button
            key={expr}
            type="button"
            className="btn-ghost"
            onClick={() => {
              setQueryExpr(expr);
              void executeQuery(expr);
            }}
          >
            <code>{expr}</code>
          </button>
        ))}
      </div>

      <form onSubmit={handleSubmit} className="search-form">
        <input
          type="text"
          aria-label="Abrial query expression"
          value={queryExpr}
          onChange={(e) => setQueryExpr(e.target.value)}
          placeholder="e.g. Брат(Анна, B) or End(W, E) or ISA(Sub, List)"
          className="search-input"
        />
        <button type="submit" disabled={isLoading || !queryExpr.trim()}>
          {isLoading ? 'Evaluating...' : 'Run Query'}
        </button>
        <button
          type="button"
          className="btn-secondary"
          disabled={isExplaining || !queryExpr.trim()}
          onClick={() => void handleExplain(true)}
        >
          {isExplaining ? 'Explaining...' : 'Explain Plan'}
        </button>
      </form>

      {plan && (
        <div className="provenance-panel" aria-label="Query execution plan">
          <div className="section-toolbar">
            <h4>
              EXPLAIN {plan.analyzed ? 'ANALYZE ' : ''}Plan: <code>{plan.relation}</code>{' '}
              <span className="tag">{plan.relation_type}</span>
            </h4>
            <button type="button" className="btn-ghost" onClick={() => setPlan(null)}>
              Hide Plan
            </button>
          </div>
          <div className="badge-row">
            <span className="pill">Strategy: {plan.strategy}</span>
            {plan.selected_slot && <span className="pill">Slot: {plan.selected_slot}</span>}
            <span className="pill">Est. rows: {plan.estimated_rows}</span>
            {plan.uses_tabling && <span className="pill">Tabling: fixpoint</span>}
            {plan.analyzed && plan.actual_rows !== null && (
              <span className="pill">
                Actual: {plan.actual_rows} row(s) · {plan.actual_steps ?? 0} steps ·{' '}
                {plan.elapsed_us ?? 0} µs
              </span>
            )}
          </div>
          {plan.clauses.length > 0 && (
            <div className="plan-clauses">
              {plan.clauses.map((cl) => (
                <div key={cl.clause_index} className="plan-clause">
                  <div>
                    <strong>Clause #{cl.clause_index + 1}:</strong> <code>{cl.head}</code>{' '}
                    {cl.recursive && <span className="tag">recursive</span>}
                  </div>
                  <ol className="compact-list">
                    {cl.steps.map((st) => (
                      <li key={st.order}>
                        <span className="tag">{st.kind}</span> <code>{st.atom}</code> →{' '}
                        <span className="muted">
                          {st.strategy} (prio {st.priority})
                        </span>
                      </li>
                    ))}
                  </ol>
                </div>
              ))}
            </div>
          )}
          {plan.recommendations.length > 0 && (
            <ul className="compact-list">
              {plan.recommendations.map((rec, i) => (
                <li key={i} className="muted">
                  Hint: {rec}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      <div className="query-options">
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={recordTrace}
            onChange={(e) => setRecordTrace(e.target.checked)}
          />
          Record derivation provenance tree
        </label>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={openScan}
            onChange={(e) => setOpenScan(e.target.checked)}
          />
          Allow open scan (for unbound VR queries)
        </label>
      </div>

      {error && (
        <div className="error-box" role="alert">
          <strong>{error.code}:</strong> {error.message}
          {error.code === 'UNBOUND_ASSOCIATION' && !openScan && (
            <div className="error-action">
              <button
                type="button"
                className="btn-secondary"
                onClick={() => {
                  setOpenScan(true);
                  void executeQuery(queryExpr, true);
                }}
              >
                Retry with Allow open scan
              </button>
            </div>
          )}
        </div>
      )}

      {result && (
        <div className="search-results">
          <div className="result-summary">
            <span>
              Relation: <code>{result.relation}</code>
            </span>
            <div className="pill-actions">
              {result.rows.some((r) => r.trace !== null) && (
                <button
                  type="button"
                  className="btn-ghost"
                  onClick={() =>
                    navigate('/graph', {
                      state: { highlight: extractHighlightFromResult(queryExpr, result) },
                    })
                  }
                >
                  Highlight All on Graph
                </button>
              )}
              {result.columns.length === 0 ? (
                <span
                  className={
                    result.rows.length > 0 ? 'truth-badge truth-true' : 'truth-badge truth-false'
                  }
                >
                  {result.rows.length > 0 ? 'TRUE (ground match)' : 'FALSE (no derivation)'}
                </span>
              ) : (
                <span className="result-count">
                  {result.rows.length} {result.rows.length === 1 ? 'result' : 'results'}
                </span>
              )}
            </div>
          </div>

          {result.columns.length === 0 ? (
            result.rows.length > 0 && result.rows[0].trace ? (
              <div className="provenance-panel">
                <h4>Derivation Proof</h4>
                <ProvenanceTree node={result.rows[0].trace} />
              </div>
            ) : null
          ) : result.rows.length === 0 ? (
            <div className="no-results">
              <p>No bindings matched for <code>{queryExpr}</code>.</p>
            </div>
          ) : (
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>#</th>
                    {result.columns.map((col) => (
                      <th key={col}>{col}</th>
                    ))}
                    <th>Provenance</th>
                  </tr>
                </thead>
                <tbody>
                  {result.rows.map((row, idx) => (
                    <React.Fragment key={idx}>
                      <tr>
                        <td>{idx + 1}</td>
                        {result.columns.map((col) => (
                          <td key={col}>
                            <code>
                              {row.bindings[col] ??
                                (row.values[col] !== undefined && row.values[col] !== null
                                  ? String(row.values[col])
                                  : '—')}
                            </code>
                          </td>
                        ))}
                        <td>
                          {row.trace ? (
                            <div className="pill-actions">
                              <button
                                type="button"
                                className="btn-ghost"
                                onClick={() => toggleRowTrace(idx)}
                              >
                                {expandedRows[idx] ? 'Hide Derivation' : 'Show Derivation'}
                              </button>
                              <button
                                type="button"
                                className="btn-ghost"
                                onClick={() =>
                                  navigate('/graph', {
                                    state: {
                                      highlight: extractHighlightFromDerivation(
                                        row.trace?.atom ?? queryExpr,
                                        row.trace,
                                      ),
                                    },
                                  })
                                }
                              >
                                Highlight on Graph
                              </button>
                            </div>
                          ) : (
                            <span className="muted">Trace off</span>
                          )}
                        </td>
                      </tr>
                      {row.trace && expandedRows[idx] && (
                        <tr className="trace-row">
                          <td colSpan={result.columns.length + 2}>
                            <div className="provenance-panel">
                              <ProvenanceTree node={row.trace} />
                            </div>
                          </td>
                        </tr>
                      )}
                    </React.Fragment>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}
    </div>
  );
};

export default SemanticSearch;
