import { count, duration } from "../format";
import { setPreferences, usePreferences } from "../state/preferences";
import { refresh, useWorkspace } from "../state/workspace";

export function StatusBar() {
  const { overview, activity } = useWorkspace();
  const { sidebarOpen, inspectorOpen } = usePreferences();
  if (!overview) return null;
  const { summary } = overview;
  return (
    <footer className="status">
      <button type="button" aria-pressed={sidebarOpen} onClick={() => setPreferences({ sidebarOpen: !sidebarOpen })}>
        Sidebar
      </button>
      <span className="status-main" role="status">
        {activity ? <Activity /> : (
          <>
            <span title={overview.root}>{overview.root}</span>
            <span>{count(summary.source_files, "file")}</span>
            <span>{count(summary.symbols, "symbol")}</span>
            <span>
              Analyzed {new Date(overview.analyzed_at).toLocaleTimeString()} in {duration(overview.duration_ms)}
            </span>
            <span>{overview.watching ? "Watching for changes" : "Not watching"}</span>
          </>
        )}
      </span>
      <button type="button" disabled={activity !== null} onClick={() => void refresh()}>
        Refresh
      </button>
      <button
        type="button"
        aria-pressed={inspectorOpen}
        onClick={() => setPreferences({ inspectorOpen: !inspectorOpen })}
      >
        Inspector
      </button>
    </footer>
  );
}

export function Activity() {
  const activity = useWorkspace((s) => s.activity);
  if (!activity) return null;
  const { label, done, total, cancel } = activity;
  return (
    <span className="activity">
      {label}
      <progress aria-label={label} {...(total > 0 ? { value: done, max: total } : {})} />
      {total > 0 && `${done} of ${total} files`}
      {cancel && (
        <button type="button" onClick={cancel}>
          Cancel
        </button>
      )}
    </span>
  );
}
