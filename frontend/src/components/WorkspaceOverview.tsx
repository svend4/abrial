import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ApiError,
  DiffResponse,
  ExportScope,
  HistoryResponse,
  LoadReport,
  SchemaKind,
  TxTraceEvent,
  WorkspaceDetail,
} from '../api/client';
import RuleDebugger from './RuleDebugger';

interface WorkspaceOverviewProps {
  kbId: string;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

type SchemaTab = 'classes' | 'links' | 'logic' | 'history';

const SAMPLE_DDL_SNIPPETS: Array<{ label: string; code: string }> = [
  {
    label: '3-ary Link + Fact',
    code: [
      'Supplier:CLASS()',
      'Part:CLASS()',
      'Project:CLASS()',
      'Supply:LINK(S:{&Supplier}, P:{&Part}, J:{&Project}, Qty:[INT])',
      'Acme:Supplier',
      'Bolt:Part',
      'Bridge:Project',
      'Supply(Acme, Bolt, Bridge, 500)',
    ].join('\n'),
  },
  {
    label: 'LIST Playlist',
    code: [
      'Playlist:CLASS()',
      'Track:CLASS()',
      'Contains:LINK(Pl:(&Playlist), Item:(&Track))',
      'Mix:Playlist',
      'T1:Track',
      'T2:Track',
      'T3:Track',
      'Contains(Mix, T1)',
      'Contains(Mix, T2)',
      'Contains(Mix, T3)',
      'NICKNAME(CLASS:CLASS, "Demo Playlist")',
    ].join('\n'),
  },
  {
    label: 'VR Association',
    code: [
      'Node:CLASS()',
      'Edge:LINK(From:{&Node}, To:{&Node})',
      'TwoHop:LINK(Src:{&Node}, Dst:{&Node})',
      'A:Node',
      'B:Node',
      'C:Node',
      'Edge(A, B)',
      'Edge(B, C)',
      'TwoHop(X, Z) :- Edge(X, Y), Edge(Y, Z).',
    ].join('\n'),
  },
];

function formatUnixTime(ts: number): string {
  if (!ts) return '—';
  return new Date(ts * 1000).toLocaleString();
}

const WorkspaceOverview: React.FC<WorkspaceOverviewProps> = ({
  kbId,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const [detail, setDetail] = useState<WorkspaceDetail | null>(null);
  const [history, setHistory] = useState<HistoryResponse | null>(null);
  const [savedRevisions, setSavedRevisions] = useState<number[]>([]);
  const [diffFrom, setDiffFrom] = useState<number>(1);
  const [diffTo, setDiffTo] = useState<number>(1);
  const [diffResult, setDiffResult] = useState<DiffResponse | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [restoreBusy, setRestoreBusy] = useState(false);
  const [historyMsg, setHistoryMsg] = useState<string | null>(null);

  const [includeNucleo, setIncludeNucleo] = useState(false);
  const [activeTab, setActiveTab] = useState<SchemaTab>('classes');
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [ddlInput, setDdlInput] = useState('');
  const [runRules, setRunRules] = useState(true);
  const [isSubmittingDdl, setIsSubmittingDdl] = useState(false);
  const [loadReport, setLoadReport] = useState<LoadReport | null>(null);
  const [ddlError, setDdlError] = useState<{
    message: string;
    trace: string[];
    events: TxTraceEvent[];
  } | null>(null);

  const [exportScope, setExportScope] = useState<ExportScope>('all');
  const [exportedScope, setExportedScope] = useState<ExportScope | null>(null);
  const [exportedDdl, setExportedDdl] = useState<string | null>(null);
  const [isExporting, setIsExporting] = useState(false);
  const [copyMessage, setCopyMessage] = useState<string | null>(null);
  const [schemaActionBusy, setSchemaActionBusy] = useState(false);
  const [schemaActionMsg, setSchemaActionMsg] = useState<string | null>(null);

  const loadWorkspace = useCallback(async () => {
    if (!kbId) return;
    setIsLoading(true);
    setError(null);
    try {
      const data = await abrialApi.getWorkspace(kbId, includeNucleo);
      setDetail(data);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to inspect workspace');
    } finally {
      setIsLoading(false);
    }
  }, [kbId, includeNucleo]);

  const loadHistoryAndRevisions = useCallback(async () => {
    if (!kbId) return;
    try {
      const [h, revResp] = await Promise.all([
        abrialApi.getHistory(kbId, 100),
        abrialApi.listRevisions(kbId).catch(() => null),
      ]);
      setHistory(h);
      const revs = revResp?.revisions ?? (h ? [h.revision] : []);
      setSavedRevisions(revs);
      if (revs.length > 0) {
        const latest = revs[revs.length - 1];
        const prev = revs.length >= 2 ? revs[revs.length - 2] : latest;
        setDiffTo(latest);
        setDiffFrom(prev);
      }
    } catch {
      setHistory(null);
      setSavedRevisions([]);
    }
  }, [kbId]);

  useEffect(() => {
    setExportedDdl(null);
    setExportedScope(null);
    setLoadReport(null);
    setDdlError(null);
    setDiffResult(null);
    setHistoryMsg(null);
    setSchemaActionMsg(null);
    void loadWorkspace();
    void loadHistoryAndRevisions();
  }, [loadWorkspace, loadHistoryAndRevisions, refreshKey]);

  const handleCompareRevisions = async (fromRev: number, toRev: number) => {
    if (!kbId) return;
    setDiffLoading(true);
    setError(null);
    try {
      const res = await abrialApi.diffRevisions(kbId, fromRev, toRev);
      setDiffFrom(fromRev);
      setDiffTo(toRev);
      setDiffResult(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to compute revision diff');
    } finally {
      setDiffLoading(false);
    }
  };

  const handleRestoreRevision = async (targetRev: number) => {
    if (!kbId) return;
    setRestoreBusy(true);
    setError(null);
    setHistoryMsg(null);
    try {
      const res = await abrialApi.restoreRevision(kbId, targetRev, detail?.revision);
      setHistoryMsg(
        `Restored workspace from rev #${res.restored_from} (now at rev #${res.workspace.revision ?? '—'}).`,
      );
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to restore revision');
    } finally {
      setRestoreBusy(false);
    }
  };

  const handleLoadDdl = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ddlInput.trim() || !kbId) return;

    setIsSubmittingDdl(true);
    setLoadReport(null);
    setDdlError(null);
    try {
      const res = await abrialApi.loadDdl(kbId, ddlInput, runRules, detail?.revision);
      setLoadReport(res.load_report);
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      if (err instanceof ApiError) {
        setDdlError({
          message: `${err.code}: ${err.message}`,
          trace: err.trace,
          events: err.events,
        });
      } else {
        setDdlError({
          message: err instanceof Error ? err.message : 'DDL load failed',
          trace: [],
          events: [],
        });
      }
    } finally {
      setIsSubmittingDdl(false);
    }
  };

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setDdlError(null);
    try {
      const text = await file.text();
      setDdlInput(text);
    } catch {
      setDdlError({ message: 'Failed to read selected .AB file', trace: [], events: [] });
    } finally {
      e.target.value = '';
    }
  };

  const handleDeleteSchema = async (kind: SchemaKind, name: string) => {
    if (!kbId) return;
    setSchemaActionBusy(true);
    setError(null);
    setSchemaActionMsg(null);
    try {
      const res = await abrialApi.deleteSchemaItem(kbId, kind, name, detail?.revision);
      setSchemaActionMsg(`Deleted ${res.kind} '${res.name}' (rev #${res.revision}).`);
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      if (err instanceof ApiError) {
        setError(`${err.code}: ${err.message}`);
      } else {
        setError(err instanceof Error ? err.message : `Failed to delete ${kind} '${name}'`);
      }
    } finally {
      setSchemaActionBusy(false);
    }
  };

  const handleExport = async () => {
    if (!kbId) return;
    setIsExporting(true);
    setCopyMessage(null);
    try {
      const res = await abrialApi.exportDdl(kbId, exportScope);
      setExportedDdl(res.ddl);
      setExportedScope(exportScope);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Export failed');
    } finally {
      setIsExporting(false);
    }
  };

  const handleCopyExport = async () => {
    if (!exportedDdl || !navigator.clipboard) return;
    try {
      await navigator.clipboard.writeText(exportedDdl);
      setCopyMessage('Copied canonical .AB DDL');
    } catch {
      setCopyMessage('Clipboard unavailable');
    }
  };

  const handleDownloadExport = async () => {
    if (!kbId) return;
    setIsExporting(true);
    setCopyMessage(null);
    try {
      let ddlText = exportedScope === exportScope ? exportedDdl : null;
      if (ddlText === null) {
        const res = await abrialApi.exportDdl(kbId, exportScope);
        ddlText = res.ddl;
        setExportedDdl(ddlText);
        setExportedScope(exportScope);
      }
      const suffix = exportScope === 'all' ? '' : `-${exportScope}`;
      const filename = `${kbId}${suffix}.ab`;
      const blob = new Blob([ddlText], { type: 'text/plain;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = filename;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(url);
      setCopyMessage(`Downloaded ${filename}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Download failed');
    } finally {
      setIsExporting(false);
    }
  };

  if (!kbId) {
    return <div className="empty-state">Select or create a knowledge base to inspect.</div>;
  }

  if (isLoading && !detail) {
    return <div className="loading">Inspecting Abrial workspace schema...</div>;
  }

  if (error && !detail) {
    return <div className="error">{error}</div>;
  }

  if (!detail) {
    return null;
  }

  const savedRevSet = new Set<number>(savedRevisions);

  return (
    <div className="workspace-overview">
      <div className="panel-header">
        <div>
          <h2>{detail.name}</h2>
          <p className="subtitle">{detail.description || 'Custom Abrial semantic network'}</p>
        </div>
        <div className="badge-row">
          <span className="pill">ID: {detail.id}</span>
          <span className="pill">Preset: {detail.preset}</span>
          <span className="pill">rev #{detail.revision ?? 1}</span>
          <span className="pill">{detail.strict_v16 ? 'Strict v1.6' : 'v3.0 compatible'}</span>
        </div>
      </div>

      {detail.metadata && detail.metadata.length > 0 && (
        <div className="metadata-banner" aria-label="Abrial v3.0 metadata">
          {detail.metadata.map((m, idx) => (
            <span key={`${m.relation}-${idx}`} className="meta-chip">
              <span className="tag nucleo-tag">{m.relation}</span>
              <code>{m.target}</code>: {m.text}
            </span>
          ))}
        </div>
      )}

      {error && <div className="error inline-alert">{error}</div>}
      {schemaActionMsg && (
        <div className="success-box inline-alert" role="status">
          {schemaActionMsg}
        </div>
      )}

      <div className="stats-grid">
        <div className="stat-card">
          <span className="stat-label">Classes (User / Total)</span>
          <strong className="stat-value">
            {detail.stats.user_classes} / {detail.stats.total_classes}
          </strong>
        </div>
        <div className="stat-card">
          <span className="stat-label">n-ary Links (User / Total)</span>
          <strong className="stat-value">
            {detail.stats.user_links} / {detail.stats.total_links}
          </strong>
        </div>
        <div className="stat-card">
          <span className="stat-label">Objects (User / Total)</span>
          <strong className="stat-value">
            {detail.stats.user_objects} / {detail.stats.total_objects}
          </strong>
        </div>
        <div className="stat-card">
          <span className="stat-label">Facts (User / Total)</span>
          <strong className="stat-value">
            {detail.stats.user_facts} / {detail.stats.total_facts}
          </strong>
        </div>
        <div className="stat-card">
          <span className="stat-label">VR / Active Rules</span>
          <strong className="stat-value">
            {detail.stats.associations} VR · {detail.stats.rules} Rules
          </strong>
        </div>
      </div>

      <section className="card">
        <div className="section-toolbar">
          <div className="tab-bar" role="tablist" aria-label="Schema sections">
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'classes'}
              className={activeTab === 'classes' ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setActiveTab('classes')}
            >
              Classes ({detail.classes.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'links'}
              className={activeTab === 'links' ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setActiveTab('links')}
            >
              n-ary Links ({detail.links.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'logic'}
              className={activeTab === 'logic' ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setActiveTab('logic')}
            >
              VR &amp; Rules ({detail.associations.length + detail.rules.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'history'}
              className={activeTab === 'history' ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setActiveTab('history')}
            >
              History ({history?.total ?? 0})
            </button>
          </div>
          {activeTab !== 'history' && (
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={includeNucleo}
                onChange={(e) => setIncludeNucleo(e.target.checked)}
              />
              Show Nucleo metamodel
            </label>
          )}
        </div>

        {activeTab === 'classes' && (
          <div className="table-wrap">
            {detail.classes.length === 0 ? (
              <p className="empty-state">No classes match the current filter.</p>
            ) : (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>ID</th>
                    <th>Class</th>
                    <th>CATEG</th>
                    <th>ISA Parents</th>
                    <th>GENLK</th>
                    <th>Scope</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {detail.classes.map((cls) => (
                    <tr key={cls.id}>
                      <td>{cls.id}</td>
                      <td>
                        <code>{cls.name}</code>
                      </td>
                      <td>
                        <span className="tag">{cls.categ}</span>
                      </td>
                      <td>
                        {cls.parents.length > 0 ? (
                          cls.parents.map((p) => (
                            <code key={p} className="inline-code-gap">
                              {p}
                            </code>
                          ))
                        ) : (
                          <span className="muted">—</span>
                        )}
                      </td>
                      <td>
                        {cls.genlk ? <code>{cls.genlk}</code> : <span className="muted">—</span>}
                      </td>
                      <td>
                        <span className={cls.is_nucleo ? 'tag nucleo-tag' : 'tag user-tag'}>
                          {cls.is_nucleo ? 'Nucleo' : 'User'}
                        </span>
                      </td>
                      <td>
                        {!cls.is_nucleo ? (
                          <button
                            type="button"
                            className="mini-icon-btn danger"
                            aria-label={`Delete class ${cls.name}`}
                            disabled={schemaActionBusy}
                            onClick={() => void handleDeleteSchema('class', cls.name)}
                          >
                            ×
                          </button>
                        ) : (
                          <span className="muted">—</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}

        {activeTab === 'links' && (
          <div className="table-wrap">
            {detail.links.length === 0 ? (
              <p className="empty-state">No LINK definitions in this workspace.</p>
            ) : (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>ID</th>
                    <th>Link</th>
                    <th>Type</th>
                    <th>Arity</th>
                    <th>Aspects (Name : Form)</th>
                    <th>Keys</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {detail.links.map((link) => (
                    <tr key={link.id}>
                      <td>{link.id}</td>
                      <td>
                        <code>{link.name}</code>
                      </td>
                      <td>
                        <span className="tag">{link.ltype}</span>
                      </td>
                      <td>{link.arity}-ary</td>
                      <td>
                        <div className="aspect-pill-list">
                          {link.aspects.map((asp) => (
                            <span
                              key={asp.id}
                              className="aspect-pill"
                              title={`type=${asp.aspect_type} domain=${asp.domain} hold=${asp.hold}`}
                            >
                              <strong>{asp.name}</strong>: <code>{asp.form}</code>
                            </span>
                          ))}
                        </div>
                      </td>
                      <td>
                        {link.keys.length > 0 ? (
                          link.keys.map((k, idx) => (
                            <code key={idx} className="inline-code-gap">
                              KEY({k.join(', ')})
                            </code>
                          ))
                        ) : (
                          <span className="muted">—</span>
                        )}
                      </td>
                      <td>
                        {!link.is_nucleo ? (
                          <button
                            type="button"
                            className="mini-icon-btn danger"
                            aria-label={`Delete link ${link.name}`}
                            disabled={schemaActionBusy}
                            onClick={() => void handleDeleteSchema('link', link.name)}
                          >
                            ×
                          </button>
                        ) : (
                          <span className="muted">—</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}

        {activeTab === 'logic' && (
          <div className="logic-grid">
            <div>
              <h3>Virtual Associations (VR)</h3>
              {detail.associations.length === 0 ? (
                <p className="muted">No virtual associations declared.</p>
              ) : (
                <ul className="compact-list">
                  {detail.associations.map((vr) => (
                    <li key={vr.link_id} className="schema-list-row">
                      <span>
                        <code>{vr.link_name}</code> — {vr.clause_count} Horn clause(s)
                      </span>
                      <button
                        type="button"
                        className="mini-icon-btn danger"
                        aria-label={`Delete association ${vr.link_name}`}
                        disabled={schemaActionBusy}
                        onClick={() => void handleDeleteSchema('association', vr.link_name)}
                      >
                        ×
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <div>
              <h3>Active Production Rules (RULE)</h3>
              {detail.rules.length === 0 ? (
                <p className="muted">No active production rules declared.</p>
              ) : (
                <ul className="compact-list">
                  {detail.rules.map((rule) => (
                    <li key={rule.id} className="schema-list-row">
                      <span>
                        <code>{rule.name}</code> — {rule.lhs_count} LHS atom(s),{' '}
                        {rule.alternatives_count} RHS branch(es)
                      </span>
                      {!rule.is_nucleo && (
                        <button
                          type="button"
                          className="mini-icon-btn danger"
                          aria-label={`Delete rule ${rule.name}`}
                          disabled={schemaActionBusy}
                          onClick={() => void handleDeleteSchema('rule', rule.name)}
                        >
                          ×
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        )}

        {activeTab === 'history' && (
          <div className="history-panel">
            {historyMsg && (
              <div className="success-box" role="status">
                {historyMsg}
              </div>
            )}

            {savedRevisions.length >= 2 && (
              <div className="diff-toolbar" aria-label="Revision diff comparator">
                <strong>Compare .AB Revisions:</strong>
                <label className="select-label">
                  From:
                  <select
                    aria-label="Diff from revision"
                    value={diffFrom}
                    onChange={(e) => setDiffFrom(Number(e.target.value))}
                  >
                    {savedRevisions.map((r) => (
                      <option key={r} value={r}>
                        rev #{r}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="select-label">
                  To:
                  <select
                    aria-label="Diff to revision"
                    value={diffTo}
                    onChange={(e) => setDiffTo(Number(e.target.value))}
                  >
                    {savedRevisions.map((r) => (
                      <option key={r} value={r}>
                        rev #{r}
                      </option>
                    ))}
                  </select>
                </label>
                <button
                  type="button"
                  className="btn-ghost"
                  disabled={diffLoading}
                  onClick={() => void handleCompareRevisions(diffFrom, diffTo)}
                >
                  {diffLoading ? 'Comparing...' : 'Compare .AB'}
                </button>
              </div>
            )}

            {diffResult && (
              <div className="diff-viewer" aria-label="Revision .AB diff output">
                <div className="diff-header">
                  <span>
                    Diff <code>rev #{diffResult.from_rev}</code> → <code>rev #{diffResult.to_rev}</code>
                  </span>
                  <div className="pill-actions">
                    <span className="diff-stat-add">+{diffResult.added}</span>
                    <span className="diff-stat-rem">-{diffResult.removed}</span>
                    <span className="muted">{diffResult.unchanged} unchanged</span>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => setDiffResult(null)}
                    >
                      Close Diff
                    </button>
                  </div>
                </div>
                <div className="diff-lines">
                  {diffResult.lines.map((line, idx) => (
                    <div key={idx} className={`diff-line diff-${line.kind}`}>
                      <span className="diff-ln">{line.old_line ?? ''}</span>
                      <span className="diff-ln">{line.new_line ?? ''}</span>
                      <span className="diff-sign">
                        {line.kind === 'add' ? '+' : line.kind === 'remove' ? '-' : ' '}
                      </span>
                      <span className="diff-text">{line.text}</span>
                    </div>
                  ))}
                </div>
              </div>
            )}

            <div className="table-wrap">
              {!history || history.entries.length === 0 ? (
                <p className="empty-state">No journal entries recorded yet.</p>
              ) : (
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Seq</th>
                      <th>Rev</th>
                      <th>Operation</th>
                      <th>Summary</th>
                      <th>Rule Steps</th>
                      <th>Timestamp</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {history.entries.map((entry) => {
                      const hasSnap = savedRevSet.has(entry.revision);
                      const prevRev = savedRevisions
                        .slice()
                        .reverse()
                        .find((r) => r < entry.revision);
                      return (
                        <tr key={entry.seq}>
                          <td>#{entry.seq}</td>
                          <td>
                            <code>rev #{entry.revision}</code>
                          </td>
                          <td>
                            <span className={`tag op-tag-${entry.op}`}>{entry.op}</span>
                          </td>
                          <td>{entry.summary}</td>
                          <td>{entry.steps > 0 ? `${entry.steps} steps` : '—'}</td>
                          <td className="muted">{formatUnixTime(entry.timestamp)}</td>
                          <td>
                            {hasSnap ? (
                              <div className="pill-actions">
                                {prevRev !== undefined && (
                                  <button
                                    type="button"
                                    className="btn-ghost"
                                    disabled={diffLoading}
                                    onClick={() =>
                                      void handleCompareRevisions(prevRev, entry.revision)
                                    }
                                  >
                                    Diff
                                  </button>
                                )}
                                {entry.revision !== detail.revision && (
                                  <button
                                    type="button"
                                    className="btn-ghost"
                                    disabled={restoreBusy}
                                    onClick={() => void handleRestoreRevision(entry.revision)}
                                  >
                                    Restore rev #{entry.revision}
                                  </button>
                                )}
                              </div>
                            ) : (
                              <span className="muted">—</span>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              )}
            </div>
          </div>
        )}
      </section>

      <div className="two-col-grid">
        <section className="card">
          <div className="section-toolbar">
            <h3>Load .AB DDL</h3>
            <div className="pill-actions">
              <label className="file-upload-btn">
                Import .AB file
                <input
                  type="file"
                  aria-label="Import .AB file into DDL editor"
                  accept=".ab,.AB,.txt"
                  onChange={(e) => void handleImportFile(e)}
                />
              </label>
              {SAMPLE_DDL_SNIPPETS.map((snippet) => (
                <button
                  key={snippet.label}
                  type="button"
                  className="btn-ghost"
                  onClick={() => setDdlInput(snippet.code)}
                >
                  + {snippet.label}
                </button>
              ))}
            </div>
          </div>

          <form onSubmit={handleLoadDdl} className="ddl-form">
            <textarea
              aria-label="Abrial DDL source"
              rows={8}
              value={ddlInput}
              onChange={(e) => setDdlInput(e.target.value)}
              placeholder="Paste .AB declarations (CLASS, LINK, RULE, VR clauses, facts) or import a .AB file..."
              className="code-textarea"
            />
            <div className="form-footer">
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={runRules}
                  onChange={(e) => setRunRules(e.target.checked)}
                />
                Run active production rules on loaded facts
              </label>
              <button type="submit" disabled={isSubmittingDdl || !ddlInput.trim()}>
                {isSubmittingDdl ? 'Loading DDL...' : 'Apply DDL'}
              </button>
            </div>
          </form>

          {loadReport && (
            <div className="success-box" role="status">
              <strong>DDL loaded atomically:</strong> {loadReport.classes_loaded} classes,{' '}
              {loadReport.links_loaded} links, {loadReport.objects_loaded} objects,{' '}
              {loadReport.facts_loaded} facts, {loadReport.associations_loaded} VR,{' '}
              {loadReport.rules_loaded} rules.
            </div>
          )}

          {ddlError && (
            <div className="error-box" role="alert">
              <strong>DDL rejected (workspace unchanged):</strong> {ddlError.message}
              <RuleDebugger events={ddlError.events} rawTrace={ddlError.trace} />
            </div>
          )}
        </section>

        <section className="card">
          <div className="section-toolbar">
            <h3>Canonical .AB Export</h3>
            <div className="pill-actions">
              <select
                aria-label="Export DDL scope"
                value={exportScope}
                onChange={(e) => setExportScope(e.target.value as ExportScope)}
              >
                <option value="all">All (.AB)</option>
                <option value="struct">Struct only</option>
                <option value="data">Data only</option>
                <option value="classes">Classes only</option>
                <option value="links">Links only</option>
              </select>
              <button type="button" onClick={handleExport} disabled={isExporting}>
                {isExporting ? 'Exporting...' : 'Generate .AB Export'}
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={isExporting}
                onClick={() => void handleDownloadExport()}
              >
                Download .ab
              </button>
              {exportedDdl !== null && (
                <button type="button" className="btn-secondary" onClick={handleCopyExport}>
                  Copy
                </button>
              )}
            </div>
          </div>
          {copyMessage && <p className="hint-inline">{copyMessage}</p>}
          {exportedDdl !== null ? (
            <pre className="code-output">{exportedDdl}</pre>
          ) : (
            <p className="muted">
              Click <strong>Generate .AB Export</strong> or <strong>Download .ab</strong> to
              serialize this workspace&apos;s user schema, facts, VR associations, and rules back
              into canonical Abrial DDL.
            </p>
          )}
        </section>
      </div>
    </div>
  );
};

export default WorkspaceOverview;
