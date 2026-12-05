import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ActorKind,
  CrdtConflict,
  CrdtOpInput,
  Dialog4State,
  DraftCell,
} from '../api/client';
import { LocalSyncSummary, offlineRuntime } from '../api/offlineEngine';
import { offlineStore, OfflineWorkspaceRecord } from '../storage/offlineStore';

interface Dialog4WorkbenchProps {
  kbId: string;
  workspaceName?: string;
  preset?: string;
  revision?: number;
  offlineMode: boolean;
  onToggleOfflineMode: (next: boolean) => void;
  onOutboxCountChange?: (count: number) => void;
  onWorkspaceMutated?: () => void;
}

const DEMO_PASSPHRASES: Record<string, string> = {
  analyst_alice: 'demo-alice-2026',
  ai_extractor: 'demo-ai-2026',
  guardian_bob: 'demo-bob-2026',
};

function scoreBadgeColor(score: number): string {
  if (score >= 8.0) return '#15803d';
  if (score >= 5.0) return '#b45309';
  return '#b91c1c';
}

function cellStatusColor(status: DraftCell['status']): string {
  if (status === 'accepted_canon') return '#15803d';
  if (status === 'submitted_review') return '#7c3aed';
  if (status === 'rejected') return '#b91c1c';
  return '#0369a1';
}

export const Dialog4Workbench: React.FC<Dialog4WorkbenchProps> = ({
  kbId,
  workspaceName = kbId,
  preset = 'empty',
  revision,
  offlineMode,
  onToggleOfflineMode,
  onOutboxCountChange,
  onWorkspaceMutated,
}) => {
  const [dialog4, setDialog4] = useState<Dialog4State | null>(null);
  const [seedCache, setSeedCache] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(false);
  const [banner, setBanner] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

  // Command bar
  const [commandInput, setCommandInput] = useState('');
  const [cmdOutput, setCmdOutput] = useState<string[]>([]);
  const [lastElapsedMs, setLastElapsedMs] = useState<number | null>(null);

  // L1 quick say
  const [saySpeaker, setSaySpeaker] = useState<ActorKind>('human');
  const [sayActor, setSayActor] = useState('analyst_alice');
  const [sayText, setSayText] = useState('');

  // L4 quick action
  const [runKind, setRunKind] = useState<'query' | 'event' | 'fetch'>('query');
  const [runExpr, setRunExpr] = useState('');
  const [fetchBack, setFetchBack] = useState(true);

  // Stage 14A: External LLM L1->L2 Bridge & MCP Server integration
  const [llmEndpoint, setLlmEndpoint] = useState('http://127.0.0.1:11434/v1/chat/completions');
  const [llmModel, setLlmModel] = useState('qwen2.5:7b');
  const [llmApiKey, setLlmApiKey] = useState('');
  const [llmFallbackOffline, setLlmFallbackOffline] = useState(true);
  const [llmBusy, setLlmBusy] = useState(false);
  const [llmWarnings, setLlmWarnings] = useState<string[]>([]);
  const [mcpTools, setMcpTools] = useState<Array<{ name: string; description: string }>>([]);
  const [mcpBusy, setMcpBusy] = useState(false);
  const [mcpCopied, setMcpCopied] = useState(false);

  // Offline WASM + IndexedDB + CRDT state
  const [offlineSnap, setOfflineSnap] = useState<OfflineWorkspaceRecord | null>(null);
  const [outboxOps, setOutboxOps] = useState<CrdtOpInput[]>([]);
  const [syncConflicts, setSyncConflicts] = useState<CrdtConflict[]>([]);
  const [lastSync, setLastSync] = useState<LocalSyncSummary | null>(null);
  const [localFactExpr, setLocalFactExpr] = useState('');
  const [localQueryExpr, setLocalQueryExpr] = useState('');
  const [localQueryOut, setLocalQueryOut] = useState<string | null>(null);
  const [localSignMsg, setLocalSignMsg] = useState('abrial-local-attestation-v1');
  const [localSigOut, setLocalSigOut] = useState<string | null>(null);

  const refreshOfflineMeta = useCallback(async () => {
    if (!kbId) return;
    const [snap, outbox] = await Promise.all([
      offlineStore.loadWorkspaceSnapshot(kbId),
      offlineStore.getOutboxOps(kbId),
    ]);
    setOfflineSnap(snap);
    setOutboxOps(outbox);
    onOutboxCountChange?.(outbox.length);
  }, [kbId, onOutboxCountChange]);

  const loadServerDialog4 = useCallback(async () => {
    if (!kbId || offlineMode) return;
    setLoading(true);
    try {
      const res = await abrialApi.getDialog4(kbId);
      setDialog4(res.dialog4);
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Не удалось загрузить состояние Dialog 2D',
      });
    } finally {
      setLoading(false);
    }
  }, [kbId, offlineMode]);

  useEffect(() => {
    void refreshOfflineMeta();
    void loadServerDialog4();
  }, [refreshOfflineMeta, loadServerDialog4, revision]);

  // Automatic background CRDT sync when browser reconnects online!
  useEffect(() => {
    const onOnline = () => {
      if (kbId && outboxOps.length > 0) {
        void offlineRuntime
          .syncWithServer(kbId)
          .then(async (summary) => {
            setLastSync(summary);
            setSyncConflicts(summary.conflicts);
            await refreshOfflineMeta();
            onWorkspaceMutated?.();
          })
          .catch(() => {
            // Keep outbox safely in IndexedDB for manual retry.
          });
      }
    };
    window.addEventListener('online', onOnline);
    return () => window.removeEventListener('online', onOnline);
  }, [kbId, outboxOps.length, refreshOfflineMeta, onWorkspaceMutated]);

  const handleSnapshotOffline = async () => {
    setBanner(null);
    try {
      const { record, elapsedMs } = await offlineRuntime.snapshotFromServer(
        kbId,
        workspaceName,
        preset,
      );
      setOfflineSnap(record);
      setLastElapsedMs(elapsedMs);
      setBanner({
        kind: 'ok',
        text: `Снимок '${record.name}' (rev #${record.revision}) сохранён в ${offlineStore.isPersistentIndexedDb() ? 'IndexedDB' : 'LocalStore'} и загружен в WASM за ${elapsedMs} ms.`,
      });
      await refreshOfflineMeta();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка загрузки WASM / создания офлайн-снимка',
      });
    }
  };

  const handleSyncCrdt = async () => {
    setBanner(null);
    try {
      const summary = await offlineRuntime.syncWithServer(kbId);
      setLastSync(summary);
      setSyncConflicts(summary.conflicts);
      setBanner({
        kind: summary.conflicts.length > 0 ? 'err' : 'ok',
        text: `CRDT Sync завершён: отправлено ${summary.pushedOps} оп., принято с сервера ${summary.appliedRemote}, конфликтов правил: ${summary.conflicts.length} (rev #${summary.revision}).`,
      });
      await refreshOfflineMeta();
      onWorkspaceMutated?.();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка CRDT синхронизации',
      });
    }
  };

  const handleLocalAssertFact = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!localFactExpr.trim()) return;
    setBanner(null);
    try {
      const res = await offlineRuntime.assertLocalFact(kbId, localFactExpr.trim());
      setLastElapsedMs(res.elapsedMs);
      setBanner({
        kind: 'ok',
        text: `Локальный WASM факт принят за ${res.elapsedMs} ms и поставлен в CRDT Outbox (${res.op.op_id}, clock=${res.op.lamport_clock}).`,
      });
      setLocalFactExpr('');
      await refreshOfflineMeta();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Локальный WASM отклонил факт',
      });
    }
  };

  const handleLocalQuery = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!localQueryExpr.trim()) return;
    setBanner(null);
    try {
      const res = await offlineRuntime.execLocalQuery(kbId, localQueryExpr.trim());
      setLastElapsedMs(res.elapsedMs);
      setLocalQueryOut(
        `[${res.elapsedMs} ms local WASM] ${res.rows.length} строк: ` +
          res.rows
            .slice(0, 6)
            .map((r) => JSON.stringify(r.bindings))
            .join(' | '),
      );
    } catch (err) {
      setLocalQueryOut(null);
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка локального WASM запроса',
      });
    }
  };

  const handleLocalSign = async () => {
    setBanner(null);
    try {
      const res = await offlineRuntime.signLocalEd25519(
        'local_guardian',
        'browser-local-key',
        localSignMsg,
      );
      setLastElapsedMs(res.elapsedMs);
      setLocalSigOut(
        `[${res.elapsedMs} ms local WASM Ed25519] pk=${res.publicKeyHex.slice(0, 20)}… sig=${res.signatureHex.slice(0, 28)}…`,
      );
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка локальной Ed25519-подписи в WASM',
      });
    }
  };

  const handleSeedDemo = async () => {
    setBanner(null);
    try {
      const res = await abrialApi.seedDialog4Demo(kbId, revision);
      setDialog4(res.dialog4);
      setSeedCache((prev) => ({ ...prev, ...res.demo_seeds }));
      setBanner({
        kind: 'ok',
        text: 'Демо-сценарий AI2DTab (L1 поток → L2 ячейка с оценкой → L3/L4 FETCH) инициализирован.',
      });
      onWorkspaceMutated?.();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка инициализации демо L1–L4',
      });
    }
  };

  const execCommand = async (rawCmd: string) => {
    const cmd = rawCmd.trim();
    if (!cmd) return;
    setBanner(null);
    try {
      if (offlineMode) {
        const res = await offlineRuntime.execLocalDialog4Command(kbId, cmd, sayActor, saySpeaker);
        setDialog4(res.dialog4);
        setCmdOutput(res.result.output_lines);
        setLastElapsedMs(res.elapsedMs);
        setBanner({
          kind: 'ok',
          text: `[Offline WASM ${res.elapsedMs} ms] ${res.result.summary}`,
        });
      } else {
        const res = await abrialApi.execDialog4Command(
          kbId,
          { command: cmd, actor_id: sayActor, actor_kind: saySpeaker },
          revision,
        );
        setDialog4(res.dialog4);
        setCmdOutput(res.result.output_lines);
        setBanner({ kind: res.result.ok ? 'ok' : 'err', text: res.result.summary });
        onWorkspaceMutated?.();
      }
      setCommandInput('');
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка выполнения команды',
      });
    }
  };

  const handleSay = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!sayText.trim()) return;
    await execCommand(`SAY ${saySpeaker} ${sayActor}: ${sayText.trim()}`);
    setSayText('');
  };

  const handleDistill = async () => {
    setBanner(null);
    try {
      const res = await abrialApi.distillDialog4(kbId, { actor_id: 'ai_extractor' }, revision);
      setDialog4(res.dialog4);
      setBanner({
        kind: 'ok',
        text: `Дистилляция L1 → L2: просканировано ${res.report.scanned_messages} реплик, создано ${res.report.planted_count} черновиков (Machine Draft).`,
      });
      onWorkspaceMutated?.();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка дистилляции L1 → L2',
      });
    }
  };

  const handleDistillLlm = async () => {
    setBanner(null);
    setLlmBusy(true);
    setLlmWarnings([]);
    try {
      const res = await abrialApi.distillDialog4Llm(
        kbId,
        {
          endpoint_url: llmEndpoint.trim() || undefined,
          model: llmModel.trim() || 'qwen2.5:7b',
          api_key: llmApiKey.trim() || undefined,
          actor_id: 'llm_distiller',
          fallback_offline: llmFallbackOffline,
        },
        revision,
      );
      setDialog4(res.dialog4);
      setLlmWarnings(res.warnings);
      setBanner({
        kind: 'ok',
        text: `LLM-дистилляция (${res.provider}, ${res.model}): создано ${res.planted_count} L2 Machine Draft ячейки${res.fallback_used ? ' (использован offline-fallback)' : ''}.`,
      });
      onWorkspaceMutated?.();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка LLM-дистилляции L1 → L2',
      });
    } finally {
      setLlmBusy(false);
    }
  };

  const handleProbeMcpTools = async () => {
    setMcpBusy(true);
    setBanner(null);
    try {
      const rpc = await abrialApi.callMcpRpc(
        { jsonrpc: '2.0', id: 1, method: 'tools/list' },
        kbId,
      );
      const result = rpc.result as { tools?: Array<{ name: string; description: string }> } | undefined;
      const list = result?.tools ?? [];
      setMcpTools(list);
      setBanner({
        kind: 'ok',
        text: `MCP JSON-RPC активен (/api/v1/kb/${kbId}/mcp): доступно ${list.length} инструментов (Machine Draft-only).`,
      });
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка проверки MCP tools/list',
      });
    } finally {
      setMcpBusy(false);
    }
  };

  const handleAcceptCell = async (
    cell: DraftCell,
    reviewerId?: string,
  ) => {
    setBanner(null);
    const authorSeed = seedCache[cell.author_id];
    const authorPass = DEMO_PASSPHRASES[cell.author_id] ?? 'demo-ai-2026';
    const revSeed = reviewerId ? seedCache[reviewerId] : undefined;
    const revPass = reviewerId ? DEMO_PASSPHRASES[reviewerId] ?? 'demo-bob-2026' : undefined;
    try {
      const res = await abrialApi.acceptDialog4Cell(
        kbId,
        cell.cell_id,
        {
          ...(authorSeed ? { author_seed_hex: authorSeed } : { author_passphrase: authorPass }),
          ...(reviewerId
            ? {
                reviewer_id: reviewerId,
                ...(revSeed ? { reviewer_seed_hex: revSeed } : { reviewer_passphrase: revPass }),
                review_note: `Promoted from L2 ${cell.cell_id} into L3 Canon`,
              }
            : {}),
        },
        revision,
      );
      setDialog4(res.dialog4);
      setBanner({
        kind: 'ok',
        text:
          res.cell.status === 'accepted_canon'
            ? `Ячейка ${res.cell.cell_id} утверждена в L3 CANON подписью Human Guardian '${reviewerId}' (фактов: ${res.cell.applied_fact_ids.length}).`
            : `Ячейка ${res.cell.cell_id} отправлена в Stage 11 Draft (${res.cell.linked_proposal_id}) — ожидает Human Guardian.`,
      });
      onWorkspaceMutated?.();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Шлюз отклонил ACCEPT ячейки',
      });
    }
  };

  const handleRunAction = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!runExpr.trim()) return;
    setBanner(null);
    try {
      const res = await abrialApi.runDialog4Action(
        kbId,
        { kind: runKind, expr: runExpr.trim(), actor_id: sayActor, fetch_to_l1: fetchBack },
        revision,
      );
      setDialog4(res.dialog4);
      setBanner({
        kind: res.action.ok ? 'ok' : 'err',
        text: `${res.action.summary}${res.fetched_message ? ` (возвращено в L1 как ${res.fetched_message.id})` : ''}`,
      });
      onWorkspaceMutated?.();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка выполнения L4 действия',
      });
    }
  };

  const cellsByCoord = new Map<string, DraftCell[]>();
  for (const c of dialog4?.cells ?? []) {
    const k = `${c.row_label}::${c.col_label}`;
    const list = cellsByCoord.get(k) ?? [];
    list.push(c);
    cellsByCoord.set(k, list);
  }

  return (
    <section className="panel" aria-label="4-Beat AI2DTab Dialog and Offline-First WASM">
      <div className="panel-header" style={{ flexWrap: 'wrap', gap: '0.65rem' }}>
        <div>
          <h2>Dialog 2D (L1–L4) &amp; Offline-First WASM</h2>
          <p className="panel-subtitle">
            Единый Rust-движок <code>abrial_wasm.wasm</code> + <code>IndexedDB</code> + <code>Lamport CRDT</code> ·
            4-тактный цикл <code>L1 → PLANT → L2 → ACCEPT (Ed25519) → L3 → RUN/FETCH → L4</code>
          </p>
        </div>
        <div style={{ display: 'flex', gap: '0.45rem', flexWrap: 'wrap', alignItems: 'center' }}>
          <button
            type="button"
            className={offlineMode ? 'btn-primary' : 'btn-secondary'}
            aria-pressed={offlineMode}
            onClick={() => onToggleOfflineMode(!offlineMode)}
          >
            {offlineMode ? 'Режим: Offline (Local WASM)' : 'Режим: Online (Server)'}
          </button>
          <button type="button" className="btn-secondary" onClick={() => void handleSnapshotOffline()}>
            Снимок в Offline (IndexedDB)
          </button>
          <button type="button" className="btn-secondary" onClick={() => void handleSyncCrdt()}>
            Синхронизировать CRDT ({outboxOps.length})
          </button>
          {!offlineMode && (
            <button type="button" className="btn-primary" onClick={() => void handleSeedDemo()}>
              Заполнить демо L1–L4
            </button>
          )}
        </div>
      </div>

      {/* Offline-First WASM + IndexedDB Status Strip */}
      <div
        style={{
          display: 'grid',
          gap: '0.65rem',
          padding: '0.75rem 0.9rem',
          borderRadius: '10px',
          border: `1px solid ${offlineMode ? 'rgba(217,119,6,0.55)' : 'rgba(14,165,233,0.4)'}`,
          marginBottom: '0.9rem',
          fontSize: '0.84rem',
        }}
      >
        <div style={{ display: 'flex', gap: '0.8rem', flexWrap: 'wrap', alignItems: 'center' }}>
          <strong>
            {offlineMode ? '⚡ Local WASM Offline Mode активен' : '🌐 Online Server Mode'}
          </strong>
          <span>
            Хранилище: <code>{offlineStore.isPersistentIndexedDb() ? 'IndexedDB' : 'MemoryFallback'}</code>
          </span>
          <span>
            Снимок: {offlineSnap ? `rev #${offlineSnap.revision} (clock ${offlineSnap.lamportClock})` : 'не создан'}
          </span>
          <span>
            CRDT Outbox: <strong>{outboxOps.length}</strong> оп.
          </span>
          {lastElapsedMs !== null && (
            <span>
              Последняя локальная операция: <strong>{lastElapsedMs} ms</strong>
            </span>
          )}
          {lastSync && (
            <span>
              Последний sync: pushed {lastSync.pushedOps}, remote {lastSync.appliedRemote}
            </span>
          )}
        </div>

        {/* Local WASM Sandbox Tools (Fact + Query + Client-side Ed25519) */}
        <div style={{ display: 'flex', gap: '0.55rem', flexWrap: 'wrap', alignItems: 'center' }}>
          <form onSubmit={handleLocalAssertFact} style={{ display: 'flex', gap: '0.35rem', flex: 1, minWidth: '240px' }}>
            <input
              aria-label="Local WASM assert fact"
              type="text"
              value={localFactExpr}
              onChange={(e) => setLocalFactExpr(e.target.value)}
              placeholder='Локальный факт в WASM -> CRDT Outbox (напр. Balance(Bob, 80))'
              style={{ flex: 1 }}
            />
            <button type="submit" className="btn-secondary">
              + Local Fact
            </button>
          </form>
          <form onSubmit={handleLocalQuery} style={{ display: 'flex', gap: '0.35rem', flex: 1, minWidth: '220px' }}>
            <input
              aria-label="Local WASM query"
              type="text"
              value={localQueryExpr}
              onChange={(e) => setLocalQueryExpr(e.target.value)}
              placeholder="Локальный WASM запрос (<1 ms)"
              style={{ flex: 1 }}
            />
            <button type="submit" className="btn-secondary">
              Local Query
            </button>
          </form>
          <div style={{ display: 'flex', gap: '0.35rem', alignItems: 'center' }}>
            <input
              aria-label="Local Ed25519 message"
              type="text"
              value={localSignMsg}
              onChange={(e) => setLocalSignMsg(e.target.value)}
              style={{ width: '175px' }}
            />
            <button type="button" className="btn-secondary" onClick={() => void handleLocalSign()}>
              Подписать Ed25519 в WASM
            </button>
          </div>
        </div>
        {localQueryOut && (
          <div>
            <code>{localQueryOut}</code>
          </div>
        )}
        {localSigOut && (
          <div>
            <code>{localSigOut}</code>
          </div>
        )}
        {syncConflicts.length > 0 && (
          <div style={{ color: '#b91c1c' }}>
            <strong>Конфликты правил при CRDT Sync ({syncConflicts.length}):</strong>
            <ul style={{ margin: '0.2rem 0 0' }}>
              {syncConflicts.map((c) => (
                <li key={c.op_id}>
                  <code>{c.op_id}</code> ({c.peer_id}): {c.reason}
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>

      {banner && (
        <div
          className={banner.kind === 'err' ? 'error inline-alert' : 'inline-alert'}
          style={
            banner.kind === 'ok'
              ? {
                  border: '1px solid rgba(21,128,61,0.5)',
                  borderRadius: '8px',
                  padding: '0.55rem 0.8rem',
                  marginBottom: '0.85rem',
                  color: '#15803d',
                }
              : undefined
          }
        >
          {banner.text}
        </div>
      )}

      {/* ==================== SAFE AI2DTAB COMMAND BAR ==================== */}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void execCommand(commandInput);
        }}
        style={{
          border: '1px solid rgba(148,163,184,0.35)',
          borderRadius: '10px',
          padding: '0.75rem',
          marginBottom: '1rem',
        }}
      >
        <div style={{ display: 'flex', gap: '0.45rem', flexWrap: 'wrap', marginBottom: '0.45rem' }}>
          <input
            aria-label="AI2DTab command bar"
            type="text"
            value={commandInput}
            onChange={(e) => setCommandInput(e.target.value)}
            placeholder="SAY | PLANT Row | Col | DDL | Note | LOOK | GRID | COUNTIF score>=8.0 | ACCEPT c-0001 | RUN | FETCH"
            style={{ flex: 1, minWidth: '280px', fontFamily: 'ui-monospace, monospace' }}
          />
          <button type="submit" className="btn-primary" disabled={!commandInput.trim()}>
            Выполнить команду
          </button>
        </div>
        <div style={{ display: 'flex', gap: '0.35rem', flexWrap: 'wrap', fontSize: '0.78rem' }}>
          {[
            'GRID',
            'COUNTIF valid=true',
            'COUNTIF score>=8.0',
            'LOOK c-0001',
            'FETCH CLASS(X)',
          ].map((presetCmd) => (
            <button
              key={presetCmd}
              type="button"
              className="btn-secondary"
              style={{ padding: '0.18rem 0.5rem', fontSize: '0.76rem' }}
              onClick={() => void execCommand(presetCmd)}
            >
              {presetCmd}
            </button>
          ))}
        </div>
        {cmdOutput.length > 0 && (
          <pre style={{ margin: '0.5rem 0 0', fontSize: '0.78rem', overflowX: 'auto' }}>
            {cmdOutput.join('\n')}
          </pre>
        )}
      </form>

      {/* ==================== 3-COLUMN L1 -> L2 -> L3/L4 WORKBENCH ==================== */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(310px, 1fr))',
          gap: '1rem',
        }}
      >
        {/* COLUMN 1: L1 STREAM */}
        <div
          style={{
            border: '1px solid rgba(148,163,184,0.35)',
            borderRadius: '10px',
            padding: '0.8rem',
            display: 'grid',
            gap: '0.6rem',
            alignContent: 'start',
          }}
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '0.4rem' }}>
            <strong>L1 · Лента диалога ({dialog4?.stream.length ?? 0})</strong>
            {!offlineMode && (
              <button
                type="button"
                className="btn-primary"
                style={{ fontSize: '0.78rem', padding: '0.25rem 0.55rem' }}
                onClick={() => void handleDistill()}
              >
                Дистиллировать L1 → L2
              </button>
            )}
          </div>

          <form onSubmit={handleSay} style={{ display: 'grid', gap: '0.4rem' }}>
            <div style={{ display: 'flex', gap: '0.35rem' }}>
              <select
                aria-label="L1 speaker kind"
                value={saySpeaker}
                onChange={(e) => setSaySpeaker(e.target.value as ActorKind)}
              >
                <option value="human">human</option>
                <option value="machine">machine</option>
              </select>
              <input
                aria-label="L1 actor id"
                type="text"
                value={sayActor}
                onChange={(e) => setSayActor(e.target.value)}
                style={{ flex: 1 }}
              />
            </div>
            <div style={{ display: 'flex', gap: '0.35rem' }}>
              <input
                aria-label="L1 message text"
                type="text"
                value={sayText}
                onChange={(e) => setSayText(e.target.value)}
                placeholder="Заметка, цитата или DDL: ..."
                style={{ flex: 1 }}
              />
              <button type="submit" className="btn-secondary" disabled={!sayText.trim()}>
                SAY
              </button>
            </div>
          </form>

          <div style={{ display: 'grid', gap: '0.45rem', maxHeight: '360px', overflowY: 'auto' }}>
            {(dialog4?.stream ?? []).map((m) => (
              <div
                key={m.id}
                style={{
                  border: '1px solid rgba(148,163,184,0.28)',
                  borderRadius: '8px',
                  padding: '0.5rem 0.65rem',
                  fontSize: '0.82rem',
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', opacity: 0.8 }}>
                  <span>
                    <code>{m.id}</code> <strong>{m.actor_id}</strong> ({m.speaker})
                  </span>
                  {m.source_query && <span style={{ color: '#15803d', fontWeight: 700 }}>FETCH</span>}
                </div>
                <div style={{ marginTop: '0.25rem' }}>{m.text}</div>
              </div>
            ))}
            {(dialog4?.stream.length ?? 0) === 0 && !loading && (
              <span style={{ opacity: 0.7, fontSize: '0.83rem' }}>
                Лента пуста — нажмите «Заполнить демо L1–L4» или отправьте `SAY`.
              </span>
            )}
          </div>
        </div>

        {/* COLUMN 2: L2 2D DRAFT PLANE */}
        <div
          style={{
            border: '1px solid rgba(148,163,184,0.35)',
            borderRadius: '10px',
            padding: '0.8rem',
            display: 'grid',
            gap: '0.6rem',
            alignContent: 'start',
          }}
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <strong>
              L2 · Плоскость черновиков ({dialog4?.cells.length ?? 0}, avg{' '}
              {(dialog4?.avg_score_10 ?? 0).toFixed(1)}/10)
            </strong>
          </div>

          {dialog4 && dialog4.rows.length > 0 && dialog4.cols.length > 0 && (
            <div style={{ overflowX: 'auto' }}>
              <table className="data-table" style={{ fontSize: '0.78rem' }}>
                <thead>
                  <tr>
                    <th>Row \ Col</th>
                    {dialog4.cols.map((col) => (
                      <th key={col}>{col}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {dialog4.rows.map((row) => (
                    <tr key={row}>
                      <td>
                        <strong>{row}</strong>
                      </td>
                      {dialog4.cols.map((col) => {
                        const list = cellsByCoord.get(`${row}::${col}`) ?? [];
                        return (
                          <td key={col} style={{ textAlign: 'center' }}>
                            {list.length === 0 ? (
                              <span style={{ opacity: 0.35 }}>·</span>
                            ) : (
                              list.map((c) => (
                                <span
                                  key={c.cell_id}
                                  style={{
                                    display: 'inline-block',
                                    background: scoreBadgeColor(c.score_10),
                                    color: '#fff',
                                    borderRadius: '5px',
                                    padding: '0.1rem 0.35rem',
                                    margin: '0.1rem',
                                    fontWeight: 700,
                                  }}
                                >
                                  {c.cell_id} ({c.score_10.toFixed(1)})
                                </span>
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
          )}

          <div style={{ display: 'grid', gap: '0.55rem' }}>
            {(dialog4?.cells ?? []).map((cell) => (
              <div
                key={cell.cell_id}
                style={{
                  border: '1px solid rgba(148,163,184,0.3)',
                  borderRadius: '8px',
                  padding: '0.55rem 0.7rem',
                  fontSize: '0.82rem',
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: '0.35rem', flexWrap: 'wrap' }}>
                  <span>
                    <code>{cell.cell_id}</code> <strong>{cell.title}</strong>
                  </span>
                  <span style={{ display: 'inline-flex', gap: '0.3rem' }}>
                    <span
                      style={{
                        background: scoreBadgeColor(cell.score_10),
                        color: '#fff',
                        borderRadius: '5px',
                        padding: '0.08rem 0.4rem',
                        fontWeight: 700,
                      }}
                    >
                      {cell.score_10.toFixed(1)}/10
                    </span>
                    <span
                      style={{
                        background: cellStatusColor(cell.status),
                        color: '#fff',
                        borderRadius: '5px',
                        padding: '0.08rem 0.4rem',
                        fontWeight: 700,
                      }}
                    >
                      {cell.status}
                    </span>
                  </span>
                </div>
                <pre style={{ margin: '0.35rem 0', fontSize: '0.76rem', overflowX: 'auto' }}>
                  {cell.candidate_ddl}
                </pre>
                <div style={{ opacity: 0.8, marginBottom: '0.4rem' }}>
                  Автор: <code>{cell.author_id}</code> ({cell.author_kind}) · Dry-run:{' '}
                  <strong>{cell.dry_run_ok ? '✓ OK' : `✗ ${cell.dry_run_error ?? 'err'}`}</strong>
                  {cell.linked_proposal_id && ` · ${cell.linked_proposal_id}`}
                </div>
                {!offlineMode && cell.status !== 'accepted_canon' && (
                  <div style={{ display: 'flex', gap: '0.35rem', flexWrap: 'wrap' }}>
                    <button
                      type="button"
                      className="btn-secondary"
                      style={{ fontSize: '0.76rem', padding: '0.2rem 0.45rem' }}
                      onClick={() => void handleAcceptCell(cell)}
                    >
                      ACCEPT → Draft
                    </button>
                    <button
                      type="button"
                      className="btn-primary"
                      style={{ fontSize: '0.76rem', padding: '0.2rem 0.45rem' }}
                      onClick={() => void handleAcceptCell(cell, 'guardian_bob')}
                    >
                      ACCEPT → L3 Canon (Guardian)
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      style={{ fontSize: '0.76rem', padding: '0.2rem 0.45rem' }}
                      onClick={() => void handleAcceptCell(cell, 'ai_extractor')}
                    >
                      Тест: ИИ → Canon
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>

        {/* COLUMN 3: L3/L4 ACTION & FETCH */}
        <div
          style={{
            border: '1px solid rgba(148,163,184,0.35)',
            borderRadius: '10px',
            padding: '0.8rem',
            display: 'grid',
            gap: '0.6rem',
            alignContent: 'start',
          }}
        >
          <strong>L3/L4 · Исполнение (RUN) и возврат (FETCH)</strong>
          {!offlineMode && (
            <form onSubmit={handleRunAction} style={{ display: 'grid', gap: '0.45rem' }}>
              <div style={{ display: 'flex', gap: '0.35rem' }}>
                <select
                  aria-label="L4 action kind"
                  value={runKind}
                  onChange={(e) => setRunKind(e.target.value as 'query' | 'event' | 'fetch')}
                >
                  <option value="query">query</option>
                  <option value="event">event</option>
                  <option value="fetch">fetch</option>
                </select>
                <input
                  aria-label="L4 action expression"
                  type="text"
                  value={runExpr}
                  onChange={(e) => setRunExpr(e.target.value)}
                  placeholder="Напр.: ReachesVia(UI_SaveBtn, D_DbRecord)"
                  style={{ flex: 1 }}
                />
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <label style={{ fontSize: '0.8rem', display: 'inline-flex', gap: '0.3rem' }}>
                  <input
                    type="checkbox"
                    checked={fetchBack}
                    onChange={(e) => setFetchBack(e.target.checked)}
                  />
                  Вернуть результат в L1 (FETCH)
                </label>
                <button type="submit" className="btn-primary" disabled={!runExpr.trim()}>
                  RUN
                </button>
              </div>
            </form>
          )}

          <div style={{ display: 'grid', gap: '0.45rem', maxHeight: '360px', overflowY: 'auto' }}>
            {(dialog4?.actions ?? []).map((a) => (
              <div
                key={a.action_id}
                style={{
                  border: `1px solid ${a.ok ? 'rgba(21,128,61,0.35)' : 'rgba(220,38,38,0.45)'}`,
                  borderRadius: '8px',
                  padding: '0.5rem 0.65rem',
                  fontSize: '0.8rem',
                }}
              >
                <div>
                  <code>{a.action_id}</code> <strong>{a.kind.toUpperCase()}</strong>{' '}
                  <code>{a.expr}</code>
                </div>
                <div style={{ opacity: 0.85, marginTop: '0.2rem' }}>{a.summary}</div>
                {a.output_preview && (
                  <pre style={{ margin: '0.25rem 0 0', fontSize: '0.75rem', overflowX: 'auto' }}>
                    {a.output_preview}
                  </pre>
                )}
              </div>
            ))}
            {(dialog4?.actions.length ?? 0) === 0 && (
              <span style={{ opacity: 0.7, fontSize: '0.83rem' }}>
                Журнал L4 пуст — запустите `RUN` или `FETCH`.
              </span>
            )}
          </div>
        </div>
      </div>

      {/* ==================== STAGE 14A: EXTERNAL LLM BRIDGE & MCP SERVER ==================== */}
      {!offlineMode && (
        <div
          style={{
            marginTop: '1rem',
            border: '1px solid rgba(124,58,237,0.45)',
            borderRadius: '10px',
            padding: '0.85rem 1rem',
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))',
            gap: '1rem',
            fontSize: '0.84rem',
          }}
        >
          {/* Left: OpenAI-Compatible LLM Bridge (L1 -> L2 Machine Drafts) */}
          <div style={{ display: 'grid', gap: '0.5rem', alignContent: 'start' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '0.5rem', flexWrap: 'wrap' }}>
              <strong>LLM-коннектор (L1 → L2 Machine Drafts · Stage 14A)</strong>
              <div style={{ display: 'flex', gap: '0.3rem', flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn-secondary"
                  style={{ fontSize: '0.74rem', padding: '0.18rem 0.45rem' }}
                  onClick={() => {
                    setLlmEndpoint('http://127.0.0.1:11434/v1/chat/completions');
                    setLlmModel('qwen2.5:7b');
                  }}
                >
                  Ollama
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  style={{ fontSize: '0.74rem', padding: '0.18rem 0.45rem' }}
                  onClick={() => {
                    setLlmEndpoint('http://127.0.0.1:1234/v1/chat/completions');
                    setLlmModel('local-model');
                  }}
                >
                  LM Studio
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  style={{ fontSize: '0.74rem', padding: '0.18rem 0.45rem' }}
                  onClick={() => {
                    setLlmEndpoint('');
                    setLlmModel('deterministic-offline');
                  }}
                >
                  Offline
                </button>
              </div>
            </div>
            <input
              aria-label="LLM OpenAI-compatible endpoint URL"
              type="text"
              value={llmEndpoint}
              onChange={(e) => setLlmEndpoint(e.target.value)}
              placeholder="http://127.0.0.1:11434/v1/chat/completions (пусто = offline)"
              style={{ fontFamily: 'ui-monospace, monospace', fontSize: '0.8rem' }}
            />
            <div style={{ display: 'flex', gap: '0.4rem', flexWrap: 'wrap' }}>
              <input
                aria-label="LLM model name"
                type="text"
                value={llmModel}
                onChange={(e) => setLlmModel(e.target.value)}
                placeholder="Модель (напр. qwen2.5:7b)"
                style={{ flex: 1, minWidth: '130px' }}
              />
              <input
                aria-label="LLM optional API key"
                type="password"
                value={llmApiKey}
                onChange={(e) => setLlmApiKey(e.target.value)}
                placeholder="API Key (опц., только в памяти)"
                style={{ flex: 1, minWidth: '140px' }}
              />
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '0.5rem', flexWrap: 'wrap' }}>
              <label style={{ display: 'inline-flex', gap: '0.3rem', alignItems: 'center', fontSize: '0.8rem' }}>
                <input
                  type="checkbox"
                  checked={llmFallbackOffline}
                  onChange={(e) => setLlmFallbackOffline(e.target.checked)}
                />
                Fallback на offline-дистиллятор при недоступности LLM
              </label>
              <button
                type="button"
                className="btn-primary"
                disabled={llmBusy}
                onClick={() => void handleDistillLlm()}
              >
                {llmBusy ? 'Дистилляция…' : 'Дистиллировать через LLM (Draft)'}
              </button>
            </div>
            {llmWarnings.length > 0 && (
              <ul style={{ margin: '0.2rem 0 0', paddingLeft: '1.1rem', color: '#d97706', fontSize: '0.78rem' }}>
                {llmWarnings.map((w, idx) => (
                  <li key={idx}>{w}</li>
                ))}
              </ul>
            )}
          </div>

          {/* Right: MCP 2024-11-05 Server (stdio + Streamable HTTP) */}
          <div style={{ display: 'grid', gap: '0.5rem', alignContent: 'start' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '0.5rem', flexWrap: 'wrap' }}>
              <strong>MCP-сервер (JSON-RPC 2.0 · stdio + HTTP)</strong>
              <div style={{ display: 'flex', gap: '0.35rem' }}>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={mcpBusy}
                  onClick={() => void handleProbeMcpTools()}
                >
                  {mcpBusy ? 'Проверка…' : 'Проверить MCP tools/list'}
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => {
                    const snippet = JSON.stringify(
                      {
                        mcpServers: {
                          abrial: {
                            command: 'abrial',
                            args: ['mcp', 'workspace.ab'],
                            httpUrl: `${window.location.origin}/api/v1/kb/${kbId}/mcp`,
                          },
                        },
                      },
                      null,
                      2,
                    );
                    void navigator.clipboard?.writeText(snippet);
                    setMcpCopied(true);
                    setTimeout(() => setMcpCopied(false), 1800);
                  }}
                >
                  {mcpCopied ? '✓ Скопировано' : 'Копировать MCP-конфиг'}
                </button>
              </div>
            </div>
            <div style={{ opacity: 0.85, fontSize: '0.79rem' }}>
              HTTP endpoint: <code>POST /api/v1/kb/{kbId}/mcp</code> · CLI stdio:{' '}
              <code>abrial mcp workspace.ab</code> · Политика:{' '}
              <strong>только чтение и L2/Trust Drafts (Canon заблокирован)</strong>.
            </div>
            {mcpTools.length > 0 && (
              <div style={{ display: 'flex', gap: '0.35rem', flexWrap: 'wrap' }}>
                {mcpTools.map((t) => (
                  <code
                    key={t.name}
                    title={t.description}
                    style={{
                      padding: '0.16rem 0.45rem',
                      borderRadius: '6px',
                      border: '1px solid rgba(124,58,237,0.45)',
                      fontSize: '0.75rem',
                    }}
                  >
                    {t.name}
                  </code>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </section>
  );
};

export default Dialog4Workbench;
