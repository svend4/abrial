import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ClassDef,
  ColumnViewSpec,
  FormFieldSpec,
  HypertablePage,
  ObjectFormSpec,
} from '../api/client';

interface HypertableViewProps {
  kbId: string;
  currentRevision?: number;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

function formatFactLiteral(raw: string, domainClass: string): string {
  const trimmed = raw.trim();
  if (domainClass === 'INT' || domainClass === 'NUM') {
    return trimmed;
  }
  if (domainClass === 'STR') {
    if (trimmed.startsWith('"') && trimmed.endsWith('"')) return trimmed;
    const esc = trimmed.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
    return `"${esc}"`;
  }
  return trimmed;
}

const HypertableView: React.FC<HypertableViewProps> = ({
  kbId,
  currentRevision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const [classes, setClasses] = useState<ClassDef[]>([]);
  const [selectedClass, setSelectedClass] = useState<string>('');
  const [search, setSearch] = useState('');
  const [sortBy, setSortBy] = useState<string>('name');
  const [sortDesc, setSortDesc] = useState(false);
  const [includeSubclasses, setIncludeSubclasses] = useState(true);
  const [offset, setOffset] = useState(0);
  const limit = 50;

  const [page, setPage] = useState<HypertablePage | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [selectedObjId, setSelectedObjId] = useState<number | null>(null);
  const [form, setForm] = useState<ObjectFormSpec | null>(null);
  const [formLoading, setFormLoading] = useState(false);
  const [draftValues, setDraftValues] = useState<Record<string, string>>({});
  const [formMsg, setFormMsg] = useState<string | null>(null);
  const [formBusy, setFormBusy] = useState(false);

  // Load class list whenever workspace changes.
  useEffect(() => {
    if (!kbId) return;
    let cancelled = false;
    abrialApi
      .getWorkspace(kbId, false)
      .then((ws) => {
        if (cancelled) return;
        const userClasses = (ws.classes ?? []).filter((c) => !c.is_nucleo);
        setClasses(userClasses);
        setSelectedClass((prev) =>
          prev && userClasses.some((c) => c.name === prev) ? prev : (userClasses[0]?.name ?? ''),
        );
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Failed to load classes');
        }
      });
    return () => {
      cancelled = true;
    };
  }, [kbId, refreshKey]);

  const loadHypertable = useCallback(async () => {
    if (!kbId || !selectedClass) {
      setPage(null);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const data = await abrialApi.getClassHypertable(kbId, selectedClass, {
        search,
        sortBy,
        sortDesc,
        offset,
        limit,
        includeSubclasses,
      });
      setPage(data);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load CQRS hypertable');
    } finally {
      setLoading(false);
    }
  }, [kbId, selectedClass, search, sortBy, sortDesc, offset, includeSubclasses]);

  useEffect(() => {
    void loadHypertable();
  }, [loadHypertable, refreshKey]);

  const loadObjectForm = useCallback(
    async (oid: number) => {
      if (!kbId) return;
      setFormLoading(true);
      setFormMsg(null);
      try {
        const spec = await abrialApi.getObjectForm(kbId, oid);
        setForm(spec);
        const initial: Record<string, string> = {};
        for (const f of [...spec.root_fields, ...spec.body_fields, ...spec.other_fields]) {
          initial[f.column.key] = f.values[0]?.display ?? '';
        }
        setDraftValues(initial);
      } catch (err) {
        setFormMsg(err instanceof Error ? err.message : 'Failed to load object form');
      } finally {
        setFormLoading(false);
      }
    },
    [kbId],
  );

  useEffect(() => {
    if (selectedObjId !== null) {
      void loadObjectForm(selectedObjId);
    } else {
      setForm(null);
    }
  }, [selectedObjId, loadObjectForm, refreshKey]);

  const handleSort = (colKey: string) => {
    if (sortBy === colKey) {
      setSortDesc((d) => !d);
    } else {
      setSortBy(colKey);
      setSortDesc(false);
    }
    setOffset(0);
  };

  const handleSaveField = async (field: FormFieldSpec) => {
    if (!form) return;
    const col = field.column;
    const valText = (draftValues[col.key] ?? '').trim();
    if (!valText) return;
    setFormBusy(true);
    setFormMsg(null);
    try {
      // For binary REAL UNIQ relations, retract existing fact before asserting replacement if needed.
      if (col.arity === 2) {
        if (col.aspect_type === 'UNIQ' && field.values[0]?.fact_id) {
          await abrialApi.deleteFact(kbId, field.values[0].fact_id, currentRevision);
        }
        const args = ['', ''];
        args[col.subject_index] = form.name;
        args[col.target_index] = formatFactLiteral(valText, col.domain_class);
        const expr = `${col.link_name}(${args.join(', ')})`;
        await abrialApi.assertFact(kbId, expr, currentRevision);
        setFormMsg(`Saved ${expr}`);
      } else if (col.arity === 1) {
        await abrialApi.assertFact(kbId, `${col.link_name}(${form.name})`, currentRevision);
        setFormMsg(`Set ${col.link_name}(${form.name})`);
      }
      onWorkspaceMutated();
      await loadObjectForm(form.object_id);
      await loadHypertable();
    } catch (err) {
      setFormMsg(err instanceof Error ? err.message : 'Failed to save field');
    } finally {
      setFormBusy(false);
    }
  };

  const handleRemoveFactValue = async (factId: number) => {
    if (!form) return;
    setFormBusy(true);
    setFormMsg(null);
    try {
      await abrialApi.deleteFact(kbId, factId, currentRevision);
      setFormMsg(`Retracted fact #${factId}`);
      onWorkspaceMutated();
      await loadObjectForm(form.object_id);
      await loadHypertable();
    } catch (err) {
      setFormMsg(err instanceof Error ? err.message : 'Failed to retract fact');
    } finally {
      setFormBusy(false);
    }
  };

  const renderCellDisplay = (col: ColumnViewSpec, vals: { display: string }[] | undefined) => {
    if (!vals || vals.length === 0) {
      return <span className="muted">{col.empty_text ?? '—'}</span>;
    }
    return vals.map((v) => v.display).join(', ');
  };

  const renderFieldGroup = (title: string, fields: FormFieldSpec[]) => {
    if (fields.length === 0) return null;
    return (
      <div style={{ marginTop: 12 }}>
        <h4 style={{ margin: '0 0 6px' }}>{title}</h4>
        <div className="stack-list">
          {fields.map((field) => {
            const col = field.column;
            return (
              <div key={col.key} className="schema-list-row" style={{ flexDirection: 'column', alignItems: 'stretch', gap: 6 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <strong>
                    {col.title}{' '}
                    <span className="muted" style={{ fontWeight: 400, fontSize: '0.82rem' }}>
                      ({col.link_name}:{col.domain_class} · {col.link_type}/{col.aspect_type})
                    </span>
                  </strong>
                  {col.mask && <span className="tag">MASK: {col.mask}</span>}
                </div>

                {field.values.length > 0 ? (
                  <div className="pill-actions">
                    {field.values.map((v, idx) => (
                      <span key={idx} className="pill">
                        {v.display}
                        {col.editable && v.fact_id !== null && (
                          <button
                            type="button"
                            className="mini-icon-btn danger"
                            style={{ marginLeft: 6 }}
                            disabled={formBusy}
                            aria-label={`Remove ${col.title} value ${v.display}`}
                            onClick={() => void handleRemoveFactValue(v.fact_id!)}
                          >
                            ×
                          </button>
                        )}
                      </span>
                    ))}
                  </div>
                ) : (
                  <span className="muted" style={{ fontSize: '0.85rem' }}>
                    {col.empty_text ?? 'Empty'}
                  </span>
                )}

                {col.editable && col.arity === 2 && (
                  <div style={{ display: 'flex', gap: 6 }}>
                    {field.candidates.length > 0 ? (
                      <select
                        aria-label={`Edit ${col.title}`}
                        value={draftValues[col.key] ?? ''}
                        onChange={(e) =>
                          setDraftValues((prev) => ({ ...prev, [col.key]: e.target.value }))
                        }
                        style={{ flex: 1 }}
                      >
                        <option value="">Select {col.domain_class}...</option>
                        {field.candidates.map((cand) => (
                          <option key={cand.object_id} value={cand.label}>
                            {cand.label} ({cand.class_name})
                          </option>
                        ))}
                      </select>
                    ) : (
                      <input
                        type="text"
                        aria-label={`Edit ${col.title}`}
                        value={draftValues[col.key] ?? ''}
                        placeholder={col.mask ?? col.empty_text ?? `Enter ${col.domain_class}...`}
                        onChange={(e) =>
                          setDraftValues((prev) => ({ ...prev, [col.key]: e.target.value }))
                        }
                        style={{ flex: 1 }}
                      />
                    )}
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={formBusy || !(draftValues[col.key] ?? '').trim()}
                      onClick={() => void handleSaveField(field)}
                    >
                      Save
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    );
  };

  if (!kbId) {
    return <p className="empty-state">Select a workspace to open CQRS Views &amp; Forms.</p>;
  }

  return (
    <div className="workspace-overview">
      <section className="card">
        <div className="section-toolbar">
          <div>
            <h2>CQRS Hypertables &amp; Auto-Generated Forms</h2>
            <p className="muted" style={{ margin: '4px 0 0' }}>
              Projected dynamically from <code>CLASS</code>/<code>LINK</code> schema, virtual associations,
              and Nucleo UI metadata (<code>TITLE</code>, <code>WIDE</code>, <code>MASK</code>,{' '}
              <code>NO_TXT</code>, <code>ROOTATR</code>, <code>BODYATR</code>).
            </p>
          </div>
          <div className="pill-actions">
            <label className="select-label">
              Class:
              <select
                aria-label="Hypertable class"
                value={selectedClass}
                onChange={(e) => {
                  setSelectedClass(e.target.value);
                  setSelectedObjId(null);
                  setOffset(0);
                }}
                disabled={classes.length === 0}
              >
                {classes.map((c) => (
                  <option key={c.id} value={c.name}>
                    {c.name} ({c.categ})
                  </option>
                ))}
              </select>
            </label>
            <input
              type="text"
              aria-label="Filter hypertable rows"
              placeholder="Search rows..."
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setOffset(0);
              }}
            />
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={includeSubclasses}
                onChange={(e) => {
                  setIncludeSubclasses(e.target.checked);
                  setOffset(0);
                }}
              />
              Include ISA subclasses
            </label>
          </div>
        </div>

        {error && <div className="error inline-alert">{error}</div>}

        {page && (
          <div className="badge-row" style={{ marginBottom: 12 }}>
            <span className="pill">
              Class: <strong>{page.class_name}</strong> ({page.class_categ})
            </span>
            <span className="pill">Rows: {page.total_rows}</span>
            <span className="pill">Columns: {page.columns.length}</span>
            {page.has_ui_metadata && <span className="tag">Nucleo UI Metadata Active</span>}
            {page.subclasses.length > 0 && (
              <span className="pill">Subclasses: {page.subclasses.join(', ')}</span>
            )}
          </div>
        )}

        {loading && <p className="muted">Loading hypertable...</p>}

        {!loading && page && page.rows.length === 0 && (
          <p className="empty-state">No objects match this class / filter.</p>
        )}

        {!loading && page && page.rows.length > 0 && (
          <div style={{ overflowX: 'auto' }}>
            <table className="data-table">
              <thead>
                <tr>
                  <th>
                    <button type="button" className="btn-ghost" onClick={() => handleSort('name')}>
                      Object {sortBy === 'name' ? (sortDesc ? '↓' : '↑') : ''}
                    </button>
                  </th>
                  <th>
                    <button type="button" className="btn-ghost" onClick={() => handleSort('class')}>
                      Class {sortBy === 'class' ? (sortDesc ? '↓' : '↑') : ''}
                    </button>
                  </th>
                  {page.columns.map((col) => (
                    <th
                      key={col.key}
                      style={col.width ? { minWidth: `${Math.max(col.width * 7, 90)}px` } : undefined}
                      title={`${col.link_name}\\${col.target_aspect} [${col.link_type}/${col.aspect_type}]${col.mask ? ` MASK=${col.mask}` : ''}`}
                    >
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => handleSort(col.key)}
                      >
                        {col.title}
                        {col.is_root_attr ? ' ★' : ''}
                        {col.link_type === 'VIRT' ? ' (VR)' : ''}
                        {sortBy === col.key ? (sortDesc ? ' ↓' : ' ↑') : ''}
                      </button>
                    </th>
                  ))}
                  <th>Form</th>
                </tr>
              </thead>
              <tbody>
                {page.rows.map((row) => (
                  <tr
                    key={row.object_id}
                    className={selectedObjId === row.object_id ? 'selected-row' : undefined}
                  >
                    <td>
                      <strong>{row.name}</strong>{' '}
                      <span className="muted" style={{ fontSize: '0.8rem' }}>
                        #{row.object_id}
                      </span>
                    </td>
                    <td>
                      <span className="tag">{row.class_name}</span>
                    </td>
                    {page.columns.map((col) => (
                      <td key={col.key}>{renderCellDisplay(col, row.cells[col.key])}</td>
                    ))}
                    <td>
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={() => setSelectedObjId(row.object_id)}
                      >
                        Edit Form
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        {page && page.total_rows > limit && (
          <div className="pill-actions" style={{ marginTop: 12 }}>
            <button
              type="button"
              className="btn-secondary"
              disabled={offset === 0}
              onClick={() => setOffset((o) => Math.max(0, o - limit))}
            >
              Prev
            </button>
            <span className="muted">
              Showing {offset + 1}–{Math.min(offset + limit, page.total_rows)} of {page.total_rows}
            </span>
            <button
              type="button"
              className="btn-secondary"
              disabled={offset + limit >= page.total_rows}
              onClick={() => setOffset((o) => o + limit)}
            >
              Next
            </button>
          </div>
        )}
      </section>

      {selectedObjId !== null && (
        <section className="card" aria-label="Auto-generated object form">
          <div className="section-toolbar">
            <h3>
              Auto-Generated Form:{' '}
              {form ? (
                <>
                  <code>{form.name}</code> ({form.class_name})
                </>
              ) : (
                `#${selectedObjId}`
              )}
            </h3>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setSelectedObjId(null)}
            >
              Close Form
            </button>
          </div>
          {formLoading && <p className="muted">Loading form specification...</p>}
          {formMsg && (
            <div className="success-box" role="status">
              {formMsg}
            </div>
          )}
          {form && !formLoading && (
            <>
              {renderFieldGroup('Root Attributes (ROOTATR)', form.root_fields)}
              {renderFieldGroup('Body Attributes (BODYATR)', form.body_fields)}
              {renderFieldGroup('Schema Relations & Computed Views', form.other_fields)}
            </>
          )}
        </section>
      )}
    </div>
  );
};

export default HypertableView;
