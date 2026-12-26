import type { Event } from "@codeatlas/shared-types";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createCall, type Engine, toEngineError } from "./engine";

const run = <T>(command: string, args?: Record<string, unknown>) =>
  invoke<T>(command, args).catch((error: unknown) => {
    throw toEngineError(error);
  });

export function tauriEngine(): Engine {
  return {
    call: createCall({
      send: (id, message) => run("request", { id, message }),
      cancel: (id) => void run("cancel", { id }),
    }),
    subscribe(listener) {
      const stop = listen<Event>("engine", (event) => listener(event.payload));
      return () => void stop.then((unlisten) => unlisten());
    },
    pickFolder: () => run<string | null>("pick_folder"),
    samplePath: () => run<string | null>("sample_path"),
    reveal: (file) => run("reveal", { file }),
    openInEditor: (file, line) => run("open_in_editor", { file, line }),
  };
}
