import {
  Background,
  getViewportForBounds,
  MarkerType,
  MiniMap,
  Panel,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { type KeyboardEvent, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { usePreferences } from "../state/preferences";
import { type CardNode, GraphNodeCard } from "./GraphNodeCard";
import { type Layout, layout } from "./layout";
import { type Ends, type Link, LinkEdge } from "./LinkEdge";
import { edgeId, type GraphEdge, type GraphNode, kindLabel } from "./model";

const nodeTypes = { card: GraphNodeCard };
const edgeTypes = { link: LinkEdge };
const ZOOM = { min: 0.05, fit: 1.1, max: 2.5 };

interface Props {
  nodes: GraphNode[];
  edges: GraphEdge[];
  selected: string | null;
  onSelect: (id: string | null) => void;
  /** Called for a double click, or Enter on the selected node. */
  onActivate?: (node: GraphNode) => void;
  label: string;
}

export function GraphCanvas(props: Props) {
  return (
    <ReactFlowProvider>
      <Canvas {...props} />
    </ReactFlowProvider>
  );
}

interface Arrangement {
  structure: string;
  layout: Layout;
  nodes: GraphNode[];
  edges: GraphEdge[];
}

/** Lays out again only when the structure changes, not for a new color. */
function useArrangement(nodes: GraphNode[], edges: GraphEdge[], canvas: RefObject<HTMLDivElement | null>) {
  const direction = usePreferences((s) => s.direction);
  const structure = useMemo(
    () => JSON.stringify([direction, nodes.map((n) => [n.id, n.container, n.expanded]), edges.map(edgeId)]),
    [direction, nodes, edges],
  );
  const latest = useRef({ nodes, edges, direction });
  useEffect(() => {
    latest.current = { nodes, edges, direction };
  });
  const [arranged, setArranged] = useState<Arrangement | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    const input = latest.current;
    const { width, height } = canvas.current?.getBoundingClientRect() ?? { width: 0, height: 0 };
    layout(input.nodes, input.edges, input.direction, { width, height }).then(
      (result) => {
        if (!current) return;
        setError(null);
        setArranged({ structure, layout: result, nodes: input.nodes, edges: input.edges });
      },
      (reason: unknown) => {
        if (current) setError(String(reason));
      },
    );
    return () => {
      current = false;
    };
  }, [structure, canvas]);
  const settled = arranged?.structure === structure;
  return {
    layout: arranged?.layout,
    // Until the new positions arrive, the previous picture stays.
    nodes: settled ? nodes : (arranged?.nodes ?? []),
    edges: settled ? edges : (arranged?.edges ?? []),
    pending: !settled && !error,
    error,
  };
}

/** Finds where an edge leaves and enters, in the coordinates of the graph. */
function anchors(nodes: GraphNode[], layout: Layout | undefined) {
  const containers = new Map(nodes.map((n) => [n.id, n.container]));
  const absolute = (id: string) => {
    const box = layout?.boxes.get(id);
    if (!box) return undefined;
    let { x, y } = box;
    for (let outer = containers.get(id); outer; outer = containers.get(outer)) {
      const frame = layout?.boxes.get(outer);
      x += frame?.x ?? 0;
      y += frame?.y ?? 0;
    }
    return { ...box, x, y };
  };
  return (edge: GraphEdge): Ends | undefined => {
    const [a, b] = [absolute(edge.source), absolute(edge.target)];
    if (!a || !b) return undefined;
    return layout?.vertical
      ? { sourceX: a.x + a.width / 2, sourceY: a.y + a.height, targetX: b.x + b.width / 2, targetY: b.y }
      : { sourceX: a.x + a.width, sourceY: a.y + a.height / 2, targetX: b.x, targetY: b.y + b.height / 2 };
  };
}

function Canvas({ nodes, edges, selected, onSelect, onActivate, label }: Props) {
  const flow = useReactFlow();
  const minimap = usePreferences((s) => s.minimap);
  const container = useRef<HTMLDivElement>(null);
  /** Whether the user has panned or zoomed since the last fit. */
  const moved = useRef(false);
  const arranged = useArrangement(nodes, edges, container);
  const { layout } = arranged;
  const vertical = layout?.vertical ?? false;

  const cards = useMemo<CardNode[]>(
    () =>
      arranged.nodes.flatMap((node) => {
        const box = layout?.boxes.get(node.id);
        if (!box) return [];
        return {
          id: node.id,
          type: "card",
          position: { x: box.x, y: box.y },
          width: box.width,
          height: box.height,
          selected: node.id === selected,
          data: { node, vertical },
          ariaLabel: [kindLabel(node.kind), node.label, node.note ?? node.detail].filter(Boolean).join(", "),
          ...(node.container === null ? {} : { parentId: node.container }),
        };
      }),
    [arranged.nodes, layout, selected, vertical],
  );
  const lines = useMemo<Link[]>(
    () => {
      const anchor = anchors(arranged.nodes, layout);
      return arranged.edges.flatMap((edge) => {
        const ends = anchor(edge);
        if (!ends) return [];
        const active = selected !== null && (edge.source === selected || edge.target === selected);
        const classes = ["link"];
        if (edge.uncertain) classes.push("link-uncertain");
        if (active) classes.push("link-active");
        if (edge.tone) classes.push(`link-${edge.tone}`);
        return {
          id: edgeId(edge),
          type: "link",
          data: { ends, vertical },
          source: edge.source,
          target: edge.target,
          className: classes.join(" "),
          focusable: false,
          // Labels on every line would hide the graph.
          ...(active || edge.tone === "added" || edge.tone === "removed" ? { label: edge.label } : {}),
          zIndex: active ? 2 : 1,
          markerEnd: { type: MarkerType.ArrowClosed, width: 16, height: 16, color: "context-stroke" },
        };
      });
    },
    [arranged.nodes, arranged.edges, layout, selected, vertical],
  );

  const fit = useCallback(() => {
    const size = container.current?.getBoundingClientRect();
    if (!size?.width || !layout) return;
    const bounds = { x: 0, y: 0, width: layout.width, height: layout.height };
    moved.current = false;
    void flow.setViewport(getViewportForBounds(bounds, size.width, size.height, ZOOM.min, ZOOM.fit, "5%"));
  }, [flow, layout]);
  useEffect(fit, [fit]);
  useEffect(() => {
    // Follow the size of the canvas until the user takes over.
    const observer = new ResizeObserver(() => {
      if (!moved.current) fit();
    });
    if (container.current) observer.observe(container.current);
    return () => observer.disconnect();
  }, [fit]);

  const byId = useMemo(() => new Map(nodes.map((n) => [n.id, n])), [nodes]);
  const onKeyDown = (event: KeyboardEvent) => {
    const id = (event.target as Element).closest<HTMLElement>(".react-flow__node")?.dataset["id"];
    const node = id === undefined ? undefined : byId.get(id);
    if (node && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      event.stopPropagation();
      if (selected === node.id) onActivate?.(node);
      else onSelect(node.id);
    } else if (event.key === "f") {
      fit();
    } else if (event.key === "+" || event.key === "=") {
      void flow.zoomIn();
    } else if (event.key === "-") {
      void flow.zoomOut();
    }
  };

  return (
    <div ref={container} className="canvas" role="region" aria-label={label} aria-busy={arranged.pending} onKeyDownCapture={onKeyDown}>
      <ReactFlow
        nodes={cards}
        edges={lines}
        nodeTypes={nodeTypes}
        edgeTypes={edgeTypes}
        minZoom={ZOOM.min}
        maxZoom={ZOOM.max}
        onMoveStart={(event) => {
          if (event) moved.current = true;
        }}
        nodesDraggable={false}
        nodesConnectable={false}
        edgesFocusable={false}
        zoomOnDoubleClick={false}
        deleteKeyCode={null}
        selectionKeyCode={null}
        onlyRenderVisibleElements={cards.length > 150}
        onNodeClick={(_, node) => onSelect(node.id)}
        onNodeDoubleClick={(_, node) => onActivate?.(node.data.node)}
        onPaneClick={() => onSelect(null)}
      >
        <Background gap={24} size={1} />
        {minimap && cards.length > 12 && <MiniMap pannable zoomable ariaLabel="Overview of the graph" />}
        <Panel position="bottom-left" className="canvas-controls">
          <button type="button" onClick={() => void flow.zoomIn()} aria-label="Zoom in">
            +
          </button>
          <button type="button" onClick={() => void flow.zoomOut()} aria-label="Zoom out">
            −
          </button>
          <button type="button" onClick={fit}>
            Fit
          </button>
        </Panel>
      </ReactFlow>
      {arranged.error && <p className="canvas-message">The graph could not be arranged: {arranged.error}</p>}
    </div>
  );
}
