import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  AnalysisReport,
  ApiError,
  BranchRecord,
  ChainVerification,
  CustomPrimitiveDef,
  DiffResponse,
  ExportScope,
  HistoryResponse,
  LoadReport,
  MergeReport,
  MergeStrategy,
  SchemaKind,
  SqlExportReport,
  StorageStatusReport,
  TestSuiteReport,
  TxTraceEvent,
  WorkspaceDetail,
} from '../api/client';
import RuleDebugger from './RuleDebugger';

interface WorkspaceOverviewProps {
  kbId: string;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

type SchemaTab = 'classes' | 'links' | 'logic' | 'history' | 'storage';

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

  // Stage 9B v3.5 Engine Tools state (Branches/Merge, Static Analysis, Tests, SHA-256 Chain)
  const [branches, setBranches] = useState<BranchRecord[]>([]);
  const [activeBranch, setActiveBranch] = useState<string>('main');
  const [newBranchName, setNewBranchName] = useState('');
  const [mergeSource, setMergeSource] = useState('');
  const [mergeStrategy, setMergeStrategy] = useState<MergeStrategy>('strict');
  const [mergeReport, setMergeReport] = useState<MergeReport | null>(null);
  const [branchBusy, setBranchBusy] = useState(false);
  const [branchMsg, setBranchMsg] = useState<string | null>(null);

  const [analysis, setAnalysis] = useState<AnalysisReport | null>(null);
  const [impactRel, setImpactRel] = useState('');
  const [analysisLoading, setAnalysisLoading] = useState(false);

  const [testReport, setTestReport] = useState<TestSuiteReport | null>(null);
  const [testsLoading, setTestsLoading] = useState(false);

  const [chainCheck, setChainCheck] = useState<ChainVerification | null>(null);
  const [chainLoading, setChainLoading] = useState(false);

  // Stage 9C: DB-stored CUSTOM_PRIMITIVE plugins & UKIF v1.0 interchange
  const [customPrims, setCustomPrims] = useState<CustomPrimitiveDef[]>([]);

  // Stage 14B: Crash-Safe WAL Storage, SQL Export & Signed Backups
  const [storageStatus, setStorageStatus] = useState<StorageStatusReport | null>(null);
  const [storageBusy, setStorageBusy] = useState(false);
  const [storageMsg, setStorageMsg] = useState<string | null>(null);
  const [storageErr, setStorageErr] = useState<string | null>(null);
  const [sqlPreview, setSqlPreview] = useState<SqlExportReport | null>(null);
  const [backupSignerId, setBackupSignerId] = useState('');
  const [backupPassphrase, setBackupPassphrase] = useState('');
  const [restoreJsonInput, setRestoreJsonInput] = useState('');
  const [primName, setPrimName] = useState('');
  const [primInputs, setPrimInputs] = useState('X:INT');
  const [primOutput, setPrimOutput] = useState('Y:INT');
  const [primExpr, setPrimExpr] = useState('');
  const [primMulti, setPrimMulti] = useState(false);
  const [primBusy, setPrimBusy] = useState(false);
  const [primMsg, setPrimMsg] = useState<string | null>(null);
  const [ukifBusy, setUkifBusy] = useState(false);
  const [ukifMsg, setUkifMsg] = useState<string | null>(null);

  const loadWorkspace = useCallback(async () => {
    if (!kbId) return;
    setIsLoading(true);
    setError(null);
    try {
      const data = await abrialApi.getWorkspace(kbId, includeNucleo);
      setDetail(data);
      if (data.active_branch) {
        setActiveBranch(data.active_branch);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to inspect workspace');
    } finally {
      setIsLoading(false);
    }
  }, [kbId, includeNucleo]);

  const loadHistoryAndRevisions = useCallback(async () => {
    if (!kbId) return;
    try {
      const [h, revResp, brResp, primResp, stResp] = await Promise.all([
        abrialApi.getHistory(kbId, 100),
        abrialApi.listRevisions(kbId).catch(() => null),
        abrialApi.listBranches(kbId).catch(() => null),
        abrialApi.listPrimitives(kbId).catch(() => null),
        abrialApi.getStorageStatus(kbId).catch(() => null),
      ]);
      setHistory(h);
      if (stResp && typeof stResp.backend === 'string') {
        setStorageStatus(stResp);
      }
      if (primResp && Array.isArray(primResp.custom)) {
        setCustomPrims(primResp.custom);
      }
      const revs = revResp?.revisions ?? (h ? [h.revision] : []);
      setSavedRevisions(revs);
      if (revs.length > 0) {
        const latest = revs[revs.length - 1];
        const prev = revs.length >= 2 ? revs[revs.length - 2] : latest;
        setDiffTo(latest);
        setDiffFrom(prev);
      }
      if (brResp && Array.isArray(brResp.branches)) {
        const active = brResp.active_branch || 'main';
        setBranches(brResp.branches);
        setActiveBranch(active);
        const other = brResp.branches.find((b) => b.name !== active);
        setMergeSource((prev) =>
          prev && brResp.branches.some((b) => b.name === prev && prev !== active)
            ? prev
            : (other?.name ?? ''),
        );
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
    setMergeReport(null);
    setBranchMsg(null);
    setAnalysis(null);
    setTestReport(null);
    setChainCheck(null);
    void loadWorkspace();
    void loadHistoryAndRevisions();
  }, [loadWorkspace, loadHistoryAndRevisions, refreshKey]);

  const handleToggleRuleEnabled = async (ruleName: string, currentEnabled: boolean) => {
    if (!kbId) return;
    setSchemaActionBusy(true);
    setError(null);
    try {
      const res = await abrialApi.patchRule(
        kbId,
        ruleName,
        { enabled: !currentEnabled },
        detail?.revision,
      );
      setSchemaActionMsg(
        `Rule '${ruleName}' ${!currentEnabled ? 'enabled' : 'disabled'} (rev #${res.revision}).`,
      );
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      setError(err instanceof Error ? err.message : `Failed to update rule '${ruleName}'`);
    } finally {
      setSchemaActionBusy(false);
    }
  };

  const handleCreateBranch = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newBranchName.trim();
    if (!kbId || !trimmed) return;
    setBranchBusy(true);
    setError(null);
    setBranchMsg(null);
    try {
      await abrialApi.createBranch(kbId, trimmed, activeBranch, detail?.revision);
      setNewBranchName('');
      setBranchMsg(`Created branch '${trimmed}' from '${activeBranch}'.`);
      await loadHistoryAndRevisions();
      onWorkspaceMutated();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create branch');
    } finally {
      setBranchBusy(false);
    }
  };

  const handleCheckoutBranch = async (targetBranch: string) => {
    if (!kbId || !targetBranch || targetBranch === activeBranch) return;
    setBranchBusy(true);
    setError(null);
    setBranchMsg(null);
    setMergeReport(null);
    try {
      await abrialApi.checkoutBranch(kbId, targetBranch, detail?.revision);
      setActiveBranch(targetBranch);
      setBranchMsg(`Checked out branch '${targetBranch}'.`);
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to checkout branch');
    } finally {
      setBranchBusy(false);
    }
  };

  const handleMergeBranch = async (dryRun: boolean) => {
    if (!kbId || !mergeSource) return;
    setBranchBusy(true);
    setError(null);
    setBranchMsg(null);
    try {
      const rep = await abrialApi.mergeBranch(
        kbId,
        mergeSource,
        mergeStrategy,
        dryRun,
        detail?.revision,
      );
      setMergeReport(rep);
      if (rep.ok && !dryRun) {
        setBranchMsg(
          `Merged '${mergeSource}' into '${activeBranch}' (${rep.stats.facts_merged} facts).`,
        );
        onWorkspaceMutated();
        await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to merge branch');
    } finally {
      setBranchBusy(false);
    }
  };

  const handleDeleteBranch = async (name: string) => {
    if (!kbId || !name || name === 'main' || name === activeBranch) return;
    setBranchBusy(true);
    setError(null);
    setBranchMsg(null);
    try {
      await abrialApi.deleteBranch(kbId, name, detail?.revision);
      setBranchMsg(`Deleted branch '${name}'.`);
      await loadHistoryAndRevisions();
      onWorkspaceMutated();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to delete branch');
    } finally {
      setBranchBusy(false);
    }
  };

  const handleRunAnalysis = async () => {
    if (!kbId) return;
    setAnalysisLoading(true);
    setError(null);
    try {
      const rep = await abrialApi.getAnalysis(kbId, impactRel || undefined);
      setAnalysis(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Static analysis failed');
    } finally {
      setAnalysisLoading(false);
    }
  };

  const handleRunTests = async () => {
    if (!kbId) return;
    setTestsLoading(true);
    setError(null);
    try {
      const rep = await abrialApi.runTests(kbId);
      setTestReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Running embedded tests failed');
    } finally {
      setTestsLoading(false);
    }
  };

  const handleVerifyChain = async () => {
    if (!kbId) return;
    setChainLoading(true);
    setError(null);
    try {
      const rep = await abrialApi.verifyProvenance(kbId);
      setChainCheck(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Chain verification failed');
    } finally {
      setChainLoading(false);
    }
  };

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

  const handleSaveCustomPrimitive = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!kbId || !primName.trim() || !primExpr.trim()) return;
    const parsedInputs = primInputs
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
      .map((pair) => {
        const [n, d] = pair.split(':').map((x) => x.trim());
        return { name: n || 'X', domain: d || 'INT' };
      });
    const [outName, outDom] = primOutput.split(':').map((x) => x.trim());
    setPrimBusy(true);
    setPrimMsg(null);
    try {
      await abrialApi.upsertPrimitive(
        kbId,
        {
          name: primName.trim(),
          inputs: parsedInputs.length > 0 ? parsedInputs : [{ name: 'X', domain: 'INT' }],
          output: { name: outName || 'Result', domain: outDom || 'INT' },
          multi: primMulti,
          expr: primExpr.trim(),
        },
        detail?.revision,
      );
      setPrimMsg(`Saved CUSTOM_PRIMITIVE '${primName.trim()}'`);
      setPrimName('');
      setPrimExpr('');
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      setPrimMsg(err instanceof Error ? err.message : 'Failed to save custom primitive');
    } finally {
      setPrimBusy(false);
    }
  };

  const handleDeleteCustomPrimitive = async (name: string) => {
    if (!kbId) return;
    setPrimBusy(true);
    setPrimMsg(null);
    try {
      await abrialApi.deletePrimitive(kbId, name, detail?.revision);
      setPrimMsg(`Deleted CUSTOM_PRIMITIVE '${name}'`);
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      setPrimMsg(err instanceof Error ? err.message : 'Failed to delete custom primitive');
    } finally {
      setPrimBusy(false);
    }
  };

  const handleExportUkif = async (download: boolean) => {
    if (!kbId) return;
    setUkifBusy(true);
    setUkifMsg(null);
    try {
      const jsonText = await abrialApi.exportUkif(kbId);
      setExportedDdl(jsonText);
      if (download) {
        const filename = `${kbId}.ukif.json`;
        const blob = new Blob([jsonText], { type: 'application/json;charset=utf-8' });
        const url = URL.createObjectURL(blob);
        const anchor = document.createElement('a');
        anchor.href = url;
        anchor.download = filename;
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
        URL.revokeObjectURL(url);
        setUkifMsg(`Downloaded ${filename}`);
      } else {
        setUkifMsg('Exported UKIF v1.0 JSON');
      }
    } catch (err) {
      setUkifMsg(err instanceof Error ? err.message : 'UKIF export failed');
    } finally {
      setUkifBusy(false);
    }
  };

  const handleImportUkifFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file || !kbId) return;
    setUkifBusy(true);
    setUkifMsg(null);
    try {
      const text = await file.text();
      const resp = await abrialApi.importUkif(kbId, text, 'merge', false, detail?.revision);
      setUkifMsg(
        `Imported UKIF v${resp.report.ukif_version}: ${resp.report.classes_imported} classes, ${resp.report.facts_imported} facts, ${resp.report.custom_primitives_imported} primitives`,
      );
      onWorkspaceMutated();
      await Promise.all([loadWorkspace(), loadHistoryAndRevisions()]);
    } catch (err) {
      setUkifMsg(err instanceof Error ? err.message : 'UKIF import failed');
    } finally {
      setUkifBusy(false);
      e.target.value = '';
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
          <span className="pill">Branch: {activeBranch}</span>
          <span className="pill">Preset: {detail.preset}</span>
          <span className="pill">rev #{detail.revision ?? 1}</span>
          <span className="pill">{detail.strict_v16 ? 'Strict v1.6' : 'v3.5 engine'}</span>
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
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'storage'}
              className={activeTab === 'storage' ? 'tab-btn active' : 'tab-btn'}
              onClick={() => setActiveTab('storage')}
            >
              Storage &amp; WAL
            </button>
          </div>
          {activeTab !== 'history' && activeTab !== 'storage' && (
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
                  {detail.rules.map((rule) => {
                    const isEnabled = rule.enabled !== false;
                    return (
                      <li key={rule.id} className="schema-list-row">
                        <span>
                          <code>{rule.name}</code>{' '}
                          {rule.priority !== undefined && rule.priority !== 0 && (
                            <span className="tag">P={rule.priority}</span>
                          )}{' '}
                          {!isEnabled && <span className="tag">disabled</span>} — {rule.lhs_count}{' '}
                          LHS atom(s), {rule.alternatives_count} RHS branch(es)
                          {(rule.require_count ?? 0) > 0 && ` · ${rule.require_count} REQ`}
                          {(rule.ensure_count ?? 0) > 0 && ` · ${rule.ensure_count} ENS`}
                        </span>
                        {!rule.is_nucleo && (
                          <div className="pill-actions">
                            <button
                              type="button"
                              className="btn-ghost"
                              disabled={schemaActionBusy}
                              onClick={() => void handleToggleRuleEnabled(rule.name, isEnabled)}
                            >
                              {isEnabled ? 'Disable' : 'Enable'}
                            </button>
                            <button
                              type="button"
                              className="mini-icon-btn danger"
                              aria-label={`Delete rule ${rule.name}`}
                              disabled={schemaActionBusy}
                              onClick={() => void handleDeleteSchema('rule', rule.name)}
                            >
                              ×
                            </button>
                          </div>
                        )}
                      </li>
                    );
                  })}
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

        {activeTab === 'storage' && (
          <div style={{ display: 'grid', gap: '14px', paddingTop: '10px' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}>
              <div>
                <h4 style={{ margin: 0 }}>Crash-Safe SHA-256 WAL, SQLite/PostgreSQL Export &amp; Signed Backups (Stage 14B)</h4>
                <p className="hint-inline" style={{ margin: '2px 0 0' }}>
                  Журнал упреждающей записи <code>wal.jsonl</code> с SHA-256 цепочкой и авто-восстановлением после обрыва питания.
                </p>
              </div>
              <div className="pill-actions">
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={storageBusy}
                  onClick={async () => {
                    setStorageBusy(true);
                    setStorageErr(null);
                    try {
                      const s = await abrialApi.getStorageStatus(kbId);
                      setStorageStatus(s);
                    } catch (err) {
                      setStorageErr(err instanceof Error ? err.message : 'Failed to load WAL status');
                    } finally {
                      setStorageBusy(false);
                    }
                  }}
                >
                  Обновить WAL
                </button>
                <button
                  type="button"
                  disabled={storageBusy}
                  onClick={async () => {
                    setStorageBusy(true);
                    setStorageErr(null);
                    setStorageMsg(null);
                    try {
                      const res = await abrialApi.checkpointStorage(kbId, detail.revision);
                      setStorageStatus(res.status);
                      setStorageMsg(
                        `WAL Checkpoint выполнен: LSN #${res.checkpoint.last_checkpoint_lsn}, rev #${res.checkpoint.last_checkpoint_rev}, активных WAL-фреймов: ${res.status.wal_frames}.`,
                      );
                    } catch (err) {
                      setStorageErr(err instanceof Error ? err.message : 'Checkpoint failed');
                    } finally {
                      setStorageBusy(false);
                    }
                  }}
                >
                  WAL Checkpoint
                </button>
              </div>
            </div>

            {storageMsg && (
              <div className="success-box inline-alert" role="status">
                {storageMsg}
              </div>
            )}
            {storageErr && (
              <div className="error-box inline-alert" role="alert">
                {storageErr}
              </div>
            )}

            {storageStatus && (
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
                  gap: '8px',
                }}
              >
                <div className="stat-card">
                  <span className="stat-label">Backend</span>
                  <strong>{storageStatus.backend}</strong>
                </div>
                <div className="stat-card">
                  <span className="stat-label">WAL Frames / LSN</span>
                  <strong>
                    {storageStatus.wal_frames} / #{storageStatus.last_lsn}
                  </strong>
                </div>
                <div className="stat-card">
                  <span className="stat-label">Last Checkpoint</span>
                  <strong>
                    LSN #{storageStatus.last_checkpoint_lsn} (rev #{storageStatus.last_checkpoint_rev})
                  </strong>
                </div>
                <div className="stat-card">
                  <span className="stat-label">WAL Chain Integrity</span>
                  <strong style={{ color: storageStatus.chain_valid ? '#15803d' : '#dc2626' }}>
                    {storageStatus.chain_valid ? '✓ VALID' : `✗ ${storageStatus.corrupt_frames} CORRUPT`}
                  </strong>
                </div>
                <div className="stat-card">
                  <span className="stat-label">Disk / WAL Bytes</span>
                  <strong>
                    {storageStatus.storage_bytes} B / {storageStatus.wal_bytes} B
                  </strong>
                </div>
              </div>
            )}

            {/* SQLite WAL & PostgreSQL SQL Export */}
            <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', alignItems: 'center' }}>
              <strong>SQL-экспорт:</strong>
              <button
                type="button"
                className="btn-secondary"
                disabled={storageBusy}
                onClick={async () => {
                  setStorageBusy(true);
                  setStorageErr(null);
                  try {
                    const rep = await abrialApi.exportSqlJson(kbId, 'sqlite');
                    setSqlPreview(rep);
                    setStorageMsg(
                      `Сгенерирован SQLite WAL дамп (${rep.facts_rows} фактов, sha256=${rep.sql_sha256.slice(0, 12)}…).`,
                    );
                  } catch (err) {
                    setStorageErr(err instanceof Error ? err.message : 'SQLite export failed');
                  } finally {
                    setStorageBusy(false);
                  }
                }}
              >
                Сгенерировать SQLite WAL (.sql)
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={storageBusy}
                onClick={async () => {
                  setStorageBusy(true);
                  setStorageErr(null);
                  try {
                    const rep = await abrialApi.exportSqlJson(kbId, 'postgres');
                    setSqlPreview(rep);
                    setStorageMsg(
                      `Сгенерирован PostgreSQL дамп (${rep.facts_rows} фактов, sha256=${rep.sql_sha256.slice(0, 12)}…).`,
                    );
                  } catch (err) {
                    setStorageErr(err instanceof Error ? err.message : 'PostgreSQL export failed');
                  } finally {
                    setStorageBusy(false);
                  }
                }}
              >
                Сгенерировать PostgreSQL (.sql)
              </button>
              <a href={abrialApi.exportSqlUrl(kbId, 'sqlite')} download>
                Скачать sqlite.sql
              </a>
              <a href={abrialApi.exportSqlUrl(kbId, 'postgres')} download>
                Скачать postgres.sql
              </a>
            </div>

            {sqlPreview && (
              <pre
                style={{
                  margin: 0,
                  padding: '10px',
                  maxHeight: '220px',
                  overflow: 'auto',
                  fontSize: '0.78rem',
                  background: '#0f172a',
                  color: '#93c5fd',
                  borderRadius: '8px',
                }}
              >
                {sqlPreview.sql}
              </pre>
            )}

            {/* Cryptographically Verified Backup & Restore */}
            <div style={{ display: 'grid', gap: '8px', borderTop: '1px solid rgba(148,163,184,0.3)', paddingTop: '10px' }}>
              <strong>Крипто-бэкап и восстановление (<code>abrial-backup-v1</code> · SHA-256 + Ed25519)</strong>
              <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                <input
                  aria-label="Backup signer ID"
                  type="text"
                  placeholder="Signer ID (опц., напр. ops_lead)"
                  value={backupSignerId}
                  onChange={(e) => setBackupSignerId(e.target.value)}
                />
                <input
                  aria-label="Backup signing passphrase"
                  type="password"
                  placeholder="Ed25519 passphrase (опц.)"
                  value={backupPassphrase}
                  onChange={(e) => setBackupPassphrase(e.target.value)}
                />
                <button
                  type="button"
                  disabled={storageBusy}
                  onClick={async () => {
                    setStorageBusy(true);
                    setStorageErr(null);
                    setStorageMsg(null);
                    try {
                      const bundle = await abrialApi.createStorageBackup(kbId, {
                        signer_id: backupSignerId.trim() || undefined,
                        signing_passphrase: backupPassphrase.trim() || undefined,
                      });
                      const raw = JSON.stringify(bundle, null, 2);
                      setRestoreJsonInput(raw);
                      setStorageMsg(
                        `Создан бэкап abrial-backup-v1 (sha256=${bundle.bundle_sha256.slice(0, 16)}…${bundle.signature_hex ? ', Ed25519 подписан' : ''}).`,
                      );
                    } catch (err) {
                      setStorageErr(err instanceof Error ? err.message : 'Backup export failed');
                    } finally {
                      setStorageBusy(false);
                    }
                  }}
                >
                  Создать крипто-бэкап
                </button>
              </div>
              <textarea
                aria-label="Backup bundle JSON for restore"
                rows={4}
                value={restoreJsonInput}
                onChange={(e) => setRestoreJsonInput(e.target.value)}
                placeholder='Вставьте JSON abrial-backup-v1 для проверки SHA-256/Ed25519 и восстановления...'
                style={{ fontFamily: 'ui-monospace, monospace', fontSize: '0.78rem' }}
              />
              <div>
                <button
                  type="button"
                  disabled={storageBusy || !restoreJsonInput.trim()}
                  onClick={async () => {
                    setStorageBusy(true);
                    setStorageErr(null);
                    setStorageMsg(null);
                    try {
                      const parsed = JSON.parse(restoreJsonInput) as unknown;
                      const res = await abrialApi.restoreStorageBackup(kbId, parsed, detail.revision);
                      setStorageStatus(res.status);
                      setStorageMsg(
                        `Восстановлено из проверенного бэкапа (rev #${res.revision}, sha256=${res.verified_sha256.slice(0, 12)}…, ed25519=${res.ed25519_verified}).`,
                      );
                      onWorkspaceMutated();
                    } catch (err) {
                      setStorageErr(err instanceof Error ? err.message : 'Restore backup failed');
                    } finally {
                      setStorageBusy(false);
                    }
                  }}
                >
                  Проверить и восстановить из Backup
                </button>
              </div>
            </div>
          </div>
        )}
      </section>

      <section className="card" aria-label="v3.5 Engine Tools">
        <div className="section-toolbar">
          <div>
            <h3>v3.5 Engine Tools</h3>
            <p className="hint-inline">
              Logical branches &amp; 3-way semantic merge, static stratification/conflict analysis,
              embedded rule tests, and SHA-256 audit chain verification.
            </p>
          </div>
          <div className="pill-actions">
            <button
              type="button"
              className="btn-secondary"
              disabled={analysisLoading}
              onClick={() => void handleRunAnalysis()}
            >
              {analysisLoading ? 'Analyzing...' : 'Analyze Rules'}
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={testsLoading}
              onClick={() => void handleRunTests()}
            >
              {testsLoading ? 'Running...' : 'Run Tests'}
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={chainLoading}
              onClick={() => void handleVerifyChain()}
            >
              {chainLoading ? 'Verifying...' : 'Verify SHA-256 Chain'}
            </button>
          </div>
        </div>

        <div className="logic-grid" style={{ marginTop: 12 }}>
          <div>
            <h4>Branches &amp; 3-Way Semantic Merge</h4>
            {branchMsg && (
              <div className="success-box inline-alert" role="status">
                {branchMsg}
              </div>
            )}
            <div className="filter-bar" style={{ marginBottom: 8 }}>
              <label className="select-label">
                Active Branch:
                <select
                  aria-label="Active branch"
                  value={activeBranch}
                  disabled={branchBusy || branches.length === 0}
                  onChange={(e) => void handleCheckoutBranch(e.target.value)}
                >
                  {(branches.length > 0
                    ? branches
                    : [{ name: activeBranch, active: true } as BranchRecord]
                  ).map((b) => (
                    <option key={b.name} value={b.name}>
                      {b.name}
                    </option>
                  ))}
                </select>
              </label>
              <form onSubmit={(e) => void handleCreateBranch(e)} className="pill-actions">
                <input
                  type="text"
                  aria-label="New branch name"
                  value={newBranchName}
                  onChange={(e) => setNewBranchName(e.target.value)}
                  placeholder="feature-branch"
                  className="search-input"
                  style={{ maxWidth: 160 }}
                />
                <button type="submit" disabled={branchBusy || !newBranchName.trim()}>
                  Create Branch
                </button>
              </form>
            </div>

            {branches.length > 1 && (
              <div className="filter-bar">
                <label className="select-label">
                  Merge from:
                  <select
                    aria-label="Merge source branch"
                    value={mergeSource}
                    disabled={branchBusy}
                    onChange={(e) => setMergeSource(e.target.value)}
                  >
                    {branches
                      .filter((b) => b.name !== activeBranch)
                      .map((b) => (
                        <option key={b.name} value={b.name}>
                          {b.name}
                        </option>
                      ))}
                  </select>
                </label>
                <label className="select-label">
                  Strategy:
                  <select
                    aria-label="Merge strategy"
                    value={mergeStrategy}
                    disabled={branchBusy}
                    onChange={(e) => setMergeStrategy(e.target.value as MergeStrategy)}
                  >
                    <option value="strict">Strict</option>
                    <option value="ours">Ours</option>
                    <option value="theirs">Theirs</option>
                  </select>
                </label>
                <button
                  type="button"
                  className="btn-ghost"
                  disabled={branchBusy || !mergeSource}
                  onClick={() => void handleMergeBranch(true)}
                >
                  Dry Run
                </button>
                <button
                  type="button"
                  disabled={branchBusy || !mergeSource}
                  onClick={() => void handleMergeBranch(false)}
                >
                  Merge
                </button>
                {mergeSource && mergeSource !== 'main' && (
                  <button
                    type="button"
                    className="btn-danger-sm"
                    disabled={branchBusy}
                    onClick={() => void handleDeleteBranch(mergeSource)}
                  >
                    Delete {mergeSource}
                  </button>
                )}
              </div>
            )}

            {mergeReport && (
              <div className="provenance-panel" style={{ marginTop: 8 }}>
                <strong>
                  Merge {mergeReport.dry_run ? '(Dry Run) ' : ''}
                  {mergeReport.ok ? 'CLEAN' : 'CONFLICT'} ({mergeReport.strategy})
                </strong>
                <p className="hint-inline">
                  Facts: {mergeReport.stats.facts_merged} · Rules: {mergeReport.stats.rules_merged}{' '}
                  · Conflicts: {mergeReport.conflicts.length}
                </p>
                {mergeReport.conflicts.length > 0 && (
                  <ul className="compact-list">
                    {mergeReport.conflicts.map((c, idx) => (
                      <li key={idx}>
                        <span className="tag">{c.kind}</span> <code>{c.entity}</code>: {c.detail}
                        {c.resolved_by ? ` (resolved: ${c.resolved_by})` : ''}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </div>

          <div>
            <h4>Impact, Diagnostics &amp; Integrity</h4>
            <div className="filter-bar" style={{ marginBottom: 8 }}>
              <label className="select-label">
                Impact relation:
                <select
                  aria-label="Impact analysis relation"
                  value={impactRel}
                  onChange={(e) => setImpactRel(e.target.value)}
                >
                  <option value="">All (global)</option>
                  {detail.links
                    .filter((l) => !l.is_nucleo)
                    .map((l) => (
                      <option key={l.id} value={l.name}>
                        {l.name}
                      </option>
                    ))}
                </select>
              </label>
            </div>

            {chainCheck && (
              <div
                className={chainCheck.valid ? 'success-box inline-alert' : 'error-box inline-alert'}
                role="status"
              >
                <strong>
                  SHA-256 Chain: {chainCheck.valid ? 'VALID' : 'BROKEN'}
                </strong>{' '}
                ({chainCheck.checked_entries} signed
                {chainCheck.legacy_entries > 0 ? `, ${chainCheck.legacy_entries} legacy` : ''})
                {chainCheck.head_hash && (
                  <span>
                    {' '}
                    · head <code>{chainCheck.head_hash.slice(0, 14)}…</code>
                  </span>
                )}
                {chainCheck.reason && <span> · {chainCheck.reason}</span>}
              </div>
            )}

            {testReport && (
              <div className="provenance-panel" style={{ marginTop: 8 }}>
                <strong>
                  Embedded Tests: {testReport.passed}/{testReport.total} passed
                  {testReport.failed > 0 ? ` (${testReport.failed} failed)` : ''}
                </strong>
                {testReport.results.length === 0 ? (
                  <p className="hint-inline">No Name:TEST(...) definitions in this workspace.</p>
                ) : (
                  <ul className="compact-list">
                    {testReport.results.map((r) => (
                      <li key={r.name}>
                        <span className={r.passed ? 'tag user-tag' : 'tag'}>
                          {r.passed ? 'PASS' : 'FAIL'}
                        </span>{' '}
                        <code>{r.name}</code>: {r.message}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}

            {analysis && (
              <div className="provenance-panel" style={{ marginTop: 8 }}>
                <div className="badge-row">
                  <span className="pill">
                    Stratified: {analysis.stratified ? 'Yes' : 'No (negative cycle!)'}
                  </span>
                  <span className="pill">Edges: {analysis.edges.length}</span>
                  <span className="pill">Conflicts: {analysis.conflicts.length}</span>
                  <span className="pill">Rule cycles: {analysis.rule_cycles.length}</span>
                </div>
                {analysis.conflicts.length > 0 && (
                  <ul className="compact-list">
                    {analysis.conflicts.map((c, idx) => (
                      <li key={idx}>
                        <code>{c.rule_a}</code> vs <code>{c.rule_b}</code> on{' '}
                        <code>{c.target_relation}</code>: {c.reason}
                      </li>
                    ))}
                  </ul>
                )}
                {analysis.warnings.length > 0 && (
                  <ul className="compact-list">
                    {analysis.warnings.map((w, idx) => (
                      <li key={idx} className="muted">
                        Warning: {w}
                      </li>
                    ))}
                  </ul>
                )}
                {analysis.impact && (
                  <p className="hint-inline">
                    Impact of <code>{analysis.impact.relation}</code>: VRs [
                    {analysis.impact.transitive_vrs.join(', ') || 'none'}], Rules [
                    {analysis.impact.transitive_rules.join(', ') || 'none'}]
                  </p>
                )}
              </div>
            )}
          </div>
        </div>

        <div style={{ marginTop: 14, borderTop: '1px solid #e2e8f0', paddingTop: 12 }}>
          <h3 style={{ marginTop: 0 }}>DB Custom Primitives (CUSTOM_PRIMITIVE)</h3>
          <form onSubmit={handleSaveCustomPrimitive} className="pill-actions" style={{ flexWrap: 'wrap' }}>
            <input
              type="text"
              aria-label="Custom primitive name"
              placeholder="Name (e.g. Tax20)"
              value={primName}
              onChange={(e) => setPrimName(e.target.value)}
            />
            <input
              type="text"
              aria-label="Custom primitive inputs"
              placeholder="IN (e.g. Amt:INT)"
              value={primInputs}
              onChange={(e) => setPrimInputs(e.target.value)}
            />
            <input
              type="text"
              aria-label="Custom primitive output"
              placeholder="OUT (e.g. Res:INT)"
              value={primOutput}
              onChange={(e) => setPrimOutput(e.target.value)}
            />
            <input
              type="text"
              aria-label="Custom primitive expression"
              placeholder="EXPR (e.g. round(Amt * 0.2))"
              value={primExpr}
              onChange={(e) => setPrimExpr(e.target.value)}
              style={{ minWidth: 200 }}
            />
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={primMulti}
                onChange={(e) => setPrimMulti(e.target.checked)}
              />
              MULTI
            </label>
            <button
              type="submit"
              className="btn-secondary"
              disabled={primBusy || !primName.trim() || !primExpr.trim()}
            >
              Save Primitive
            </button>
          </form>
          {primMsg && <p className="hint-inline">{primMsg}</p>}
          {customPrims.length > 0 && (
            <ul className="compact-list" style={{ marginTop: 8 }}>
              {customPrims.map((cp) => (
                <li key={cp.name} className="schema-list-row">
                  <span>
                    <code>{cp.ddl}</code>
                  </span>
                  <button
                    type="button"
                    className="mini-icon-btn danger"
                    aria-label={`Delete primitive ${cp.name}`}
                    disabled={primBusy}
                    onClick={() => void handleDeleteCustomPrimitive(cp.name)}
                  >
                    ×
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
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
              <button
                type="button"
                className="btn-secondary"
                disabled={ukifBusy}
                onClick={() => void handleExportUkif(false)}
              >
                Export UKIF
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={ukifBusy}
                onClick={() => void handleExportUkif(true)}
              >
                Download .ukif.json
              </button>
              <label className="file-upload-btn">
                Import UKIF
                <input
                  type="file"
                  aria-label="Import UKIF JSON file"
                  accept=".json,.ukif.json"
                  onChange={(e) => void handleImportUkifFile(e)}
                />
              </label>
              {exportedDdl !== null && (
                <button type="button" className="btn-secondary" onClick={handleCopyExport}>
                  Copy
                </button>
              )}
            </div>
          </div>
          {copyMessage && <p className="hint-inline">{copyMessage}</p>}
          {ukifMsg && <p className="hint-inline">{ukifMsg}</p>}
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
