import type { ImpactResult, ViewNode } from "@codeatlas/shared-types";
import { useMemo } from "react";
import { useRequest } from "../engine/useRequest";
import { count } from "../format";
import { GraphCanvas } from "../graph/GraphCanvas";
import { describe, type GraphEdge, type GraphNode, isUncertain, kindLabel, verb } from "../graph/model";
import { usePreferences } from "../state/preferences";
import { focusOn, select, toggle, useWorkspace } from "../state/workspace";

export interface Mark {
  tone: "target" | "direct" | "indirect" | "uncertain";
  note: string;
}

/** Transfers impact results to the nodes that stand for them on screen. */
export function markImpact(result: ImpactResult, shown: ReadonlySet<string>): Map<string, Mark> {
  const marks = new Map<string, Mark>();
  const place = (id: string) => [id, ...(result.containers[id] ?? [])].find((n) => shown.has(n));
  for (const target of result.report.targets) {
    const id = place(target.id);
    if (id) marks.set(id, { tone: "target", note: "selected" });
  }
  // Nearest first, so the first mark on a container is the strongest.
  for (const item of result.report.affected) {
    const id = place(item.id);
    if (!id || marks.has(id)) continue;
    const reach = item.direct ? "direct dependent" : `indirect, ${item.distance} hops`;
    marks.set(
      id,
      item.confidence === "ambiguous"
        ? { tone: "uncertain", note: `${reach}, ambiguous` }
        : { tone: item.direct ? "direct" : "indirect", note: reach },
    );
  }
  return marks;
}

function toGraphNode(node: ViewNode): GraphNode {
  const { context } = describe(node.id);
  return {
    id: node.id,
    label: node.kind === "group" ? describe(node.id).name : node.label,
    detail:
      node.kind === "group"
        ? count(node.children, "file")
        : node.container === null && context
          ? context
          : kindLabel(node.kind),
    kind: node.kind,
    container: node.container,
    children: node.children,
    expanded: node.expanded,
  };
}

export function Explorer() {
  const { selected, expanded, focus, showImpact, filters, overview } = useWorkspace();
  const limit = usePreferences((s) => s.nodeLimit);
  const { data, error } = useRequest("graph", {
    expanded,
    focus: focus?.id ?? null,
    depth: focus?.depth ?? 1,
    languages: filters.languages,
    kinds: filters.kinds,
    weakest: filters.weakest,
    include_type_only: filters.includeTypeOnly,
    limit,
  });
  const marking = showImpact && selected !== null;
  const impact = useRequest(marking ? "impact" : null, {
    target: selected ?? "",
    options: { weakest: filters.weakest, include_type_only: filters.includeTypeOnly },
  });

  const { nodes, edges } = useMemo(() => {
    const nodes = (data?.nodes ?? []).map(toGraphNode);
    const edges: GraphEdge[] = (data?.edges ?? []).map((edge) => ({
      source: edge.source,
      target: edge.target,
      label: edge.kinds.map(verb).join(", ") + (edge.count > 1 ? ` (${edge.count})` : ""),
      uncertain: isUncertain(edge.resolution),
    }));
    if (!marking || !impact.data) return { nodes, edges };
    const marks = markImpact(impact.data, new Set(nodes.map((n) => n.id)));
    return {
      nodes: nodes.map((node): GraphNode => {
        const mark = marks.get(node.id);
        // Fading an open container would fade its contents as well.
        return mark ? { ...node, ...mark } : node.expanded ? node : { ...node, tone: "faded" };
      }),
      edges: edges.map((edge): GraphEdge =>
        marks.has(edge.source) && marks.has(edge.target) ? edge : { ...edge, tone: "faded" },
      ),
    };
  }, [data, marking, impact.data]);

  const groups = data?.nodes.filter((n) => n.kind === "group") ?? [];
  return (
    <div className="view">
      <div className="toolbar">
        {focus ? (
          <>
            <span>
              Around <code>{describe(focus.id).name}</code>
            </span>
            <label>
              Hops
              <input
                type="number"
                min={1}
                max={10}
                value={focus.depth}
                onChange={(e) => focusOn(focus.id, Math.min(10, Math.max(1, e.target.valueAsNumber || 1)))}
              />
            </label>
            <button type="button" onClick={() => useWorkspace.setState({ focus: null })}>
              Leave focus
            </button>
          </>
        ) : (
          <>
            <button
              type="button"
              onClick={() =>
                useWorkspace.setState({ expanded: [...new Set([...expanded, ...groups.map((g) => g.id)])] })
              }
            >
              Open directories
            </button>
            <button type="button" disabled={expanded.length === 0} onClick={() => useWorkspace.setState({ expanded: [] })}>
              Close all
            </button>
          </>
        )}
        <label className="check">
          <input
            type="checkbox"
            checked={showImpact}
            onChange={(e) => useWorkspace.setState({ showImpact: e.target.checked })}
          />
          Mark dependents of the selection
        </label>
        <span className="muted toolbar-end">
          {data && `${count(nodes.length, "node")}, ${count(edges.length, "relationship")}. `}
          Arrows point to dependencies. Dashed lines are inferred or ambiguous.
        </span>
      </div>
      {data && (data.not_expanded.length > 0 || data.hidden > 0) && (
        <p className="notice" role="status">
          {data.not_expanded.length > 0 &&
            `${data.not_expanded.map((id) => describe(id).name).join(", ")} stayed closed`}
          {data.hidden > 0 && `${count(data.hidden, "node")} left out`} because the graph is limited to {limit} nodes.
          Close something, use focus, or raise the limit in Settings.
        </p>
      )}
      {error && <p className="message">{error.message}</p>}
      {data && nodes.length === 0 && (
        <p className="message">
          {overview?.summary.source_files === 0
            ? "There are no supported source files to show."
            : focus
              ? "This component is no longer part of the analysis."
              : "Nothing matches the current filters."}
        </p>
      )}
      {nodes.length > 0 && (
        <GraphCanvas
          label="Architecture graph"
          nodes={nodes}
          edges={edges}
          selected={selected}
          onSelect={select}
          onActivate={(node) => {
            if (focus) focusOn(node.id, focus.depth);
            else if (node.children > 0) toggle(node.id);
          }}
        />
      )}
    </div>
  );
}
