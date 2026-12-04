import { DerivationNode, QueryResult } from '../api/client';

export interface GraphHighlight {
  label: string;
  factIds: number[];
  objectIds: number[];
}

function collectNodeIds(
  node: DerivationNode | null | undefined,
  facts: Set<number>,
  objects: Set<number>,
): void {
  if (!node) return;
  if (typeof node.fact_id === 'number') {
    facts.add(node.fact_id);
  }
  if (Array.isArray(node.object_ids)) {
    for (const oid of node.object_ids) {
      objects.add(oid);
    }
  }
  for (const child of node.children) {
    collectNodeIds(child, facts, objects);
  }
}

export function extractHighlightFromDerivation(
  label: string,
  node: DerivationNode | null,
): GraphHighlight {
  const facts = new Set<number>();
  const objects = new Set<number>();
  collectNodeIds(node, facts, objects);
  return {
    label,
    factIds: Array.from(facts),
    objectIds: Array.from(objects),
  };
}

export function extractHighlightFromResult(
  expr: string,
  result: QueryResult,
): GraphHighlight {
  const facts = new Set<number>();
  const objects = new Set<number>();
  for (const row of result.rows) {
    collectNodeIds(row.trace, facts, objects);
  }
  return {
    label: expr,
    factIds: Array.from(facts),
    objectIds: Array.from(objects),
  };
}
