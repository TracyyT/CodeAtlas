import type { Diagnostic, DiagnosticKind, Severity } from "@codeatlas/shared-types";
import { useMemo, useState } from "react";
import { useRequest } from "../engine/useRequest";
import { count, words } from "../format";
import { reveal, select, useWorkspace, viewSource } from "../state/workspace";

const PAGE = 200;

export function filterDiagnostics(
  all: Diagnostic[],
  filter: { severity: Severity | ""; kind: DiagnosticKind | ""; path: string },
): Diagnostic[] {
  const path = filter.path.trim().toLowerCase();
  return all.filter(
    (d) =>
      (!filter.severity || d.severity === filter.severity) &&
      (!filter.kind || d.kind === filter.kind) &&
      (!path || d.location.file.toLowerCase().includes(path)),
  );
}

export function Diagnostics() {
  const { data, error } = useRequest("diagnostics", null);
  const [severity, setSeverity] = useState<Severity | "">("");
  const [kind, setKind] = useState<DiagnosticKind | "">("");
  const [path, setPath] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const selected = useWorkspace((s) => s.selected);
  const all = useMemo(() => data?.diagnostics ?? [], [data]);
  const kinds = useMemo(() => [...new Set(all.map((d) => d.kind))], [all]);
  const found = useMemo(() => filterDiagnostics(all, { severity, kind, path }), [all, severity, kind, path]);
  if (error) return <p className="message">{error.message}</p>;
  if (!data) return null;
  return (
    <div className="view">
      <div className="toolbar">
        <label>
          Severity
          <select value={severity} onChange={(e) => setSeverity(e.target.value as Severity | "")}>
            <option value="">All</option>
            <option value="error">Error</option>
            <option value="warning">Warning</option>
            <option value="info">Info</option>
          </select>
        </label>
        <label>
          Type
          <select value={kind} onChange={(e) => setKind(e.target.value as DiagnosticKind | "")}>
            <option value="">All</option>
            {kinds.map((k) => (
              <option key={k} value={k}>
                {words(k)}
              </option>
            ))}
          </select>
        </label>
        <label>
          File
          <input value={path} onChange={(e) => setPath(e.target.value)} placeholder="Part of a path" spellCheck={false} />
        </label>
        <span className="muted toolbar-end" role="status">
          {found.length === all.length ? count(all.length, "finding") : `${found.length} of ${count(all.length, "finding")}`}
        </span>
      </div>
      {found.length === 0 ? (
        <p className="message">{all.length === 0 ? "No findings." : "No finding matches the filters."}</p>
      ) : (
        <ul className="findings">
          {found.slice(0, limit).map((d, i) => (
            <Finding key={`${d.kind} ${d.location.file} ${d.location.range.start.line} ${i}`} diagnostic={d} selected={selected} />
          ))}
        </ul>
      )}
      {found.length > limit && (
        <button type="button" onClick={() => setLimit(limit + PAGE)}>
          Show more
        </button>
      )}
    </div>
  );
}

function Finding({ diagnostic: d, selected }: { diagnostic: Diagnostic; selected: string | null }) {
  const node = d.nodes[0];
  const place = (location: Diagnostic["location"]) => (
    <button
      type="button"
      className="link-button"
      onClick={() => {
        if (node) select(node);
        viewSource({ file: location.file, startLine: location.range.start.line, endLine: location.range.end.line });
      }}
    >
      {location.file}:{location.range.start.line}
    </button>
  );
  return (
    <li aria-current={node && selected === node ? "true" : undefined}>
      <div>
        <span className={`severity severity-${d.severity}`}>{d.severity}</span> <strong>{words(d.kind)}</strong>{" "}
        {place(d.location)}
        {node && (
          <button type="button" className="link-button" onClick={() => void reveal(node)}>
            Show in graph
          </button>
        )}
      </div>
      <p>{d.message.replaceAll("`", "")}</p>
      {d.related && d.related.length > 0 && (
        <ul className="plain">
          {d.related.map((r, i) => (
            <li key={i}>
              {place(r.location)} {r.message.replaceAll("`", "")}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
