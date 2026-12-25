import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { setEngine } from "./engine/engine";
import { handleEvent } from "./state/workspace";
import "./styles.css";

async function start() {
  const host =
    import.meta.env.MODE === "browser"
      ? await (await import("./engine/browser")).browserEngine()
      : (await import("./engine/tauri")).tauriEngine();
  setEngine(host);
  host.subscribe(handleEvent);
}

const root = createRoot(document.getElementById("root")!);
start().then(
  () =>
    root.render(
      <StrictMode>
        <App />
      </StrictMode>,
    ),
  (error: unknown) => root.render(<p className="message">CodeAtlas could not start: {String(error)}</p>),
);
