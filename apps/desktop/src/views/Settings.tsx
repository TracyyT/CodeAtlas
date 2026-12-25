import type { CacheDetails, ConfigOverrides, DiagnosticKind, Language } from "@codeatlas/shared-types";
import { useState } from "react";
import { engine } from "../engine/engine";
import { useRequest } from "../engine/useRequest";
import { bytes, words } from "../format";
import { type Direction, setPreferences, type Theme, usePreferences } from "../state/preferences";
import { configure, setWatching, useWorkspace } from "../state/workspace";

const LANGUAGES: Record<Language, string> = {
  typescript: "TypeScript",
  tsx: "TSX",
  javascript: "JavaScript",
  jsx: "JSX",
  python: "Python",
  rust: "Rust",
};

const CHECKS: DiagnosticKind[] = [
  "forbidden_dependency",
  "circular_dependency",
  "unresolved_import",
  "syntax_error",
  "high_coupling",
  "high_complexity",
  "long_function",
  "deep_nesting",
  "too_many_parameters",
  "unused_export",
  "unreachable_module",
];

export function Settings() {
  const preferences = usePreferences();
  const root = useWorkspace((s) => s.overview?.root ?? "");
  const saved = preferences.overrides[root];
  return (
    <div className="page settings">
      <h1>Settings</h1>
      <section>
        <h2>Appearance</h2>
        <label>
          Theme
          <select value={preferences.theme} onChange={(e) => setPreferences({ theme: e.target.value as Theme })}>
            <option value="system">Follow the system</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </select>
        </label>
        <label>
          Graph direction
          <select
            value={preferences.direction}
            onChange={(e) => setPreferences({ direction: e.target.value as Direction })}
          >
            <option value="AUTO">Whichever fits better</option>
            <option value="RIGHT">Left to right</option>
            <option value="DOWN">Top to bottom</option>
          </select>
        </label>
        <label>
          Largest graph
          <select
            value={preferences.nodeLimit}
            onChange={(e) => setPreferences({ nodeLimit: Number(e.target.value) })}
          >
            {[150, 300, 600, 1000].map((n) => (
              <option key={n} value={n}>
                {n} nodes
              </option>
            ))}
          </select>
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={preferences.minimap}
            onChange={(e) => setPreferences({ minimap: e.target.checked })}
          />
          Show a small map in larger graphs
        </label>
      </section>
      <section>
        <h2>Analysis</h2>
        <label>
          Default impact depth
          <select
            value={preferences.impactDepth}
            onChange={(e) => setPreferences({ impactDepth: Number(e.target.value) })}
          >
            <option value={0}>Unlimited</option>
            {[1, 2, 3, 4, 5].map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <label className="check">
          <input type="checkbox" checked={preferences.watch} onChange={(e) => void setWatching(e.target.checked)} />
          Update the analysis when files change
        </label>
      </section>
      <RepositorySettings key={JSON.stringify([root, saved])} saved={saved ?? {}} />
      <Cache />
    </div>
  );
}

/** Kept by the application. `codeatlas.toml` stays the place for shared rules. */
function RepositorySettings({ saved }: { saved: ConfigOverrides }) {
  const busy = useWorkspace((s) => s.activity !== null);
  const [exclude, setExclude] = useState((saved.exclude ?? []).join("\n"));
  const [languages, setLanguages] = useState<Language[]>(saved.languages ?? []);
  const [disabled, setDisabled] = useState<DiagnosticKind[]>(saved.disabled_diagnostics ?? []);
  const all = Object.keys(LANGUAGES) as Language[];
  const enabled = languages.length ? languages : all;
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void configure({
          exclude: exclude.split("\n").map((line) => line.trim()).filter(Boolean),
          languages,
          disabled_diagnostics: disabled,
        });
      }}
    >
      <h2>This repository</h2>
      <p className="muted">
        These preferences stay on this computer and add to codeatlas.toml, which is the place for rules shared with a
        team.
      </p>
      <label className="stacked">
        Exclude files, one pattern per line
        <textarea rows={4} value={exclude} onChange={(e) => setExclude(e.target.value)} placeholder="legacy/**" spellCheck={false} />
      </label>
      <fieldset>
        <legend>Languages</legend>
        {all.map((language) => (
          <label className="check" key={language}>
            <input
              type="checkbox"
              checked={enabled.includes(language)}
              // An empty list means every language, so one has to remain.
              disabled={enabled.length === 1 && enabled[0] === language}
              onChange={(e) => {
                const next = e.target.checked ? [...enabled, language] : enabled.filter((l) => l !== language);
                setLanguages(next.length === all.length ? [] : next);
              }}
            />
            {LANGUAGES[language]}
          </label>
        ))}
      </fieldset>
      <fieldset>
        <legend>Diagnostics</legend>
        {CHECKS.map((kind) => (
          <label className="check" key={kind}>
            <input
              type="checkbox"
              checked={!disabled.includes(kind)}
              onChange={(e) =>
                setDisabled(e.target.checked ? disabled.filter((k) => k !== kind) : [...disabled, kind])
              }
            />
            {words(kind)}
          </label>
        ))}
      </fieldset>
      <button type="submit" className="primary" disabled={busy}>
        Apply and analyze again
      </button>
    </form>
  );
}

function Cache() {
  const { data } = useRequest("cache_info", null);
  const [cleared, setCleared] = useState<CacheDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  const details = cleared ?? data;
  return (
    <section>
      <h2>Cache</h2>
      <p>
        {!details?.path
          ? "The index is kept in memory only."
          : details.bytes === null
            ? "There is no stored index for this repository."
            : `The stored index takes ${bytes(details.bytes)}.`}
      </p>
      {details?.path && <p className="muted">{details.path}</p>}
      {error && <p role="alert">{error}</p>}
      <button
        type="button"
        disabled={details?.bytes == null}
        onClick={() =>
          void engine()
            .call("clear_cache")
            .then(setCleared, (e: unknown) => setError(String(e)))
        }
      >
        Clear cache
      </button>
    </section>
  );
}
