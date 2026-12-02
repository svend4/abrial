import React, { useEffect, useRef } from 'react';
import * as d3 from 'd3';

interface Node extends d3.SimulationNodeDatum {
  id: string;
  label: string;
  type: string;
}

interface Link extends d3.SimulationLinkDatum<Node> {
  source: Node;
  target: Node;
  type: string;
}

interface KnowledgeGraphProps {
  kbId: string;
}

const KnowledgeGraph: React.FC<KnowledgeGraphProps> = ({ kbId }) => {
  const svgRef = useRef<SVGSVGElement>(null);

  useEffect(() => {
    if (!svgRef.current) return;

    // Sample data for visualization
    const nodes: Node[] = [
      { id: '1', label: 'AI', type: 'concept' },
      { id: '2', label: 'Explainability', type: 'concept' },
      { id: '3', label: 'Transparency', type: 'concept' },
      { id: '4', label: 'Knowledge', type: 'concept' },
      { id: '5', label: 'Semantic', type: 'concept' },
    ];

    const links: Link[] = [
      { source: nodes[0], target: nodes[1], type: 'requires' },
      { source: nodes[1], target: nodes[2], type: 'related_to' },
      { source: nodes[2], target: nodes[3], type: 'enables' },
      { source: nodes[3], target: nodes[4], type: 'is_a' },
      { source: nodes[0], target: nodes[4], type: 'related_to' },
    ];

    const svg = d3.select(svgRef.current);
    const width = 800;
    const height = 600;

    // Clear previous content
    svg.selectAll("*").remove();

    // Create simulation
    const simulation = d3.forceSimulation<Node>(nodes)
      .force('link', d3.forceLink(links).id(d => d.id).distance(100))
      .force('charge', d3.forceManyBody().strength(-300))
      .force('center', d3.forceCenter(width / 2, height / 2));

    // Create links
    const link = svg
      .selectAll('line')
      .data(links)
      .enter()
      .append('line')
      .attr('stroke', '#999')
      .attr('stroke-width', 2)
      .attr('stroke-opacity', 0.6);

    // Create nodes
    const node = svg
      .selectAll('circle')
      .data(nodes)
      .enter()
      .append('g')
      .call(d3.drag<any, Node>()
        .on('start', dragStarted)
        .on('drag', dragged)
        .on('end', dragEnded));

    node.append('circle')
      .attr('r', 20)
      .attr('fill', '#4A90E2')
      .attr('opacity', 0.8);

    node.append('text')
      .text(d => d.label)
      .attr('text-anchor', 'middle')
      .attr('dy', '0.3em')
      .attr('fill', 'white')
      .attr('font-size', '12px')
      .attr('font-weight', 'bold');

    // Update positions on each tick
    simulation.on('tick', () => {
      link
        .attr('x1', d => (d.source as Node).x || 0)
        .attr('y1', d => (d.source as Node).y || 0)
        .attr('x2', d => (d.target as Node).x || 0)
        .attr('y2', d => (d.target as Node).y || 0);

      node.attr('transform', d => `translate(${d.x},${d.y})`);
    });

    function dragStarted(event: d3.D3DragEvent<any, Node, any>) {
      if (!event.active) simulation.alphaTarget(0.3).restart();
      event.subject.fx = event.subject.x;
      event.subject.fy = event.subject.y;
    }

    function dragged(event: d3.D3DragEvent<any, Node, any>) {
      event.subject.fx = event.x;
      event.subject.fy = event.y;
    }

    function dragEnded(event: d3.D3DragEvent<any, Node, any>) {
      if (!event.active) simulation.alphaTarget(0);
      event.subject.fx = null;
      event.subject.fy = null;
    }
  }, [kbId]);

  return (
    <div className="knowledge-graph">
      <h2>Knowledge Graph</h2>
      <svg
        ref={svgRef}
        width={800}
        height={600}
        style={{ border: '1px solid #ccc', borderRadius: '8px' }}
      />
      <p className="hint">Drag nodes to reposition | Click to select</p>
    </div>
  );
};

export default KnowledgeGraph;
