import React, { useCallback, useEffect, useRef, useState } from 'react';
import * as d3 from 'd3';
import {
  abrialApi,
  GraphMode,
  GraphNode,
  GraphPayload,
  NavObjectResponse,
} from '../api/client';

interface KnowledgeGraphProps {
  kbId: string;
  refreshKey?: number;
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
    default:
      return '#2563eb';
  }
}

const SVG_WIDTH = 780;
const SVG_HEIGHT = 540;

const KnowledgeGraph: React.FC<KnowledgeGraphProps> = ({ kbId, refreshKey = 0 }) => {
  const svgRef = useRef<SVGSVGElement | null>(null);
  const [mode, setMode] = useState<GraphMode>('data');
  const [includeNucleo, setIncludeNucleo] = useState(false);
  const [graphData, setGraphData] = useState<GraphPayload | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [selectedNode, setSelectedNode] = useState<GraphNode | null>(null);
  const [navDetail, setNavDetail] = useState<NavObjectResponse | null>(null);
  const [navLoading, setNavLoading] = useState(false);
  const [navError, setNavError] = useState<string | null>(null);

  const inspectObject = useCallback(
    async (objectId: number, fallbackNode?: GraphNode) => {
      if (!kbId) return;
      if (fallbackNode) {
        setSelectedNode(fallbackNode);
      }
      setNavLoading(true);
      setNavError(null);
      try {
        const nav = await abrialApi.navigateObject(kbId, objectId, includeNucleo);
        setNavDetail(nav);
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
      const payload = await abrialApi.getGraph(kbId, {
        mode,
        includeNucleo,
        limit: 300,
      });
      setGraphData(payload);
    } catch (err) {
      setGraphData(null);
      setError(err instanceof Error ? err.message : 'Failed to load graph');
    } finally {
      setIsLoading(false);
    }
  }, [kbId, mode, includeNucleo]);

  useEffect(() => {
    setSelectedNode(null);
    setNavDetail(null);
    setNavError(null);
    void fetchGraph();
  }, [fetchGraph, refreshKey]);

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
      .attr('stroke', '#94a3b8')
      .attr('stroke-width', 1.8)
      .attr('stroke-opacity', 0.85)
      .attr('marker-end', 'url(#abrial-arrow)');

    const edgeLabels = container
      .append('g')
      .attr('class', 'graph-edge-labels')
      .selectAll<SVGTextElement, SimLink>('text')
      .data(simLinks)
      .enter()
      .append('text')
      .text((d) => (d.aspect_name ? `${d.relation}.${d.aspect_name}` : d.relation))
      .attr('font-size', '10px')
      .attr('fill', '#475569')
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
      .attr('class', 'graph-node')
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
      const stroke = d.is_nucleo ? '#0f172a' : '#ffffff';
      const dash = d.is_nucleo ? '3,2' : null;

      if (d.kind === 'hyperedge') {
        g.append('polygon')
          .attr('points', '0,-16 16,0 0,16 -16,0')
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', 2);
      } else if (d.kind === 'class') {
        g.append('rect')
          .attr('x', -20)
          .attr('y', -14)
          .attr('width', 40)
          .attr('height', 28)
          .attr('rx', 6)
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', 2)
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
          .attr('stroke-width', 2);
      } else {
        g.append('circle')
          .attr('r', 18)
          .attr('fill', fill)
          .attr('stroke', stroke)
          .attr('stroke-width', 2)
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
  }, [graphData, inspectObject]);

  if (!kbId) {
    return <div className="empty-state">Select a workspace to visualize its semantic graph.</div>;
  }

  return (
    <div className="knowledge-graph card">
      <div className="section-toolbar">
        <div>
          <h2>n-ary Semantic Graph &amp; Aspect Navigator</h2>
          <p className="subtitle">
            Binary links render as direct edges; n-ary links (arity ≥ 3) render as explicit amber
            hyperedge hubs. Click any object node to navigate its non-empty aspects.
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
          <button type="button" className="btn-secondary" onClick={() => void fetchGraph()}>
            Reload
          </button>
        </div>
      </div>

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
              No nodes in <strong>{mode}</strong> mode. Try switching to <strong>Schema</strong> or{' '}
              <strong>Both</strong>, or enable <strong>Include Nucleo</strong>.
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
              Click any entity, class, or value node in the graph to inspect its non-empty Abrial
              aspects via <code>GET /nav/&#123;oid&#125;</code>.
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
          ) : navError ? (
            <div className="error inline-alert">{navError}</div>
          ) : navDetail ? (
            <div className="nav-detail">
              <div className="nav-detail-header">
                <div>
                  <strong>{navDetail.display}</strong>
                  <div className="muted">
                    OID #{navDetail.object_id} · Class <code>{navDetail.class_name}</code>
                  </div>
                </div>
                {navDetail.is_nucleo && <span className="tag nucleo-tag">Nucleo</span>}
              </div>

              {navDetail.aspects.length === 0 ? (
                <p className="muted">No non-empty aspects for this object under current filter.</p>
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
                        <span className="tag">
                          {grp.summary.aspect_type} ({grp.summary.count})
                        </span>
                      </div>
                      <ul className="nav-fact-list">
                        {grp.facts.map((fact) => (
                          <li key={fact.id}>
                            <span className="muted">#{fact.id}</span>{' '}
                            <code>{fact.relation}</code>(
                            {fact.args.map((arg, idx) => (
                              <React.Fragment key={`${fact.id}-${idx}`}>
                                {idx > 0 ? ', ' : ''}
                                <button
                                  type="button"
                                  className="link-chip"
                                  onClick={() =>
                                    void inspectObject(arg.object_id, {
                                      id: `obj:${arg.object_id}`,
                                      object_id: arg.object_id,
                                      kind: 'entity',
                                      label: arg.display,
                                      class_name: arg.class_name,
                                      categ: null,
                                      is_nucleo: false,
                                    })
                                  }
                                >
                                  {arg.display}
                                </button>
                              </React.Fragment>
                            ))}
                            )
                          </li>
                        ))}
                      </ul>
                    </div>
                  ))}
                </div>
              )}
            </div>
          ) : null}
        </aside>
      </div>
    </div>
  );
};

export default KnowledgeGraph;
