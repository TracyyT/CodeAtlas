import type { GraphEdge, GraphNode } from "../src/graph/model";

interface Props {
  nodes: GraphNode[];
  edges: GraphEdge[];
  label: string;
  onSelect: (id: string) => void;
  onActivate?: (node: GraphNode) => void;
}

/** Lists the nodes that the canvas would draw. */
export function GraphCanvas({ nodes, edges, label, onSelect, onActivate }: Props) {
  return (
    <ul aria-label={label} data-edges={edges.length}>
      {nodes.map((node) => (
        <li key={node.id} data-tone={node.tone}>
          <button type="button" onClick={() => onSelect(node.id)} onDoubleClick={() => onActivate?.(node)}>
            {node.label}
          </button>
          {node.note}
        </li>
      ))}
    </ul>
  );
}
