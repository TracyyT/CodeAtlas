import type { Affected, ImpactResult, Resolution } from "@codeatlas/shared-types";
import { useMemo, useState } from "react";
import { useRequest } from "../engine/useRequest";
import { count } from "../format";
import { GraphCanvas } from "../graph/GraphCanvas";
import { describe, type GraphEdge, type GraphNode, isUncertain, verb } from "../graph/model";
import { usePreferences } from "../state/preferences";
import { analyzeImpact, select, useWorkspace } from "../state/workspace";
import { markImpact } from "./Explorer";

/** Draws the shortest paths, nearest components first. */
export function impactGraph(result: ImpactResult, limit: number) {
  const { report } = result;
  const affected = report.affected.slice(0, Math.max(0, limit - report.targets.length));
  const nodes: GraphNode[] = [...report.targets, ...affected].map((item) => ({
    id: item.id,
    label: item.kind === "file" ? describe(item.id).name : item.label,
    detail: "",
    kind: item.kind,
    container: null,
    children: 0,
    expanded: false,
  }));
  const shown = new Set(nodes.map((n) => n.id));
  const edges: GraphEdge[] = [];
  for (const { via } of affected) {
    // At file level, or through a member, the path may end at a node that
    // stands inside the target.
    const target = [via.target, ...(result.containers[via.target] ?? [])].find((id) => shown.has(id));
    const end = target ?? report.targets.find((t) => via.target.startsWith(t.id) || t.id.startsWith(via.target))?.id;
    if (end && end !== via.source && shown.has(via.source)) {
      edges.push({ source: via.source, target: end, label: verb(via.kind), uncertain: isUncertain(via.resolution) });
    }
  }
  const marks = markImpact(result, shown);
  return { nodes: nodes.map((n): GraphNode => ({ ...n, ...marks.get(n.id) })), edges, omitted: report.affected.length - affected.length };
}

export function Impact() {
  const { impactTarget, selected } = useWorkspace();
  const defaultDepth = usePreferences((s) => s.impactDepth);
  const limit = usePreferences((s) => s.nodeLimit);
  const [depth, setDepth] = useState(defaultDepth);
  const [weakest, setWeakest] = useState<Resolution>("ambiguous");
  const [runtimeOnly, setRuntimeOnly] = useState(false);
  const [draft, setDraft] = useState<string | null>(null);
  const { data, error, loading } = useRequest(impactTarget ? "impact" : null, {
    target: impactTarget ?? "",
    options: { max_depth: depth || null, weakest, include_type_only: !runtimeOnly },
  });
  const graph = useMemo(() => (data ? impactGraph(data, limit) : null), [data, limit]);
  const text = draft ?? impactTarget ?? "";
  return (
    <div className="view">
      <form
        className="toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          if (text.trim()) analyzeImpact(text.trim());
          setDraft(null);
        }}
      >
        <label className="grow">
          Changed component
          <input
            value={text}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="File path or symbol name"
            spellCheck={false}
          />
        </label>
        <button type="submit" className="primary" disabled={!text.trim()}>
          Analyze
        </button>
        <label>
          Hops
          <select value={depth} onChange={(e) => setDepth(Number(e.target.value))}>
            <option value={0}>Any</option>
            {[1, 2, 3, 4, 5].map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <label>
          Certainty
          <select value={weakest} onChange={(e) => setWeakest(e.target.value as Resolution)}>
            <option value="resolved">Resolved only</option>
            <option value="inferred">Resolved and inferred</option>
            <option value="ambiguous">Include ambiguous</option>
          </select>
        </label>
        <label className="check">
          <input type="checkbox" checked={runtimeOnly} onChange={(e) => setRuntimeOnly(e.target.checked)} />
          Runtime only
        </label>
      </form>
      {error && (
        <p className="message" role="alert">
          <span className="preserve">{error.message}</span>
        </p>
      )}
      {!impactTarget && (
        <p className="message">
          Name a file or symbol, or choose “Analyze impact” for a node in the graph, to see what depends on it.
        </p>
      )}
      {data && graph && (
        <div className="split" aria-busy={loading}>
          <GraphCanvas
            label="Impact graph"
            nodes={graph.nodes}
            edges={graph.edges}
            selected={selected}
            onSelect={select}
            onActivate={(node) => analyzeImpact(node.id)}
          />
          <div className="results">
            <h2>
              {count(data.report.direct_count, "direct dependent")}, {data.report.indirect_count} indirect
            </h2>
            <p className="muted">
              These components may be affected. They depend on the target in the source code, which does not mean that a
              change breaks them.
              {graph.omitted > 0 && ` The graph shows the nearest ${graph.nodes.length}.`}
            </p>
            <AffectedList affected={data.report.affected} />
          </div>
        </div>
      )}
    </div>
  );
}

const PAGE = 200;

/** Grouped by directory; each entry explains why it is listed. */
export function AffectedList({ affected }: { affected: Affected[] }) {
  const [limit, setLimit] = useState(PAGE);
  const selected = useWorkspace((s) => s.selected);
  const groups = useMemo(() => {
    const groups = new Map<string, Affected[]>();
    for (const item of affected.slice(0, limit)) {
      const group = groups.get(item.group);
      if (group) group.push(item);
      else groups.set(item.group, [item]);
    }
    return [...groups];
  }, [affected, limit]);
  if (affected.length === 0) return <p className="message">No dependents were found.</p>;
  return (
    <>
      {groups.map(([name, items]) => (
        <section key={name}>
          <h3>{name}</h3>
          <ul className="rows">
            {items.map((item) => (
              <li key={item.id}>
                <button type="button" aria-current={selected === item.id ? "true" : undefined} onClick={() => select(item.id)}>
                  <span>
                    <code>{item.label}</code>{" "}
                    <span className={`tag tone-${item.confidence === "ambiguous" ? "uncertain" : item.direct ? "direct" : "indirect"}`}>
                      {item.direct ? "direct" : `${item.distance} hops`}
                    </span>
                    {isUncertain(item.confidence) && <span className="uncertain"> {item.confidence}</span>}
                  </span>
                  <small>{item.explanation.replaceAll("`", "")}</small>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {affected.length > limit && (
        <button type="button" onClick={() => setLimit(limit + PAGE)}>
          Show more
        </button>
      )}
    </>
  );
}
