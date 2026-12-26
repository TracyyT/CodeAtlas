import ELK, { type ElkNode } from "elkjs/lib/elk-api.js";
import workerUrl from "elkjs/lib/elk-worker.min.js?url";
import type { Direction } from "../state/preferences";
import type { GraphEdge, GraphNode } from "./model";

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export const NODE_WIDTH = 184;
export const NODE_HEIGHT = 44;
const HEADER = 38;

let elk: InstanceType<typeof ELK> | undefined;

export interface Layout {
  /** Relative to the container of each node. */
  boxes: Map<string, Box>;
  vertical: boolean;
  width: number;
  height: number;
}

/**
 * Computes positions in a worker, so the window stays responsive. `AUTO`
 * keeps the direction in which the graph appears larger on the canvas.
 */
export async function layout(
  nodes: GraphNode[],
  edges: GraphEdge[],
  direction: Direction,
  canvas: { width: number; height: number },
): Promise<Layout> {
  if (direction !== "AUTO") return arrange(nodes, edges, direction);
  const [right, down] = await Promise.all([arrange(nodes, edges, "RIGHT"), arrange(nodes, edges, "DOWN")]);
  const scale = (l: Layout) => Math.min(canvas.width / l.width, canvas.height / l.height);
  // Labels read better from left to right, so the other way has to pay off.
  return scale(down) > scale(right) * 1.15 ? down : right;
}

async function arrange(nodes: GraphNode[], edges: GraphEdge[], direction: "RIGHT" | "DOWN"): Promise<Layout> {
  elk ??= new ELK({ workerUrl });
  const byId = new Map<string, ElkNode>();
  const root: ElkNode = {
    id: "\0root",
    children: [],
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": direction,
      "elk.hierarchyHandling": "INCLUDE_CHILDREN",
      "elk.aspectRatio": "1.6",
      "elk.spacing.nodeNode": "18",
      "elk.spacing.componentComponent": "36",
      "elk.layered.spacing.nodeNodeBetweenLayers": "56",
      "elk.layered.spacing.edgeNodeBetweenLayers": "18",
    },
  };
  for (const node of nodes) {
    byId.set(
      node.id,
      node.expanded
        ? {
            id: node.id,
            children: [],
            layoutOptions: {
              "elk.padding": `[top=${HEADER},left=14,bottom=14,right=14]`,
            },
          }
        : { id: node.id, width: NODE_WIDTH, height: NODE_HEIGHT },
    );
  }
  for (const node of nodes) {
    const container = node.container === null ? root : byId.get(node.container);
    container?.children?.push(byId.get(node.id)!);
  }
  root.edges = edges.map((edge, i) => ({ id: `e${i}`, sources: [edge.source], targets: [edge.target] }));

  const result = await elk.layout(root);
  const boxes = new Map<string, Box>();
  const collect = (node: ElkNode) => {
    for (const child of node.children ?? []) {
      boxes.set(child.id, {
        x: child.x ?? 0,
        y: child.y ?? 0,
        width: child.width ?? NODE_WIDTH,
        height: child.height ?? NODE_HEIGHT,
      });
      collect(child);
    }
  };
  collect(result);
  return { boxes, vertical: direction === "DOWN", width: result.width || 1, height: result.height || 1 };
}
