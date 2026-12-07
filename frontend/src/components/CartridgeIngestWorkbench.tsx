import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  CartridgeInstallResponse,
  CartridgeVerifyResponse,
  DocumentIngestResponse,
  DomainCartridgePack,
} from '../api/client';
import A2uiRendererPanel from './A2uiRendererPanel';
import CodeScanPanel from './CodeScanPanel';
import FormalAuditPanel from './FormalAuditPanel';
import PipelineMacroPanel from './PipelineMacroPanel';

interface CartridgeIngestWorkbenchProps {
  kbId: string;
  workspaceName?: string;
  revision?: number;
  refreshKey?: number;
  onWorkspaceMutated?: () => void;
}

const SAMPLE_MD_DOC = `# Access & Audit Architecture
The \`ApiGateway\` delegates verification to \`AuthService\` per \`REQ-01\`.
All write mutations record cryptographic provenance via \`AuditStore\` (§ 78).

## Compliance Boundary
Machine agents submit drafts into \`L2_DraftGrid\` and never promote \`REQ-02\` directly to Canon.
`;

const SAMPLE_CSV_DOC = `Component,Target,Status,Evidence
ApiGateway,AuthService,measured_pass,JWT verified in gateway.rs
AuthService,AuditStore,planned,Audit hook pending review
`;

const SAMPLE_JSON_DOC = JSON.stringify(
  [
    {
      section: 'ZeroDepCore',
      entity: 'RustKernel',
      relation: 'Mentions',
      note: 'Zero external crates across all 5 workspace crates',
    },
    {
      section: 'WalStorage',
      entity: 'Sha256Chain',
      relation: 'Mentions',
      note: 'Crash-safe fsync WAL with automatic checkpointing',
    },
  ],
  null,
  2,
);

const CartridgeIngestWorkbench: React.FC<CartridgeIngestWorkbenchProps> = ({
  kbId,
  workspaceName,
  revision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const [activeTab, setActiveTab] = useState<
    'ingest' | 'codescan' | 'pipeline' | 'formal' | 'a2ui' | 'cartridges'
  >('ingest');

  // --- Sub-tab 1: Document Ingest state ---
  const [filename, setFilename] = useState('architecture_spec.md');
  const [format, setFormat] = useState<'auto' | 'md' | 'txt' | 'csv' | 'json'>('auto');
  const [version, setVersion] = useState('v1');
  const [mode, setMode] = useState<'draft_l2' | 'assert_direct'>('draft_l2');
  const [actorId, setActorId] = useState('doc_ingestor');
  const [checkAnchorImpact, setCheckAnchorImpact] = useState(true);
  const [content, setContent] = useState(SAMPLE_MD_DOC);
  const [ingestBusy, setIngestBusy] = useState(false);
  const [ingestError, setIngestError] = useState<string | null>(null);
  const [ingestResult, setIngestResult] = useState<DocumentIngestResponse | null>(null);

  // --- Sub-tab 2: Cartridges state ---
  const [catalog, setCatalog] = useState<DomainCartridgePack[]>([]);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [cartridgeBusy, setCartridgeBusy] = useState<string | null>(null);
  const [cartridgeError, setCartridgeError] = useState<string | null>(null);
  const [installResult, setInstallResult] = useState<CartridgeInstallResponse | null>(null);

  // Export KB as Cartridge
  const [exportId, setExportId] = useState('');
  const [exportName, setExportName] = useState('');
  const [exportVersion, setExportVersion] = useState('1.0.0');
  const [exportDomain, setExportDomain] = useState('custom');
  const [exportSigner, setExportSigner] = useState('steward_main');
  const [exportPassphrase, setExportPassphrase] = useState('');
  const [exportedPack, setExportedPack] = useState<DomainCartridgePack | null>(null);

  // Verify / Install external pack
  const [externalPackText, setExternalPackText] = useState('');
  const [verifyResult, setVerifyResult] = useState<CartridgeVerifyResponse | null>(null);
  const [verifyError, setVerifyError] = useState<string | null>(null);

  const loadCatalog = useCallback(async () => {
    setCatalogLoading(true);
    setCatalogError(null);
    try {
      const res = await abrialApi.getCartridgeCatalog();
      setCatalog(res.cartridges);
    } catch (err) {
      setCatalogError(
        err instanceof Error ? err.message : 'Не удалось загрузить каталог картриджей',
      );
    } finally {
      setCatalogLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadCatalog();
  }, [loadCatalog, refreshKey]);

  useEffect(() => {
    if (kbId && !exportId) {
      setExportId(`${kbId}-pack`);
    }
    if (workspaceName && !exportName) {
      setExportName(`${workspaceName} Cartridge`);
    }
  }, [kbId, workspaceName, exportId, exportName]);

  const handleDocFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      setFilename(file.name);
      setContent(text);
      setFormat('auto');
      setIngestError(null);
    } catch {
      setIngestError('Не удалось прочитать выбранный файл документа');
    } finally {
      e.target.value = '';
    }
  };

  const handleRunIngest = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!kbId || !content.trim()) return;
    setIngestBusy(true);
    setIngestError(null);
    try {
      const res = await abrialApi.ingestDocument(
        kbId,
        {
          filename: filename.trim() || 'document.md',
          format,
          content,
          version: version.trim() || 'v1',
          mode,
          actor_id: actorId.trim() || 'doc_ingestor',
          check_anchor_impact: checkAnchorImpact,
        },
        revision,
      );
      setIngestResult(res);
      onWorkspaceMutated?.();
    } catch (err) {
      setIngestError(err instanceof Error ? err.message : 'Ошибка ингеста документа');
    } finally {
      setIngestBusy(false);
    }
  };

  const handleInstallBuiltin = async (cartridgeId: string, dryRun: boolean) => {
    if (!kbId) return;
    setCartridgeBusy(`${cartridgeId}:${dryRun ? 'dry' : 'apply'}`);
    setCartridgeError(null);
    try {
      const res = await abrialApi.installCartridge(
        kbId,
        { cartridge_id: cartridgeId, run_rules: true, dry_run: dryRun },
        revision,
      );
      setInstallResult(res);
      if (!dryRun) {
        onWorkspaceMutated?.();
      }
    } catch (err) {
      setCartridgeError(err instanceof Error ? err.message : 'Ошибка установки картриджа');
    } finally {
      setCartridgeBusy(null);
    }
  };

  const handleExportPack = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!kbId) return;
    setCartridgeBusy('export');
    setCartridgeError(null);
    try {
      const pack = await abrialApi.exportCartridge(kbId, {
        cartridge_id: exportId.trim() || `${kbId}-pack`,
        name: exportName.trim() || workspaceName || kbId,
        version: exportVersion.trim() || '1.0.0',
        domain: exportDomain.trim() || 'custom',
        signer_id: exportSigner.trim() || undefined,
        signing_passphrase: exportPassphrase.trim() || undefined,
      });
      setExportedPack(pack);
      setExternalPackText(JSON.stringify(pack, null, 2));
      setVerifyResult(null);
      setVerifyError(null);
    } catch (err) {
      setCartridgeError(err instanceof Error ? err.message : 'Ошибка экспорта картриджа');
    } finally {
      setCartridgeBusy(null);
    }
  };

  const handleDownloadExportedPack = () => {
    if (!exportedPack) return;
    const blob = new Blob([JSON.stringify(exportedPack, null, 2)], {
      type: 'application/json;charset=utf-8',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${exportedPack.cartridge_id}-${exportedPack.version}.cartridge.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const handlePackFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      setExternalPackText(text);
      setVerifyResult(null);
      setVerifyError(null);
    } catch {
      setVerifyError('Не удалось прочитать файл картриджа');
    } finally {
      e.target.value = '';
    }
  };

  const parseExternalJson = (): unknown | null => {
    try {
      return JSON.parse(externalPackText);
    } catch {
      setVerifyError('Некорректный JSON картриджа');
      return null;
    }
  };

  const handleVerifyExternal = async () => {
    setVerifyError(null);
    setVerifyResult(null);
    const parsed = parseExternalJson();
    if (!parsed) return;
    setCartridgeBusy('verify');
    try {
      const res = await abrialApi.verifyCartridge(parsed);
      setVerifyResult(res);
    } catch (err) {
      setVerifyError(err instanceof Error ? err.message : 'Проверка целостности не пройдена');
    } finally {
      setCartridgeBusy(null);
    }
  };

  const handleInstallExternal = async (dryRun: boolean) => {
    if (!kbId) return;
    setVerifyError(null);
    setCartridgeError(null);
    const parsed = parseExternalJson();
    if (!parsed) return;
    setCartridgeBusy(dryRun ? 'ext-dry' : 'ext-apply');
    try {
      const res = await abrialApi.installCartridge(
        kbId,
        { pack: parsed, run_rules: true, dry_run: dryRun },
        revision,
      );
      setInstallResult(res);
      if (!dryRun) {
        onWorkspaceMutated?.();
      }
    } catch (err) {
      setVerifyError(err instanceof Error ? err.message : 'Ошибка установки внешнего картриджа');
    } finally {
      setCartridgeBusy(null);
    }
  };

  return (
    <div className="panel">
      <div className="section-toolbar">
        <div>
          <h2>Docs &amp; Domain Cartridges (Stage 14C)</h2>
          <p className="muted-note">
            Детерминированный ингест реальных документов (<code>.md</code>, <code>.txt</code>,{' '}
            <code>.csv</code>, <code>.json</code>) с крипто-якорями <code>SourceAnchor</code>,
            автоматической проверкой дрейфа <code>Anchor Impact</code> и переносимыми Ed25519
            предметными картриджами <code>abrial-cartridge-v1</code>.
          </p>
        </div>
        <div role="tablist" aria-label="Stage 14C mode tabs" className="pill-actions">
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'ingest'}
            className={activeTab === 'ingest' ? '' : 'btn-secondary'}
            onClick={() => setActiveTab('ingest')}
          >
            Ингест документов
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'codescan'}
            className={activeTab === 'codescan' ? '' : 'btn-secondary'}
            onClick={() => setActiveTab('codescan')}
          >
            Code Scan (Grep → Structural)
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'pipeline'}
            className={activeTab === 'pipeline' ? '' : 'btn-secondary'}
            onClick={() => setActiveTab('pipeline')}
          >
            Pipeline Macro (4 Stages)
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'formal'}
            className={activeTab === 'formal' ? '' : 'btn-secondary'}
            onClick={() => setActiveTab('formal')}
          >
            Formal Audit & Lean 4
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'a2ui'}
            className={activeTab === 'a2ui' ? '' : 'btn-secondary'}
            onClick={() => setActiveTab('a2ui')}
          >
            A2UI 1.0 (Agent UI)
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'cartridges'}
            className={activeTab === 'cartridges' ? '' : 'btn-secondary'}
            onClick={() => setActiveTab('cartridges')}
          >
            Предметные картриджи ({catalog.length})
          </button>
        </div>
      </div>

      {!kbId && (
        <div className="error inline-alert">
          Выберите или создайте рабочее пространство (Workspace) в шапке.
        </div>
      )}

      {activeTab === 'ingest' && (
        <div className="stack-md">
          <div
            className="card"
            style={{
              borderLeft: '4px solid #38bdf8',
              background: 'rgba(56, 189, 248, 0.08)',
              padding: '10px 14px',
            }}
          >
            <strong>Эпистемический инвариант:</strong> автоматический ингест{' '}
            <em>никогда</em> не переводит извлечённые связи в <code>applicable</code> /{' '}
            <code>Canon</code>. Режим <code>draft_l2</code> помещает кандидаты строго в{' '}
            <strong>L2 Machine Drafts</strong> (для независимой проверки Human Guardian), а{' '}
            <code>assert_direct</code> материализует факты только со статусом{' '}
            <code>mentioned</code> и SHA-256 якорями <code>SourceAnchor</code>.
          </div>

          <form onSubmit={handleRunIngest} className="card stack-sm">
            <div className="section-toolbar">
              <h3>Загрузка документа с SourceAnchor и детекцией дрейфа</h3>
              <div className="pill-actions">
                <label className="file-upload-btn">
                  Выбрать файл (.md/.txt/.csv/.json)
                  <input
                    type="file"
                    aria-label="Выбрать файл документа"
                    accept=".md,.markdown,.txt,.csv,.tsv,.json"
                    onChange={(e) => void handleDocFileUpload(e)}
                  />
                </label>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => {
                    setFilename('architecture_spec.md');
                    setFormat('md');
                    setContent(SAMPLE_MD_DOC);
                  }}
                >
                  Пример MD
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => {
                    setFilename('component_matrix.csv');
                    setFormat('csv');
                    setContent(SAMPLE_CSV_DOC);
                  }}
                >
                  Пример CSV
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => {
                    setFilename('audit_records.json');
                    setFormat('json');
                    setContent(SAMPLE_JSON_DOC);
                  }}
                >
                  Пример JSON
                </button>
              </div>
            </div>

            <div className="create-kb-fields">
              <label>
                Имя файла (SourceAnchor.File)
                <input
                  type="text"
                  value={filename}
                  onChange={(e) => setFilename(e.target.value)}
                  placeholder="spec.md"
                />
              </label>
              <label>
                Формат
                <select
                  aria-label="Формат документа"
                  value={format}
                  onChange={(e) =>
                    setFormat(e.target.value as 'auto' | 'md' | 'txt' | 'csv' | 'json')
                  }
                >
                  <option value="auto">Auto-detect</option>
                  <option value="md">Markdown (.md)</option>
                  <option value="csv">CSV / TSV (.csv)</option>
                  <option value="json">JSON (.json)</option>
                  <option value="txt">Plain text (.txt)</option>
                </select>
              </label>
              <label>
                Версия документа
                <input
                  type="text"
                  value={version}
                  onChange={(e) => setVersion(e.target.value)}
                  placeholder="v1"
                />
              </label>
              <label>
                Режим записи
                <select
                  aria-label="Режим ингеста"
                  value={mode}
                  onChange={(e) => setMode(e.target.value as 'draft_l2' | 'assert_direct')}
                >
                  <option value="draft_l2">L2 Machine Drafts (безопасный)</option>
                  <option value="assert_direct">Прямой (status=mentioned + SourceAnchor)</option>
                </select>
              </label>
              <label>
                Actor ID (Machine)
                <input
                  type="text"
                  value={actorId}
                  onChange={(e) => setActorId(e.target.value)}
                  placeholder="doc_ingestor"
                />
              </label>
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={checkAnchorImpact}
                  onChange={(e) => setCheckAnchorImpact(e.target.checked)}
                />
                Проверять Anchor Impact (дрейф якорей)
              </label>
            </div>

            <label className="full-width-field">
              Содержимое документа
              <textarea
                rows={8}
                className="code-textarea"
                aria-label="Содержимое документа"
                value={content}
                onChange={(e) => setContent(e.target.value)}
                placeholder="# Heading&#10;Text referencing `Entity` or `REQ-01`..."
              />
            </label>

            {ingestError && <div className="error inline-alert">{ingestError}</div>}

            <div className="pill-actions">
              <button type="submit" disabled={ingestBusy || !kbId || !content.trim()}>
                {ingestBusy ? 'Выполняется ингест...' : 'Загрузить документ (Ingest)'}
              </button>
            </div>
          </form>

          {ingestResult && (
            <div className="card stack-sm" aria-label="Результаты ингеста">
              <div className="section-toolbar">
                <h3>
                  Результат ингеста: <code>{ingestResult.report.filename}</code> (rev #
                  {ingestResult.revision})
                </h3>
                <span className="badge">
                  {ingestResult.report.detected_format} · {ingestResult.report.mode} ·{' '}
                  {ingestResult.report.version}
                </span>
              </div>

              <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
                <span className="rev-pill">
                  SHA-256: {ingestResult.report.document_sha256.slice(0, 16)}…
                </span>
                <span className="rev-pill">Секций: {ingestResult.report.sections_count}</span>
                <span className="rev-pill">
                  Кандидатов: {ingestResult.report.candidates_count}
                </span>
                <span className="rev-pill">
                  L2 Drafts: {ingestResult.report.planted_l2_count}
                </span>
                <span className="rev-pill">
                  Прямых фактов (mentioned): {ingestResult.report.asserted_facts_count}
                </span>
                <span className="rev-pill">
                  Дрейф якорей: {ingestResult.report.changed_anchors_count} (stale:{' '}
                  {ingestResult.report.total_marked_stale})
                </span>
              </div>

              {ingestResult.report.changed_anchors.length > 0 && (
                <div
                  className="error inline-alert"
                  role="alert"
                  style={{
                    background: 'rgba(245, 158, 11, 0.16)',
                    borderColor: '#f59e0b',
                    color: '#fef3c7',
                  }}
                >
                  <strong>Обнаружен дрейф SourceAnchor (Anchor Impact):</strong> изменилось{' '}
                  {ingestResult.report.changed_anchors.length} якорь(я), помечено устаревшими
                  (stale): {ingestResult.report.total_marked_stale}.
                  <ul style={{ margin: '6px 0 0 18px' }}>
                    {ingestResult.report.changed_anchors.map((ca) => (
                      <li key={`${ca.file}#${ca.anchor}`}>
                        <code>
                          {ca.file}#{ca.anchor}
                        </code>
                        : <code>{ca.old_hash}</code> → <code>{ca.new_hash}</code> (прямых:{' '}
                        {ca.affected_direct_count}, производных: {ca.affected_derived_count},
                        stale: {ca.marked_stale_count})
                      </li>
                    ))}
                  </ul>
                </div>
              )}

              {ingestResult.report.warnings.length > 0 && (
                <div className="muted-note">
                  Предупреждения: {ingestResult.report.warnings.join('; ')}
                </div>
              )}

              {ingestResult.report.sections.length > 0 && (
                <div>
                  <h4>Якоря и секции документа (SourceAnchor)</h4>
                  <div style={{ overflowX: 'auto' }}>
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>Anchor</th>
                          <th>Заголовок</th>
                          <th>Строки</th>
                          <th>Hash</th>
                          <th>Упоминания (Mentions)</th>
                        </tr>
                      </thead>
                      <tbody>
                        {ingestResult.report.sections.map((sec) => (
                          <tr key={`${sec.anchor}-${sec.line_start}`}>
                            <td>
                              <code>{sec.anchor}</code>
                            </td>
                            <td>{sec.heading}</td>
                            <td>
                              L{sec.line_start}–L{sec.line_end}
                            </td>
                            <td>
                              <code>{sec.content_hash}</code>
                            </td>
                            <td>{sec.mentions.join(', ') || '—'}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}

              {ingestResult.report.candidates.length > 0 && (
                <div>
                  <h4>Извлечённые кандидаты ({ingestResult.report.candidates.length})</h4>
                  <div className="stack-sm">
                    {ingestResult.report.candidates.map((cand, idx) => (
                      <div
                        key={`${cand.anchor}-${cand.col_label}-${idx}`}
                        className="card"
                        style={{ padding: '8px 12px' }}
                      >
                        <div className="section-toolbar">
                          <strong>
                            {cand.row_label} → {cand.col_label} ({cand.relation})
                          </strong>
                          <code>
                            #{cand.anchor} · {cand.content_hash}
                          </code>
                        </div>
                        <div className="muted-note">{cand.note}</div>
                        <pre className="code-block" style={{ marginTop: 6 }}>
                          {cand.candidate_ddl}
                        </pre>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {activeTab === 'codescan' && (
        <CodeScanPanel
          kbId={kbId}
          revision={revision}
          onWorkspaceMutated={onWorkspaceMutated}
        />
      )}

      {activeTab === 'pipeline' && (
        <PipelineMacroPanel
          kbId={kbId}
          revision={revision}
          onWorkspaceMutated={onWorkspaceMutated}
        />
      )}

      {activeTab === 'formal' && (
        <FormalAuditPanel
          kbId={kbId}
          revision={revision}
          onWorkspaceMutated={onWorkspaceMutated}
        />
      )}

      {activeTab === 'a2ui' && (
        <A2uiRendererPanel
          kbId={kbId}
          revision={revision}
          onWorkspaceMutated={onWorkspaceMutated}
        />
      )}

      {activeTab === 'cartridges' && (
        <div className="stack-md">
          {cartridgeError && <div className="error inline-alert">{cartridgeError}</div>}

          {installResult && (
            <div
              className="card"
              style={{
                borderLeft: `4px solid ${installResult.report.tests.failed === 0 ? '#22c55e' : '#ef4444'}`,
                padding: '12px 14px',
              }}
            >
              <div className="section-toolbar">
                <strong>
                  {installResult.dry_run ? 'Dry-Run картриджа' : 'Установлен картридж'}:{' '}
                  {installResult.report.name} (<code>{installResult.report.cartridge_id}</code> v
                  {installResult.report.version})
                </strong>
                <span className="badge">
                  :TEST {installResult.report.tests.passed}/{installResult.report.tests.total} ·{' '}
                  {installResult.report.ed25519_verified ? 'Ed25519 OK' : 'SHA-256 OK'}
                </span>
              </div>
              <div className="pill-actions" style={{ marginTop: 8, flexWrap: 'wrap' }}>
                <span className="rev-pill">rev #{installResult.revision}</span>
                <span className="rev-pill">Классов: {installResult.report.classes_loaded}</span>
                <span className="rev-pill">Связей: {installResult.report.links_loaded}</span>
                <span className="rev-pill">Правил: {installResult.report.rules_loaded}</span>
                <span className="rev-pill">Фактов: {installResult.report.facts_loaded}</span>
                <span className="rev-pill">
                  SHA-256: {installResult.report.pack_sha256.slice(0, 16)}…
                </span>
              </div>
              {installResult.report.tests.results.length > 0 && (
                <ul style={{ margin: '8px 0 0 18px' }}>
                  {installResult.report.tests.results.map((tc) => (
                    <li key={tc.name}>
                      <code>{tc.name}</code>: {tc.passed ? 'PASS' : `FAIL (${tc.message})`}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          <div className="card stack-sm">
            <div className="section-toolbar">
              <h3>Встроенный каталог подписанных картриджей (Ed25519)</h3>
              <button
                type="button"
                className="btn-secondary"
                disabled={catalogLoading}
                onClick={() => void loadCatalog()}
              >
                {catalogLoading ? 'Обновление...' : 'Обновить каталог'}
              </button>
            </div>
            {catalogError && <div className="error inline-alert">{catalogError}</div>}
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fit, minmax(290px, 1fr))',
                gap: 12,
              }}
            >
              {catalog.map((pack) => (
                <div
                  key={pack.cartridge_id}
                  className="card stack-sm"
                  style={{ padding: '12px 14px', border: '1px solid rgba(148,163,184,0.28)' }}
                >
                  <div className="section-toolbar">
                    <strong>{pack.name}</strong>
                    <span className="badge">v{pack.version}</span>
                  </div>
                  <div className="muted-note">
                    <code>{pack.cartridge_id}</code> · домен: <strong>{pack.domain}</strong>
                  </div>
                  <p style={{ margin: 0, fontSize: '0.9rem' }}>{pack.description}</p>
                  <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
                    {pack.signature_hex && (
                      <span className="rev-pill" title={pack.pack_sha256}>
                        Ed25519 · {pack.signer_id ?? 'signed'}
                      </span>
                    )}
                    {pack.tags.map((t) => (
                      <span key={t} className="rev-pill">
                        #{t}
                      </span>
                    ))}
                  </div>
                  <div className="pill-actions">
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={!kbId || cartridgeBusy !== null}
                      onClick={() => void handleInstallBuiltin(pack.cartridge_id, true)}
                    >
                      {cartridgeBusy === `${pack.cartridge_id}:dry`
                        ? 'Проверка...'
                        : 'Dry-Run + :TEST'}
                    </button>
                    <button
                      type="button"
                      disabled={!kbId || cartridgeBusy !== null}
                      onClick={() => void handleInstallBuiltin(pack.cartridge_id, false)}
                    >
                      {cartridgeBusy === `${pack.cartridge_id}:apply`
                        ? 'Установка...'
                        : 'Установить в KB'}
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </div>

          <form onSubmit={handleExportPack} className="card stack-sm">
            <h3>Экспорт текущей KB в подписанный картридж (.cartridge.json)</h3>
            <div className="create-kb-fields">
              <label>
                Cartridge ID
                <input
                  type="text"
                  value={exportId}
                  onChange={(e) => setExportId(e.target.value)}
                  placeholder="my-domain-pack"
                />
              </label>
              <label>
                Название
                <input
                  type="text"
                  value={exportName}
                  onChange={(e) => setExportName(e.target.value)}
                  placeholder="My Domain Pack"
                />
              </label>
              <label>
                Версия
                <input
                  type="text"
                  value={exportVersion}
                  onChange={(e) => setExportVersion(e.target.value)}
                />
              </label>
              <label>
                Домен
                <input
                  type="text"
                  value={exportDomain}
                  onChange={(e) => setExportDomain(e.target.value)}
                />
              </label>
              <label>
                Signer ID
                <input
                  type="text"
                  value={exportSigner}
                  onChange={(e) => setExportSigner(e.target.value)}
                />
              </label>
              <label>
                Ed25519 Passphrase (опционально)
                <input
                  type="password"
                  value={exportPassphrase}
                  onChange={(e) => setExportPassphrase(e.target.value)}
                  placeholder="Оставьте пустым для SHA-256 без подписи"
                />
              </label>
            </div>
            <div className="pill-actions">
              <button type="submit" disabled={!kbId || cartridgeBusy !== null}>
                {cartridgeBusy === 'export' ? 'Экспорт...' : 'Экспортировать картридж'}
              </button>
              {exportedPack && (
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={handleDownloadExportedPack}
                >
                  Скачать .cartridge.json
                </button>
              )}
            </div>
            {exportedPack && (
              <div className="muted-note">
                Экспортирован <code>{exportedPack.cartridge_id}</code> · SHA-256:{' '}
                <code>{exportedPack.pack_sha256.slice(0, 20)}…</code> ·{' '}
                {exportedPack.signature_hex ? 'Ed25519 подписан' : 'Только SHA-256'}
              </div>
            )}
          </form>

          <div className="card stack-sm">
            <div className="section-toolbar">
              <h3>Проверка и установка внешнего картриджа (.cartridge.json)</h3>
              <label className="file-upload-btn">
                Загрузить .cartridge.json
                <input
                  type="file"
                  aria-label="Загрузить файл картриджа"
                  accept=".json,.cartridge.json"
                  onChange={(e) => void handlePackFileUpload(e)}
                />
              </label>
            </div>
            <textarea
              rows={7}
              className="code-textarea"
              aria-label="JSON картриджа abrial-cartridge-v1"
              value={externalPackText}
              onChange={(e) => setExternalPackText(e.target.value)}
              placeholder='{"format":"abrial-cartridge-v1", ...}'
            />
            {verifyError && <div className="error inline-alert">{verifyError}</div>}
            {verifyResult && (
              <div
                className="card"
                style={{ borderLeft: '4px solid #22c55e', padding: '8px 12px' }}
              >
                <strong>Проверка пройдена (VALID):</strong> <code>{verifyResult.cartridge_id}</code>{' '}
                v{verifyResult.version} · SHA-256{' '}
                <code>{verifyResult.pack_sha256.slice(0, 16)}…</code> ·{' '}
                {verifyResult.ed25519_verified
                  ? `Ed25519 подтверждён (${verifyResult.signer_id ?? 'signer'})`
                  : 'Без Ed25519 подписи'}
              </div>
            )}
            <div className="pill-actions">
              <button
                type="button"
                className="btn-secondary"
                disabled={!externalPackText.trim() || cartridgeBusy !== null}
                onClick={() => void handleVerifyExternal()}
              >
                Проверить SHA-256 &amp; Ed25519
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={!kbId || !externalPackText.trim() || cartridgeBusy !== null}
                onClick={() => void handleInstallExternal(true)}
              >
                Dry-Run внешнего пакета
              </button>
              <button
                type="button"
                disabled={!kbId || !externalPackText.trim() || cartridgeBusy !== null}
                onClick={() => void handleInstallExternal(false)}
              >
                Установить внешний пакет
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default CartridgeIngestWorkbench;
