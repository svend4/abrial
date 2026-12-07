import React, { useState } from 'react';
import {
  abrialApi,
  AudienceLevel,
  ProvenanceLevelsReport,
  ProvenanceLevelsRequestInput,
} from '../api/client';

interface ProvenanceLevelsPanelProps {
  kbId: string;
  initialFactId?: number;
  initialQuery?: string;
  initialWhyNot?: string;
  initialIsEvent?: boolean;
  demoSeeds?: Record<string, string>;
  compact?: boolean;
}

const LEVELS: { id: Exclude<AudienceLevel, 'all'>; label: string; badge: string }[] = [
  { id: 'executive', label: '1. Executive', badge: 'Вердикт' },
  { id: 'manager', label: '2. Manager', badge: 'Правила & Why-Not' },
  { id: 'analyst', label: '3. Analyst', badge: 'Дерево & @CONF' },
  { id: 'evidence', label: '4. Evidence', badge: 'Якоря & Факты' },
  { id: 'auditor', label: '5. Auditor', badge: 'SHA-256 + Ed25519' },
];

function verdictColor(verdict: string): string {
  if (verdict === 'VERIFIED_CANON' || verdict === 'DERIVED_VERIFIED' || verdict === 'WOULD_SUCCEED') {
    return '#15803d';
  }
  if (verdict === 'STORED_FACT' || verdict === 'DERIVED_BY_RULE') {
    return '#0369a1';
  }
  if (verdict === 'APPEALED' || verdict === 'UNVERIFIED_DRAFT') {
    return '#b45309';
  }
  return '#b91c1c';
}

export const ProvenanceLevelsPanel: React.FC<ProvenanceLevelsPanelProps> = ({
  kbId,
  initialFactId,
  initialQuery,
  initialWhyNot,
  initialIsEvent = false,
  demoSeeds,
  compact = false,
}) => {
  const [mode, setMode] = useState<'fact' | 'query' | 'why_not'>(
    initialFactId ? 'fact' : initialWhyNot ? 'why_not' : 'query',
  );
  const [factIdInput, setFactIdInput] = useState(initialFactId ? String(initialFactId) : '');
  const [queryInput, setQueryInput] = useState(initialQuery ?? '');
  const [whyNotInput, setWhyNotInput] = useState(initialWhyNot ?? '');
  const [isEvent, setIsEvent] = useState(initialIsEvent);
  const [locale, setLocale] = useState<'ru' | 'en'>('ru');
  const [signBundle, setSignBundle] = useState(true);
  const [activeTab, setActiveTab] = useState<Exclude<AudienceLevel, 'all'>>('executive');

  const [report, setReport] = useState<ProvenanceLevelsReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copiedMsg, setCopiedMsg] = useState<string | null>(null);

  const runProjection = async (override?: Partial<ProvenanceLevelsRequestInput>) => {
    setLoading(true);
    setError(null);
    setCopiedMsg(null);
    try {
      const payload: ProvenanceLevelsRequestInput = {
        locale,
        level: 'all',
        ...override,
      };
      if (!override?.fact_id && !override?.query && !override?.why_not_expr) {
        if (mode === 'fact') {
          const parsed = Number(factIdInput);
          if (!Number.isInteger(parsed) || parsed <= 0) {
            throw new Error('Укажите корректный числовой Fact ID (> 0)');
          }
          payload.fact_id = parsed;
        } else if (mode === 'query') {
          if (!queryInput.trim()) {
            throw new Error('Введите запрос (например, ReachesVia(UI_SaveBtn, D_DbRecord))');
          }
          payload.query = queryInput.trim();
        } else {
          if (!whyNotInput.trim()) {
            throw new Error('Введите выражение для Why-Not (например, Transfer(Alice, Bob, 500))');
          }
          payload.why_not_expr = whyNotInput.trim();
          payload.is_event = isEvent;
        }
      }
      if (signBundle && demoSeeds?.steward_carol) {
        payload.bundle_signing_seed_hex = demoSeeds.steward_carol;
        payload.bundle_signer_id = 'steward_carol';
      }
      const res = await abrialApi.getProvenanceLevels(kbId, payload);
      setReport(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка построения 5-уровневого Provenance');
    } finally {
      setLoading(false);
    }
  };

  const downloadText = (filename: string, content: string, mime: string) => {
    const blob = new Blob([content], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
    setCopiedMsg(`Сохранён файл ${filename}`);
  };

  return (
    <div
      style={{
        border: '1px solid rgba(148,163,184,0.35)',
        borderRadius: '10px',
        padding: compact ? '0.75rem' : '1rem',
        marginTop: compact ? '0.65rem' : 0,
      }}
    >
      <div
        style={{
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          flexWrap: 'wrap',
          gap: '0.5rem',
          marginBottom: '0.65rem',
        }}
      >
        <strong>5-уровневый Provenance (Executive → Auditor)</strong>
        <div style={{ display: 'flex', gap: '0.4rem', alignItems: 'center', flexWrap: 'wrap' }}>
          <select
            aria-label="Provenance locale"
            value={locale}
            onChange={(e) => setLocale(e.target.value as 'ru' | 'en')}
          >
            <option value="ru">RU</option>
            <option value="en">EN</option>
          </select>
          {demoSeeds?.steward_carol && (
            <label style={{ fontSize: '0.8rem', display: 'inline-flex', gap: '0.25rem', alignItems: 'center' }}>
              <input
                type="checkbox"
                checked={signBundle}
                onChange={(e) => setSignBundle(e.target.checked)}
              />
              Подписать Auditor-пакет (Ed25519)
            </label>
          )}
          <button
            type="button"
            className="btn-primary"
            disabled={loading}
            onClick={() => void runProjection()}
          >
            {loading ? 'Расчёт...' : 'Построить 5 уровней'}
          </button>
        </div>
      </div>

      {!compact && (
        <div
          style={{
            display: 'flex',
            gap: '0.5rem',
            flexWrap: 'wrap',
            alignItems: 'center',
            marginBottom: '0.75rem',
          }}
        >
          <select
            aria-label="Provenance target mode"
            value={mode}
            onChange={(e) => setMode(e.target.value as 'fact' | 'query' | 'why_not')}
          >
            <option value="query">Query (REAL / VIRT)</option>
            <option value="fact">Fact ID</option>
            <option value="why_not">Why-Not (Counterfactual)</option>
          </select>

          {mode === 'fact' && (
            <input
              aria-label="Provenance fact id"
              type="number"
              min={1}
              value={factIdInput}
              onChange={(e) => setFactIdInput(e.target.value)}
              placeholder="Fact ID (напр. 42)"
              style={{ width: '160px' }}
            />
          )}
          {mode === 'query' && (
            <input
              aria-label="Provenance query expression"
              type="text"
              value={queryInput}
              onChange={(e) => setQueryInput(e.target.value)}
              placeholder="ReachesVia(UI_SaveBtn, D_DbRecord) или MentionsNorm(Doc_NightSupport, N, O, V, S)"
              style={{ flex: 1, minWidth: '240px' }}
            />
          )}
          {mode === 'why_not' && (
            <>
              <input
                aria-label="Provenance why-not expression"
                type="text"
                value={whyNotInput}
                onChange={(e) => setWhyNotInput(e.target.value)}
                placeholder="Transfer(Alice, Bob, 500)"
                style={{ flex: 1, minWidth: '220px' }}
              />
              <label style={{ fontSize: '0.82rem', display: 'inline-flex', gap: '0.25rem' }}>
                <input
                  type="checkbox"
                  checked={isEvent}
                  onChange={(e) => setIsEvent(e.target.checked)}
                />
                Transient Event
              </label>
            </>
          )}
        </div>
      )}

      {error && <div className="error inline-alert">{error}</div>}
      {copiedMsg && (
        <div style={{ fontSize: '0.82rem', color: '#15803d', marginBottom: '0.5rem' }}>
          {copiedMsg}
        </div>
      )}

      {report && (
        <div>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: '0.5rem',
              flexWrap: 'wrap',
              marginBottom: '0.65rem',
            }}
          >
            <span
              style={{
                background: verdictColor(report.verdict),
                color: '#fff',
                padding: '0.18rem 0.55rem',
                borderRadius: '6px',
                fontSize: '0.78rem',
                fontWeight: 700,
              }}
            >
              {report.verdict}
            </span>
            <code style={{ fontSize: '0.84rem' }}>{report.target_summary}</code>
          </div>

          {/* 5 Audience Level Tabs */}
          <div
            role="tablist"
            aria-label="Audience provenance levels"
            style={{ display: 'flex', gap: '0.35rem', flexWrap: 'wrap', marginBottom: '0.75rem' }}
          >
            {LEVELS.map((lvl) => (
              <button
                key={lvl.id}
                role="tab"
                type="button"
                aria-selected={activeTab === lvl.id}
                className={activeTab === lvl.id ? 'btn-primary' : 'btn-secondary'}
                onClick={() => setActiveTab(lvl.id)}
              >
                {lvl.label} <span style={{ opacity: 0.78, fontSize: '0.76rem' }}>({lvl.badge})</span>
              </button>
            ))}
          </div>

          {/* Level 1: Executive */}
          {activeTab === 'executive' && report.executive && (
            <div style={{ fontSize: '0.88rem', display: 'grid', gap: '0.45rem' }}>
              <div>
                <strong>{report.executive.headline}</strong>
              </div>
              <p style={{ margin: 0 }}>{report.executive.summary}</p>
              <div style={{ display: 'flex', gap: '0.8rem', flexWrap: 'wrap' }}>
                <span>
                  Уверенность: <strong>{(report.executive.confidence_score * 100).toFixed(0)}%</strong>
                </span>
                <span>
                  Эскалация: <strong>{report.executive.escalation_decision}</strong>
                </span>
                <span>
                  Подпись Human Guardian:{' '}
                  <strong>{report.executive.signed_by_human_guardian ? '✓ ДА' : '✗ НЕТ'}</strong>
                </span>
                <span>
                  Активная апелляция:{' '}
                  <strong>{report.executive.has_active_appeal ? '⚠ ДА' : 'нет'}</strong>
                </span>
              </div>
              <div>
                <strong>Рекомендации:</strong>
                <ul style={{ margin: '0.25rem 0 0' }}>
                  {report.executive.recommendations.map((rec, i) => (
                    <li key={i}>{rec}</li>
                  ))}
                </ul>
              </div>
            </div>
          )}

          {/* Level 2: Manager */}
          {activeTab === 'manager' && report.manager && (
            <div style={{ fontSize: '0.86rem', display: 'grid', gap: '0.45rem' }}>
              <div>{report.manager.operational_summary}</div>
              {report.manager.governance && (
                <div
                  style={{
                    padding: '0.55rem 0.7rem',
                    borderRadius: '8px',
                    border: '1px solid rgba(148,163,184,0.3)',
                  }}
                >
                  <strong>Контур управления ({report.manager.governance.proposal_id}):</strong>{' '}
                  статус <code>{report.manager.governance.status}</code> · автор{' '}
                  <code>{report.manager.governance.author_id}</code> (
                  {report.manager.governance.author_kind}) · ревьюер{' '}
                  <code>{report.manager.governance.reviewer_id ?? '—'}</code>
                  {report.manager.governance.contested && (
                    <span style={{ color: '#b91c1c', marginLeft: '0.5rem' }}>
                      [ОСПОРЕНО ПО АПЕЛЛЯЦИИ]
                    </span>
                  )}
                </div>
              )}
              {(report.manager.failed_rule || report.manager.rollback_reason) && (
                <div style={{ color: '#b91c1c' }}>
                  <strong>Откат правила:</strong> {report.manager.failed_rule ?? '—'} —{' '}
                  {report.manager.rollback_reason ?? '—'}
                </div>
              )}
              {report.manager.counterfactual_fixes.length > 0 && (
                <div>
                  <strong>Проверенные контрафактические фиксы (Why-Not):</strong>
                  <ul style={{ margin: '0.25rem 0 0' }}>
                    {report.manager.counterfactual_fixes.map((fix, i) => (
                      <li key={i}>
                        <code>{fix.target}</code>: {fix.description}
                        {fix.candidate_expr && (
                          <>
                            {' '}
                            → <code>{fix.candidate_expr}</code>
                          </>
                        )}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          {/* Level 3: Analyst */}
          {activeTab === 'analyst' && report.analyst && (
            <div style={{ fontSize: '0.84rem', display: 'grid', gap: '0.5rem' }}>
              <div>
                <strong>5-факторная калибровка @CONF:</strong> итого{' '}
                <strong>{(report.analyst.confidence_score * 100).toFixed(1)}%</strong> (95% ДИ:{' '}
                {(report.analyst.ci_low * 100).toFixed(0)}%..
                {(report.analyst.ci_high * 100).toFixed(0)}%)
              </div>
              <div style={{ display: 'flex', gap: '0.75rem', flexWrap: 'wrap' }}>
                <span>DataQuality: {(report.analyst.confidence_factors.data_quality * 100).toFixed(0)}%</span>
                <span>RuleValidity: {(report.analyst.confidence_factors.rule_validity * 100).toFixed(0)}%</span>
                <span>ModelAgreement: {(report.analyst.confidence_factors.model_agreement * 100).toFixed(0)}%</span>
                <span>Freshness: {(report.analyst.confidence_factors.data_freshness * 100).toFixed(0)}%</span>
                <span>Coverage: {(report.analyst.confidence_factors.semantic_coverage * 100).toFixed(0)}%</span>
              </div>
              {report.analyst.matched_rows.length > 0 && (
                <div>
                  <strong>Строки вывода ({report.analyst.matched_rows.length}):</strong>
                  <ul style={{ margin: '0.2rem 0 0' }}>
                    {report.analyst.matched_rows.slice(0, 10).map((r, i) => (
                      <li key={i}>
                        <code>{r}</code>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {report.analyst.execution_trace.length > 0 && (
                <div>
                  <strong>Трасса исполнения:</strong>
                  <pre style={{ margin: '0.25rem 0 0', fontSize: '0.78rem', overflowX: 'auto' }}>
                    {report.analyst.execution_trace.join('\n')}
                  </pre>
                </div>
              )}
            </div>
          )}

          {/* Level 4: Evidence */}
          {activeTab === 'evidence' && report.evidence && (
            <div style={{ fontSize: '0.85rem', display: 'grid', gap: '0.5rem' }}>
              {report.evidence.epistemic_warning && (
                <div
                  style={{
                    padding: '0.5rem 0.7rem',
                    borderRadius: '8px',
                    border: '1px solid rgba(217,119,6,0.55)',
                    color: '#b45309',
                  }}
                >
                  <strong>⚠ {report.evidence.epistemic_warning}</strong>
                </div>
              )}
              <div>
                <strong>Базовые факты ({report.evidence.supporting_facts.length}):</strong>
                {report.evidence.supporting_facts.length === 0 ? (
                  <span style={{ opacity: 0.7 }}> нет привязанных базовых фактов</span>
                ) : (
                  <ul style={{ margin: '0.25rem 0 0' }}>
                    {report.evidence.supporting_facts.map((f) => (
                      <li key={f.fact_id}>
                        <code>#{f.fact_id}</code> {f.fact_text} · статус{' '}
                        <code>{f.epistemic_status}</code>
                        {f.proposal_id ? ` · канон ${f.proposal_id}` : ''}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              <div>
                <strong>Якоря первоисточников ({report.evidence.source_anchors.length}):</strong>
                {report.evidence.source_anchors.length === 0 ? (
                  <span style={{ opacity: 0.7 }}> не прикреплены</span>
                ) : (
                  <ul style={{ margin: '0.25rem 0 0' }}>
                    {report.evidence.source_anchors.map((a, i) => (
                      <li key={i}>
                        <code>{a.file}</code> :: <code>{a.anchor}</code> (v{a.version}
                        {a.content_hash ? `, hash ${a.content_hash}` : ''})
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              {report.evidence.review_rationales.length > 0 && (
                <div>
                  <strong>Аргументация черновиков, ревью и апелляций:</strong>
                  <ul style={{ margin: '0.25rem 0 0' }}>
                    {report.evidence.review_rationales.map((r, i) => (
                      <li key={i}>{r}</li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}

          {/* Level 5: Auditor */}
          {activeTab === 'auditor' && report.auditor && (
            <div style={{ fontSize: '0.84rem', display: 'grid', gap: '0.5rem' }}>
              <div
                style={{
                  padding: '0.55rem 0.75rem',
                  borderRadius: '8px',
                  border: `1px solid ${report.auditor.ed25519_all_valid ? 'rgba(21,128,61,0.5)' : 'rgba(220,38,38,0.6)'}`,
                }}
              >
                <strong>
                  Крипто-целостность ({report.auditor.bundle_version}):{' '}
                  {report.auditor.ed25519_all_valid ? '✓ ВСЕ ПОДПИСИ Ed25519 ВАЛИДНЫ' : '✗ НАРУШЕНИЕ'}
                </strong>{' '}
                ({report.auditor.checked_signatures} проверенных Ed25519 подписей)
              </div>
              <div>
                <strong>Bundle SHA-256:</strong>{' '}
                <code style={{ wordBreak: 'break-all' }}>{report.auditor.bundle_sha256}</code>
              </div>
              <div>
                <strong>Trust Ledger Head:</strong>{' '}
                <code style={{ wordBreak: 'break-all' }}>{report.auditor.trust_ledger_head_hash}</code>
              </div>
              {report.auditor.bundle_signature_hex && (
                <div>
                  <strong>Ed25519 подпись пакета ({report.auditor.bundle_signer_id}):</strong>{' '}
                  <code style={{ wordBreak: 'break-all' }}>{report.auditor.bundle_signature_hex}</code>
                </div>
              )}
              <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() =>
                    downloadText(
                      `abrial-audit-${kbId}.json`,
                      JSON.stringify(report, null, 2),
                      'application/json',
                    )
                  }
                >
                  Экспорт Auditor JSON
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() =>
                    downloadText(
                      `abrial-audit-${kbId}.md`,
                      report.auditor?.markdown_report ?? '',
                      'text/markdown',
                    )
                  }
                >
                  Экспорт Markdown-отчёта
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
};

export default ProvenanceLevelsPanel;
