import { Handle, type Node, type NodeProps, Position } from "@xyflow/react";
import { kindLabel, type GraphNode } from "./model";

export type CardNode = Node<{ node: GraphNode; vertical: boolean }, "card">;

/** A node, or the frame around the contents of an open one. */
export function GraphNodeCard({ data, selected }: NodeProps<CardNode>) {
  const { node, vertical } = data;
  const classes = ["card", `card-${node.kind === "group" ? "group" : node.kind === "file" ? "file" : "symbol"}`];
  if (node.expanded) classes.push("card-open");
  if (selected) classes.push("card-selected");
  if (node.tone) classes.push(`tone-${node.tone}`);
  return (
    <div className={classes.join(" ")} title={node.id.replace(/^group:/, "")}>
      <Handle type="target" position={vertical ? Position.Top : Position.Left} isConnectable={false} />
      <div className="card-label">
        {node.children > 0 && <span aria-hidden="true">{node.expanded ? "▾ " : "▸ "}</span>}
        {node.label}
      </div>
      {!node.expanded && (
        <div className="card-detail">{node.note ?? (node.detail || kindLabel(node.kind))}</div>
      )}
      <Handle type="source" position={vertical ? Position.Bottom : Position.Right} isConnectable={false} />
    </div>
  );
}
