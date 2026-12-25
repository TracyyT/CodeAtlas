import type { ConfigOverrides } from "@codeatlas/shared-types";
import { create } from "zustand";
import { persist } from "zustand/middleware";

export type Theme = "system" | "light" | "dark";
export type Direction = "AUTO" | "RIGHT" | "DOWN";

export interface Recent {
  path: string;
  name: string;
}

export interface Preferences {
  theme: Theme;
  direction: Direction;
  minimap: boolean;
  watch: boolean;
  /** Hops for new impact analyses, 0 for unlimited. */
  impactDepth: number;
  nodeLimit: number;
  sidebarWidth: number;
  inspectorWidth: number;
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  recent: Recent[];
  /** Analysis preferences by repository root. */
  overrides: Record<string, ConfigOverrides>;
}

export const DEFAULTS: Preferences = {
  theme: "system",
  direction: "AUTO",
  minimap: true,
  watch: true,
  impactDepth: 0,
  nodeLimit: 300,
  sidebarWidth: 260,
  inspectorWidth: 320,
  sidebarOpen: true,
  inspectorOpen: true,
  recent: [],
  overrides: {},
};

/** Kept on this computer, outside of any repository. */
export const usePreferences = create<Preferences>()(persist(() => DEFAULTS, { name: "codeatlas", version: 1 }));

export function setPreferences(change: Partial<Preferences>) {
  usePreferences.setState(change);
}

export function remember(entry: Recent) {
  const { recent } = usePreferences.getState();
  setPreferences({ recent: [entry, ...recent.filter((r) => r.path !== entry.path)].slice(0, 8) });
}

export function forget(path: string) {
  setPreferences({ recent: usePreferences.getState().recent.filter((r) => r.path !== path) });
}
