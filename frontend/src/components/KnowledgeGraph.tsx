import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import * as d3 from 'd3';
import { useLocation } from 'react-router-dom';
import {
  abrialApi,
  ApiError,
  GraphMode,
  GraphNode,
  GraphPayload,
  LinkDef,
  NavObjectResponse,
} from '../api/client';
import { extractHighlightFromResult, GraphHighlight } from '../utils/provenance';

interface KnowledgeGraphProps {
  kbId: string;
  currentRevision?: number;
  refreshKey?: number;
  onWorkspaceMutated?: () => void;
}

interface GraphLocationState {
  highlight?: GraphHighlight;
}

interface SimNode extends d3.SimulationNodeDatum {
  id: string;
  object_id: number | null;
  kind: string;
  label: string;
  class_name: string;
  categ: string | null;
  is_nucleo: boolean;
}

interface SimLink extends d3.SimulationLinkDatum<SimNode> {
  id: string;
  source: string | SimNode;
  target: string | SimNode;
  relation: string;
  aspect_name: string;
  aspect_form: string;
  fact_id: number | null;
}

function endpointCoord(endpoint: string | number | SimNode, axis: 'x' | 'y'): number {
  if (typeof endpoint === 'object' && endpoint !== null) {
    return endpoint[axis] ?? 0;
  }
  return 0;
}

function nodeColor(kind: string): string {
  switch (kind) {
    case 'class':
      return '#7c3aed';
    case 'value':
      return '#0d9488';
    case 'hyperedge':
      return '#d97706';
    case 'link':
      return '#0284c7';
    default:
      return '#2563eb';
  }
}

const SVG_WIDTH = 780;
const SVG_HEIGHT = 540;

const KnowledgeGraph: React.FC<KnowledgeGraphProps> = ({
  kbId,
  currentRevision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const location = useLocation();
  const navState = (location.state ?? null) as GraphLocationState | null;

  const svgRef = useRef<SVGSVGElement | null>(null);
  const [mode, setMode] = useState<GraphMode>('data');
  const [includeNucleo, setIncludeNucleo] = useState(false);
  const [searchInput, setSearchInput] = useState('');
  const [appliedSearch, setAppliedSearch] = useState('');
  const [relationFilter, setRelationFilter] = useState('');
  const [focusObjectId, setFocusObjectId] = useState<number | null>(null);
  const [focusLabel, setFocusLabel] = useState<string>('');
  const [hops, setHops] = useState<number>(1);
  const [workspaceLinks, setWorkspaceLinks] = useState<LinkDef[]>([]);

  const [graphData, setGraphData] = useState<GraphPayload | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [highlightExpr, setHighlightExpr] = useState('');
  const [highlight, setHighlight] = useState<GraphHighlight | null>(navState?.highlight ?? null);
  const [highlightError, setHighlightError] = useState<string | null>(null);
  const [isHighlighting, setIsHighlighting] = useState(false);

  const [selectedNode, setSelectedNode] = useState<GraphNode | null>(null);
  const [navDetail, setNavDetail] = useState<NavObjectResponse | null>(null);
  const [navLoading, setNavLoading] = useState(false);
  const [navError, setNavError] = useState<string | null>(null);
  const [includeEmptyAspects, setIncludeEmptyAspects] = useState(false);
  const includeEmptyRef = useRef(false);
  const [editObjectText, setEditObjectText] = useState('');

  const [quickFactExpr, setQuickFactExpr] = useState('');
  const [navActionBusy, setNavActionBusy] = useState(false);
  const [navActionMsg, setNavActionMsg] = useState<string | null>(null);

  useEffect(() => {
    if (navState?.highlight) {
      setHighlight(navState.highlight);
      setHighlightExpr(navState.highlight.label);
    }
  }, [navState]);

  const highlightedFacts = useMemo(
    () => new Set<number>(highlight?.factIds ?? []),
    [highlight],
  );
  const highlightedObjects = useMemo(
    () => new Set<number>(highlight?.objectIds ?? []),
    [highlight],
  );
  const hasActiveHighlight =
    highlightedFacts.size > 0 || highlightedObjects.size > 0;

  const inspectObject = useCallback(
    async (objectId: number, fallbackNode?: GraphNode, emptyOverride?: boolean) => {
      if (!kbId) return;
      if (fallbackNode) {
        setSelectedNode(fallbackNode);
      }
      setNavLoading(true);
      setNavError(null);
      setNavActionMsg(null);
      const showEmpty = emptyOverride ?? includeEmptyRef.current;
      try {
        const nav = await abrialApi.navigateObject(kbId, objectId, includeNucleo, showEmpty);
        setNavDetail(nav);
        if (nav.value !== undefined && nav.value !== null) {
          setEditObjectText(String(nav.value));
        } else if (nav.name) {
          setEditObjectText(nav.name);
        } else {
          setEditObjectText(nav.display);
        }
      } catch (err) {
        setNavDetail(null);
        setNavError(err instanceof Error ? err.message : 'Failed to inspect object aspects');
      } finally {
        setNavLoading(false);
      }
    },
    [kbId, includeNucleo],
  );

  const fetchGraph = useCallback(async () => {
    if (!kbId) return;
    setIsLoading(true);
    setError(null);
    try {
      const [payload, wsDetail] = await Promise.all([
        abrialApi.getGraph(kbId, {
          mode,
          includeNucleo,
          limit: 300,
          search: appliedSearch || undefined,
          relation: relationFilter || undefined,
          focus: focusObjectId,
          hops,
        }),
        abrialApi.getWorkspace(kbId, includeNucleo).catch(() => null),
      ]);
      setGraphData(payload);
      if (wsDetail) {
        setWorkspaceLinks(wsDetail.links);
      }
    } catch (err) {
      setGraphData(null);
      setError(err instanceof Error ? err.message : 'Failed to load graph');
    } finally {
      setIsLoading(false);
    }
  }, [kbId, mode, includeNucleo, appliedSearch, relationFilter, focusObjectId, hops]);

  useEffect(() => {
    setFocusObjectId(null);
    setFocusLabel('');
    setSearchInput('');
    setAppliedSearch('');
    setRelationFilter('');
    setSelectedNode(null);
    setNavDetail(null);
    setNavError(null);
    setNavActionMsg(null);
    setIncludeEmptyAspects(false);
    includeEmptyRef.current = false;
    setEditObjectText('');
  }, [kbId]);

  useEffect(() => {
    void fetchGraph();
  }, [fetchGraph, refreshKey]);

  const handleApplySearch = (e: React.FormEvent) => {
    e.preventDefault();
    setAppliedSearch(searchInput.trim());
  };

  const handleHighlightVr = async (e: React.FormEvent) => {
    e.preventDefault();
    const expr = highlightExpr.trim();
    if (!expr || !kbId) return;
    setIsHighlighting(true);
    setHighlightError(null);
    try {
      const res = await abrialApi.query(kbId, expr, { trace: true, openScan: false });
      const extracted = extractHighlightFromResult(expr, res);
      if (extracted.factIds.length === 0 && extracted.objectIds.length === 0) {
        setHighlight(null);
        setHighlightError('Query returned no derivation facts/objects to highlight.');
      } else {
        setHighlight(extracted);
      }
    } catch (err) {
      setHighlightError(err instanceof Error ? err.message : 'Highlight query failed');
    } finally {
      setIsHighlighting(false);
    }
  };

  const handleMoveList = async (
    linkName: string,
    aspectName: string,
    factId: number,
    newPos: number,
  ) => {
    if (!kbId || !navDetail) return;
    setNavActionBusy(true);
    setNavError(null);
    setNavActionMsg(null);
    try {
      await abrialApi.moveListFact(
        kbId,
        {
          link_name: linkName,
          aspect_name: aspectName,
          object_id: navDetail.object_id,
          fact_id: factId,
          new_pos: newPos,
        },
        currentRevision,
      );
      setNavActionMsg(`Moved ${linkName} fact #${factId} to position ${newPos + 1}.`);
      onWorkspaceMutated?.();
      await Promise.all([inspectObject(navDetail.object_id), fetchGraph()]);
    } catch (err) {
      setNavError(err instanceof Error ? err.message : 'Failed to reorder LIST aspect');
    } finally {
      setNavActionBusy(false);
    }
  };

  const handleRetractFact = async (factId: number) => {
    if (!kbId || !navDetail) return;
    setNavActionBusy(true);
    setNavError(null);
    setNavActionMsg(null);
    try {
      await abrialApi.deleteFact(kbId, factId, currentRevision);
      setNavActionMsg(`Retracted fact #${factId}.`);
      onWorkspaceMutated?.();
      await Promise.all([inspectObject(navDetail.object_id), fetchGraph()]);
    } catch (err) {
      setNavError(err instanceof Error ? err.message : 'Failed to retract fact');
    } finally {
      setNavActionBusy(false);
    }
  };

  const handleQuickAssert = async (e: React.FormEvent) => {
    e.preventDefault();
    const expr = quickFactExpr.trim();
    if (!expr || !kbId || !navDetail) return;
    setNavActionBusy(true);
    setNavError(null);
    setNavActionMsg(null);
    try {
      const res = await abrialApi.assertFact(kbId, expr, currentRevision);
      setQuickFactExpr('');
      setNavActionMsg(`Committed ${expr} (${res.tx.steps} steps).`);
      onWorkspaceMutated?.();
      await Promise.all([inspectObject(navDetail.object_id), fetchGraph()]);
    } catch (err) {
      if (err instanceof ApiError) {
        setNavError(`${err.code}: ${err.message}`);
      } else {
        setNavError(err instanceof Error ? err.message : 'Assert failed');
      }
    } finally {
      setNavActionBusy(false);
    }
  };

  const handlePatchObject = async (e: React.FormEvent, isValueObj: boolean) => {
    e.preventDefault();
    if (!kbId || !navDetail) return;
    const raw = editObjectText.trim();
    if (!raw && navDetail.class_name !== 'STR') return;
    setNavActionBusy(true);
    setNavError(null);
    setNavActionMsg(null);
    try {
      let payload: { name?: string; value?: string | number };
      if (isValueObj) {
        if (navDetail.class_name === 'INT' || navDetail.class_name === 'NUM') {
          const parsed = Number(raw);
          if (!raw || !Number.isFinite(parsed)) {
            setNavError(`Value for ${navDetail.class_name} must be a valid finite number.`);
            setNavActionBusy(false);
            return;
          }
          payload = { value: parsed };
        } else {
          payload = { value: editObjectText };
        }
      } else {
        payload = { name: raw };
      }
      const res = await abrialApi.updateObject(kbId, navDetail.object_id, payload, currentRevision);
      if (focusObjectId === navDetail.object_id) {
        setFocusLabel(res.object.display);
      }
      const stepNote = res.tx ? ` (${res.tx.steps} rule steps)` : '';
      setNavActionMsg(
        isValueObj
          ? `Updated value to ${res.object.display}${stepNote}.`
          : `Renamed object to ${res.object.display}.`,
      );
      onWorkspaceMutated?.();
      await Promise.all([inspectObject(navDetail.object_id), fetchGraph()]);
    } catch (err) {
      if (err instanceof ApiError) {
        setNavError(`${err.code}: ${err.message}`);
      } else {
        setNavError(err instanceof Error ? err.message : 'Failed to update object');
      }
    } finally {
      setNavActionBusy(false);
    }
  };

  const handleDeleteObject = async () => {
    if (!kbId || !navDetail) return;
    setNavActionBusy(true);
    setNavError(null);
    setNavActionMsg(null);
    const deletedId = navDetail.object_id;
    try {
      await abrialApi.deleteObject(kbId, deletedId, currentRevision);
      if (focusObjectId === deletedId) {
        setFocusObjectId(null);
        setFocusLabel('');
      }
      setSelectedNode(null);
      setNavDetail(null);
      onWorkspaceMutated?.();
      await fetchGraph();
    } catch (err) {
      if (err instanceof ApiError) {
        setNavError(`${err.code}: ${err.message}`);
      } else {
        setNavError(err instanceof Error ? err.message : 'Failed to delete object');
      }
    } finally {
      setNavActionBusy(false);
    }
  };

  const handleClearAspect = async (linkName: string, aspectName: string) => {
    if (!kbId || !navDetail) return;
    setNavActionBusy(true);
    setNavError(null);
    setNavActionMsg(null);
    try {
      const res = await abrialApi.clearAspectLinks(
        kbId,
        navDetail.object_id,
        linkName,
        aspectName,
        currentRevision,
      );
      setNavActionMsg(`Cleared ${linkName}.${aspectName} (${res.deleted} fact(s)).`);
      onWorkspaceMutated?.();
      await Promise.all([inspectObject(navDetail.object_id), fetchGraph()]);
    } catch (err) {
      if (err instanceof ApiError) {
        setNavError(`${err.code}: ${err.message}`);
      } else {
        setNavError(err instanceof Error ? err.message : 'Failed to clear aspect');
      }
    } finally {
      setNavActionBusy(false);
    }
  };

  const serializeCurrentSvg = (): string | null => {
    if (!svgRef.current) return null;
    const clone = svgRef.current.cloneNode(true) as SVGSVGElement;
    clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    clone.setAttribute('width', String(SVG_WIDTH));
    clone.setAttribute('height', String(SVG_HEIGHT));
    const bg = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    bg.setAttribute('width', '100%');
    bg.setAttribute('height', '100%');
    bg.setAttribute('fill', '#f8fafc');
    clone.insertBefore(bg, clone.firstChild);
    return new XMLSerializer().serializeToString(clone);
  };

  const handleExportSvg = () => {
    const svgText = serializeCurrentSvg();
    if (!svgText) return;
    const blob = new Blob([svgText], { type: 'image/svg+xml;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${kbId}-graph.svg`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
  };

  const handleExportPng = () => {
    const svgText = serializeCurrentSvg();
    if (!svgText) return;
    const blob = new Blob([svgText], { type: 'image/svg+xml;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const img = new Image();
    img.onload = () => {
      const canvas = document.createElement('canvas');
      canvas.width = SVG_WIDTH * 2;
      canvas.height = SVG_HEIGHT * 2;
      const ctx = canvas.getContext('2d');
      if (ctx) {
        ctx.scale(2, 2);
        ctx.drawImage(img, 0, 0, SVG_WIDTH, SVG_HEIGHT);
        canvas.toBlob((pngBlob) => {
          if (pngBlob) {
            const pngUrl = URL.createObjectURL(pngBlob);
            const a = document.createElement('a');
            a.href = pngUrl;
            a.download = `${kbId}-graph.png`;
            document.body.appendChild(a);
            a.click();
            a.remove();
            URL.revokeObjectURL(pngUrl);
          }
        }, 'image/png');
      }
      URL.revokeObjectURL(url);
    };
    img.src = url;
  };

  useEffect(() => {
    if (!svgRef.current || !graphData) return;

    const svg = d3.select(svgRef.current);
    svg.selectAll('*').remove();

    if (graphData.nodes.length === 0) {
      return;
    }

    const simNodes: SimNode[] = graphData.nodes.map((n) => ({ ...n }));
    const nodeIds = new Set(simNodes.map((n) => n.id));
    const simLinks: SimLink[] = graphData.edges
      .filter((e) => nodeIds.has(e.source) && nodeIds.has(e.target))
      .map((e) => ({ ...e }));

    const isEdgeHighlighted = (e: SimLink): boolean =>
      e.fact_id !== null && highlightedFacts.has(e.fact_id);

    const highlightedNodeIds = new Set<string>();
    for (const n of simNodes) {
      if (n.object_id !== null && highlightedObjects.has(n.object_id)) {
        highlightedNodeIds.add(n.id);
      }
    }
    for (const e of simLinks) {
      if (isEdgeHighlighted(e)) {
        if (typeof e.source === 'string') highlightedNodeIds.add(e.source);
        if (typeof e.target === 'string') highlightedNodeIds.add(e.target);
      }
    }

    const container = svg.append('g').attr('class', 'graph-viewport');

    const zoomBehavior = d3
      .zoom<SVGSVGElement, unknown>()
      .scaleExtent([0.25, 3])
      .on('zoom', (event: d3.D3ZoomEvent<SVGSVGElement, unknown>) => {
        container.attr('transform', event.transform.toString());
      });
    svg.call(zoomBehavior);

    const defs = svg.append('defs');
    defs
      .append('marker')
      .attr('id', 'abrial-arrow')
      .attr('viewBox', '0 -5 10 10')
      .attr('refX', 24)
      .attr('refY', 0)
      .attr('markerWidth', 6)
      .attr('markerHeight', 6)
      .attr('orient', 'auto')
      .append('path')
      .attr('d', 'M0,-5L10,0L0,5')
      .attr('fill', '#64748b');

    defs
      .append('marker')
      .attr('id', 'abrial-arrow-hl')
      .attr('viewBox', '0 -5 10 10')
      .attr('refX', 24)
      .attr('refY', 0)
      .attr('markerWidth', 7)
      .attr('markerHeight', 7)
      .attr('orient', 'auto')
      .append('path')
      .attr('d', 'M0,-5L10,0L0,5')
      .attr('fill', '#059669');

    const simulation = d3
      .forceSimulation<SimNode>(simNodes)
      .force(
        'link',
        d3
          .forceLink<SimNode, SimLink>(simLinks)
          .id((d) => d.id)
          .distance(115),
      )
      .force('charge', d3.forceManyBody<SimNode>().strength(-340))
      .force('center', d3.forceCenter(SVG_WIDTH / 2, SVG_HEIGHT / 2))
      .force('collide', d3.forceCollide<SimNode>(30));

    const linkGroup = container
      .append('g')
      .attr('class', 'graph-links')
      .selectAll<SVGLineElement, SimLink>('line')
      .data(simLinks)
      .enter()
      .append('line')
      .attr('stroke', (d) => (isEdgeHighlighted(d) ? '#059669' : '#94a3b8'))
      .attr('stroke-width', (d) => (isEdgeHighlighted(d) ? 3.4 : 1.8))
      .attr('stroke-opacity', (d) =>
        hasActiveHighlight ? (isEdgeHighlighted(d) ? 1 : 0.2) : 0.85,
      )
      .attr('marker-end', (d) =>
        isEdgeHighlighted(d) ? 'url(#abrial-arrow-hl)' : 'url(#abrial-arrow)',
      );

    const edgeLabels = container
      .append('g')
      .attr('class', 'graph-edge-labels')
      .selectAll<SVGTextElement, SimLink>('text')
      .data(simLinks)
      .enter()
      .append('text')
      .text((d) => (d.aspect_name ? `${d.relation}.${d.aspect_name}` : d.relation))
      .attr('font-size', '10px')
      .attr('fill', (d) => (isEdgeHighlighted(d) ? '#047857' : '#475569'))
      .attr('font-weight', (d) => (isEdgeHighlighted(d) ? '700' : '400'))
      .attr('opacity', (d) => (hasActiveHighlight ? (isEdgeHighlighted(d) ? 1 : 0.25) : 1))
      .attr('text-anchor', 'middle');

    const dragBehavior = d3
      .drag<SVGGElement, SimNode>()
      .on('start', (event: d3.D3DragEvent<SVGGElement, SimNode, SimNode>, d: SimNode) => {
        if (!event.active) simulation.alphaTarget(0.3).restart();
        d.fx = d.x;
        d.fy = d.y;
      })
      .on('drag', (event: d3.D3DragEvent<SVGGElement, SimNode, SimNode>, d: SimNode) => {
        d.fx = event.x;
        d.fy = event.y;
      })
      .on('end', (event: d3.D3DragEvent<SVGGElement, SimNode, SimNode>, d: SimNode) => {
        if (!event.active) simulation.alphaTarget(0);
        d.fx = null;
        d.fy = null;
      });

    const nodeGroup = container
      .append('g')
      .attr('class', 'graph-nodes')
      .selectAll<SVGGElement, SimNode>('g')
      .data(simNodes)
      .enter()
      .append('g')
      .attr('class', (d) =>
        highlightedNodeIds.has(d.id) ? 'graph-node highlighted-node' : 'graph-node',
      )
      .attr('opacity', (d) =>
        hasActiveHighlight ? (highlightedNodeIds.has(d.id) ? 1 : 0.28) : 1,
      )
      .style('cursor', 'pointer')
      .call(dragBehavior)
      .on('click', (_event: MouseEvent, d: SimNode) => {
        setSelectedNode(d);
        if (d.object_id !== null) {
          void inspectObject(d.object_id, d);
        } else {
          setNavDetail(null);
          setNavError(null);
        }
      });

    nodeGroup.each(function renderShape(d) {
      const g = d3.select<SVGGElement, SimNode>(this);
      const fill = nodeColor(d.kind);
      const isHl = highlightedNodeIds.has(d.id);
      const isFocus = focusObjectId !== null && d.object_id === focusObjectId;
      const stroke = isHl
        ? '#10b981'
        : isFocus
          ? '#f59e0b'
          : d.is_nucleo
            ? '#0f172a'
            : '#ffffff';
      const strokeWidth = isHl || isFocus ? 3.5 : 2;
      const dash = d.is_nucleo && !isHl ? '3,2' : null;

      if (d.kind === 'hyperedge') {
        g.append('polygon')
          .attr('points', '0,-16 16,0 0,16 -16,0')
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', strokeWidth);
      } else if (d.kind === 'class' || d.kind === 'link') {
        g.append('rect')
          .attr('x', -20)
          .attr('y', -14)
          .attr('width', 40)
          .attr('height', 28)
          .attr('rx', 6)
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', strokeWidth)
          .attr('stroke-dasharray', dash);
      } else if (d.kind === 'value') {
        g.append('rect')
          .attr('x', -18)
          .attr('y', -11)
          .attr('width', 36)
          .attr('height', 22)
          .attr('rx', 11)
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', strokeWidth);
      } else {
        g.append('circle')
          .attr('r', 18)
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', strokeWidth)
          .attr('stroke-dasharray', dash);
      }

      g.append('title').text(`${d.label} (${d.kind} · ${d.class_name})`);
    });

    nodeGroup
      .append('text')
      .text((d) => (d.label.length > 16 ? `${d.label.slice(0, 15)}…` : d.label))
      .attr('text-anchor', 'middle')
      .attr('dy', '29px')
      .attr('fill', '#0f172a')
      .attr('font-size', '11px')
      .attr('font-weight', '600');

    simulation.on('tick', () => {
      linkGroup
        .attr('x1', (d) => endpointCoord(d.source, 'x'))
        .attr('y1', (d) => endpointCoord(d.source, 'y'))
        .attr('x2', (d) => endpointCoord(d.target, 'x'))
        .attr('y2', (d) => endpointCoord(d.target, 'y'));

      edgeLabels
        .attr('x', (d) => (endpointCoord(d.source, 'x') + endpointCoord(d.target, 'x')) / 2)
        .attr('y', (d) => (endpointCoord(d.source, 'y') + endpointCoord(d.target, 'y')) / 2 - 4);

      nodeGroup.attr('transform', (d) => `translate(${d.x ?? 0},${d.y ?? 0})`);
    });

    return () => {
      simulation.stop();
      svg.selectAll('*').remove();
    };
  }, [graphData, inspectObject, hasActiveHighlight, highlightedFacts, highlightedObjects, focusObjectId]);

  if (!kbId) {
    return <div className="empty-state">Select a workspace to visualize its semantic graph.</div>;
  }

  return (
    <div className="knowledge-graph card">
      <div className="section-toolbar">
        <div>
          <h2>n-ary Semantic Graph &amp; Aspect Navigator</h2>
          <p className="subtitle">
            Search, filter by relation, inspect 1–3 hop ego-graphs, highlight VR proof paths, and
            edit facts or LIST order directly from the Aspect Navigator.
          </p>
        </div>
        <div className="filter-bar">
          <div className="tab-bar" role="group" aria-label="Graph projection mode">
            {(['data', 'schema', 'both'] as GraphMode[]).map((m) => (
              <button
                key={m}
                type="button"
                className={mode === m ? 'tab-btn active' : 'tab-btn'}
                onClick={() => setMode(m)}
              >
                {m === 'data' ? 'Data' : m === 'schema' ? 'Schema' : 'Both'}
              </button>
            ))}
          </div>
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={includeNucleo}
              onChange={(e) => setIncludeNucleo(e.target.checked)}
            />
            Include Nucleo
          </label>
          <button type="button" className="btn-secondary" onClick={handleExportSvg}>
            Export SVG
          </button>
          <button type="button" className="btn-secondary" onClick={handleExportPng}>
            Export PNG
          </button>
          <button type="button" className="btn-secondary" onClick={() => void fetchGraph()}>
            Reload
          </button>
        </div>
      </div>

      <div className="graph-controls-strip">
        <form onSubmit={handleApplySearch} className="inline-filter-form">
          <input
            type="text"
            aria-label="Search graph nodes"
            value={searchInput}
            onChange={(e) => setSearchInput(e.target.value)}
            placeholder="Search node or class..."
            className="compact-input"
          />
          <button type="submit" className="btn-ghost">
            Search
          </button>
          {appliedSearch && (
            <button
              type="button"
              className="btn-ghost"
              onClick={() => {
                setSearchInput('');
                setAppliedSearch('');
              }}
            >
              Clear
            </button>
          )}
        </form>

        <label className="select-label">
          Relation:
          <select
            aria-label="Filter graph by relation"
            value={relationFilter}
            onChange={(e) => setRelationFilter(e.target.value)}
          >
            <option value="">All relations</option>
            <option value="ISA">ISA</option>
            {workspaceLinks.map((l) => (
              <option key={l.id} value={l.name}>
                {l.name}
              </option>
            ))}
          </select>
        </label>

        <form onSubmit={handleHighlightVr} className="inline-filter-form">
          <input
            type="text"
            aria-label="Highlight VR query on graph"
            value={highlightExpr}
            onChange={(e) => setHighlightExpr(e.target.value)}
            placeholder="Highlight VR path (e.g. Брат(Анна, B))"
            className="compact-input vr-hl-input"
          />
          <button type="submit" className="btn-ghost" disabled={isHighlighting || !highlightExpr.trim()}>
            {isHighlighting ? 'Proving...' : 'Highlight Path'}
          </button>
          {highlight && (
            <button
              type="button"
              className="btn-ghost"
              onClick={() => {
                setHighlight(null);
                setHighlightError(null);
              }}
            >
              Clear Highlight
            </button>
          )}
        </form>
      </div>

      {(focusObjectId !== null || highlight) && (
        <div className="active-filters-bar">
          {focusObjectId !== null && (
            <div className="filter-chip ego-chip">
              <strong>Ego-Graph:</strong> {focusLabel || `OID #${focusObjectId}`}
              <div className="hop-buttons" role="group" aria-label="Ego-graph hop depth">
                {[1, 2, 3].map((h) => (
                  <button
                    key={h}
                    type="button"
                    className={hops === h ? 'hop-btn active' : 'hop-btn'}
                    onClick={() => setHops(h)}
                  >
                    {h}h
                  </button>
                ))}
              </div>
              <button
                type="button"
                className="chip-close"
                onClick={() => {
                  setFocusObjectId(null);
                  setFocusLabel('');
                }}
              >
                Clear focus
              </button>
            </div>
          )}
          {highlight && (
            <div className="filter-chip hl-chip">
              <strong>VR Proof Highlight:</strong> <code>{highlight.label}</code> (
              {highlight.factIds.length} facts · {highlight.objectIds.length} objects)
              <button
                type="button"
                className="chip-close"
                onClick={() => setHighlight(null)}
              >
                ×
              </button>
            </div>
          )}
        </div>
      )}

      {highlightError && <div className="error inline-alert">{highlightError}</div>}

      <div className="legend-row">
        <span className="legend-item">
          <span className="legend-dot entity-dot" /> Entity
        </span>
        <span className="legend-item">
          <span className="legend-dot class-dot" /> Class
        </span>
        <span className="legend-item">
          <span className="legend-dot value-dot" /> Value
        </span>
        <span className="legend-item">
          <span className="legend-dot hyperedge-dot" /> n-ary Hyperedge (arity ≥ 3)
        </span>
        {graphData && (
          <span className="muted">
            {graphData.nodes.length} nodes · {graphData.edges.length} edges
            {graphData.total_nodes !== undefined &&
            graphData.total_nodes !== graphData.nodes.length
              ? ` (filtered from ${graphData.total_nodes})`
              : ''}
            {graphData.truncated ? ' (truncated to limit)' : ''}
          </span>
        )}
      </div>

      {error && <div className="error inline-alert">{error}</div>}

      <div className="graph-layout">
        <div className="graph-canvas-wrap">
          {isLoading ? (
            <div className="loading">Building n-ary graph projection...</div>
          ) : graphData && graphData.nodes.length === 0 ? (
            <div className="empty-state">
              No nodes match the current filter in <strong>{mode}</strong> mode. Try clearing
              search/focus, switching to <strong>Schema</strong> or <strong>Both</strong>, or
              enabling <strong>Include Nucleo</strong>.
            </div>
          ) : (
            <svg
              ref={svgRef}
              viewBox={`0 0 ${SVG_WIDTH} ${SVG_HEIGHT}`}
              className="graph-svg"
              aria-label="Abrial semantic knowledge graph"
            />
          )}
          <p className="hint">Scroll to zoom · Drag canvas to pan · Drag or click nodes to inspect</p>
        </div>

        <aside className="nav-drawer" aria-label="Object aspect navigator">
          <h3>Object-Aspect Navigator</h3>
          {!selectedNode ? (
            <p className="muted">
              Click any entity, class, or value node in the graph to inspect and edit its aspects,
              reorder <code>LIST</code> elements, or focus a 1–3 hop ego-graph.
            </p>
          ) : selectedNode.object_id === null ? (
            <div>
              <p>
                <strong>{selectedNode.label}</strong>
              </p>
              <span className="tag">{selectedNode.kind}</span>
              <p className="muted">
                Hyperedge hub node representing an n-ary fact (click an attached entity or value
                node to navigate its aspects).
              </p>
            </div>
          ) : navLoading ? (
            <div className="loading">Loading aspects...</div>
          ) : navError && !navDetail ? (
            <div className="error inline-alert">{navError}</div>
          ) : navDetail ? (
            (() => {
              const isSchemaDescriptor = ['CLASS', 'LINK', 'SLOT', 'RULE'].includes(
                navDetail.class_name,
              );
              const isValueObj =
                navDetail.categ === 'VALUE' ||
                (navDetail.value !== undefined && navDetail.value !== null) ||
                (navDetail.categ === undefined && selectedNode?.kind === 'value');
              const isEditableName =
                !navDetail.is_nucleo &&
                !isSchemaDescriptor &&
                !isValueObj &&
                navDetail.categ !== 'DATA' &&
                navDetail.name !== null;
              const isEditableValue = !navDetail.is_nucleo && isValueObj;
              const isDeletableObject = !navDetail.is_nucleo && !isSchemaDescriptor;

              return (
                <div className="nav-detail">
                  <div className="nav-detail-header">
                    <div>
                      <strong>{navDetail.display}</strong>
                      <div className="muted">
                        OID #{navDetail.object_id} · Class <code>{navDetail.class_name}</code>
                        {navDetail.categ ? ` · ${navDetail.categ}` : ''}
                      </div>
                    </div>
                    {navDetail.is_nucleo && <span className="tag nucleo-tag">Nucleo</span>}
                  </div>

                  <div className="nav-quick-actions">
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => {
                        setFocusObjectId(navDetail.object_id);
                        setFocusLabel(navDetail.display);
                        setHops(1);
                      }}
                    >
                      Focus Ego (1h)
                    </button>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => {
                        setFocusObjectId(navDetail.object_id);
                        setFocusLabel(navDetail.display);
                        setHops(2);
                      }}
                    >
                      Focus Ego (2h)
                    </button>
                    {isDeletableObject && (
                      <button
                        type="button"
                        className="btn-ghost danger-text"
                        aria-label="Delete selected object"
                        disabled={navActionBusy}
                        onClick={() => void handleDeleteObject()}
                      >
                        Delete Object
                      </button>
                    )}
                  </div>

                  {(isEditableName || isEditableValue) && (
                    <form
                      onSubmit={(e) => void handlePatchObject(e, isEditableValue)}
                      className="nav-edit-form"
                    >
                      <input
                        type="text"
                        aria-label={isEditableValue ? 'Edit scalar value' : 'Rename object'}
                        value={editObjectText}
                        onChange={(e) => setEditObjectText(e.target.value)}
                        placeholder={isEditableValue ? 'New scalar value...' : 'New object name...'}
                        className="compact-input"
                      />
                      <button
                        type="submit"
                        className="btn-ghost"
                        disabled={
                          navActionBusy ||
                          (!editObjectText.trim() && navDetail.class_name !== 'STR')
                        }
                      >
                        {isEditableValue ? 'Update Value' : 'Rename'}
                      </button>
                    </form>
                  )}

                  <label className="checkbox-label nav-empty-toggle">
                    <input
                      type="checkbox"
                      aria-label="Show empty aspects (FORALLASP)"
                      checked={includeEmptyAspects}
                      onChange={(e) => {
                        const next = e.target.checked;
                        setIncludeEmptyAspects(next);
                        includeEmptyRef.current = next;
                        void inspectObject(navDetail.object_id, undefined, next);
                      }}
                    />
                    Show empty aspects (FORALLASP)
                  </label>

                  {navError && <div className="error inline-alert">{navError}</div>}
                  {navActionMsg && (
                    <div className="success-box" role="status">
                      {navActionMsg}
                    </div>
                  )}

                  {navDetail.aspects.length === 0 ? (
                    <p className="muted">
                      {includeEmptyAspects
                        ? 'No applicable aspects for this object under current filter.'
                        : 'No non-empty aspects for this object under current filter.'}
                    </p>
                  ) : (
                    <div className="aspect-group-list">
                      {navDetail.aspects.map((grp) => (
                        <div
                          key={`${grp.summary.link_id}-${grp.summary.aspect_idx}`}
                          className="aspect-group-card"
                        >
                          <div className="aspect-group-title">
                            <code>
                              {grp.summary.link_name}.{grp.summary.aspect_name}
                            </code>
                            <span className="aspect-title-badges">
                              {grp.summary.is_virtual && <span className="tag">VIRT</span>}{' '}
                              <span className="tag">
                                {grp.summary.aspect_type} ({grp.summary.count})
                              </span>
                              {!grp.summary.is_virtual &&
                                !navDetail.is_nucleo &&
                                grp.summary.count > 0 && (
                                  <button
                                    type="button"
                                    className="mini-icon-btn danger"
                                    aria-label={`Clear aspect ${grp.summary.link_name}.${grp.summary.aspect_name}`}
                                    disabled={navActionBusy}
                                    onClick={() =>
                                      void handleClearAspect(
                                        grp.summary.link_name,
                                        grp.summary.aspect_name,
                                      )
                                    }
                                  >
                                    Clear
                                  </button>
                                )}
                            </span>
                          </div>
                          {grp.facts.length === 0 ? (
                            <p className="muted empty-aspect-hint">No facts in this aspect.</p>
                          ) : (
                            <ul className="nav-fact-list">
                              {grp.facts.map((fact, factIdx) => {
                                const isVirt = Boolean(
                                  fact.is_virtual || grp.summary.is_virtual,
                                );
                                return (
                                  <li
                                    key={
                                      isVirt
                                        ? `virt-${grp.summary.link_id}-${factIdx}`
                                        : fact.id
                                    }
                                    className="nav-fact-row"
                                  >
                                    <span className="nav-fact-expr">
                                      <span className="muted">
                                        {isVirt ? 'VIRT' : `#${fact.id}`}
                                      </span>{' '}
                                      <code>{fact.relation}</code>(
                                      {fact.args.map((arg, idx) => (
                                        <React.Fragment key={`${fact.id}-${factIdx}-${idx}`}>
                                          {idx > 0 ? ', ' : ''}
                                          {arg.object_id > 0 ? (
                                            <button
                                              type="button"
                                              className="link-chip"
                                              onClick={() =>
                                                void inspectObject(arg.object_id, {
                                                  id: `obj:${arg.object_id}`,
                                                  object_id: arg.object_id,
                                                  kind: 'object',
                                                  label: arg.display,
                                                  class_name: arg.class_name,
                                                  categ: null,
                                                  is_nucleo: false,
                                                })
                                              }
                                            >
                                              {arg.display}
                                            </button>
                                          ) : (
                                            <code>{arg.display}</code>
                                          )}
                                        </React.Fragment>
                                      ))}
                                      )
                                    </span>
                                    <span className="nav-fact-controls">
                                      {!isVirt && grp.summary.aspect_type === 'LIST' && (
                                        <>
                                          <button
                                            type="button"
                                            className="mini-icon-btn"
                                            aria-label={`Move fact #${fact.id} up`}
                                            disabled={navActionBusy || factIdx === 0}
                                            onClick={() =>
                                              void handleMoveList(
                                                grp.summary.link_name,
                                                grp.summary.aspect_name,
                                                fact.id,
                                                factIdx - 1,
                                              )
                                            }
                                          >
                                            ↑
                                          </button>
                                          <button
                                            type="button"
                                            className="mini-icon-btn"
                                            aria-label={`Move fact #${fact.id} down`}
                                            disabled={
                                              navActionBusy || factIdx === grp.facts.length - 1
                                            }
                                            onClick={() =>
                                              void handleMoveList(
                                                grp.summary.link_name,
                                                grp.summary.aspect_name,
                                                fact.id,
                                                factIdx + 1,
                                              )
                                            }
                                          >
                                            ↓
                                          </button>
                                        </>
                                      )}
                                      {!isVirt && !fact.is_nucleo && (
                                        <button
                                          type="button"
                                          className="mini-icon-btn danger"
                                          aria-label={`Retract fact #${fact.id}`}
                                          disabled={navActionBusy}
                                          onClick={() => void handleRetractFact(fact.id)}
                                        >
                                          ×
                                        </button>
                                      )}
                                    </span>
                                  </li>
                                );
                              })}
                            </ul>
                          )}
                        </div>
                      ))}
                    </div>
                  )}

                  <form onSubmit={handleQuickAssert} className="nav-assert-form">
                    <label className="nav-assert-label">
                      Quick Assert Fact
                      <input
                        type="text"
                        aria-label="Quick assert fact for selected object"
                        value={quickFactExpr}
                        onChange={(e) => setQuickFactExpr(e.target.value)}
                        placeholder={`e.g. Rel(${navDetail.display}, ...)`}
                        className="compact-input"
                      />
                    </label>
                    <button
                      type="submit"
                      className="btn-ghost"
                      disabled={navActionBusy || !quickFactExpr.trim()}
                    >
                      + Assert
                    </button>
                  </form>
                </div>
              );
            })()
          ) : null}
        </aside>
      </div>
    </div>
  );
};

export default KnowledgeGraph;
