import React, { useCallback, useEffect, useState } from 'react';
import {
  BrowserRouter,
  NavLink,
  Navigate,
  Route,
  Routes,
} from 'react-router-dom';
import './App.css';
import {
  abrialApi,
  HealthResponse,
  WorkspaceSummary,
} from './api/client';
import CartridgeIngestWorkbench from './components/CartridgeIngestWorkbench';
import Dialog4Workbench from './components/Dialog4Workbench';
import FactList from './components/FactList';
import HypertableView from './components/HypertableView';
import InnovationLab from './components/InnovationLab';
import KnowledgeGraph from './components/KnowledgeGraph';
import MacroStudio from './components/MacroStudio';
import MatrixGraphWorkbench from './components/MatrixGraphWorkbench';
import RuleStudioDocsWorkbench from './components/RuleStudioDocsWorkbench';
import SemanticSearch from './components/SemanticSearch';
import TrustGovernanceWorkbench from './components/TrustGovernanceWorkbench';
import WorkspaceOverview from './components/WorkspaceOverview';

const BUILTIN_PRESETS = [
  'empty',
  'calendar',
  'family',
  'banking',
  'roget',
  'spec-matrix',
  'doc-cartridge',
] as const;

export const AppShell: React.FC = () => {
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [healthError, setHealthError] = useState(false);
  const [workspaces, setWorkspaces] = useState<WorkspaceSummary[]>([]);
  const [selectedKbId, setSelectedKbId] = useState<string>('');
  const [loadError, setLoadError] = useState<string | null>(null);
  const [refreshTick, setRefreshTick] = useState(0);
  const [historyBusy, setHistoryBusy] = useState(false);
  const [offlineMode, setOfflineMode] = useState(false);
  const [offlineOutboxCount, setOfflineOutboxCount] = useState(0);

  const [showCreateForm, setShowCreateForm] = useState(false);
  const [newName, setNewName] = useState('');
  const [newDescription, setNewDescription] = useState('');
  const [newPreset, setNewPreset] = useState<string>('empty');
  const [newStrictV16, setNewStrictV16] = useState(false);
  const [newDdl, setNewDdl] = useState('');
  const [isCreating, setIsCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);

  const loadHeaderState = useCallback(async () => {
    try {
      const [h, list] = await Promise.all([
        abrialApi.getHealth(),
        abrialApi.listWorkspaces(),
      ]);
      setHealth(h);
      setHealthError(false);
      setWorkspaces(list.knowledge_bases);
      setLoadError(null);
      setSelectedKbId((prev) => {
        if (prev && list.knowledge_bases.some((ws) => ws.id === prev)) {
          return prev;
        }
        return list.knowledge_bases[0]?.id ?? '';
      });
    } catch (err) {
      setHealthError(true);
      setLoadError(
        err instanceof Error ? err.message : 'Unable to reach abrial-server (/api/v1)',
      );
    }
  }, []);

  useEffect(() => {
    void loadHeaderState();
  }, [loadHeaderState, refreshTick]);

  const handleWorkspaceMutated = useCallback(() => {
    setRefreshTick((t) => t + 1);
  }, []);

  const activeWorkspace = workspaces.find((ws) => ws.id === selectedKbId) ?? null;

  const handleHistoryAction = async (action: 'undo' | 'redo' | 'reset') => {
    if (!activeWorkspace) return;
    setHistoryBusy(true);
    setLoadError(null);
    try {
      if (action === 'undo') {
        await abrialApi.undo(activeWorkspace.id, activeWorkspace.revision);
      } else if (action === 'redo') {
        await abrialApi.redo(activeWorkspace.id, activeWorkspace.revision);
      } else {
        await abrialApi.resetWorkspace(activeWorkspace.id, activeWorkspace.revision);
      }
      setRefreshTick((t) => t + 1);
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : `Failed to ${action} workspace`);
    } finally {
      setHistoryBusy(false);
    }
  };

  const handleCreateKb = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newName.trim()) return;
    setIsCreating(true);
    setCreateError(null);
    try {
      const created = await abrialApi.createWorkspace({
        name: newName.trim(),
        description: newDescription.trim(),
        preset: newPreset,
        strict_v16: newStrictV16,
        ddl: newDdl.trim() ? newDdl : undefined,
      });
      setNewName('');
      setNewDescription('');
      setNewPreset('empty');
      setNewStrictV16(false);
      setNewDdl('');
      setShowCreateForm(false);
      setSelectedKbId(created.id);
      setRefreshTick((t) => t + 1);
    } catch (err) {
      setCreateError(err instanceof Error ? err.message : 'Failed to create workspace');
    } finally {
      setIsCreating(false);
    }
  };

  const handleCreateFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      setNewDdl(text);
      if (!newName.trim()) {
        setNewName(file.name.replace(/\.(ab|txt)$/i, ''));
      }
    } catch {
      setCreateError('Failed to read selected .AB file');
    } finally {
      e.target.value = '';
    }
  };

  const handleDeleteCurrentKb = async () => {
    if (!selectedKbId) return;
    setLoadError(null);
    try {
      await abrialApi.deleteWorkspace(selectedKbId);
      setSelectedKbId('');
      setRefreshTick((t) => t + 1);
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : 'Failed to delete workspace');
    }
  };

  return (
    <div className="app">
      <header className="app-header">
        <div className="brand-block">
          <h1>Abrial — Active Semantic Network</h1>
          <span className="brand-tagline">
            Reflexive Nucleo · n-ary LINKs · Bidirectional VR · Backtracking Rules
          </span>
        </div>

        <div className="header-controls">
          <label className="kb-picker">
            <span>Workspace</span>
            <select
              aria-label="Active workspace"
              value={selectedKbId}
              onChange={(e) => setSelectedKbId(e.target.value)}
              disabled={workspaces.length === 0}
            >
              {workspaces.map((ws) => (
                <option key={ws.id} value={ws.id}>
                  {ws.name} ({ws.id})
                </option>
              ))}
            </select>
          </label>

          {activeWorkspace && (
            <div className="history-controls" aria-label="Workspace history controls">
              <span className="rev-pill" title="Current workspace revision">
                rev #{activeWorkspace.revision ?? 1}
              </span>
              <button
                type="button"
                className="btn-header"
                disabled={historyBusy || !activeWorkspace.can_undo}
                title={
                  activeWorkspace.undo_label
                    ? `Undo: ${activeWorkspace.undo_label}`
                    : 'Nothing to undo'
                }
                onClick={() => void handleHistoryAction('undo')}
              >
                Undo
              </button>
              <button
                type="button"
                className="btn-header"
                disabled={historyBusy || !activeWorkspace.can_redo}
                title={
                  activeWorkspace.redo_label
                    ? `Redo: ${activeWorkspace.redo_label}`
                    : 'Nothing to redo'
                }
                onClick={() => void handleHistoryAction('redo')}
              >
                Redo
              </button>
              <button
                type="button"
                className="btn-header"
                disabled={historyBusy}
                title={`Reset workspace to preset '${activeWorkspace.preset}'`}
                onClick={() => void handleHistoryAction('reset')}
              >
                Reset
              </button>
            </div>
          )}

          <button
            type="button"
            className="btn-header"
            onClick={() => {
              setCreateError(null);
              setShowCreateForm((prev) => !prev);
            }}
          >
            {showCreateForm ? 'Close' : '+ New KB'}
          </button>

          {activeWorkspace && workspaces.length > 1 && (
            <button
              type="button"
              className="btn-header-danger"
              onClick={() => void handleDeleteCurrentKb()}
              title={`Delete workspace '${activeWorkspace.id}'`}
            >
              Delete KB
            </button>
          )}

          <button
            type="button"
            className="btn-header"
            title="Toggle Local WASM Offline-First mode (IndexedDB + CRDT)"
            onClick={() => setOfflineMode((prev) => !prev)}
          >
            {offlineMode ? '⚡ Offline WASM' : 'Online'}
            {offlineOutboxCount > 0 ? ` · ${offlineOutboxCount} CRDT` : ''}
          </button>

          <div
            className="status"
            title={
              health
                ? `Engine: ${health.engine} v${health.version} (${health.persistent ? 'Disk persistence active' : 'In-memory mode'})`
                : ''
            }
          >
            <span
              className={`indicator ${!healthError && health?.status === 'healthy' ? 'green' : 'red'}`}
            />
            <span>
              {healthError
                ? 'API Offline'
                : health
                  ? `API ${health.status} · v${health.version}${health.persistent ? ' · Disk' : ''}`
                  : 'Connecting...'}
            </span>
          </div>
        </div>
      </header>

      <nav className="app-nav" aria-label="Primary navigation">
        <NavLink to="/" end className={({ isActive }) => (isActive ? 'active' : '')}>
          Workspace &amp; Schema
        </NavLink>
        <NavLink to="/graph" className={({ isActive }) => (isActive ? 'active' : '')}>
          n-ary Graph
        </NavLink>
        <NavLink to="/query" className={({ isActive }) => (isActive ? 'active' : '')}>
          VR Query &amp; Provenance
        </NavLink>
        <NavLink to="/facts" className={({ isActive }) => (isActive ? 'active' : '')}>
          Facts &amp; Transactions
        </NavLink>
        <NavLink to="/macro" className={({ isActive }) => (isActive ? 'active' : '')}>
          Abris Macro
        </NavLink>
        <NavLink to="/views" className={({ isActive }) => (isActive ? 'active' : '')}>
          Views &amp; Forms
        </NavLink>
        <NavLink to="/lab" className={({ isActive }) => (isActive ? 'active' : '')}>
          Innovation Lab
        </NavLink>
        <NavLink to="/matrix-graph" className={({ isActive }) => (isActive ? 'active' : '')}>
          Matrix ↔ Graph
        </NavLink>
        <NavLink to="/trust" className={({ isActive }) => (isActive ? 'active' : '')}>
          Trust &amp; Provenance
        </NavLink>
        <NavLink to="/dialog4" className={({ isActive }) => (isActive ? 'active' : '')}>
          Dialog 2D &amp; Offline
        </NavLink>
        <NavLink to="/studio" className={({ isActive }) => (isActive ? 'active' : '')}>
          Rule Studio &amp; Docs
        </NavLink>
        <NavLink to="/cartridges" className={({ isActive }) => (isActive ? 'active' : '')}>
          Docs &amp; Cartridges
        </NavLink>
      </nav>

      {showCreateForm && (
        <section className="create-kb-banner" aria-label="Create knowledge base">
          <form onSubmit={handleCreateKb} className="create-kb-form">
            <h3>Create New Abrial Workspace</h3>
            <div className="create-kb-fields">
              <label>
                Name *
                <input
                  type="text"
                  required
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  placeholder="e.g. Supply Chain Model"
                />
              </label>
              <label>
                Preset
                <select value={newPreset} onChange={(e) => setNewPreset(e.target.value)}>
                  {BUILTIN_PRESETS.map((p) => (
                    <option key={p} value={p}>
                      {p}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Description
                <input
                  type="text"
                  value={newDescription}
                  onChange={(e) => setNewDescription(e.target.value)}
                  placeholder="Optional summary"
                />
              </label>
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={newStrictV16}
                  onChange={(e) => setNewStrictV16(e.target.checked)}
                />
                Strict v1.6 mode
              </label>
            </div>
            <div className="full-width-field">
              <div className="section-toolbar">
                <span>Optional initial .AB DDL</span>
                <label className="file-upload-btn">
                  Import .AB file
                  <input
                    type="file"
                    aria-label="Import initial .AB file"
                    accept=".ab,.AB,.txt"
                    onChange={(e) => void handleCreateFileUpload(e)}
                  />
                </label>
              </div>
              <textarea
                rows={3}
                value={newDdl}
                onChange={(e) => setNewDdl(e.target.value)}
                placeholder="Person:CLASS()&#10;Knows:LINK(A:{&Person}, B:{&Person})"
                className="code-textarea"
              />
            </div>
            {createError && <div className="error inline-alert">{createError}</div>}
            <div className="pill-actions">
              <button type="submit" disabled={isCreating || !newName.trim()}>
                {isCreating ? 'Creating...' : 'Create Workspace'}
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setShowCreateForm(false)}
              >
                Cancel
              </button>
            </div>
          </form>
        </section>
      )}

      <main className="app-main">
        {loadError && <div className="error inline-alert">{loadError}</div>}
        <Routes>
          <Route
            path="/"
            element={
              <WorkspaceOverview
                kbId={selectedKbId}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/graph"
            element={
              <KnowledgeGraph
                kbId={selectedKbId}
                currentRevision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/query"
            element={
              <SemanticSearch
                kbId={selectedKbId}
                preset={activeWorkspace?.preset ?? 'empty'}
              />
            }
          />
          <Route path="/search" element={<Navigate to="/query" replace />} />
          <Route
            path="/facts"
            element={
              <FactList
                kbId={selectedKbId}
                preset={activeWorkspace?.preset ?? 'empty'}
                currentRevision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/macro"
            element={
              <MacroStudio
                kbId={selectedKbId}
                preset={activeWorkspace?.preset ?? 'empty'}
                currentRevision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/views"
            element={
              <HypertableView
                kbId={selectedKbId}
                currentRevision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/lab"
            element={
              <InnovationLab
                kbId={selectedKbId}
                currentRevision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/matrix-graph"
            element={
              <MatrixGraphWorkbench
                kbId={selectedKbId}
                currentRevision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/trust"
            element={
              <TrustGovernanceWorkbench
                kbId={selectedKbId}
                revision={activeWorkspace?.revision}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/dialog4"
            element={
              <Dialog4Workbench
                kbId={selectedKbId}
                workspaceName={activeWorkspace?.name}
                preset={activeWorkspace?.preset}
                revision={activeWorkspace?.revision}
                offlineMode={offlineMode}
                onToggleOfflineMode={setOfflineMode}
                onOutboxCountChange={setOfflineOutboxCount}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/studio"
            element={
              <RuleStudioDocsWorkbench
                kbId={selectedKbId}
                workspaceName={activeWorkspace?.name}
                revision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
          <Route
            path="/cartridges"
            element={
              <CartridgeIngestWorkbench
                kbId={selectedKbId}
                workspaceName={activeWorkspace?.name}
                revision={activeWorkspace?.revision}
                refreshKey={refreshTick}
                onWorkspaceMutated={handleWorkspaceMutated}
              />
            }
          />
        </Routes>
      </main>
    </div>
  );
};

function App() {
  return (
    <BrowserRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
      <AppShell />
    </BrowserRouter>
  );
}

export default App;
