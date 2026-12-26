import { useEffect } from "react";
import { Inspector } from "./panels/Inspector";
import { Resizer } from "./panels/Resizer";
import { Sidebar } from "./panels/Sidebar";
import { SourceDialog } from "./panels/SourceDialog";
import { StatusBar } from "./panels/StatusBar";
import { setPreferences, usePreferences } from "./state/preferences";
import { dismissError, refresh, show, useWorkspace, type View } from "./state/workspace";
import { Changes } from "./views/Changes";
import { Diagnostics } from "./views/Diagnostics";
import { Explorer } from "./views/Explorer";
import { Impact } from "./views/Impact";
import { Overview } from "./views/Overview";
import { Settings } from "./views/Settings";
import { Welcome } from "./views/Welcome";

const VIEWS: Record<View, () => React.JSX.Element | null> = {
  overview: Overview,
  explorer: Explorer,
  impact: Impact,
  changes: Changes,
  diagnostics: Diagnostics,
  settings: Settings,
};
const ORDER = Object.keys(VIEWS) as View[];

function useShortcuts() {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLElement && event.target.closest("input, textarea, select");
      const command = event.metaKey || event.ctrlKey;
      if (!useWorkspace.getState().overview) return;
      if (command && event.key >= "1" && event.key <= String(ORDER.length)) {
        event.preventDefault();
        show(ORDER[Number(event.key) - 1]!);
      } else if (command && event.key === "r") {
        event.preventDefault();
        void refresh();
      } else if (command && event.key === "b") {
        event.preventDefault();
        setPreferences({ sidebarOpen: !usePreferences.getState().sidebarOpen });
      } else if ((command && event.key === "p") || (event.key === "/" && !typing)) {
        event.preventDefault();
        setPreferences({ sidebarOpen: true });
        requestAnimationFrame(() => document.getElementById("search")?.focus());
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}

export function App() {
  const open = useWorkspace((s) => s.overview !== null);
  const view = useWorkspace((s) => s.view);
  const error = useWorkspace((s) => s.error);
  const { theme, sidebarOpen, inspectorOpen, sidebarWidth, inspectorWidth } = usePreferences();
  useShortcuts();
  useEffect(() => {
    document.documentElement.dataset["theme"] = theme;
  }, [theme]);

  const alert = error && (
    <div className="alert" role="alert">
      <span>{error}</span>
      <button type="button" onClick={dismissError}>
        Dismiss
      </button>
    </div>
  );
  if (!open) {
    return (
      <div className="shell">
        {alert}
        <Welcome />
      </div>
    );
  }
  const CurrentView = VIEWS[view];
  // The inspector describes a graph node; elsewhere it would only take space.
  const inspecting = inspectorOpen && view !== "overview" && view !== "settings";
  return (
    <div className="shell">
      {alert}
      <div className="workspace">
        {sidebarOpen && (
          <>
            <Sidebar width={sidebarWidth} />
            <Resizer
              label="Resize sidebar"
              value={sidebarWidth}
              grow="right"
              onChange={(sidebarWidth) => setPreferences({ sidebarWidth })}
            />
          </>
        )}
        <main className="main">
          <CurrentView />
        </main>
        {inspecting && (
          <>
            <Resizer
              label="Resize inspector"
              value={inspectorWidth}
              grow="left"
              onChange={(inspectorWidth) => setPreferences({ inspectorWidth })}
            />
            <Inspector width={inspectorWidth} />
          </>
        )}
      </div>
      <StatusBar />
      <SourceDialog />
    </div>
  );
}
