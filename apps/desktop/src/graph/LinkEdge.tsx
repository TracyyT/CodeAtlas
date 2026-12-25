import { BaseEdge, type Edge, type EdgeProps, getBezierPath, Position } from "@xyflow/react";

export interface Ends {
  sourceX: number;
  sourceY: number;
  targetX: number;
  targetY: number;
}

export type Link = Edge<{ ends: Ends; vertical: boolean }, "link">;

/**
 * Connects the boxes that the layout computed. Measured handle positions are
 * not used because they lag behind while the graph changes.
 */
export function LinkEdge({ id, data, label, markerEnd }: EdgeProps<Link>) {
  if (!data) return null;
  const [path, labelX, labelY] = getBezierPath({
    ...data.ends,
    sourcePosition: data.vertical ? Position.Bottom : Position.Right,
    targetPosition: data.vertical ? Position.Top : Position.Left,
  });
  return (
    <BaseEdge id={id} path={path} label={label} labelX={labelX} labelY={labelY} {...(markerEnd ? { markerEnd } : {})} />
  );
}
