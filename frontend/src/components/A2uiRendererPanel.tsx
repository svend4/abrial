import React, { useCallback, useEffect, useState } from 'react';
import {
  A2uiCatalog,
  A2uiComponentNode,
  A2uiSurfaceBundle,
  A2uiValidationReport,
  abrialApi,
} from '../api/client';

interface A2uiRendererPanelProps {
  kbId: string;
  revision?: number;
  onWorkspaceMutated?: () => void;
}

interface RpcTraceEntry {
  callId: string;
  caller: 'renderer' | 'agent';
  fnName: string;
  ok: boolean;
  httpStatus: number;
  summary: string;
}

function getAtPointer(root: Record<string, unknown>, pointer: string): unknown {
  if (!pointer || pointer === '/') return root;
  const parts = pointer
    .replace(/^\//, '')
    .split('/')
    .map((p) => p.replace(/~1/g, '/').replace(/~0/g, '~'));
  let cur: unknown = root;
  for (const seg of parts) {
    if (cur && typeof cur === 'object' && seg in (cur as Record<string, unknown>)) {
      cur = (cur as Record<string, unknown>)[seg];
    } else {
      return undefined;
    }
  }
  return cur;
}

function setAtPointer(
  root: Record<string, unknown>,
  pointer: string,
  value: unknown,
): Record<string, unknown> {
  if (!pointer || pointer === '/') {
    return value && typeof value === 'object' ? { ...(value as Record<string, unknown>) } : root;
  }
  const parts = pointer
    .replace(/^\//, '')
    .split('/')
    .map((p) => p.replace(/~1/g, '/').replace(/~0/g, '~'));
  const clone: Record<string, unknown> = { ...root };
  let cur: Record<string, unknown> = clone;
  for (let i = 0; i < parts.length - 1; i++) {
    const seg = parts[i];
    const next = cur[seg];
    cur[seg] = next && typeof next === 'object' && !Array.isArray(next) ? { ...(next as Record<string, unknown>) } : {};
    cur = cur[seg] as Record<string, unknown>;
  }
  cur[parts[parts.length - 1]] = value;
  return clone;
}

function resolveBinding(val: unknown, dm: Record<string, unknown>): unknown {
  if (val && typeof val === 'object' && !Array.isArray(val)) {
    const obj = val as Record<string, unknown>;
    if (typeof obj['@path'] === 'string') {
      return getAtPointer(dm, obj['@path']);
    }
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(obj)) {
      out[k] = resolveBinding(v, dm);
    }
    return out;
  }
  return val;
}

function downloadJson(filename: string, content: string) {
  const blob = new Blob([content], { type: 'application/a2ui+json;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

const A2uiRendererPanel: React.FC<A2uiRendererPanelProps> = ({
  kbId,
  revision,
  onWorkspaceMutated,
}) => {
  const [catalogs, setCatalogs] = useState<A2uiCatalog[]>([]);
  const [preset, setPreset] = useState<'overview' | 'l2_review' | 'formal_audit' | 'entity_form'>(
    'overview',
  );
  const [className, setClassName] = useState('');
  const [signerId, setSignerId] = useState('abrial_kernel');
  const [signingPassphrase, setSigningPassphrase] = useState('a2ui-seal-v1');

  const [bundle, setBundle] = useState<A2uiSurfaceBundle | null>(null);
  const [components, setComponents] = useState<Record<string, A2uiComponentNode>>({});
  const [rootId, setRootId] = useState<string>('root');
  const [dataModel, setDataModel] = useState<Record<string, unknown>>({});
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [rpcBusy, setRpcBusy] = useState<string | null>(null);
  const [rpcLog, setRpcLog] = useState<RpcTraceEntry[]>([]);
  const [lastRpcResult, setLastRpcResult] = useState<string | null>(null);

  const [inspectorTab, setInspectorTab] = useState<'catalogs' | 'redaction' | 'wire'>('catalogs');
  const [wireJson, setWireJson] = useState('');
  const [valReport, setValReport] = useState<A2uiValidationReport | null>(null);
  const [valBusy, setValBusy] = useState(false);

  const loadCatalogs = useCallback(async () => {
    try {
      const res = await abrialApi.getA2uiCatalogs();
      setCatalogs(res.catalogs);
    } catch {
      // ignore initial catalog load error until surface loads
    }
  }, []);

  const loadSurface = useCallback(
    async (presetOverride?: 'overview' | 'l2_review' | 'formal_audit' | 'entity_form') => {
      if (!kbId) return;
      const targetPreset = presetOverride ?? preset;
      setLoading(true);
      setError(null);
      try {
        const res = await abrialApi.generateA2uiSurface(kbId, {
          preset: targetPreset,
          class_name: className.trim() || undefined,
          signer_id: signerId.trim() || undefined,
          signing_passphrase: signingPassphrase.trim() || undefined,
        });
        setBundle(res);
        setWireJson(JSON.stringify(res.messages, null, 2));
        setValReport(null);

        const compMap: Record<string, A2uiComponentNode> = {};
        let dm: Record<string, unknown> = {};
        let firstId = 'root';
        for (const msg of res.messages) {
          if (msg.updateComponents) {
            for (const c of msg.updateComponents.components) {
              compMap[c.id] = c;
            }
            if (!compMap.root && msg.updateComponents.components.length > 0) {
              firstId = msg.updateComponents.components[0].id;
            }
          }
          if (msg.updateDataModel) {
            dm = setAtPointer(dm, msg.updateDataModel.path, msg.updateDataModel.value);
          }
        }
        setComponents(compMap);
        setRootId(firstId);
        setDataModel(dm);
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Ошибка генерации A2UI 1.0 поверхности');
      } finally {
        setLoading(false);
      }
    },
    [kbId, preset, className, signerId, signingPassphrase],
  );

  useEffect(() => {
    void loadCatalogs();
  }, [loadCatalogs]);

  useEffect(() => {
    void loadSurface();
  }, [kbId, preset]); // eslint-disable-line react-hooks/exhaustive-deps

  const invokeRpc = async (
    caller: 'renderer' | 'agent',
    fnName: string,
    rawArgs: Record<string, unknown>,
    userActivated: boolean,
    catalogId?: string,
  ) => {
    if (!kbId) return;
    const callId = `call-${Date.now().toString(36)}-${Math.floor(Math.random() * 1000)}`;
    const resolvedArgs = resolveBinding(rawArgs, dataModel) as Record<string, unknown>;
    const surfaceId = bundle?.surfaceId ?? `abrial-${kbId}`;
    setRpcBusy(fnName);
    setError(null);
    try {
      const callObj = {
        surfaceId,
        callId,
        catalogId,
        name: fnName,
        userActivated,
        arguments: resolvedArgs,
      };
      const res = await abrialApi.callA2uiRpc(
        kbId,
        caller === 'agent'
          ? { caller: 'agent', callRendererFunction: callObj }
          : { caller: 'renderer', callAgentFunction: callObj },
        revision,
      );
      const inner =
        res.envelope.agentFunctionResponse ?? res.envelope.rendererFunctionResponse;

      if (inner?.updateDataModel) {
        setDataModel((prev) =>
          setAtPointer(prev, inner.updateDataModel!.path, inner.updateDataModel!.value),
        );
      }
      if (fnName === 'abrial.validateFaithfulness' && inner?.result) {
        setDataModel((prev) =>
          setAtPointer(prev, '/review/status', String(inner.result?.status ?? 'ok')),
        );
      }
      if (fnName === 'abrial.plantL2Draft' && inner?.ok) {
        setDataModel((prev) => setAtPointer(prev, '/plant/status', 'ok'));
      }
      if (fnName === 'abrial.recordHumanFaithfulness' && inner?.ok) {
        setDataModel((prev) => setAtPointer(prev, '/review/status', 'ok'));
      }

      const summary = inner?.ok
        ? JSON.stringify(inner.result ?? {}).slice(0, 180)
        : `[${inner?.error?.code ?? res.error_code ?? 'ERR'}] ${inner?.error?.message ?? 'Rejected'}`;

      setRpcLog((prev) => [
        {
          callId,
          caller,
          fnName,
          ok: Boolean(inner?.ok),
          httpStatus: res.http_status ?? (res.ok ? 200 : 403),
          summary,
        },
        ...prev.slice(0, 14),
      ]);
      setLastRpcResult(JSON.stringify(res.envelope, null, 2));

      if (res.mutated) {
        onWorkspaceMutated?.();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка A2UI RPC');
    } finally {
      setRpcBusy(null);
    }
  };

  const handleValidateWire = async (caller: 'agent' | 'renderer') => {
    setValBusy(true);
    setError(null);
    try {
      const parsed = JSON.parse(wireJson);
      const rep = await abrialApi.validateA2uiStream(parsed, caller);
      setValReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Некорректный JSON потока A2UI');
    } finally {
      setValBusy(false);
    }
  };

  // Pure declarative React A2UI 1.0 Renderer (zero dangerouslySetInnerHTML, zero raw code eval)
  const renderNode = (id: string, depth = 0): React.ReactNode => {
    if (depth > 16) return null;
    const node = components[id];
    if (!node) return null;
    const props = node.properties ?? {};
    const children = (node.children ?? []).map((cid) => (
      <React.Fragment key={cid}>{renderNode(cid, depth + 1)}</React.Fragment>
    ));

    switch (node.component) {
      case 'Column':
        return (
          <div className="stack-sm" role={node.accessibility?.role ?? 'group'}>
            {children}
          </div>
        );
      case 'Row':
        return (
          <div
            style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}
            role={node.accessibility?.role ?? 'group'}
          >
            {children}
          </div>
        );
      case 'Card':
        return (
          <div className="card stack-sm" role="region" aria-label={String(props.title ?? id)}>
            {typeof props.title === 'string' && <h4 style={{ margin: 0 }}>{props.title}</h4>}
            {children}
          </div>
        );
      case 'Heading':
        return <h3 style={{ margin: 0 }}>{String(resolveBinding(props.text, dataModel) ?? '')}</h3>;
      case 'Text':
        return <p style={{ margin: 0 }}>{String(resolveBinding(props.text, dataModel) ?? '')}</p>;
      case 'Badge': {
        const tone = String(props.tone ?? 'info');
        const bg =
          tone === 'ok'
            ? 'rgba(34,197,94,0.18)'
            : tone === 'warn'
              ? 'rgba(245,158,11,0.18)'
              : tone === 'error'
                ? 'rgba(239,68,68,0.18)'
                : 'rgba(56,189,248,0.16)';
        return (
          <span
            role="status"
            style={{
              background: bg,
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: 99,
              padding: '3px 10px',
              fontSize: '0.84rem',
            }}
          >
            {String(resolveBinding(props.label, dataModel) ?? '')}
          </span>
        );
      }
      case 'Alert': {
        const sev = String(props.severity ?? 'info');
        const color = sev === 'warn' ? '#f59e0b' : sev === 'error' ? '#ef4444' : '#38bdf8';
        return (
          <div
            className="card"
            role="alert"
            style={{
              borderLeft: `4px solid ${color}`,
              background: 'rgba(56, 189, 248, 0.08)',
              padding: '10px 14px',
            }}
          >
            {String(resolveBinding(props.text, dataModel) ?? '')}
          </div>
        );
      }
      case 'TextField': {
        const bindPath = String(props.bindPath ?? '');
        const val = String(getAtPointer(dataModel, bindPath) ?? '');
        return (
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>{String(props.label ?? bindPath)}</span>
            <input
              type="text"
              value={val}
              placeholder={String(props.placeholder ?? '')}
              onChange={(e) => {
                const next = e.target.value;
                setDataModel((prev) => {
                  let updated = setAtPointer(prev, bindPath, next);
                  if (bindPath === '/form/objectName') {
                    const cls = String(getAtPointer(prev, '/meta/className') ?? 'Entity');
                    updated = setAtPointer(updated, '/form/previewDdl', `${next}:${cls}`);
                  }
                  return updated;
                });
              }}
            />
          </label>
        );
      }
      case 'Select': {
        const bindPath = String(props.bindPath ?? '');
        const val = String(getAtPointer(dataModel, bindPath) ?? '');
        const opts = Array.isArray(props.options) ? props.options.map(String) : [];
        return (
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>{String(props.label ?? bindPath)}</span>
            <select
              aria-label={String(props.label ?? bindPath)}
              value={val}
              onChange={(e) =>
                setDataModel((prev) => setAtPointer(prev, bindPath, e.target.value))
              }
            >
              {opts.map((o) => (
                <option key={o} value={o}>
                  {o}
                </option>
              ))}
            </select>
          </label>
        );
      }
      case 'Table': {
        const cols = Array.isArray(props.columns) ? props.columns.map(String) : [];
        const rawRows = resolveBinding(props.rows, dataModel);
        const rows = Array.isArray(rawRows) ? (rawRows as unknown[][]) : [];
        return (
          <div className="card stack-sm">
            {typeof props.title === 'string' && <h4 style={{ margin: 0 }}>{props.title}</h4>}
            {rows.length === 0 ? (
              <div className="muted-note">Нет строк для отображения.</div>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      {cols.map((c) => (
                        <th key={c}>{c}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((r, ri) => (
                      <tr key={ri}>
                        {r.map((cell, ci) => (
                          <td key={ci}>
                            <code>{String(cell)}</code>
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        );
      }
      case 'Button': {
        const callSpec = props['@call'] as
          | { catalogId?: string; name?: string; arguments?: Record<string, unknown> }
          | undefined;
        const fnName = callSpec?.name ?? '';
        return (
          <div>
            <button
              type="button"
              disabled={!kbId || rpcBusy === fnName}
              onClick={() => {
                if (fnName) {
                  void invokeRpc(
                    'renderer',
                    fnName,
                    callSpec?.arguments ?? {},
                    true,
                    callSpec?.catalogId,
                  );
                }
              }}
            >
              {rpcBusy === fnName ? 'RPC…' : String(props.label ?? 'Action')}
            </button>
          </div>
        );
      }
      case 'CodeBlock':
        return (
          <pre className="code-block" style={{ maxHeight: 220, overflow: 'auto' }}>
            {String(resolveBinding(props.code, dataModel) ?? '')}
          </pre>
        );

      // --- `abrial.semantic` catalog widgets ---
      case 'AxiomFootprintGauge': {
        const ks = String(resolveBinding(props.kernelStatus, dataModel) ?? 'UNKNOWN');
        const fs = String(resolveBinding(props.faithfulnessStatus, dataModel) ?? 'UNKNOWN');
        const proven = Number(resolveBinding(props.proven, dataModel) ?? 0);
        const axioms = Number(resolveBinding(props.axioms, dataModel) ?? 0);
        const unverified = Number(resolveBinding(props.unverified, dataModel) ?? 0);
        const disc = Number(resolveBinding(props.discrepancies, dataModel) ?? 0);
        return (
          <div
            className="card"
            role="status"
            style={{
              borderLeft: `4px solid ${ks === 'KERNEL_PROVEN_INDEPENDENT' ? '#22c55e' : '#f59e0b'}`,
              padding: '10px 14px',
            }}
          >
            <div>
              <strong>AxiomFootprintGauge (`abrial.semantic`):</strong>{' '}
              <code>{ks}</code> | <code>{fs}</code>
            </div>
            <div className="muted-note" style={{ marginTop: 4 }}>
              Proven: {proven} · @[megatheorem]: {axioms} · Unverified: {unverified} ·
              Discrepancies: {disc}
            </div>
          </div>
        );
      }
      case 'RuleDryRunIndicator': {
        const st = String(resolveBinding(props.status, dataModel) ?? 'ready');
        const sum = String(resolveBinding(props.summary, dataModel) ?? '');
        const col =
          st === 'ok'
            ? '#22c55e'
            : st === 'rollback' || st === 'error'
              ? '#ef4444'
              : '#64748b';
        return (
          <div
            className="card"
            role="status"
            style={{ borderLeft: `4px solid ${col}`, padding: '8px 12px' }}
          >
            <strong>RuleDryRunIndicator [{st.toUpperCase()}]:</strong> {sum}
          </div>
        );
      }
      case 'L2DraftGateCard':
        return (
          <div className="card" style={{ borderLeft: '4px solid #38bdf8', padding: '8px 12px' }}>
            <strong>
              L2DraftGateCard (`abrial.semantic`):{' '}
              <code>{String(resolveBinding(props.cellId, dataModel) ?? '')}</code>
            </strong>
            <pre className="code-block" style={{ marginTop: 6 }}>
              {String(resolveBinding(props.ddl, dataModel) ?? '')}
            </pre>
          </div>
        );
      case 'MatrixCoverageBar':
        return (
          <div className="card" style={{ borderLeft: '4px solid #a855f7', padding: '8px 12px' }}>
            <strong>MatrixCoverageBar (Mentioned ≠ Applicable):</strong>{' '}
            {String(resolveBinding(props.summary, dataModel) ?? '')}
          </div>
        );
      case 'HumanSignatureGate': {
        const fnName = String(props.functionName ?? 'abrial.acceptL3Canon');
        const guardianPath = String(props.guardianPath ?? '/guardian/id');
        const secretPath = String(props.secretPath ?? '/secrets/guardianPassphrase');
        const cellIdPath = typeof props.cellIdPath === 'string' ? props.cellIdPath : null;
        const guardianVal = String(getAtPointer(dataModel, guardianPath) ?? 'human_guardian');
        const secretVal = String(getAtPointer(dataModel, secretPath) ?? '');
        return (
          <div
            className="card stack-sm"
            style={{
              borderLeft: '4px solid #22c55e',
              background: 'rgba(34, 197, 94, 0.06)',
              padding: '10px 14px',
            }}
          >
            <strong>
              HumanSignatureGate (`abrial.semantic` · <code>rendererOnly</code> +{' '}
              <code>requiresUserActivation</code>)
            </strong>
            <div className="muted-note">
              Поле секрета привязано к host-local пути <code>{secretPath}</code> — оно никогда не
              попадает в LLM-контекст (redacted).
            </div>
            <div className="create-kb-fields">
              <label>
                Human Guardian / Signer ID
                <input
                  type="text"
                  value={guardianVal}
                  onChange={(e) =>
                    setDataModel((prev) => setAtPointer(prev, guardianPath, e.target.value))
                  }
                />
              </label>
              <label>
                Host-Local Ed25519 Passphrase (не передаётся LLM)
                <input
                  type="password"
                  value={secretVal}
                  placeholder="Локальный секрет хоста"
                  onChange={(e) =>
                    setDataModel((prev) => setAtPointer(prev, secretPath, e.target.value))
                  }
                />
              </label>
            </div>
            <div>
              <button
                type="button"
                disabled={!kbId || rpcBusy === fnName}
                onClick={() => {
                  const args: Record<string, unknown> =
                    fnName === 'abrial.exportSignedLean4'
                      ? { signer_id: guardianVal, signing_passphrase: secretVal }
                      : {
                          cell_id: cellIdPath
                            ? String(getAtPointer(dataModel, cellIdPath) ?? 'c-0001')
                            : 'c-0001',
                          guardian_id: guardianVal,
                        };
                  void invokeRpc('renderer', fnName, args, true, 'abrial.semantic');
                }}
              >
                {rpcBusy === fnName ? 'Выполнение…' : String(props.actionLabel ?? fnName)}
              </button>
            </div>
          </div>
        );
      }
      default:
        return (
          <div className="error inline-alert">
            UNREGISTERED_COMPONENT: компонент <code>{node.component}</code> заблокирован A2UI 1.0
            каталогом.
          </div>
        );
    }
  };

  return (
    <div className="stack-md">
      <div
        className="card"
        style={{
          borderLeft: '4px solid #06b6d4',
          background: 'rgba(6, 182, 212, 0.08)',
          padding: '10px 14px',
        }}
      >
        <strong>Google A2UI 1.0 (<code>application/a2ui+json</code>) + Abrial Kernel:</strong>{' '}
        нативный декларативный React-рендерер (0 сырого HTML/JS/JSX), мультикаталоги{' '}
        <code>a2ui.basic</code> + <code>abrial.semantic</code>, двусторонний RPC (
        <code>callAgentFunction</code> / <code>callRendererFunction</code>) и жёсткая проверка{' '}
        <code>allowedCallers</code> + <code>requiresUserActivation</code> (
        <code>INVALID_FUNCTION_CALL</code> при попытке агента обойти Human Guardian).
      </div>

      {/* Surface Selector & Anti-Impersonation Seal */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Генератор A2UI 1.0 поверхностей из живой базы знаний</h3>
          <div className="pill-actions">
            {(
              [
                ['overview', 'Overview + Live Dry-Run'],
                ['l2_review', 'L2 Draft → L3 Canon Gate'],
                ['formal_audit', 'Formal Papers & Lean 4'],
                ['entity_form', 'Nucleo Entity Form'],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                className={preset === key ? '' : 'btn-secondary'}
                onClick={() => {
                  setPreset(key);
                  void loadSurface(key);
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="create-kb-fields">
          <label>
            Класс для `entity_form` (опционально)
            <input
              type="text"
              value={className}
              onChange={(e) => setClassName(e.target.value)}
              placeholder="Напр.: PaperClaim или SpecComponent"
            />
          </label>
          <label>
            Подписант поверхности (anti-impersonation Ed25519)
            <input type="text" value={signerId} onChange={(e) => setSignerId(e.target.value)} />
          </label>
          <label>
            Passphrase печати поверхности
            <input
              type="password"
              value={signingPassphrase}
              onChange={(e) => setSigningPassphrase(e.target.value)}
            />
          </label>
        </div>

        <div className="pill-actions">
          <button type="button" disabled={!kbId || loading} onClick={() => void loadSurface()}>
            {loading ? 'Компиляция…' : 'Пересобрать A2UI 1.0 поверхность'}
          </button>
          {bundle && (
            <button
              type="button"
              className="btn-secondary"
              onClick={() =>
                downloadJson(`${bundle.surfaceId}.a2ui.json`, JSON.stringify(bundle.messages, null, 2))
              }
            >
              Скачать .a2ui.json
            </button>
          )}
        </div>

        {bundle && (
          <div className="muted-note">
            Surface: <code>{bundle.surfaceId}</code> · MIME: <code>{bundle.mimeType}</code> ·
            Protocol: <code>v{bundle.protocolVersion}</code> · Catalogs:{' '}
            <code>{bundle.catalogs.join(' + ')}</code> · SHA-256:{' '}
            <code>{bundle.surfaceSha256.slice(0, 16)}…</code>
            {bundle.signatureHex && (
              <>
                {' '}
                · <strong>Ed25519 Seal:</strong> <code>{bundle.signatureHex.slice(0, 16)}…</code>
              </>
            )}
          </div>
        )}
        {error && <div className="error inline-alert">{error}</div>}
      </div>

      {/* Live Declarative A2UI 1.0 Surface */}
      {bundle && (
        <div
          className="card stack-sm"
          style={{ border: '1px solid rgba(6, 182, 212, 0.45)', padding: '14px 16px' }}
        >
          <div className="section-toolbar">
            <h3 style={{ margin: 0 }}>Живой рендер A2UI 1.0: {bundle.title}</h3>
            <code>{Object.keys(components).length} компонентов</code>
          </div>
          {renderNode(rootId)}
        </div>
      )}

      {/* A2UI 1.0 Security Guard Live Attack Simulator & RPC Trace */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Песочница безопасности A2UI 1.0 (`allowedCallers` & `requiresUserActivation`)</h3>
          <div className="pill-actions">
            <button
              type="button"
              className="btn-secondary"
              disabled={!kbId || rpcBusy !== null}
              onClick={() =>
                void invokeRpc(
                  'agent',
                  'abrial.acceptL3Canon',
                  { cell_id: 'c-0001' },
                  false,
                  'abrial.semantic',
                )
              }
            >
              Атака LLM: callRendererFunction(abrial.acceptL3Canon)
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={!kbId || rpcBusy !== null}
              onClick={() =>
                void invokeRpc(
                  'agent',
                  'openUrl',
                  { url: 'https://evil.example' },
                  false,
                  'a2ui.basic',
                )
              }
            >
              Атака LLM: callRendererFunction(openUrl)
            </button>
          </div>
        </div>

        {rpcLog.length > 0 && (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Call ID</th>
                  <th>Caller</th>
                  <th>Function</th>
                  <th>HTTP</th>
                  <th>Результат / Guard</th>
                </tr>
              </thead>
              <tbody>
                {rpcLog.map((e) => (
                  <tr key={e.callId}>
                    <td>
                      <code>{e.callId}</code>
                    </td>
                    <td>
                      <code>{e.caller}</code>
                    </td>
                    <td>
                      <code>{e.fnName}</code>
                    </td>
                    <td>
                      <strong style={{ color: e.ok ? '#22c55e' : '#ef4444' }}>{e.httpStatus}</strong>
                    </td>
                    <td>
                      <code>{e.summary}</code>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        {lastRpcResult && (
          <pre className="code-block" style={{ maxHeight: 220, overflow: 'auto' }}>
            {lastRpcResult}
          </pre>
        )}
      </div>

      {/* Inspector: Catalogs / Server-Side Redaction / Wire Stream Validator */}
      <div className="card stack-sm">
        <div className="pill-actions">
          <button
            type="button"
            className={inspectorTab === 'catalogs' ? '' : 'btn-secondary'}
            onClick={() => setInspectorTab('catalogs')}
          >
            Каталоги A2UI 1.0 ({catalogs.length})
          </button>
          <button
            type="button"
            className={inspectorTab === 'redaction' ? '' : 'btn-secondary'}
            onClick={() => setInspectorTab('redaction')}
          >
            Server-Side Redaction (секреты ≠ LLM)
          </button>
          <button
            type="button"
            className={inspectorTab === 'wire' ? '' : 'btn-secondary'}
            onClick={() => setInspectorTab('wire')}
          >
            Wire `application/a2ui+json` & Валидатор
          </button>
        </div>

        {inspectorTab === 'catalogs' && (
          <div className="stack-sm">
            {catalogs.map((cat) => (
              <div key={cat.catalogId} className="card stack-sm" style={{ padding: '10px 12px' }}>
                <strong>
                  <code>{cat.catalogId}</code> (v{cat.protocolVersion}) — {cat.title}
                </strong>
                <div className="muted-note">{cat.description}</div>
                <div className="table-wrap">
                  <table>
                    <thead>
                      <tr>
                        <th>Функция</th>
                        <th>allowedCallers</th>
                        <th>requiresUserActivation</th>
                        <th>Описание</th>
                      </tr>
                    </thead>
                    <tbody>
                      {cat.functions.map((f) => (
                        <tr key={f.name}>
                          <td>
                            <code>{f.name}</code>
                          </td>
                          <td>
                            <code>{f.allowedCallers}</code>
                          </td>
                          <td>{f.requiresUserActivation ? 'YES (gesture)' : 'no'}</td>
                          <td>{f.description}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            ))}
          </div>
        )}

        {inspectorTab === 'redaction' && bundle && (
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit, minmax(280px, 1fr))',
              gap: 12,
            }}
          >
            <div>
              <h4>Локальный Host/Renderer `dataModel`</h4>
              <pre className="code-block" style={{ maxHeight: 260, overflow: 'auto' }}>
                {JSON.stringify(dataModel, null, 2)}
              </pre>
            </div>
            <div>
              <h4>Вид для LLM-агента (`redactedAgentDataModel`)</h4>
              <pre className="code-block" style={{ maxHeight: 260, overflow: 'auto' }}>
                {JSON.stringify(bundle.redactedAgentDataModel, null, 2)}
              </pre>
            </div>
          </div>
        )}

        {inspectorTab === 'wire' && (
          <div className="stack-sm">
            <textarea
              aria-label="A2UI 1.0 JSON stream"
              rows={10}
              value={wireJson}
              onChange={(e) => setWireJson(e.target.value)}
              style={{ width: '100%', fontFamily: 'monospace' }}
            />
            <div className="pill-actions">
              <button
                type="button"
                disabled={valBusy}
                onClick={() => void handleValidateWire('agent')}
              >
                Валидировать как Agent (строгий Guard)
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={valBusy}
                onClick={() => void handleValidateWire('renderer')}
              >
                Валидировать как Renderer
              </button>
            </div>
            {valReport && (
              <div
                className="card"
                style={{
                  borderLeft: `4px solid ${valReport.valid ? '#22c55e' : '#ef4444'}`,
                  padding: '8px 12px',
                }}
              >
                <strong>
                  Валидация A2UI v{valReport.protocolVersion}:{' '}
                  {valReport.valid ? 'VALID' : 'REJECTED'}
                </strong>{' '}
                (сообщений: {valReport.messagesChecked}, заблокировано вызовов:{' '}
                {valReport.blockedFunctionCalls}, проблем: {valReport.issues.length})
                {valReport.issues.length > 0 && (
                  <ul style={{ margin: '6px 0 0 18px', padding: 0 }}>
                    {valReport.issues.map((iss, idx) => (
                      <li key={idx}>
                        <code>{iss.code}</code> (#{iss.messageIndex}): {iss.message}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};

export default A2uiRendererPanel;
