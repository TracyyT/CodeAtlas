import type { Edge, Inspection } from "@codeatlas/shared-types";
import { useState } from "react";
import { engine } from "../engine/engine";
import { useRequest } from "../engine/useRequest";
import { words } from "../format";
import { describe, isUncertain, kindLabel, verb } from "../graph/model";
import { analyzeImpact, attempt, focusOn, reveal, toggle, useWorkspace, viewSource } from "../state/workspace";

export function Inspector({ width }: { width: number }) {
  const selected = useWorkspace((s) => s.selected);
  const { data, error } = useRequest(selected ? "inspect" : null, { id: selected ?? "" });
  return (
    <aside className="inspector" style={{ width }} aria-label="Inspector">
      {!selected && (
        <p className="message">
          Select a node to see its signature, metrics, and relationships. Double-click a directory or file to open it.
        </p>
      )}
      {error && <p className="message">{error.message}</p>}
      {selected && data && <Details key={data.node.id} inspection={data} />}
    </aside>
  );
}

function Details({ inspection }: { inspection: Inspection }) {
  const { node, members, incoming, outgoing, unresolved, file_metrics: file } = inspection;
  const { view, expanded } = useWorkspace();
  const { location, metrics } = node;
  const host = engine();
  const facts: [string, string | number][] = [];
  if (metrics) {
    facts.push(
      ["Cyclomatic complexity", metrics.cyclomatic],
      ["Lines", metrics.lines],
      ["Nesting depth", metrics.max_nesting],
      ["Parameters", metrics.parameters],
    );
  }
  if (file) {
    facts.push(
      ["Dependents", file.fan_in],
      ["Dependencies", file.fan_out],
      ["Dependency depth", file.depth],
      ["Instability", file.instability.toFixed(2)],
      ["Lines", file.lines],
    );
  }
  return (
    <>
      <h2>{node.kind === "group" ? describe(node.id).name : node.label}</h2>
      <p className="muted">
        {[kindLabel(node.kind), node.visibility, node.exported && "exported"].filter(Boolean).join(", ")}
      </p>
      {location && (
        <button
          type="button"
          className="link-button"
          onClick={() =>
            viewSource({ file: location.file, startLine: location.range.start.line, endLine: location.range.end.line })
          }
        >
          {location.file}:{location.range.start.line}
          {location.range.end.line !== location.range.start.line && `–${location.range.end.line}`}
        </button>
      )}
      {node.signature && <pre className="signature">{node.signature}</pre>}
      {node.doc && <p className="doc">{node.doc}</p>}
      <div className="actions">
        {view === "explorer" && members.length > 0 && (
          <button type="button" onClick={() => toggle(node.id)}>
            {expanded.includes(node.id) ? "Close" : "Open"}
          </button>
        )}
        {view !== "explorer" && (
          <button type="button" onClick={() => void reveal(node.id)}>
            Show in graph
          </button>
        )}
        <button type="button" onClick={() => focusOn(node.id)}>
          Focus
        </button>
        <button type="button" onClick={() => analyzeImpact(node.id)}>
          Analyze impact
        </button>
        {location && host.openInEditor && (
          <button type="button" onClick={() => attempt(host.openInEditor?.(location.file, location.range.start.line))}>
            Open in VS Code
          </button>
        )}
        {location && host.reveal && (
          <button type="button" onClick={() => attempt(host.reveal?.(location.file))}>
            Show in folder
          </button>
        )}
      </div>
      {facts.length > 0 && (
        <dl className="facts">
          {facts.map(([name, value]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      )}
      <Relationships title="Used by" edges={incoming} end="source" />
      <Relationships title="Depends on" edges={outgoing} end="target" />
      {members.length > 0 && (
        <Section title="Contains" total={members.length}>
          {(limit) =>
            members.slice(0, limit).map((member) => (
              <li key={member.id}>
                <button type="button" onClick={() => void reveal(member.id)}>
                  <code>{describe(member.id).name}</code>
                  <small>{kindLabel(member.kind)}</small>
                </button>
              </li>
            ))
          }
        </Section>
      )}
      {unresolved.length > 0 && (
        <Section title="Not linked" total={unresolved.length}>
          {(limit) =>
            unresolved.slice(0, limit).map((item, i) => (
              <li key={i}>
                <button
                  type="button"
                  onClick={() =>
                    viewSource({
                      file: item.location.file,
                      startLine: item.location.range.start.line,
                      endLine: item.location.range.end.line,
                    })
                  }
                >
                  <code>{item.name}</code>
                  <small>
                    {words(item.reason).toLowerCase()}
                    {item.detail && `: ${item.detail}`}
                  </small>
                </button>
              </li>
            ))
          }
        </Section>
      )}
    </>
  );
}

function Relationships({ title, edges, end }: { title: string; edges: Edge[]; end: "source" | "target" }) {
  return (
    <Section title={title} total={edges.length}>
      {(limit) =>
        edges.slice(0, limit).map((edge) => {
          const { name, context } = describe(edge[end]);
          return (
            <li key={`${edge.source} ${edge.target} ${edge.kind}`}>
              <button type="button" onClick={() => void reveal(edge[end])}>
                <span>
                  <span className="muted">{verb(edge.kind)}</span> <code>{name}</code>
                </span>
                <small>
                  {context}
                  {isUncertain(edge.resolution) && (
                    <span className="uncertain">
                      {" "}
                      {edge.resolution}
                      {edge.explanation && `: ${edge.explanation}`}
                    </span>
                  )}
                </small>
              </button>
            </li>
          );
        })
      }
    </Section>
  );
}

const PAGE = 40;

function Section({
  title,
  total,
  children,
}: {
  title: string;
  total: number;
  children: (limit: number) => React.ReactNode;
}) {
  const [limit, setLimit] = useState(PAGE);
  return (
    <section>
      <h3>
        {title} <span className="muted">{total}</span>
      </h3>
      {total > 0 && <ul className="rows">{children(limit)}</ul>}
      {total > limit && (
        <button type="button" onClick={() => setLimit(limit + PAGE * 5)}>
          Show more
        </button>
      )}
    </section>
  );
}
