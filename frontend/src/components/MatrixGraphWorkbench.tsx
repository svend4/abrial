import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  abrialApi,
  AnchorImpactReport,
  BranchRecord,
  ClassDef,
  MatrixAxisItem,
  MatrixGraphEdge,
  MatrixGraphProjection,
  MatrixVerifyReport,
  PairwiseCompareReport,
} from '../api/client';
import ProvenanceLevelsPanel from './ProvenanceLevelsPanel';

interface MatrixGraphWorkbenchProps {
  kbId: string;
  currentRevision?: number;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

function statusColor(status: string): string {
  switch (status) {
    case 'human_verified':
      return '#15803d';
    case 'measured_pass':
      return '#0284c7';
    case 'measured_fail':
    case 'refuted':
      return '#dc2626';
    case 'needs_reverification':
      return '#d97706';
    case 'mentioned':
      return '#7c3aed';
    default:
      return '#64748b';
  }
}

function verdictColor(verdict: string): string {
  switch (verdict) {
    case 'improved':
      return '#15803d';
    case 'match':
      return '#0284c7';
    case 'regression':
    case 'both_diverged':
      return '#dc2626';
    case 'unmeasured':
      return '#64748b';
    default:
      return '#d97706';
  }
}

const MatrixGraphWorkbench: React.FC<MatrixGraphWorkbenchProps> = ({
  kbId,
  currentRevision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const [classes, setClasses] = useState<ClassDef[]>([]);
  const [branches, setBranches] = useState<BranchRecord[]>([]);
  const [rowClass, setRowClass] = useState('');
  const [colClass, setColClass] = useState('');
  const [includeDerived, setIncludeDerived] = useState(true);
  const [hideEmptyAxes, setHideEmptyAxes] = useState(false);
  const [roleFilter, setRoleFilter] = useState('');
  const [versionFilter, setVersionFilter] = useState('');
  const [statusFilter, setStatusFilter] = useState('');

  const [projection, setProjection] = useState<MatrixGraphProjection | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Synchronized selection state shared bidirectionally between Matrix and Graph!
  const [selectedCellKey, setSelectedCellKey] = useState<string | null>(null);
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);

  // Verification gate, Anchor Impact Simulator, and Pairwise Compare
  const [verifyReport, setVerifyReport] = useState<MatrixVerifyReport | null>(null);
  const [impactFile, setImpactFile] = useState('');
  const [impactAnchor, setImpactAnchor] = useState('');
  const [impactHash, setImpactHash] = useState('');
  const [impactReport, setImpactReport] = useState<AnchorImpactReport | null>(null);

  const [compareLeft, setCompareLeft] = useState('main');
  const [compareRight, setCompareRight] = useState('main');
  const [compareReport, setCompareReport] = useState<PairwiseCompareReport | null>(null);

  // Load workspace classes & branches whenever KB changes.
  useEffect(() => {
    if (!kbId) return;
    let cancelled = false;
    setError(null);
    Promise.all([
      abrialApi.getWorkspace(kbId, false),
      abrialApi.listBranches(kbId).catch(() => null),
    ])
      .then(([ws, br]) => {
        if (cancelled) return;
        const userClasses = (ws.classes ?? []).filter((c) => !c.is_nucleo);
        setClasses(userClasses);
        if (br) {
          setBranches(br.branches);
          setCompareLeft(br.branches[0]?.name ?? 'main');
          setCompareRight(br.active_branch || 'main');
        }
        setRowClass((prev) =>
          prev && userClasses.some((c) => c.name === prev) ? prev : (userClasses[0]?.name ?? ''),
        );
        setColClass((prev) => {
          if (prev && userClasses.some((c) => c.name === prev)) return prev;
          // Prefer rectangular Material x Norm when Material & Norm exist; otherwise square Component x Component.
          if (userClasses.some((c) => c.name === 'Material') && userClasses.some((c) => c.name === 'Norm')) {
            return 'Norm';
          }
          return userClasses[0]?.name ?? '';
        });
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Failed to load workspace classes');
        }
      });
    return () => {
      cancelled = true;
    };
  }, [kbId, refreshKey]);

  const currentFilter = useCallback(
    () => ({
      row_class: rowClass || undefined,
      col_class: colClass || undefined,
      include_derived: includeDerived,
      hide_empty_axes: hideEmptyAxes,
      role: roleFilter.trim() || undefined,
      version: versionFilter.trim() || undefined,
      status: statusFilter || undefined,
    }),
    [rowClass, colClass, includeDerived, hideEmptyAxes, roleFilter, versionFilter, statusFilter],
  );

  const loadProjection = useCallback(async () => {
    if (!kbId || !rowClass || !colClass) return;
    setLoading(true);
    setError(null);
    try {
      const data = await abrialApi.projectMatrixGraph(kbId, currentFilter());
      setProjection(data);
      // Preserve selection across refreshes if cell still exists in slice.
      setSelectedCellKey((prev) => (prev && data.cells[prev]?.length ? prev : null));
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to build Graph-Matrix projection');
      setProjection(null);
    } finally {
      setLoading(false);
    }
  }, [kbId, rowClass, colClass, currentFilter]);

  useEffect(() => {
    if (rowClass && colClass) {
      void loadProjection();
    }
  }, [rowClass, colClass, loadProjection]);

  const handleVerify = async () => {
    setError(null);
    try {
      const rep = await abrialApi.verifyMatrixGraph(kbId, currentFilter());
      setVerifyReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Graph-Matrix verification failed');
    }
  };

  const handleImpact = async (markStale: boolean) => {
    if (!impactFile.trim()) return;
    setError(null);
    setNotice(null);
    try {
      const res = await abrialApi.analyzeAnchorImpact(
        kbId,
        {
          ...currentFilter(),
          file: impactFile.trim(),
          anchor: impactAnchor.trim() || undefined,
          new_hash: impactHash.trim() || undefined,
          mark_stale: markStale,
        },
        currentRevision,
      );
      setImpactReport(res.report);
      if (markStale) {
        setNotice(
          `Marked ${res.report.marked_stale_count} edge(s) as needs_reverification (${res.report.affected_derived_ids.length} derived path(s) impacted).`,
        );
        onWorkspaceMutated();
        void loadProjection();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Anchor impact analysis failed');
    }
  };

  const handleCompare = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      const rep = await abrialApi.compareMatrixGraphs(kbId, {
        ...currentFilter(),
        left_branch: compareLeft,
        right_branch: compareRight,
      });
      setCompareReport(rep);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Pairwise comparison failed');
    }
  };

  // Deduplicated graph nodes (rows union cols) + deterministic circular layout for crisp SVG rendering.
  const graphLayout = useMemo(() => {
    if (!projection) {
      return { nodes: [] as (MatrixAxisItem & { x: number; y: number })[], byId: new Map<number, { x: number; y: number; label: string }>() };
    }
    const seen = new Map<number, MatrixAxisItem>();
    for (const r of projection.rows) seen.set(r.object_id, r);
    for (const c of projection.cols) seen.set(c.object_id, c);
    const list = Array.from(seen.values());
    const cx = 240;
    const cy = 185;
    const rx = 175;
    const ry = 135;
    const nodes = list.map((item, idx) => {
      const angle = (2 * Math.PI * idx) / Math.max(list.length, 1) - Math.PI / 2;
      return {
        ...item,
        x: cx + rx * Math.cos(angle),
        y: cy + ry * Math.sin(angle),
      };
    });
    const byId = new Map<number, { x: number; y: number; label: string }>();
    for (const n of nodes) byId.set(n.object_id, { x: n.x, y: n.y, label: n.label });
    return { nodes, byId };
  }, [projection]);

  // Active selected cell edges + active selected edge + highlighted via_edges path set!
  const selectedCellEdges: MatrixGraphEdge[] = useMemo(() => {
    if (!projection || !selectedCellKey) return [];
    return projection.cells[selectedCellKey] ?? [];
  }, [projection, selectedCellKey]);

  const activeEdge: MatrixGraphEdge | null = useMemo(() => {
    if (!projection) return null;
    if (selectedEdgeId) {
      const found = projection.edges.find((e) => e.id === selectedEdgeId);
      if (found) return found;
    }
    return selectedCellEdges[0] ?? null;
  }, [projection, selectedEdgeId, selectedCellEdges]);

  const highlightedEdgeIds = useMemo(() => {
    const s = new Set<string>();
    if (activeEdge) {
      s.add(activeEdge.id);
      for (const ve of activeEdge.via_edges) s.add(ve);
    }
    return s;
  }, [activeEdge]);

  const impactEdgeIds = useMemo(() => {
    const s = new Set<string>();
    if (impactReport) {
      for (const id of impactReport.affected_direct_ids) s.add(id);
      for (const id of impactReport.affected_derived_ids) s.add(id);
    }
    return s;
  }, [impactReport]);

  const selectCell = (rowId: number, colId: number) => {
    const key = `${rowId}:${colId}`;
    setSelectedCellKey(key);
    const first = projection?.cells[key]?.[0] ?? null;
    setSelectedEdgeId(first ? first.id : null);
  };

  const selectEdgeFromGraph = (edge: MatrixGraphEdge) => {
    setSelectedCellKey(`${edge.from_id}:${edge.to_id}`);
    setSelectedEdgeId(edge.id);
  };

  return (
    <section className="panel" aria-label="Matrix Graph Workbench">
      <div
        style={{
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'flex-start',
          flexWrap: 'wrap',
          gap: '0.75rem',
          marginBottom: '1rem',
        }}
      >
        <div>
          <h2 style={{ margin: 0 }}>Matrix ↔ Graph Specification &amp; Evidence Workbench</h2>
          <p style={{ margin: '0.25rem 0 0', opacity: 0.8, fontSize: '0.9rem' }}>
            Единая обратимая проекция <code>REAL</code> (direct) + <code>VIRT</code> (derived paths) ·
            честные знаменатели · якоря источников · парное сравнение веток
          </p>
        </div>
        <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap' }}>
          <button type="button" className="btn-secondary" onClick={() => void handleVerify()}>
            Verify Gate
          </button>
          <button
            type="button"
            className="btn-primary"
            disabled={loading}
            onClick={() => void loadProjection()}
          >
            {loading ? 'Projecting...' : 'Refresh Slice'}
          </button>
        </div>
      </div>

      {/* Slice controls */}
      <div
        style={{
          display: 'flex',
          gap: '0.65rem',
          flexWrap: 'wrap',
          alignItems: 'flex-end',
          marginBottom: '0.85rem',
        }}
      >
        <label>
          Row Class (From)
          <select
            aria-label="Graph-Matrix row class"
            value={rowClass}
            onChange={(e) => setRowClass(e.target.value)}
          >
            {classes.map((c) => (
              <option key={c.name} value={c.name}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Column Class (To)
          <select
            aria-label="Graph-Matrix column class"
            value={colClass}
            onChange={(e) => setColClass(e.target.value)}
          >
            {classes.map((c) => (
              <option key={c.name} value={c.name}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Role
          <input
            type="text"
            value={roleFilter}
            onChange={(e) => setRoleFilter(e.target.value)}
            placeholder="All"
            style={{ width: '90px' }}
          />
        </label>
        <label>
          Version
          <input
            type="text"
            value={versionFilter}
            onChange={(e) => setVersionFilter(e.target.value)}
            placeholder="All"
            style={{ width: '95px' }}
          />
        </label>
        <label>
          Status
          <select value={statusFilter} onChange={(e) => setStatusFilter(e.target.value)}>
            <option value="">All statuses</option>
            <option value="measured_pass">measured_pass</option>
            <option value="human_verified">human_verified</option>
            <option value="mentioned">mentioned</option>
            <option value="unmeasured">unmeasured</option>
            <option value="needs_reverification">needs_reverification</option>
            <option value="measured_fail">measured_fail</option>
          </select>
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '0.3rem' }}>
          <input
            type="checkbox"
            checked={includeDerived}
            onChange={(e) => setIncludeDerived(e.target.checked)}
          />
          Derived (VIRT)
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '0.3rem' }}>
          <input
            type="checkbox"
            checked={hideEmptyAxes}
            onChange={(e) => setHideEmptyAxes(e.target.checked)}
          />
          Hide empty axes
        </label>
      </div>

      {error && (
        <div className="error-banner" role="alert" style={{ marginBottom: '0.85rem' }}>
          {error}
        </div>
      )}
      {notice && (
        <div
          role="status"
          style={{
            marginBottom: '0.85rem',
            padding: '0.6rem 0.9rem',
            borderRadius: '8px',
            background: 'rgba(21,128,61,0.12)',
            border: '1px solid rgba(21,128,61,0.35)',
          }}
        >
          {notice}
        </div>
      )}

      {/* Honest Denominator Strip */}
      {projection && (
        <div
          aria-label="Coverage denominators"
          style={{
            display: 'flex',
            gap: '0.75rem',
            flexWrap: 'wrap',
            padding: '0.65rem 0.9rem',
            borderRadius: '8px',
            border: '1px solid rgba(148,163,184,0.35)',
            marginBottom: '0.9rem',
            fontSize: '0.84rem',
          }}
        >
          <span>
            <strong>Покрытие:</strong> {projection.denominator.coverage_summary}
          </span>
          <span>
            Срез: {projection.denominator.discovered} ({projection.denominator.direct_count} direct ·{' '}
            {projection.denominator.derived_count} derived)
          </span>
          <span>Измерено: {projection.denominator.measured}</span>
          <span>Упоминаний: {projection.denominator.mentioned}</span>
          <span>Проверено чел.: {projection.denominator.human_verified}</span>
          {projection.denominator.stale > 0 && (
            <span style={{ color: '#d97706', fontWeight: 700 }}>
              Stale: {projection.denominator.stale}
            </span>
          )}
        </div>
      )}

      {/* Verification Gate Result */}
      {verifyReport && (
        <div
          style={{
            marginBottom: '0.9rem',
            padding: '0.65rem 0.9rem',
            borderRadius: '8px',
            border: `1px solid ${verifyReport.all_ok ? 'rgba(21,128,61,0.45)' : 'rgba(220,38,38,0.5)'}`,
            fontSize: '0.84rem',
          }}
        >
          <strong>
            Verify Gate: {verifyReport.all_ok ? 'ALL PASSED' : 'ISSUES FOUND'}
          </strong>{' '}
          ({verifyReport.checked_edges} edges, {verifyReport.checked_anchors} anchors) — Reversible:{' '}
          {verifyReport.reversible_ok ? '✓' : '✗'} · Unique IDs:{' '}
          {verifyReport.unique_ids_ok ? '✓' : '✗'} · Unique Anchors:{' '}
          {verifyReport.unique_anchors_ok ? '✓' : '⚠'} · Paths Compatible:{' '}
          {verifyReport.paths_compatible_ok ? '✓' : '✗'} · Independent Review:{' '}
          {verifyReport.independent_review_ok ? '✓' : '✗'}
          {verifyReport.errors.length > 0 && (
            <ul>
              {verifyReport.errors.map((e, i) => (
                <li key={i}>{e}</li>
              ))}
            </ul>
          )}
        </div>
      )}

      {/* ==================== SYNCHRONIZED SPLIT-SCREEN: MATRIX <-> GRAPH ==================== */}
      {projection && (
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(340px, 1fr))',
            gap: '1rem',
            marginBottom: '1rem',
          }}
        >
          {/* LEFT: Interactive Lossless Matrix */}
          <div
            style={{
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: '10px',
              padding: '0.75rem',
              overflowX: 'auto',
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: '0.5rem' }}>
              <strong>
                Матрица: {projection.row_class} → {projection.col_class}
              </strong>
              <span style={{ fontSize: '0.78rem', opacity: 0.75 }}>
                «·» = не записано (не запрет)
              </span>
            </div>
            <table className="data-table" style={{ fontSize: '0.82rem' }}>
              <thead>
                <tr>
                  <th>From ↓ \ To →</th>
                  {projection.cols.map((col) => (
                    <th key={col.object_id}>{col.label}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {projection.rows.map((row) => (
                  <tr key={row.object_id}>
                    <td>
                      <strong>{row.label}</strong>
                    </td>
                    {projection.cols.map((col) => {
                      const key = `${row.object_id}:${col.object_id}`;
                      const cellEdges = projection.cells[key] ?? [];
                      const isSelected = selectedCellKey === key;
                      const isHighlightedHop = cellEdges.some((e) => highlightedEdgeIds.has(e.id));
                      const isImpacted = cellEdges.some((e) => impactEdgeIds.has(e.id));
                      const directCnt = cellEdges.filter((e) => e.kind === 'direct').length;
                      const derivedCnt = cellEdges.filter((e) => e.kind === 'derived').length;

                      return (
                        <td
                          key={col.object_id}
                          style={{
                            textAlign: 'center',
                            padding: '0.35rem',
                            background: isSelected
                              ? 'rgba(59,130,246,0.22)'
                              : isImpacted
                                ? 'rgba(217,119,6,0.2)'
                                : isHighlightedHop
                                  ? 'rgba(14,165,233,0.16)'
                                  : undefined,
                            outline: isSelected ? '2px solid #2563eb' : undefined,
                          }}
                        >
                          {cellEdges.length === 0 ? (
                            <span title={projection.empty_meaning} style={{ opacity: 0.38 }}>
                              ·
                            </span>
                          ) : (
                            <button
                              type="button"
                              aria-label={`Cell ${row.label} to ${col.label} (${cellEdges.length} edges)`}
                              onClick={() => selectCell(row.object_id, col.object_id)}
                              style={{
                                width: '100%',
                                border: '1px solid rgba(148,163,184,0.4)',
                                borderRadius: '6px',
                                padding: '0.25rem 0.35rem',
                                cursor: 'pointer',
                                background: 'transparent',
                                color: 'inherit',
                                display: 'inline-flex',
                                alignItems: 'center',
                                justifyContent: 'center',
                                gap: '0.25rem',
                                fontSize: '0.78rem',
                                fontWeight: 600,
                              }}
                            >
                              <span
                                style={{
                                  width: '8px',
                                  height: '8px',
                                  borderRadius: '999px',
                                  background: statusColor(cellEdges[0].status),
                                  display: 'inline-block',
                                }}
                              />
                              {directCnt > 0 && <span>D:{directCnt}</span>}
                              {derivedCnt > 0 && <span>P:{derivedCnt}</span>}
                            </button>
                          )}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          {/* RIGHT: Synchronized Interactive SVG Graph of exact same slice */}
          <div
            style={{
              border: '1px solid rgba(148,163,184,0.35)',
              borderRadius: '10px',
              padding: '0.75rem',
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: '0.5rem' }}>
              <strong>Синхронный граф среза ({projection.edges.length} рёбер)</strong>
              <span style={{ fontSize: '0.78rem', opacity: 0.75 }}>
                сплошная = direct · пунктир = derived
              </span>
            </div>
            <svg
              role="img"
              aria-label="Synchronized Graph view"
              viewBox="0 0 480 370"
              style={{
                width: '100%',
                height: '340px',
                background: 'rgba(15,23,42,0.04)',
                borderRadius: '8px',
              }}
            >
              <defs>
                <marker
                  id="mg-arrow"
                  viewBox="0 0 10 10"
                  refX="8"
                  refY="5"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto-start-reverse"
                >
                  <path d="M 0 1 L 10 5 L 0 9 z" fill="#64748b" />
                </marker>
                <marker
                  id="mg-arrow-active"
                  viewBox="0 0 10 10"
                  refX="8"
                  refY="5"
                  markerWidth="7"
                  markerHeight="7"
                  orient="auto-start-reverse"
                >
                  <path d="M 0 1 L 10 5 L 0 9 z" fill="#2563eb" />
                </marker>
              </defs>

              {projection.edges.map((edge, idx) => {
                const src = graphLayout.byId.get(edge.from_id);
                const dst = graphLayout.byId.get(edge.to_id);
                if (!src || !dst) return null;
                const isActive = highlightedEdgeIds.has(edge.id);
                const isImpacted = impactEdgeIds.has(edge.id);
                // Curve offset distinguishes parallel multi-edges & reverse arrows!
                const mx = (src.x + dst.x) / 2;
                const my = (src.y + dst.y) / 2;
                const dx = dst.x - src.x;
                const dy = dst.y - src.y;
                const dist = Math.hypot(dx, dy) || 1;
                const bend = (edge.kind === 'derived' ? 32 : 16) + ((idx % 3) - 1) * 14;
                const cx = mx - (dy / dist) * bend;
                const cy = my + (dx / dist) * bend;
                const stroke = isActive
                  ? '#2563eb'
                  : isImpacted
                    ? '#d97706'
                    : statusColor(edge.status);

                return (
                  <g
                    key={edge.id}
                    style={{ cursor: 'pointer' }}
                    onClick={() => selectEdgeFromGraph(edge)}
                  >
                    <path
                      d={`M ${src.x} ${src.y} Q ${cx} ${cy} ${dst.x} ${dst.y}`}
                      fill="none"
                      stroke={stroke}
                      strokeWidth={isActive ? 3.5 : 1.75}
                      strokeDasharray={edge.kind === 'derived' ? '6 4' : undefined}
                      opacity={activeEdge && !isActive ? 0.35 : 0.9}
                      markerEnd={isActive ? 'url(#mg-arrow-active)' : 'url(#mg-arrow)'}
                    />
                    <title>
                      {edge.from_label} → {edge.to_label} [{edge.relation}, {edge.kind},{' '}
                      {edge.status}]
                    </title>
                  </g>
                );
              })}

              {graphLayout.nodes.map((node) => {
                const isEndpoint =
                  activeEdge?.from_id === node.object_id || activeEdge?.to_id === node.object_id;
                const isVia = activeEdge?.via.includes(node.label) ?? false;
                return (
                  <g key={node.object_id}>
                    <circle
                      cx={node.x}
                      cy={node.y}
                      r={isEndpoint ? 15 : isVia ? 13 : 11}
                      fill={isEndpoint ? '#2563eb' : isVia ? '#0ea5e9' : '#334155'}
                      stroke="#fff"
                      strokeWidth={2}
                    />
                    <text
                      x={node.x}
                      y={node.y - 16}
                      textAnchor="middle"
                      fontSize="11"
                      fontWeight={isEndpoint || isVia ? 700 : 500}
                      fill="currentColor"
                    >
                      {node.label}
                    </text>
                  </g>
                );
              })}
            </svg>
          </div>
        </div>
      )}

      {/* ==================== SELECTED CELL / EDGE EVIDENCE INSPECTOR ==================== */}
      {selectedCellEdges.length > 0 && (
        <div
          aria-label="Selected edge evidence card"
          style={{
            border: '1px solid rgba(59,130,246,0.4)',
            borderRadius: '10px',
            padding: '0.85rem',
            marginBottom: '1rem',
          }}
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: '0.5rem' }}>
            <strong>
              Карточка ячейки: {selectedCellEdges[0].from_label} → {selectedCellEdges[0].to_label} (
              {selectedCellEdges.length} связ.)
            </strong>
            <div style={{ display: 'flex', gap: '0.4rem', flexWrap: 'wrap' }}>
              {selectedCellEdges.map((e) => (
                <button
                  key={e.id}
                  type="button"
                  className={activeEdge?.id === e.id ? 'btn-primary' : 'btn-secondary'}
                  onClick={() => setSelectedEdgeId(e.id)}
                >
                  {e.relation} ({e.kind})
                </button>
              ))}
            </div>
          </div>

          {activeEdge && (
            <div style={{ marginTop: '0.65rem', fontSize: '0.86rem', display: 'grid', gap: '0.35rem' }}>
              <div>
                <strong>ID:</strong> <code>{activeEdge.id}</code> ·{' '}
                <strong>Action:</strong> {activeEdge.action} ·{' '}
                <span
                  style={{
                    background: statusColor(activeEdge.status),
                    color: '#fff',
                    borderRadius: '6px',
                    padding: '0.1rem 0.45rem',
                    fontSize: '0.78rem',
                    fontWeight: 700,
                  }}
                >
                  {activeEdge.status}
                </span>
                {activeEdge.role && ` · Role: ${activeEdge.role}`}
                {activeEdge.scope_version && ` · Ver: ${activeEdge.scope_version}`}
              </div>
              {activeEdge.observation && (
                <div>
                  <strong>Observation / Quote:</strong> {activeEdge.observation}
                </div>
              )}
              {(activeEdge.author || activeEdge.reviewer) && (
                <div>
                  <strong>Author:</strong> {activeEdge.author ?? '—'} ·{' '}
                  <strong>Reviewer:</strong> {activeEdge.reviewer ?? '—'}
                </div>
              )}
              {activeEdge.kind === 'derived' && (
                <div>
                  <strong>Composite Path (via):</strong>{' '}
                  {activeEdge.via.length > 0
                    ? `${activeEdge.from_label} → ${activeEdge.via.join(' → ')} → ${activeEdge.to_label}`
                    : `${activeEdge.from_label} → ${activeEdge.to_label}`}{' '}
                  (<code>{activeEdge.via_edges.join(', ')}</code>)
                </div>
              )}
              {activeEdge.path_warnings.length > 0 && (
                <div style={{ color: '#d97706' }}>
                  <strong>Path warnings:</strong> {activeEdge.path_warnings.join('; ')}
                </div>
              )}
              {activeEdge.sources.length > 0 && (
                <div>
                  <strong>Source Anchors:</strong>
                  <ul style={{ margin: '0.25rem 0 0' }}>
                    {activeEdge.sources.map((s, idx) => (
                      <li key={idx}>
                        <code>{s.file}</code> · anchor: <code>{s.anchor}</code> (v{s.version}
                        {s.content_hash ? `, hash ${s.content_hash}` : ''})
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              <ProvenanceLevelsPanel
                key={activeEdge.id}
                kbId={kbId}
                compact
                initialFactId={activeEdge.fact_id ?? undefined}
                initialQuery={
                  activeEdge.fact_id == null
                    ? `${activeEdge.relation}(${activeEdge.from_label}, ${activeEdge.to_label})`
                    : undefined
                }
              />
            </div>
          )}
        </div>
      )}

      {/* ==================== ANCHOR IMPACT SIMULATOR & PAIRWISE COMPARE ==================== */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))',
          gap: '1rem',
        }}
      >
        {/* Anchor Impact */}
        <div
          style={{
            border: '1px solid rgba(148,163,184,0.35)',
            borderRadius: '10px',
            padding: '0.8rem',
          }}
        >
          <h3 style={{ marginTop: 0, fontSize: '1rem' }}>
            Обратное влияние изменения файла / цитаты
          </h3>
          <div style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap', alignItems: 'flex-end' }}>
            <label style={{ flex: 1, minWidth: '140px' }}>
              File
              <input
                aria-label="Impact source file"
                type="text"
                value={impactFile}
                onChange={(e) => setImpactFile(e.target.value)}
                placeholder="e.g. cases_db.py"
              />
            </label>
            <label style={{ flex: 1, minWidth: '140px' }}>
              Anchor (optional)
              <input
                type="text"
                value={impactAnchor}
                onChange={(e) => setImpactAnchor(e.target.value)}
                placeholder="add_deadline"
              />
            </label>
            <label style={{ width: '110px' }}>
              New Hash
              <input
                type="text"
                value={impactHash}
                onChange={(e) => setImpactHash(e.target.value)}
                placeholder="sha_v2"
              />
            </label>
          </div>
          <div style={{ display: 'flex', gap: '0.5rem', marginTop: '0.6rem', flexWrap: 'wrap' }}>
            <button type="button" className="btn-secondary" onClick={() => void handleImpact(false)}>
              Preview Impact
            </button>
            <button type="button" className="btn-primary" onClick={() => void handleImpact(true)}>
              Mark Stale (needs_reverification)
            </button>
          </div>
          {impactReport && (
            <div style={{ marginTop: '0.6rem', fontSize: '0.84rem' }}>
              Direct affected: <strong>{impactReport.affected_direct_ids.length}</strong> · Derived
              paths affected: <strong>{impactReport.affected_derived_ids.length}</strong> · Nodes:{' '}
              {impactReport.affected_nodes.join(', ') || 'none'}
            </div>
          )}
        </div>

        {/* Pairwise Branch Comparison */}
        <div
          style={{
            border: '1px solid rgba(148,163,184,0.35)',
            borderRadius: '10px',
            padding: '0.8rem',
          }}
        >
          <h3 style={{ marginTop: 0, fontSize: '1rem' }}>Парное сравнение версий / веток</h3>
          <form
            onSubmit={handleCompare}
            style={{ display: 'flex', gap: '0.5rem', flexWrap: 'wrap', alignItems: 'flex-end' }}
          >
            <label>
              Left (Old) Branch
              <select
                aria-label="Compare left branch"
                value={compareLeft}
                onChange={(e) => setCompareLeft(e.target.value)}
              >
                {(branches.length ? branches : [{ name: 'main' } as BranchRecord]).map((b) => (
                  <option key={b.name} value={b.name}>
                    {b.name}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Right (New) Branch
              <select
                aria-label="Compare right branch"
                value={compareRight}
                onChange={(e) => setCompareRight(e.target.value)}
              >
                {(branches.length ? branches : [{ name: 'main' } as BranchRecord]).map((b) => (
                  <option key={b.name} value={b.name}>
                    {b.name}
                  </option>
                ))}
              </select>
            </label>
            <button type="submit" className="btn-primary">
              Compare Branches
            </button>
          </form>

          {compareReport && (
            <div style={{ marginTop: '0.65rem', fontSize: '0.82rem' }}>
              <div>
                <strong>
                  {compareReport.left_label} vs {compareReport.right_label}:
                </strong>{' '}
                Match: {compareReport.match_count} · Improved: {compareReport.improved_count} ·
                Regression: {compareReport.regression_count} · Unmeasured:{' '}
                {compareReport.unmeasured_count}
              </div>
              {compareReport.diffs.length > 0 && (
                <table className="data-table" style={{ marginTop: '0.45rem', fontSize: '0.78rem' }}>
                  <thead>
                    <tr>
                      <th>Edge</th>
                      <th>{compareReport.left_label}</th>
                      <th>{compareReport.right_label}</th>
                      <th>Verdict</th>
                    </tr>
                  </thead>
                  <tbody>
                    {compareReport.diffs.map((d) => (
                      <tr key={d.cell_key}>
                        <td>
                          {d.from_label} → {d.to_label} ({d.relation})
                        </td>
                        <td>{d.left_status ?? '—'}</td>
                        <td>{d.right_status ?? '—'}</td>
                        <td>
                          <span
                            style={{
                              background: verdictColor(d.verdict),
                              color: '#fff',
                              borderRadius: '5px',
                              padding: '0.1rem 0.4rem',
                              fontWeight: 700,
                            }}
                          >
                            {d.verdict}
                          </span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          )}
        </div>
      </div>
    </section>
  );
};

export default MatrixGraphWorkbench;
