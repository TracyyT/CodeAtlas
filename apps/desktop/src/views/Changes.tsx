import type { DiffReport, RevisionParam } from "@codeatlas/shared-types";
import { useMemo, useState } from "react";
import { useRequest } from "../engine/useRequest";
import { count, words } from "../format";
import { GraphCanvas } from "../graph/GraphCanvas";
import { describe, type GraphEdge, type GraphNode, kindLabel, type Tone, verb } from "../graph/model";
import { select, useWorkspace, viewSource } from "../state/workspace";
import { AffectedList } from "./Impact";

type Side = "both" | "before" | "after";

const FILE_TONE = { added: "added", deleted: "removed", modified: "modified", renamed: "modified" } as const;

/** Changed files, and the files at the other end of changed dependencies. */
export function changeGraph(report: DiffReport, side: Side): { nodes: GraphNode[]; edges: GraphEdge[] } {
  const hidden = side === "before" ? "added" : side === "after" ? "removed" : null;
  const nodes = new Map<string, GraphNode>();
  const add = (id: string, tone?: Tone, note?: string) => {
    if (nodes.has(id)) return;
    const { name, context } = describe(id);
    nodes.set(id, {
      id,
      label: name,
      detail: context,
      kind: "file",
      container: null,
      children: 0,
      expanded: false,
      ...(tone ? { tone } : {}),
      ...(note ? { note } : {}),
    });
  };
  const changed = new Map(report.files.map((f) => [f.path, FILE_TONE[f.status]]));
  for (const file of report.files) {
    const tone = FILE_TONE[file.status];
    if (tone !== hidden) add(file.path, tone, file.status);
  }
  const edges: GraphEdge[] = [];
  const known = new Set<string>();
  for (const edge of report.dependencies) {
    if (edge.change === hidden || [edge.source, edge.target].some((id) => changed.get(id) === hidden && hidden)) continue;
    add(edge.source);
    add(edge.target);
    const key = `${edge.source}\n${edge.target}`;
    if (known.has(key)) continue;
    known.add(key);
    edges.push({
      source: edge.source,
      target: edge.target,
      label: `${edge.change}: ${verb(edge.kind)}`,
      uncertain: false,
      ...(edge.change === "modified" ? {} : { tone: edge.change }),
    });
  }
  return { nodes: [...nodes.values()], edges };
}

const REVISIONS: Record<"working_tree" | "staged", string> = {
  working_tree: "Working tree",
  staged: "Staged changes",
};

export function Changes() {
  const overview = useWorkspace((s) => s.overview);
  const hasGit = overview?.has_git ?? false;
  const branches = useRequest(hasGit ? "branches" : null, null);
  const [base, setBase] = useState("HEAD");
  const [headKind, setHeadKind] = useState<RevisionParam["kind"]>("working_tree");
  const [headName, setHeadName] = useState("HEAD");
  const [compared, setCompared] = useState<{ base: RevisionParam; head: RevisionParam } | null>(null);
  const { data, error, loading } = useRequest(compared ? "diff" : null, compared ?? { base: { kind: "staged" }, head: { kind: "staged" } });

  if (!hasGit) {
    return (
      <div className="view">
        <p className="message">
          {overview?.name} is not in a Git repository, or Git is not installed. Comparisons need both.
        </p>
      </div>
    );
  }
  const compare = () => {
    const head: RevisionParam = headKind === "commit" ? { kind: "commit", name: headName.trim() } : { kind: headKind };
    setCompared({ base: { kind: "commit", name: base.trim() }, head });
  };
  return (
    <div className="view">
      <form
        className="toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          compare();
        }}
      >
        <datalist id="revisions">
          {branches.data?.names.map((name) => (
            <option key={name} value={name} />
          ))}
        </datalist>
        <label>
          Compare
          <input list="revisions" value={base} onChange={(e) => setBase(e.target.value)} spellCheck={false} />
        </label>
        <label>
          with
          <select value={headKind} onChange={(e) => setHeadKind(e.target.value as RevisionParam["kind"])}>
            <option value="working_tree">{REVISIONS.working_tree}</option>
            <option value="staged">{REVISIONS.staged}</option>
            <option value="commit">Revision…</option>
          </select>
        </label>
        {headKind === "commit" && (
          <input
            aria-label="Newer revision"
            list="revisions"
            value={headName}
            onChange={(e) => setHeadName(e.target.value)}
            spellCheck={false}
          />
        )}
        <button type="submit" className="primary" disabled={!base.trim() || (headKind === "commit" && !headName.trim())}>
          Compare
        </button>
        {loading && <span role="status">Comparing…</span>}
      </form>
      {error && (
        <p className="message" role="alert">
          {error.message}
        </p>
      )}
      {!compared && <p className="message">Choose two states of the repository to see what changed between them.</p>}
      {data && <Comparison report={data} />}
    </div>
  );
}

function Comparison({ report }: { report: DiffReport }) {
  const [side, setSide] = useState<Side>("both");
  const selected = useWorkspace((s) => s.selected);
  const graph = useMemo(() => changeGraph(report, side), [report, side]);
  if (report.files.length === 0 && report.dependencies.length === 0) {
    return (
      <p className="message">
        No analyzed file differs between {report.base} and {report.head}.
      </p>
    );
  }
  const { introduced, resolved } = report.cycles;
  return (
    <div className="split">
      <div className="split-main">
        <fieldset className="segmented">
          <legend className="visually-hidden">Graph</legend>
          {(["before", "both", "after"] as const).map((value) => (
            <label key={value}>
              <input type="radio" name="side" checked={side === value} onChange={() => setSide(value)} />
              {value === "both" ? "Differences" : words(value)}
            </label>
          ))}
        </fieldset>
        <GraphCanvas label="Changed dependencies" {...graph} selected={selected} onSelect={select} />
      </div>
      <div className="results">
        <h2>
          {report.base} to {report.head}
        </h2>
        {introduced.length > 0 && (
          <section>
            <h3>New circular dependencies</h3>
            {introduced.map((cycle) => (
              <p key={cycle.members.join()} className="severity-text-warning">
                {cycle.members.join(", ")}
              </p>
            ))}
          </section>
        )}
        {resolved.length > 0 && (
          <section>
            <h3>Resolved circular dependencies</h3>
            {resolved.map((cycle) => (
              <p key={cycle.members.join()}>{cycle.members.join(", ")}</p>
            ))}
          </section>
        )}
        {report.new_violations.length > 0 && (
          <section>
            <h3>New rule violations</h3>
            {report.new_violations.map((d) => (
              <p key={d.message} className="severity-text-error">
                {d.message.replaceAll("`", "")}
              </p>
            ))}
          </section>
        )}
        <section>
          <h3>{count(report.files.length, "changed file")}</h3>
          <ul className="rows">
            {report.files.map((file) => (
              <li key={file.path}>
                <button type="button" onClick={() => select(file.path)}>
                  <span>
                    <span className={`tag tone-${FILE_TONE[file.status]}`}>{file.status}</span> <code>{file.path}</code>
                  </span>
                  {file.previous_path && <small>from {file.previous_path}</small>}
                </button>
              </li>
            ))}
          </ul>
        </section>
        {report.symbols.length > 0 && (
          <section>
            <h3>{count(report.symbols.length, "changed symbol")}</h3>
            <ul className="rows">
              {report.symbols.map((symbol) => (
                <li key={`${symbol.change} ${symbol.id}`}>
                  <button
                    type="button"
                    // A removed symbol has no source to show any more.
                    disabled={symbol.change === "removed"}
                    onClick={() =>
                      viewSource({
                        file: symbol.location.file,
                        startLine: symbol.location.range.start.line,
                        endLine: symbol.location.range.end.line,
                      })
                    }
                  >
                    <span>
                      <span className={`tag tone-${symbol.change}`}>{symbol.change}</span> <code>{symbol.name}</code>
                    </span>
                    <small>
                      {kindLabel(symbol.kind)} in {symbol.location.file}
                      {symbol.signature_changed && ", signature changed"}
                    </small>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
        {report.dependencies.length > 0 && (
          <section>
            <h3>{count(report.dependencies.length, "changed dependency", "changed dependencies")}</h3>
            <ul className="plain">
              {report.dependencies.map((d) => (
                <li key={`${d.change} ${d.source} ${d.target} ${d.kind}`}>
                  <span className={`tag tone-${d.change}`}>{d.change}</span> {d.source} {verb(d.kind)} {d.target}
                </li>
              ))}
            </ul>
          </section>
        )}
        <section>
          <h3>
            Potentially affected: {report.impact.direct_count} direct, {report.impact.indirect_count} indirect
          </h3>
          <AffectedList affected={report.impact.affected} />
        </section>
      </div>
    </div>
  );
}
