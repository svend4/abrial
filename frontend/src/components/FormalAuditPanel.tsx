import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  FormalAuditReport,
  Lean4ExportBundle,
} from '../api/client';

interface FormalAuditPanelProps {
  kbId: string;
  revision?: number;
  onWorkspaceMutated?: () => void;
}

function downloadText(filename: string, content: string, mime = 'text/plain;charset=utf-8') {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

function kernelColor(status: string): string {
  if (status === 'KERNEL_PROVEN_INDEPENDENT') return '#22c55e';
  if (status === 'KERNEL_VALID_WITH_AXIOMS') return '#f59e0b';
  return '#ef4444';
}

function faithfulnessColor(status: string): string {
  if (status === 'ALIGNED_HUMAN_VERIFIED') return '#22c55e';
  if (status === 'PARTIAL_OR_DISCREPANCY') return '#f59e0b';
  return '#64748b';
}

const FormalAuditPanel: React.FC<FormalAuditPanelProps> = ({
  kbId,
  revision,
  onWorkspaceMutated,
}) => {
  const [scopeExpr, setScopeExpr] = useState('');
  const [auditBusy, setAuditBusy] = useState(false);
  const [auditError, setAuditError] = useState<string | null>(null);
  const [audit, setAudit] = useState<FormalAuditReport | null>(null);

  // Faithfulness review form (RuleFormalIndepAuditor: author_id != auditor_id)
  const [claimId, setClaimId] = useState('Claim_MainConvergence');
  const [sourceFile, setSourceFile] = useState('deepmind_paper.pdf');
  const [sourceAnchor, setSourceAnchor] = useState('thm-4.1-main');
  const [authorId, setAuthorId] = useState('ai_formalizer');
  const [auditorId, setAuditorId] = useState('human_math_auditor');
  const [verdict, setVerdict] = useState<
    | 'aligned_human_verified'
    | 'oversimplified'
    | 'dropped_condition'
    | 'specialized_case'
    | 'diverged_from_source'
    | 'unaligned'
  >('dropped_condition');
  const [note, setNote] = useState(
    'Упрощена гипотеза сепарабельности при формализации (расхождение перевода, не ошибка статьи).',
  );
  const [reviewBusy, setReviewBusy] = useState(false);
  const [reviewError, setReviewError] = useState<string | null>(null);
  const [reviewSuccess, setReviewSuccess] = useState<string | null>(null);

  // Lean 4 + formalization.yaml export state
  const [signerId, setSignerId] = useState('formal_auditor');
  const [signingPassphrase, setSigningPassphrase] = useState('');
  const [exportBusy, setExportBusy] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [leanBundle, setLeanBundle] = useState<Lean4ExportBundle | null>(null);
  const [previewTab, setPreviewTab] = useState<'lean' | 'yaml'>('lean');

  const [seedBusy, setSeedBusy] = useState(false);

  const runAudit = useCallback(
    async (exprOverride?: string) => {
      if (!kbId) return;
      setAuditBusy(true);
      setAuditError(null);
      try {
        const expr = (exprOverride ?? scopeExpr).trim();
        const rep = await abrialApi.runFormalAudit(kbId, {
          expr: expr || undefined,
          open_scan: true,
        });
        setAudit(rep);
      } catch (err) {
        setAuditError(err instanceof Error ? err.message : 'Ошибка запуска Formal Audit');
      } finally {
        setAuditBusy(false);
      }
    },
    [kbId, scopeExpr],
  );

  useEffect(() => {
    void runAudit('');
  }, [kbId, revision]); // eslint-disable-line react-hooks/exhaustive-deps

  const handleInstallFormalCartridge = async () => {
    if (!kbId) return;
    setSeedBusy(true);
    setAuditError(null);
    try {
      await abrialApi.installCartridge(
        kbId,
        { cartridge_id: 'formal-paper-audit', run_rules: true, dry_run: false },
        revision,
      );
      onWorkspaceMutated?.();
      await runAudit('');
    } catch (err) {
      setAuditError(
        err instanceof Error ? err.message : 'Не удалось установить картридж formal-paper-audit',
      );
    } finally {
      setSeedBusy(false);
    }
  };

  const handleSubmitReview = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!kbId) return;
    setReviewBusy(true);
    setReviewError(null);
    setReviewSuccess(null);
    try {
      const res = await abrialApi.recordFaithfulnessReview(
        kbId,
        {
          claim_id: claimId.trim(),
          source_file: sourceFile.trim() || 'source.pdf',
          source_anchor: sourceAnchor.trim() || 'sec-1',
          author_id: authorId.trim(),
          auditor_id: auditorId.trim(),
          verdict,
          note: note.trim(),
        },
        revision,
      );
      setAudit(res.audit);
      setReviewSuccess(
        `Записана проверка соответствия для ${res.entry.claim_id} (${res.entry.verdict}) аудитором ${res.entry.auditor_id} (rev #${res.revision}).`,
      );
      onWorkspaceMutated?.();
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : 'Ошибка записи проверки соответствия');
    } finally {
      setReviewBusy(false);
    }
  };

  const handleExportLean4 = async () => {
    if (!kbId) return;
    setExportBusy(true);
    setExportError(null);
    try {
      const b = await abrialApi.exportLean4Json(kbId, {
        signer_id: signerId.trim() || undefined,
        signing_passphrase: signingPassphrase.trim() || undefined,
      });
      setLeanBundle(b);
    } catch (err) {
      setExportError(err instanceof Error ? err.message : 'Ошибка экспорта Lean 4');
    } finally {
      setExportBusy(false);
    }
  };

  return (
    <div className="stack-md">
      <div
        className="card"
        style={{
          borderLeft: '4px solid #a855f7',
          background: 'rgba(168, 85, 247, 0.08)',
          padding: '10px 14px',
        }}
      >
        <strong>Две независимые оси верификации (DeepMind Formal Papers / PaperLib):</strong>{' '}
        <strong>Ось 1 — Валидность ядра и след аксиом (<code>lake exe axioms</code>)</strong>{' '}
        проверяет, опирается ли вывод на доказанные факты или на <code>@[megatheorem]</code> /{' '}
        <code>mentioned</code> / <code>stale</code> листья.{' '}
        <strong>Ось 2 — Соответствие оригиналу (Source Faithfulness)</strong> требует независимого
        человека-аудитора (<code>author ≠ auditor</code>, активное правило{' '}
        <code>RuleFormalIndepAuditor</code>) и отделяет расхождения перевода от ошибок исходной
        статьи.
      </div>

      {/* Controls */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Аудит аксиом (Axiom Footprint) и вердикт по двум осям</h3>
          <div className="pill-actions">
            <button
              type="button"
              className="btn-secondary"
              disabled={!kbId || seedBusy}
              onClick={() => void handleInstallFormalCartridge()}
            >
              {seedBusy ? 'Установка…' : 'Загрузить демо-картридж formal-paper-audit'}
            </button>
          </div>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void runAudit();
          }}
          className="inline-form"
          style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}
        >
          <input
            type="text"
            value={scopeExpr}
            onChange={(e) => setScopeExpr(e.target.value)}
            placeholder="Опционально VIRT/REAL запрос, напр.: PaperDependsOn(A, B) (пусто = вся KB)"
            style={{ flex: 1, minWidth: 260 }}
          />
          <button type="submit" disabled={!kbId || auditBusy}>
            {auditBusy ? 'Аудит…' : 'Запустить Formal Audit'}
          </button>
          <button
            type="button"
            className="btn-secondary"
            disabled={!kbId || auditBusy}
            onClick={() => {
              setScopeExpr('PaperDependsOn(A, B)');
              void runAudit('PaperDependsOn(A, B)');
            }}
          >
            Аудит PaperDependsOn(A, B)
          </button>
        </form>

        {auditError && <div className="error inline-alert">{auditError}</div>}

        {audit && (
          <div className="stack-sm">
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fit, minmax(280px, 1fr))',
                gap: 12,
              }}
            >
              <div
                className="card"
                style={{
                  borderLeft: `4px solid ${kernelColor(audit.kernel_status)}`,
                  padding: '10px 14px',
                }}
              >
                <div className="muted-note">Ось 1 · Валидность ядра (Kernel & Axioms)</div>
                <strong style={{ fontSize: '1rem' }}>{audit.kernel_status}</strong>
                <div className="muted-note" style={{ marginTop: 4 }}>
                  Тесты :TEST: <strong>{audit.tests_passed}/{audit.tests_total}</strong> · Стратификация:{' '}
                  <strong>{audit.stratified ? 'OK' : 'FAIL'}</strong>
                </div>
                <div className="muted-note">
                  Доказано: <strong>{audit.proven_facts_count}</strong> · @[megatheorem]:{' '}
                  <strong>{audit.megatheorem_axioms_count}</strong> · Неподтвержд.:{' '}
                  <strong>{audit.unverified_leaves_count}</strong> · Stale:{' '}
                  <strong>{audit.stale_leaves_count}</strong>
                </div>
              </div>

              <div
                className="card"
                style={{
                  borderLeft: `4px solid ${faithfulnessColor(audit.source_faithfulness_status)}`,
                  padding: '10px 14px',
                }}
              >
                <div className="muted-note">Ось 2 · Соответствие тексту (Source Faithfulness)</div>
                <strong style={{ fontSize: '1rem' }}>{audit.source_faithfulness_status}</strong>
                <div className="muted-note" style={{ marginTop: 4 }}>
                  Подтверждено человеком: <strong>{audit.aligned_claims_count}</strong> · Расхождения
                  перевода (Discrepancy): <strong>{audit.discrepancy_count}</strong>
                </div>
                <div className="muted-note">
                  SHA-256 аудита: <code>{audit.audit_sha256.slice(0, 16)}…</code>
                </div>
              </div>
            </div>

            {audit.warnings.length > 0 && (
              <div
                className="card"
                style={{
                  borderLeft: '4px solid #f59e0b',
                  background: 'rgba(245, 158, 11, 0.08)',
                  padding: '8px 12px',
                }}
              >
                <strong>Предупреждения границ верификации:</strong>
                <ul style={{ margin: '6px 0 0 18px', padding: 0 }}>
                  {audit.warnings.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              </div>
            )}

            {audit.derived_claims.length > 0 && (
              <div>
                <h4>Аудит выведенных VIRT-строк ({audit.derived_claims.length})</h4>
                <div className="table-wrap">
                  <table>
                    <thead>
                      <tr>
                        <th>#</th>
                        <th>Привязки (Bindings)</th>
                        <th>Доказано</th>
                        <th>@[megatheorem]</th>
                        <th>Unverified</th>
                        <th>Независимо от аксиом</th>
                      </tr>
                    </thead>
                    <tbody>
                      {audit.derived_claims.map((c) => (
                        <tr key={c.row_index}>
                          <td>{c.row_index}</td>
                          <td>
                            <code>{c.bindings_summary}</code>
                          </td>
                          <td>{c.proven_leaves}</td>
                          <td>{c.axiom_leaves}</td>
                          <td>{c.unverified_leaves}</td>
                          <td>{c.independent_of_axioms ? 'YES' : 'NO (аксиомы)'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            )}

            {audit.axioms.length > 0 && (
              <div>
                <h4>След аксиом и неподтверждённых листьев ({audit.axioms.length})</h4>
                <div className="table-wrap">
                  <table>
                    <thead>
                      <tr>
                        <th>Тип опоры</th>
                        <th>Имя аксиомы Lean 4</th>
                        <th>Факт Abrial</th>
                        <th>Статус</th>
                        <th>Якорь (SourceAnchor)</th>
                      </tr>
                    </thead>
                    <tbody>
                      {audit.axioms.map((ax) => (
                        <tr key={ax.fact_id}>
                          <td>
                            <code>{ax.foundation_kind}</code>
                          </td>
                          <td>
                            <code>{ax.lean_axiom_name}</code>
                          </td>
                          <td>
                            <code>{ax.fact_display}</code>
                          </td>
                          <td>{ax.raw_status}</td>
                          <td>{ax.source_anchor ?? '—'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            )}

            {audit.discrepancies.length > 0 && (
              <div>
                <h4>Заметки о расхождении перевода ({audit.discrepancies.length})</h4>
                <div className="stack-sm">
                  {audit.discrepancies.map((d, idx) => (
                    <div
                      key={`${d.claim_id}-${idx}`}
                      className="card"
                      style={{ borderLeft: '4px solid #f59e0b', padding: '8px 12px' }}
                    >
                      <div className="section-toolbar">
                        <strong>
                          {d.claim_id} · <code>{d.verdict}</code>
                        </strong>
                        <code>
                          {d.source_file}#{d.source_anchor}
                        </code>
                      </div>
                      <div className="muted-note">
                        Автор формализации: <code>{d.author_id}</code> · Независимый аудитор:{' '}
                        <code>{d.auditor_id}</code>
                      </div>
                      <p style={{ margin: '4px 0' }}>{d.note}</p>
                      <div className="muted-note" style={{ fontStyle: 'italic' }}>
                        {d.warning}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}
      </div>

      {/* Independent Human Faithfulness Review Form */}
      <form onSubmit={handleSubmitReview} className="card stack-sm">
        <h3>Записать независимую проверку Source Faithfulness / Discrepancy Note</h3>
        <div className="muted-note">
          Активное правило ядра <code>RuleFormalIndepAuditor</code> откатывает транзакцию (HTTP 409),
          если <code>author_id === auditor_id</code>.
        </div>
        <div className="create-kb-fields">
          <label>
            ID утверждения (Claim)
            <input type="text" value={claimId} onChange={(e) => setClaimId(e.target.value)} />
          </label>
          <label>
            Файл-источник
            <input type="text" value={sourceFile} onChange={(e) => setSourceFile(e.target.value)} />
          </label>
          <label>
            Якорь (теорема/секция)
            <input
              type="text"
              value={sourceAnchor}
              onChange={(e) => setSourceAnchor(e.target.value)}
            />
          </label>
          <label>
            Автор формализации (Author)
            <input type="text" value={authorId} onChange={(e) => setAuthorId(e.target.value)} />
          </label>
          <label>
            Независимый аудитор (Auditor ≠ Author)
            <input type="text" value={auditorId} onChange={(e) => setAuditorId(e.target.value)} />
          </label>
          <label>
            Вердикт соответствия
            <select
              aria-label="Вердикт соответствия"
              value={verdict}
              onChange={(e) =>
                setVerdict(
                  e.target.value as
                    | 'aligned_human_verified'
                    | 'oversimplified'
                    | 'dropped_condition'
                    | 'specialized_case'
                    | 'diverged_from_source'
                    | 'unaligned',
                )
              }
            >
              <option value="aligned_human_verified">aligned_human_verified (Полное совпадение)</option>
              <option value="dropped_condition">dropped_condition (Опущено условие)</option>
              <option value="oversimplified">oversimplified (Упрощённая формулировка)</option>
              <option value="specialized_case">specialized_case (Частный случай)</option>
              <option value="diverged_from_source">diverged_from_source (Расхождение с источником)</option>
              <option value="unaligned">unaligned (Требует доработки)</option>
            </select>
          </label>
        </div>
        <label>
          Комментарий аудитора (Discrepancy Note)
          <input type="text" value={note} onChange={(e) => setNote(e.target.value)} />
        </label>
        <div className="pill-actions">
          <button type="submit" disabled={!kbId || reviewBusy}>
            {reviewBusy ? 'Запись…' : 'Записать проверку соответствия'}
          </button>
        </div>
        {reviewError && <div className="error inline-alert">{reviewError}</div>}
        {reviewSuccess && <div className="success inline-alert">{reviewSuccess}</div>}
      </form>

      {/* Zero-dep Lean 4 (.lean) + formalization.yaml Exporter */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Экспорт в Lean 4 (<code>.lean</code> без <code>sorry</code>) и <code>formalization.yaml</code></h3>
          <div className="pill-actions">
            <button type="button" disabled={!kbId || exportBusy} onClick={() => void handleExportLean4()}>
              {exportBusy ? 'Экспорт…' : 'Сгенерировать Lean 4 + YAML'}
            </button>
            {leanBundle && (
              <>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() =>
                    downloadText(`${leanBundle.module_name}.lean`, leanBundle.lean_code)
                  }
                >
                  Скачать .lean
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() =>
                    downloadText(
                      'formalization.yaml',
                      leanBundle.formalization_yaml,
                      'text/yaml;charset=utf-8',
                    )
                  }
                >
                  Скачать formalization.yaml
                </button>
              </>
            )}
          </div>
        </div>

        <div className="create-kb-fields">
          <label>
            Подписант Ed25519 (опционально)
            <input type="text" value={signerId} onChange={(e) => setSignerId(e.target.value)} />
          </label>
          <label>
            Passphrase Ed25519 (для подписи экспорта)
            <input
              type="password"
              value={signingPassphrase}
              onChange={(e) => setSigningPassphrase(e.target.value)}
              placeholder="Оставьте пустым без подписи"
            />
          </label>
        </div>

        {exportError && <div className="error inline-alert">{exportError}</div>}

        {leanBundle && (
          <div className="stack-sm">
            <div className="muted-note">
              Модуль: <code>{leanBundle.module_name}</code> (Lean {leanBundle.lean_version}) ·{' '}
              <code>no_sorry={String(leanBundle.no_sorry)}</code> · Классов: {leanBundle.classes_exported}{' '}
              · Связей: {leanBundle.links_exported} · Фактов: {leanBundle.facts_exported} · Аксиом:{' '}
              {leanBundle.megatheorem_axioms_count}
              {leanBundle.signature_hex && (
                <>
                  {' '}
                  · <strong>Ed25519:</strong> <code>{leanBundle.signature_hex.slice(0, 16)}…</code>
                </>
              )}
            </div>
            <div className="pill-actions">
              <button
                type="button"
                className={previewTab === 'lean' ? '' : 'btn-secondary'}
                onClick={() => setPreviewTab('lean')}
              >
                {leanBundle.module_name}.lean
              </button>
              <button
                type="button"
                className={previewTab === 'yaml' ? '' : 'btn-secondary'}
                onClick={() => setPreviewTab('yaml')}
              >
                formalization.yaml
              </button>
            </div>
            <pre className="code-block" style={{ maxHeight: 340, overflow: 'auto' }}>
              {previewTab === 'lean' ? leanBundle.lean_code : leanBundle.formalization_yaml}
            </pre>
          </div>
        )}
      </div>
    </div>
  );
};

export default FormalAuditPanel;
