import { useState } from "react";
import { engine } from "../engine/engine";
import { Activity } from "../panels/StatusBar";
import { forget, usePreferences } from "../state/preferences";
import { openRepository, useWorkspace } from "../state/workspace";

export function Welcome() {
  const busy = useWorkspace((s) => s.activity !== null);
  const recent = usePreferences((s) => s.recent);
  const [path, setPath] = useState("");

  const browse = async () => {
    const picked = await engine().pickFolder();
    if (picked) void openRepository(picked);
    else if (picked === undefined) document.getElementById("path")?.focus();
  };
  const openSample = async () => {
    const sample = await engine().samplePath();
    if (sample) void openRepository(sample);
  };
  return (
    <main className="welcome">
      <h1>CodeAtlas</h1>
      <p>
        Understand your codebase. See the impact. CodeAtlas reads a repository on this computer, links its files and
        symbols, and shows what a change may affect. Nothing is uploaded and no code is run.
      </p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (path.trim()) void openRepository(path.trim());
        }}
      >
        <label htmlFor="path">Repository</label>
        <div className="field-row">
          <input
            id="path"
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder="Path to a local directory"
            spellCheck={false}
          />
          <button type="submit" className="primary" disabled={!path.trim() || busy}>
            Open
          </button>
          <button type="button" disabled={busy} onClick={() => void browse()}>
            Browse…
          </button>
        </div>
      </form>
      <div role="status">{busy && <Activity />}</div>
      {recent.length > 0 && (
        <section>
          <h2>Recent</h2>
          <ul className="rows recent">
            {recent.map((entry) => (
              <li key={entry.path}>
                <button type="button" disabled={busy} onClick={() => void openRepository(entry.path)}>
                  <strong>{entry.name}</strong>
                  <small>{entry.path}</small>
                </button>
                <button type="button" aria-label={`Forget ${entry.name}`} onClick={() => forget(entry.path)}>
                  Forget
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section>
        <h2>No repository at hand?</h2>
        <p>
          The sample is a small web application with a dependency cycle, a rule violation, and a file with syntax
          errors. It goes through the same analysis as any other repository.
        </p>
        <button type="button" disabled={busy} onClick={() => void openSample()}>
          Open the sample
        </button>
      </section>
      <p className="muted">Supported languages: TypeScript, JavaScript (with TSX and JSX), Python, and Rust.</p>
    </main>
  );
}
