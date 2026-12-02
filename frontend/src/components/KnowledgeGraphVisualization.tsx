import React, { useEffect, useRef, useState } from 'react';
import './KnowledgeGraphVisualization.css';

interface Node {
  id: string;
  label: string;
  type?: string;
}

interface Link {
  source: string;
  target: string;
  value: number;
  type?: string;
}

interface GraphData {
  nodes: Node[];
  links: Link[];
}

export const KnowledgeGraphVisualization = () => {
  const svgRef = useRef<SVGSVGElement>(null);
  const [graphData, setGraphData] = useState<GraphData | null>(null);
  const [loading, setLoading] = useState(true);
  const [selectedNode, setSelectedNode] = useState<string | null>(null);
  const [nodeInfo, setNodeInfo] = useState<any>(null);

  useEffect(() => {
    fetchGraphData();
  }, []);

  const fetchGraphData = async () => {
    try {
      const response = await fetch('/api/v2/graph');
      const data = await response.json();
      setGraphData(data);
      setLoading(false);
    } catch (error) {
      console.error('Graph fetch error:', error);
      setLoading(false);
    }
  };

  const handleNodeClick = async (nodeId: string) => {
    setSelectedNode(nodeId);

    try {
      const response = await fetch(`/api/v2/facts/${nodeId}`);
      const data = await response.json();
      setNodeInfo(data);
    } catch (error) {
      console.error('Node info error:', error);
    }
  };

  useEffect(() => {
    if (!svgRef.current || !graphData || graphData.nodes.length === 0) return;

    drawGraph();
  }, [graphData]);

  const drawGraph = () => {
    if (!graphData || !svgRef.current) return;

    const svg = svgRef.current;
    const width = svg.clientWidth;
    const height = svg.clientHeight;

    // Clear previous content
    while (svg.firstChild) {
      svg.removeChild(svg.firstChild);
    }

    // Create visualization using simple force-directed layout
    const nodes = graphData.nodes.map(n => ({ ...n, x: Math.random() * width, y: Math.random() * height }));
    const links = graphData.links;

    // Simple force simulation (without D3)
    const simulation = simpleForceSimulation(nodes, links, width, height);

    // Draw links
    const linkGroup = document.createElementNS('http://www.w3.org/2000/svg', 'g');
    linkGroup.setAttribute('class', 'links');

    links.forEach((link: any) => {
      const line = document.createElementNS('http://www.w3.org/2000/svg', 'line');
      const sourceNode = nodes.find(n => n.id === link.source);
      const targetNode = nodes.find(n => n.id === link.target);

      if (sourceNode && targetNode) {
        line.setAttribute('x1', String(sourceNode.x));
        line.setAttribute('y1', String(sourceNode.y));
        line.setAttribute('x2', String(targetNode.x));
        line.setAttribute('y2', String(targetNode.y));
        line.setAttribute('stroke', `rgba(74, 144, 226, ${link.value})`);
        line.setAttribute('stroke-width', String(1 + link.value * 2));
        line.setAttribute('class', 'link');
        linkGroup.appendChild(line);
      }
    });

    svg.appendChild(linkGroup);

    // Draw nodes
    const nodeGroup = document.createElementNS('http://www.w3.org/2000/svg', 'g');
    nodeGroup.setAttribute('class', 'nodes');

    nodes.forEach(node => {
      const g = document.createElementNS('http://www.w3.org/2000/svg', 'g');
      g.setAttribute('class', `node ${selectedNode === node.id ? 'selected' : ''}`);
      g.setAttribute('transform', `translate(${node.x},${node.y})`);

      const circle = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
      circle.setAttribute('r', '12');
      circle.setAttribute('fill', selectedNode === node.id ? '#FF6B6B' : '#4A90E2');
      circle.setAttribute('class', 'node-circle');
      circle.style.cursor = 'pointer';
      circle.onclick = () => handleNodeClick(node.id);

      const text = document.createElementNS('http://www.w3.org/2000/svg', 'text');
      text.setAttribute('dy', '4');
      text.setAttribute('text-anchor', 'middle');
      text.setAttribute('class', 'node-label');
      text.setAttribute('font-size', '10');
      text.setAttribute('fill', 'white');
      text.setAttribute('font-weight', 'bold');
      text.textContent = node.label.substring(0, 3);

      g.appendChild(circle);
      g.appendChild(text);
      nodeGroup.appendChild(g);
    });

    svg.appendChild(nodeGroup);

    // Add labels below nodes
    const labelGroup = document.createElementNS('http://www.w3.org/2000/svg', 'g');
    labelGroup.setAttribute('class', 'labels');

    nodes.forEach(node => {
      const text = document.createElementNS('http://www.w3.org/2000/svg', 'text');
      text.setAttribute('x', String(node.x));
      text.setAttribute('y', String(node.y + 25));
      text.setAttribute('text-anchor', 'middle');
      text.setAttribute('class', 'entity-label');
      text.setAttribute('font-size', '12');
      text.setAttribute('fill', '#333');
      text.textContent = node.label;
      labelGroup.appendChild(text);
    });

    svg.appendChild(labelGroup);
  };

  const simpleForceSimulation = (nodes: any[], links: any[], width: number, height: number) => {
    // Simple physics simulation (10 iterations)
    for (let i = 0; i < 10; i++) {
      nodes.forEach(node => {
        let fx = 0;
        let fy = 0;

        // Repulsion from other nodes
        nodes.forEach(other => {
          if (node.id !== other.id) {
            const dx = node.x - other.x;
            const dy = node.y - other.y;
            const dist = Math.sqrt(dx * dx + dy * dy) || 1;
            const force = 50 / (dist * dist);
            fx += (dx / dist) * force;
            fy += (dy / dist) * force;
          }
        });

        // Attraction to linked nodes
        links.forEach((link: any) => {
          if (link.source === node.id) {
            const other = nodes.find(n => n.id === link.target);
            if (other) {
              const dx = other.x - node.x;
              const dy = other.y - node.y;
              const dist = Math.sqrt(dx * dx + dy * dy) || 1;
              const force = (dist - 100) / 10;
              fx += (dx / dist) * force;
              fy += (dy / dist) * force;
            }
          } else if (link.target === node.id) {
            const other = nodes.find(n => n.id === link.source);
            if (other) {
              const dx = other.x - node.x;
              const dy = other.y - node.y;
              const dist = Math.sqrt(dx * dx + dy * dy) || 1;
              const force = (dist - 100) / 10;
              fx += (dx / dist) * force;
              fy += (dy / dist) * force;
            }
          }
        });

        // Center attraction
        const centerForce = 0.001;
        fx += (width / 2 - node.x) * centerForce;
        fy += (height / 2 - node.y) * centerForce;

        // Update position
        node.x += fx * 0.5;
        node.y += fy * 0.5;

        // Boundary
        node.x = Math.max(20, Math.min(width - 20, node.x));
        node.y = Math.max(20, Math.min(height - 20, node.y));
      });
    }

    return nodes;
  };

  return (
    <div className="knowledge-graph">
      <div className="graph-header">
        <h2>🔗 Knowledge Graph</h2>
        <p>Interactive visualization of entities and their relationships</p>
      </div>

      <div className="graph-container">
        {loading ? (
          <div className="graph-loading">
            <p>⏳ Loading knowledge graph...</p>
          </div>
        ) : graphData && graphData.nodes.length > 0 ? (
          <>
            <svg ref={svgRef} className="graph-svg" />
            <div className="graph-info">
              <p><strong>Nodes:</strong> {graphData.nodes.length}</p>
              <p><strong>Relationships:</strong> {graphData.links.length}</p>
              {selectedNode && (
                <div className="selected-node-info">
                  <p><strong>Selected:</strong> {selectedNode}</p>
                  {nodeInfo && nodeInfo.related && (
                    <div className="related-facts">
                      <p><strong>Related facts:</strong> {nodeInfo.related.length}</p>
                    </div>
                  )}
                </div>
              )}
            </div>
          </>
        ) : (
          <div className="graph-empty">
            <p>No data available for knowledge graph</p>
          </div>
        )}
      </div>

      <div className="graph-legend">
        <div className="legend-item">
          <div className="legend-color" style={{ backgroundColor: '#4A90E2' }} />
          <span>Entity Node</span>
        </div>
        <div className="legend-item">
          <div className="legend-color" style={{ backgroundColor: '#FF6B6B' }} />
          <span>Selected Node</span>
        </div>
        <div className="legend-item">
          <div className="legend-line" style={{ backgroundColor: '#4A90E2' }} />
          <span>Relationship</span>
        </div>
      </div>
    </div>
  );
};
