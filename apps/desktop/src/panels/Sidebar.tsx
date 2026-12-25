import type { FileRow, Language, Resolution } from "@codeatlas/shared-types";
import { useDeferredValue, useMemo, useState } from "react";
import { useRequest } from "../engine/useRequest";
import { count } from "../format";
import { describe, EDGE_KINDS, kindLabel, verb } from "../graph/model";
import { closeRepository, reveal, setFilters, show, useWorkspace, type View } from "../state/workspace";

const LINKS: [View, string][] = [
  ["overview", "Overview"],
  ["explorer", "Architecture"],
  ["impact", "Impact"],
  ["changes", "Changes"],
  ["diagnostics", "Diagnostics"],
  ["settings", "Settings"],
];

export function Sidebar({ width }: { width: number }) {
  const { overview, view } = useWorkspace();
  const [query, setQuery] = useState("");
  return (
    <aside className="sidebar" style={{ width }} aria-label="Repository">
      <header className="sidebar-head">
        <strong title={overview?.root}>{overview?.name}</strong>
        <button type="button" onClick={closeRepository}>
          Close
        </button>
      </header>
      <nav aria-label="Views">
        {LINKS.map(([id, label]) => (
          <button key={id} type="button" aria-current={view === id ? "page" : undefined} onClick={() => show(id)}>
            {label}
          </button>
        ))}
      </nav>
      <input
        id="search"
        type="search"
        placeholder="Find files and symbols"
        aria-label="Find files and symbols"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      <div className="sidebar-body">{query.trim() ? <Results query={query} /> : <Tree />}</div>
      {view === "explorer" && <Filters />}
    </aside>
  );
}

function Results({ query }: { query: string }) {
  const deferred = useDeferredValue(query);
  const { data, error } = useRequest("search", { query: deferred, limit: 100 });
  if (error) return <p className="message">{error.message}</p>;
  if (!data) return null;
  if (data.total === 0) return <p className="message">Nothing matches “{deferred}”.</p>;
  return (
    <>
      <ul className="rows" aria-label="Search results">
        {data.hits.map((hit) => (
          <li key={hit.id}>
            <button type="button" onClick={() => void reveal(hit.id)}>
              <code>{hit.label}</code>
              <small>
                {kindLabel(hit.kind)} {describe(hit.id).context}
              </small>
            </button>
          </li>
        ))}
      </ul>
      {data.total > data.hits.length && (
        <p className="message">{count(data.total - data.hits.length, "more match", "more matches")}</p>
      )}
    </>
  );
}

interface Folder {
  path: string;
  name: string;
  folders: Folder[];
  files: FileRow[];
}

function buildTree(files: FileRow[]): Folder {
  const root: Folder = { path: "", name: "", folders: [], files: [] };
  const known = new Map([["", root]]);
  const folder = (path: string): Folder => {
    const existing = known.get(path);
    if (existing) return existing;
    const slash = path.lastIndexOf("/");
    const created: Folder = { path, name: path.slice(slash + 1), folders: [], files: [] };
    known.set(path, created);
    folder(path.slice(0, Math.max(slash, 0))).folders.push(created);
    return created;
  };
  for (const file of files) folder(file.path.slice(0, Math.max(file.path.lastIndexOf("/"), 0))).files.push(file);
  return root;
}

function Tree() {
  const { data, error } = useRequest("files", null);
  const tree = useMemo(() => buildTree(data?.files ?? []), [data]);
  if (error) return <p className="message">{error.message}</p>;
  if (!data) return null;
  if (data.files.length === 0) return <p className="message">No supported source files were found.</p>;
  return (
    <>
      <ul className="rows tree" aria-label="Files">
        <FolderContents folder={tree} depth={0} />
      </ul>
      {data.skipped.length > 0 && (
        <details className="skipped">
          <summary>{count(data.skipped.length, "file")} skipped</summary>
          <ul>
            {data.skipped.slice(0, 200).map((file) => (
              <li key={file.path}>
                {file.path} <small>{file.reason}</small>
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}

function FolderContents({ folder, depth }: { folder: Folder; depth: number }) {
  const selected = useWorkspace((s) => s.selected);
  const indent = { paddingLeft: 8 + depth * 14 };
  return (
    <>
      {folder.folders.map((child) => (
        <FolderRow key={child.path} folder={child} depth={depth} />
      ))}
      {folder.files.map((file) => (
        <li key={file.path}>
          <button
            type="button"
            style={indent}
            aria-current={selected === file.path ? "true" : undefined}
            onClick={() => void reveal(file.path)}
          >
            <code>{describe(file.path).name}</code>
            {file.syntax_errors > 0 && <small>syntax errors</small>}
          </button>
        </li>
      ))}
    </>
  );
}

/** Contents exist only while the folder is open, which keeps large trees cheap. */
function FolderRow({ folder, depth }: { folder: Folder; depth: number }) {
  const [open, setOpen] = useState(depth === 0);
  return (
    <li>
      <button
        type="button"
        style={{ paddingLeft: 8 + depth * 14 }}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <span aria-hidden="true">{open ? "▾" : "▸"}</span> {folder.name}
      </button>
      {open && (
        <ul>
          <FolderContents folder={folder} depth={depth + 1} />
        </ul>
      )}
    </li>
  );
}

function Filters() {
  const { filters, overview } = useWorkspace();
  const languages = overview?.summary.languages ?? [];
  const toggled = <T,>(list: T[], item: T) => (list.includes(item) ? list.filter((i) => i !== item) : [...list, item]);
  return (
    <details className="filters" open>
      <summary>Filters</summary>
      <label>
        Certainty
        <select
          value={filters.weakest}
          onChange={(e) => setFilters({ weakest: e.target.value as Resolution })}
        >
          <option value="resolved">Resolved only</option>
          <option value="inferred">Resolved and inferred</option>
          <option value="ambiguous">Include ambiguous</option>
        </select>
      </label>
      <label className="check">
        <input
          type="checkbox"
          checked={filters.includeTypeOnly}
          onChange={(e) => setFilters({ includeTypeOnly: e.target.checked })}
        />
        Type-only dependencies
      </label>
      {languages.length > 1 && (
        <fieldset>
          <legend>Languages</legend>
          {languages.map(({ language, label }) => (
            <label className="check" key={language}>
              <input
                type="checkbox"
                checked={filters.languages.length === 0 || filters.languages.includes(language)}
                onChange={() => {
                  const all = languages.map((l) => l.language);
                  const next = toggled<Language>(filters.languages.length ? filters.languages : all, language);
                  setFilters({ languages: next.length === all.length ? [] : next });
                }}
              />
              {label}
            </label>
          ))}
        </fieldset>
      )}
      <details>
        <summary>Relationships{filters.kinds.length > 0 && ` (${filters.kinds.length})`}</summary>
        {EDGE_KINDS.map((kind) => (
          <label className="check" key={kind}>
            <input
              type="checkbox"
              checked={filters.kinds.length === 0 || filters.kinds.includes(kind)}
              onChange={() => {
                const next = toggled(filters.kinds.length ? filters.kinds : EDGE_KINDS, kind);
                setFilters({ kinds: next.length === EDGE_KINDS.length ? [] : next });
              }}
            />
            {verb(kind)}
          </label>
        ))}
      </details>
    </details>
  );
}
