import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ActorKind,
  GovernanceProposal,
  TrustActorRecord,
  TrustAuditResponse,
  TrustRole,
} from '../api/client';
import ProvenanceLevelsPanel from './ProvenanceLevelsPanel';

interface TrustGovernanceWorkbenchProps {
  kbId: string;
  revision?: number;
  onWorkspaceMutated?: () => void;
}

const DEMO_DEFAULT_PASSPHRASES: Record<string, string> = {
  analyst_alice: 'demo-alice-2026',
  ai_extractor: 'demo-ai-2026',
  guardian_bob: 'demo-bob-2026',
  steward_carol: 'demo-carol-2026',
};

function statusBadgeStyle(status: string): React.CSSProperties {
  const bg =
    status === 'canon'
      ? '#15803d'
      : status === 'draft'
        ? '#0369a1'
        : status === 'appealed'
          ? '#b45309'
          : '#b91c1c';
  return {
    background: bg,
    color: '#fff',
    borderRadius: '6px',
    padding: '0.12rem 0.5rem',
    fontSize: '0.76rem',
    fontWeight: 700,
    textTransform: 'uppercase',
  };
}

export const TrustGovernanceWorkbench: React.FC<TrustGovernanceWorkbenchProps> = ({
  kbId,
  revision,
  onWorkspaceMutated,
}) => {
  const [section, setSection] = useState<'governance' | 'actors' | 'provenance'>('governance');
  const [actors, setActors] = useState<TrustActorRecord[]>([]);
  const [proposals, setProposals] = useState<GovernanceProposal[]>([]);
  const [audit, setAudit] = useState<TrustAuditResponse | null>(null);
  const [seedCache, setSeedCache] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(false);
  const [banner, setBanner] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

  // Register actor form
  const [newActorId, setNewActorId] = useState('');
  const [newDisplayName, setNewDisplayName] = useState('');
  const [newKind, setNewKind] = useState<ActorKind>('human');
  const [newRole, setNewRole] = useState<TrustRole>('author');
  const [newPassphrase, setNewPassphrase] = useState('');

  // Submit draft form
  const [draftAuthorId, setDraftAuthorId] = useState('ai_extractor');
  const [draftTitle, setDraftTitle] = useState('');
  const [draftDdl, setDraftDdl] = useState('');
  const [draftRationale, setDraftRationale] = useState('');
  const [draftPassphrase, setDraftPassphrase] = useState('');

  // Review / Appeal inputs per proposal
  const [reviewerId, setReviewerId] = useState('guardian_bob');
  const [reviewNote, setReviewNote] = useState('Independently verified against primary source');
  const [appellantId, setAppellantId] = useState('analyst_alice');
  const [appealRationale, setAppealRationale] = useState('');
  const [resolverId, setResolverId] = useState('steward_carol');

  // Audit filter
  const [auditActorFilter, setAuditActorFilter] = useState('');
  const [auditKindFilter, setAuditKindFilter] = useState('');
  const [auditActionFilter, setAuditActionFilter] = useState('');

  const loadAll = useCallback(async () => {
    if (!kbId) return;
    setLoading(true);
    try {
      const [actRes, propRes, audRes] = await Promise.all([
        abrialApi.listTrustActors(kbId),
        abrialApi.listTrustProposals(kbId),
        abrialApi.getTrustAudit(kbId, {
          performed_by: auditActorFilter || undefined,
          actor_kind: auditKindFilter || undefined,
          action: auditActionFilter || undefined,
        }),
      ]);
      setActors(actRes.actors);
      setProposals(propRes.proposals);
      setAudit(audRes);
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Failed to load trust governance state',
      });
    } finally {
      setLoading(false);
    }
  }, [kbId, auditActorFilter, auditKindFilter, auditActionFilter]);

  useEffect(() => {
    void loadAll();
  }, [loadAll, revision]);

  const proofFor = (actorId: string, manualPassphrase?: string) => {
    if (seedCache[actorId]) {
      return { signing_seed_hex: seedCache[actorId] };
    }
    if (manualPassphrase?.trim()) {
      return { passphrase: manualPassphrase.trim() };
    }
    if (DEMO_DEFAULT_PASSPHRASES[actorId]) {
      return { passphrase: DEMO_DEFAULT_PASSPHRASES[actorId] };
    }
    return {};
  };

  const handleSeedDemo = async () => {
    setBanner(null);
    try {
      const res = await abrialApi.seedTrustDemo(kbId, revision);
      setSeedCache((prev) => ({ ...prev, ...res.demo_seeds }));
      setBanner({
        kind: 'ok',
        text: `Демо-контур Ed25519 инициализирован: 4 актора, ${res.verification.valid_signatures} валидных RFC 8032 подписей.`,
      });
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка инициализации демо-контура',
      });
    }
  };

  const handleRegisterActor = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newActorId.trim()) return;
    setBanner(null);
    try {
      const res = await abrialApi.registerTrustActor(
        kbId,
        {
          actor_id: newActorId.trim(),
          display_name: newDisplayName.trim() || undefined,
          kind: newKind,
          role: newRole,
          passphrase: newPassphrase.trim() || undefined,
        },
        revision,
      );
      if (res.generated_seed_hex) {
        setSeedCache((prev) => ({ ...prev, [res.actor.actor_id]: res.generated_seed_hex! }));
      }
      setBanner({
        kind: 'ok',
        text: `Актор '${res.actor.actor_id}' (${res.actor.kind}/${res.actor.role}) зарегистрирован с Ed25519 ключом ${res.actor.public_key_hex.slice(0, 16)}…`,
      });
      setNewActorId('');
      setNewDisplayName('');
      setNewPassphrase('');
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Ошибка регистрации актора',
      });
    }
  };

  const handleRevokeActor = async (targetActorId: string) => {
    setBanner(null);
    const revoker = actors.find((a) => a.kind === 'human' && !a.revoked && (a.role === 'steward' || a.role === 'guardian'))?.actor_id ?? 'steward_carol';
    try {
      await abrialApi.revokeTrustActor(
        kbId,
        targetActorId,
        {
          revoked_by: revoker,
          reason: 'Key rotated / revoked via Trust Workbench',
          ...proofFor(revoker),
        },
        revision,
      );
      setBanner({ kind: 'ok', text: `Ключ актора '${targetActorId}' отозван (подпись ${revoker}).` });
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({ kind: 'err', text: err instanceof Error ? err.message : 'Ошибка отзыва ключа' });
    }
  };

  const handleSubmitDraft = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!draftAuthorId.trim() || !draftDdl.trim()) return;
    setBanner(null);
    try {
      const res = await abrialApi.submitTrustProposal(
        kbId,
        {
          author_id: draftAuthorId,
          title: draftTitle.trim() || 'Draft DDL proposal',
          ddl: draftDdl.trim(),
          rationale: draftRationale.trim() || 'Submitted via Trust Workbench',
          ...proofFor(draftAuthorId, draftPassphrase),
        },
        revision,
      );
      setBanner({
        kind: 'ok',
        text: `Черновик ${res.proposal.id} подписан Ed25519 от '${res.proposal.author_id}' (${res.proposal.author_kind}) и ожидает Human Guardian.`,
      });
      setDraftTitle('');
      setDraftDdl('');
      setDraftRationale('');
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({ kind: 'err', text: err instanceof Error ? err.message : 'Ошибка подачи черновика' });
    }
  };

  const handleReview = async (pid: string, who: string, approve: boolean) => {
    setBanner(null);
    try {
      const res = await abrialApi.reviewTrustProposal(
        kbId,
        pid,
        {
          reviewer_id: who,
          approve,
          note: reviewNote.trim() || (approve ? 'Approved into Canon' : 'Rejected'),
          ...proofFor(who),
        },
        revision,
      );
      setBanner({
        kind: 'ok',
        text: approve
          ? `Предложение ${res.proposal.id} переведено в CANON подписью ${who} (добавлено фактов: ${res.proposal.applied_fact_ids.length}).`
          : `Предложение ${res.proposal.id} отклонено ревьюером ${who}.`,
      });
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Шлюз отклонил операцию ревью',
      });
    }
  };

  const handleAppeal = async (pid: string) => {
    setBanner(null);
    try {
      await abrialApi.fileTrustAppeal(
        kbId,
        pid,
        {
          appellant_id: appellantId,
          rationale: appealRationale.trim() || 'Disputed evidence anchor or norm applicability',
          ...proofFor(appellantId),
        },
        revision,
      );
      setBanner({ kind: 'ok', text: `Подана подписанная апелляция на ${pid} от ${appellantId}.` });
      setAppealRationale('');
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({ kind: 'err', text: err instanceof Error ? err.message : 'Ошибка подачи апелляции' });
    }
  };

  const handleResolveAppeal = async (pid: string, uphold: boolean) => {
    setBanner(null);
    try {
      const res = await abrialApi.resolveTrustAppeal(
        kbId,
        pid,
        {
          resolver_id: resolverId,
          uphold,
          note: uphold ? 'Appeal upheld — prior decision overturned' : 'Appeal dismissed — decision confirmed',
          ...proofFor(resolverId),
        },
        revision,
      );
      setBanner({
        kind: 'ok',
        text: `Апелляция по ${pid} разрешена (${uphold ? 'удовлетворена' : 'отклонена'}) -> статус '${res.proposal.status}'.`,
      });
      onWorkspaceMutated?.();
      await loadAll();
    } catch (err) {
      setBanner({ kind: 'err', text: err instanceof Error ? err.message : 'Ошибка разрешения апелляции' });
    }
  };

  const tv = audit?.trust_verification;

  return (
    <section className="panel" aria-label="Cryptographic Trust & 5-Level Provenance">
      <div className="panel-header" style={{ flexWrap: 'wrap', gap: '0.65rem' }}>
        <div>
          <h2>Trust, Ed25519 Governance &amp; 5-Level Provenance</h2>
          <p className="panel-subtitle">
            Крипто-подписи RFC 8032 Ed25519 · Жёсткий барьер <code>Machine → Draft ONLY</code> ·
            Независимый шлюз <code>Draft → Human Guardian → Canon / Appeal</code> · 5-уровневая объяснимость
          </p>
        </div>
        <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap' }}>
          <button type="button" className="btn-primary" onClick={() => void handleSeedDemo()}>
            Заполнить демо-контур Ed25519
          </button>
          <button
            type="button"
            className="btn-secondary"
            disabled={loading}
            onClick={() => void loadAll()}
          >
            Обновить
          </button>
        </div>
      </div>

      {/* Live Cryptographic Integrity Strip */}
      <div
        style={{
          display: 'flex',
          gap: '0.75rem',
          flexWrap: 'wrap',
          alignItems: 'center',
          padding: '0.65rem 0.9rem',
          borderRadius: '10px',
          border: `1px solid ${tv?.valid !== false ? 'rgba(21,128,61,0.45)' : 'rgba(220,38,38,0.6)'}`,
          marginBottom: '0.9rem',
          fontSize: '0.85rem',
        }}
      >
        <strong>
          {tv?.valid !== false
            ? '✓ SHA-256 + Ed25519 Ledger: VALID'
            : '✗ INTEGRITY VIOLATION DETECTED'}
        </strong>
        <span>Акторы: {actors.length}</span>
        <span>Предложения: {proposals.length}</span>
        <span>Проверенных Ed25519 подписей: {tv?.valid_signatures ?? 0}</span>
        {tv?.head_hash && (
          <span>
            Head: <code>{tv.head_hash.slice(0, 16)}…</code>
          </span>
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

      {/* Sub-navigation tabs */}
      <div style={{ display: 'flex', gap: '0.45rem', flexWrap: 'wrap', marginBottom: '1rem' }}>
        <button
          type="button"
          className={section === 'governance' ? 'btn-primary' : 'btn-secondary'}
          onClick={() => setSection('governance')}
        >
          1. Шлюз Draft → Canon → Appeal &amp; Audit
        </button>
        <button
          type="button"
          className={section === 'actors' ? 'btn-primary' : 'btn-secondary'}
          onClick={() => setSection('actors')}
        >
          2. Акторы (Human vs Machine) &amp; Ed25519 ключи
        </button>
        <button
          type="button"
          className={section === 'provenance' ? 'btn-primary' : 'btn-secondary'}
          onClick={() => setSection('provenance')}
        >
          3. 5-уровневый Provenance (Executive → Auditor)
        </button>
      </div>

      {/* ==================== SECTION 1: GOVERNANCE GATE & AUDIT ==================== */}
      {section === 'governance' && (
        <div style={{ display: 'grid', gap: '1rem' }}>
          {/* Submit Draft Form */}
          <form
            onSubmit={handleSubmitDraft}
            style={{
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: '10px',
              padding: '0.85rem',
              display: 'grid',
              gap: '0.6rem',
            }}
          >
            <strong>Подать подписанный Draft-черновик (Human или Machine)</strong>
            <div style={{ display: 'flex', gap: '0.6rem', flexWrap: 'wrap' }}>
              <label style={{ minWidth: '170px' }}>
                Автор
                <select
                  aria-label="Draft author"
                  value={draftAuthorId}
                  onChange={(e) => setDraftAuthorId(e.target.value)}
                >
                  {actors.filter((a) => !a.revoked).map((a) => (
                    <option key={a.actor_id} value={a.actor_id}>
                      {a.actor_id} ({a.kind}/{a.role})
                    </option>
                  ))}
                  {actors.length === 0 && <option value="ai_extractor">ai_extractor</option>}
                </select>
              </label>
              <label style={{ flex: 1, minWidth: '200px' }}>
                Заголовок предложения
                <input
                  type="text"
                  value={draftTitle}
                  onChange={(e) => setDraftTitle(e.target.value)}
                  placeholder="Напр.: Добавить проверенную связь или факт"
                />
              </label>
              <label style={{ minWidth: '170px' }}>
                Passphrase (если не демо)
                <input
                  type="password"
                  value={draftPassphrase}
                  onChange={(e) => setDraftPassphrase(e.target.value)}
                  placeholder="auto для демо-акторов"
                />
              </label>
            </div>
            <label>
              Предлагаемый Abrial DDL (не изменяет канон до подписи Human Guardian)
              <textarea
                rows={2}
                className="code-textarea"
                value={draftDdl}
                onChange={(e) => setDraftDdl(e.target.value)}
                placeholder='Note:CLASS()&#10;DraftItem:Note'
              />
            </label>
            <div style={{ display: 'flex', gap: '0.6rem', alignItems: 'flex-end', flexWrap: 'wrap' }}>
              <label style={{ flex: 1, minWidth: '220px' }}>
                Обоснование / ссылка на источник
                <input
                  type="text"
                  value={draftRationale}
                  onChange={(e) => setDraftRationale(e.target.value)}
                  placeholder="Извлечено из спецификации, раздел 4.2"
                />
              </label>
              <button type="submit" className="btn-primary" disabled={!draftDdl.trim()}>
                Подписать Ed25519 и отправить в Draft
              </button>
            </div>
          </form>

          {/* Review Controls + Proposal List */}
          <div
            style={{
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: '10px',
              padding: '0.85rem',
            }}
          >
            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                flexWrap: 'wrap',
                gap: '0.6rem',
                marginBottom: '0.75rem',
              }}
            >
              <strong>Реестр предложений ({proposals.length})</strong>
              <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap', alignItems: 'center', fontSize: '0.82rem' }}>
                <label>
                  Ревьюер:{' '}
                  <select
                    aria-label="Reviewer actor"
                    value={reviewerId}
                    onChange={(e) => setReviewerId(e.target.value)}
                  >
                    {actors.map((a) => (
                      <option key={a.actor_id} value={a.actor_id}>
                        {a.actor_id} ({a.kind}/{a.role})
                      </option>
                    ))}
                    {actors.length === 0 && <option value="guardian_bob">guardian_bob</option>}
                  </select>
                </label>
                <input
                  type="text"
                  aria-label="Review note"
                  value={reviewNote}
                  onChange={(e) => setReviewNote(e.target.value)}
                  placeholder="Комментарий ревьюера"
                  style={{ width: '240px' }}
                />
              </div>
            </div>

            {proposals.length === 0 ? (
              <p style={{ opacity: 0.75, margin: 0 }}>
                Предложений пока нет — нажмите «Заполнить демо-контур Ed25519» или подайте Draft выше.
              </p>
            ) : (
              <div style={{ display: 'grid', gap: '0.7rem' }}>
                {proposals.map((p) => (
                  <div
                    key={p.id}
                    style={{
                      border: '1px solid rgba(148,163,184,0.3)',
                      borderRadius: '8px',
                      padding: '0.7rem',
                      fontSize: '0.85rem',
                    }}
                  >
                    <div
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                        flexWrap: 'wrap',
                        gap: '0.45rem',
                      }}
                    >
                      <div>
                        <code>{p.id}</code> <strong>{p.title}</strong>{' '}
                        <span style={statusBadgeStyle(p.status)}>{p.status}</span>
                      </div>
                      <span style={{ opacity: 0.8 }}>
                        Автор: <code>{p.author_id}</code> (<strong>{p.author_kind}</strong>)
                        {p.reviewer_id && (
                          <>
                            {' '}
                            → Ревьюер: <code>{p.reviewer_id}</code>
                          </>
                        )}
                      </span>
                    </div>
                    <pre style={{ margin: '0.45rem 0', fontSize: '0.78rem', overflowX: 'auto' }}>
                      {p.ddl}
                    </pre>
                    <div style={{ opacity: 0.82, marginBottom: '0.5rem' }}>
                      {p.rationale} · Ed25519 sig: <code>{p.author_signature_hex.slice(0, 20)}…</code>
                      {p.applied_fact_ids.length > 0 && (
                        <> · Canon facts: {p.applied_fact_ids.map((id) => `#${id}`).join(', ')}</>
                      )}
                    </div>

                    {/* Action buttons per lifecycle state */}
                    <div style={{ display: 'flex', gap: '0.45rem', flexWrap: 'wrap', alignItems: 'center' }}>
                      {p.status === 'draft' && (
                        <>
                          <button
                            type="button"
                            className="btn-primary"
                            onClick={() => void handleReview(p.id, reviewerId, true)}
                          >
                            Утвердить в Canon (Ed25519)
                          </button>
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => void handleReview(p.id, reviewerId, false)}
                          >
                            Отклонить Draft
                          </button>
                          {actors.some((a) => a.kind === 'machine' && !a.revoked) && (
                            <button
                              type="button"
                              className="btn-secondary"
                              title="Демонстрация жёсткого запрета движка: ИИ не может утвердить Canon"
                              onClick={() => {
                                const bot = actors.find((a) => a.kind === 'machine' && !a.revoked)!;
                                void handleReview(p.id, bot.actor_id, true);
                              }}
                            >
                              Тест запрета: ИИ → Canon
                            </button>
                          )}
                        </>
                      )}

                      {(p.status === 'canon' || p.status === 'rejected') && (
                        <>
                          <select
                            aria-label="Appellant actor"
                            value={appellantId}
                            onChange={(e) => setAppellantId(e.target.value)}
                          >
                            {actors.filter((a) => a.kind === 'human' && !a.revoked).map((a) => (
                              <option key={a.actor_id} value={a.actor_id}>
                                {a.actor_id}
                              </option>
                            ))}
                          </select>
                          <input
                            type="text"
                            value={appealRationale}
                            onChange={(e) => setAppealRationale(e.target.value)}
                            placeholder="Причина апелляции"
                            style={{ width: '210px' }}
                          />
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => void handleAppeal(p.id)}
                          >
                            Подать апелляцию
                          </button>
                        </>
                      )}

                      {p.status === 'appealed' && (
                        <>
                          <select
                            aria-label="Appeal resolver"
                            value={resolverId}
                            onChange={(e) => setResolverId(e.target.value)}
                          >
                            {actors
                              .filter((a) => a.kind === 'human' && !a.revoked && (a.role === 'steward' || a.role === 'guardian'))
                              .map((a) => (
                                <option key={a.actor_id} value={a.actor_id}>
                                  {a.actor_id} ({a.role})
                                </option>
                              ))}
                          </select>
                          <button
                            type="button"
                            className="btn-primary"
                            onClick={() => void handleResolveAppeal(p.id, true)}
                          >
                            Удовлетворить апелляцию (Upheld)
                          </button>
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => void handleResolveAppeal(p.id, false)}
                          >
                            Отклонить апелляцию (Dismissed)
                          </button>
                        </>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Filterable Cryptographic Audit Log */}
          <div
            style={{
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: '10px',
              padding: '0.85rem',
            }}
          >
            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                flexWrap: 'wrap',
                gap: '0.5rem',
                marginBottom: '0.65rem',
              }}
            >
              <strong>Крипто-аудит Trust Ledger ({audit?.events_count ?? 0} событий)</strong>
              <div style={{ display: 'flex', gap: '0.4rem', flexWrap: 'wrap' }}>
                <input
                  aria-label="Filter audit by actor"
                  type="text"
                  value={auditActorFilter}
                  onChange={(e) => setAuditActorFilter(e.target.value)}
                  placeholder="performed_by..."
                  style={{ width: '130px' }}
                />
                <select
                  aria-label="Filter audit by actor kind"
                  value={auditKindFilter}
                  onChange={(e) => setAuditKindFilter(e.target.value)}
                >
                  <option value="">All kinds</option>
                  <option value="human">human</option>
                  <option value="machine">machine</option>
                </select>
                <input
                  aria-label="Filter audit by action"
                  type="text"
                  value={auditActionFilter}
                  onChange={(e) => setAuditActionFilter(e.target.value)}
                  placeholder="action..."
                  style={{ width: '130px' }}
                />
              </div>
            </div>
            <div style={{ overflowX: 'auto' }}>
              <table className="data-table" style={{ fontSize: '0.8rem' }}>
                <thead>
                  <tr>
                    <th>#</th>
                    <th>Action</th>
                    <th>Actor</th>
                    <th>Kind</th>
                    <th>Proposal</th>
                    <th>Summary</th>
                    <th>Ed25519 Sig</th>
                  </tr>
                </thead>
                <tbody>
                  {(audit?.events ?? []).map((ev) => (
                    <tr key={ev.seq}>
                      <td>{ev.seq}</td>
                      <td>
                        <code>{ev.action}</code>
                      </td>
                      <td>
                        <code>{ev.actor_id}</code>
                      </td>
                      <td>{ev.actor_kind}</td>
                      <td>{ev.proposal_id ?? '—'}</td>
                      <td>{ev.summary}</td>
                      <td>
                        <code>{ev.signature_hex.slice(0, 14)}…</code>
                      </td>
                    </tr>
                  ))}
                  {(audit?.events.length ?? 0) === 0 && (
                    <tr>
                      <td colSpan={7} style={{ textAlign: 'center', opacity: 0.7 }}>
                        Нет записей по текущему фильтру
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* ==================== SECTION 2: ACTORS & ED25519 KEYS ==================== */}
      {section === 'actors' && (
        <div style={{ display: 'grid', gap: '1rem' }}>
          <form
            onSubmit={handleRegisterActor}
            style={{
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: '10px',
              padding: '0.85rem',
              display: 'grid',
              gap: '0.6rem',
            }}
          >
            <strong>Регистрация актора и генерация ключа Ed25519 (RFC 8032)</strong>
            <div style={{ display: 'flex', gap: '0.55rem', flexWrap: 'wrap' }}>
              <label>
                Actor ID *
                <input
                  type="text"
                  required
                  value={newActorId}
                  onChange={(e) => setNewActorId(e.target.value)}
                  placeholder="reviewer_elena"
                />
              </label>
              <label>
                Имя
                <input
                  type="text"
                  value={newDisplayName}
                  onChange={(e) => setNewDisplayName(e.target.value)}
                  placeholder="Elena (Guardian)"
                />
              </label>
              <label>
                Тип (Human vs Machine)
                <select
                  aria-label="New actor kind"
                  value={newKind}
                  onChange={(e) => setNewKind(e.target.value as ActorKind)}
                >
                  <option value="human">human</option>
                  <option value="machine">machine (AI — Draft ONLY)</option>
                </select>
              </label>
              <label>
                Роль
                <select
                  aria-label="New actor role"
                  value={newRole}
                  onChange={(e) => setNewRole(e.target.value as TrustRole)}
                >
                  <option value="reader">reader</option>
                  <option value="author">author</option>
                  <option value="guardian">guardian (Human only)</option>
                  <option value="steward">steward (Human only)</option>
                </select>
              </label>
              <label>
                Passphrase (опционально)
                <input
                  type="password"
                  value={newPassphrase}
                  onChange={(e) => setNewPassphrase(e.target.value)}
                  placeholder="или случайный ключ"
                />
              </label>
            </div>
            <div>
              <button type="submit" className="btn-primary">
                Зарегистрировать актора
              </button>
            </div>
          </form>

          <div style={{ overflowX: 'auto' }}>
            <table className="data-table" style={{ fontSize: '0.84rem' }}>
              <thead>
                <tr>
                  <th>Actor ID</th>
                  <th>Name</th>
                  <th>Kind</th>
                  <th>Role</th>
                  <th>Ed25519 Public Key</th>
                  <th>Status</th>
                  <th>Action</th>
                </tr>
              </thead>
              <tbody>
                {actors.map((a) => (
                  <tr key={a.actor_id}>
                    <td>
                      <code>{a.actor_id}</code>
                    </td>
                    <td>{a.display_name}</td>
                    <td>
                      <strong>{a.kind}</strong>
                    </td>
                    <td>{a.role}</td>
                    <td>
                      <code>{a.public_key_hex.slice(0, 24)}…</code>
                    </td>
                    <td>{a.revoked ? `REVOKED (${a.revoked_reason ?? ''})` : 'ACTIVE'}</td>
                    <td>
                      {!a.revoked && (
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() => void handleRevokeActor(a.actor_id)}
                        >
                          Отозвать ключ
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
                {actors.length === 0 && (
                  <tr>
                    <td colSpan={7} style={{ textAlign: 'center', opacity: 0.7 }}>
                      Акторы ещё не зарегистрированы
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* ==================== SECTION 3: 5-LEVEL AUDIENCE PROVENANCE ==================== */}
      {section === 'provenance' && (
        <ProvenanceLevelsPanel kbId={kbId} demoSeeds={seedCache} />
      )}
    </section>
  );
};

export default TrustGovernanceWorkbench;
