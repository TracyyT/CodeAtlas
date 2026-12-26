import type { ConfigOverrides, EdgeKind, Event, Language, Overview, Resolution } from "@codeatlas/shared-types";
import { create } from "zustand";
import { engine, toEngineError } from "../engine/engine";
import { remember, setPreferences, usePreferences } from "./preferences";

export type View = "overview" | "explorer" | "impact" | "changes" | "diagnostics" | "settings";

export interface Filters {
  languages: Language[];
  kinds: EdgeKind[];
  weakest: Resolution;
  includeTypeOnly: boolean;
}

export interface SourceTarget {
  file: string;
  startLine: number;
  endLine: number;
}

export interface Workspace {
  overview: Overview | null;
  /** Set while a repository is being indexed. */
  activity: { label: string; done: number; total: number; cancel?: () => void } | null;
  error: string | null;
  view: View;
  selected: string | null;
  expanded: string[];
  focus: { id: string; depth: number } | null;
  /** Mark dependents of the selection in the explorer. */
  showImpact: boolean;
  filters: Filters;
  impactTarget: string | null;
  source: SourceTarget | null;
}

export const NO_FILTERS: Filters = { languages: [], kinds: [], weakest: "ambiguous", includeTypeOnly: true };

const EMPTY = {
  selected: null,
  expanded: [],
  focus: null,
  showImpact: false,
  filters: NO_FILTERS,
  impactTarget: null,
  source: null,
} satisfies Partial<Workspace>;

export const useWorkspace = create<Workspace>()(() => ({
  overview: null,
  activity: null,
  error: null,
  view: "overview",
  ...EMPTY,
}));

const set = useWorkspace.setState;
const get = useWorkspace.getState;

function report(error: unknown) {
  const failure = toEngineError(error);
  if (failure.code !== "cancelled") set({ error: failure.message });
}

export function dismissError() {
  set({ error: null });
}

/** The newest generation the engine has announced. */
let announced = 0;

/** Events and answers travel separately, so either may arrive first. */
function catchUp() {
  const { overview } = get();
  if (!overview || announced <= overview.generation) return;
  engine()
    .call("overview")
    .then((next) => set({ overview: next, error: null }), report);
}

export async function openRepository(path: string) {
  announced = 0;
  get().activity?.cancel?.();
  const controller = new AbortController();
  const activity = { label: "Indexing", done: 0, total: 0, cancel: () => controller.abort() };
  set({ activity, error: null });
  try {
    const overrides = usePreferences.getState().overrides[path] ?? {};
    let overview = await engine().call("open", { path, overrides }, controller.signal);
    if (usePreferences.getState().watch) overview = await watch(true, overview);
    set({ overview, view: "overview", ...EMPTY });
    catchUp();
    remember({ path: overview.root, name: overview.name });
  } catch (error) {
    report(error);
  } finally {
    // A newer request may own the indicator by now.
    if (get().activity?.cancel === activity.cancel) set({ activity: null });
  }
}

/** Watching is a convenience; the analysis remains usable without it. */
async function watch(enabled: boolean, fallback: Overview): Promise<Overview> {
  try {
    return await engine().call("watch", { enabled });
  } catch (error) {
    report(error);
    return fallback;
  }
}

export async function setWatching(enabled: boolean) {
  setPreferences({ watch: enabled });
  const { overview } = get();
  if (overview) set({ overview: await watch(enabled, overview) });
}

async function reanalyze(run: (signal: AbortSignal) => Promise<Overview>): Promise<boolean> {
  const controller = new AbortController();
  set({ activity: { label: "Refreshing", done: 0, total: 0, cancel: () => controller.abort() }, error: null });
  try {
    set({ overview: await run(controller.signal) });
    return true;
  } catch (error) {
    report(error);
    return false;
  } finally {
    set({ activity: null });
  }
}

export const refresh = () => reanalyze((signal) => engine().call("refresh", null, signal));

export async function configure(overrides: ConfigOverrides) {
  const root = get().overview?.root;
  if (!root) return;
  if (await reanalyze((signal) => engine().call("configure", overrides, signal))) {
    setPreferences({ overrides: { ...usePreferences.getState().overrides, [root]: overrides } });
  }
}

export function closeRepository() {
  void engine().call("watch", { enabled: false }).catch(() => undefined);
  set({ overview: null, error: null, ...EMPTY });
}

export function handleEvent(event: Event) {
  if (event.event === "progress") {
    const { activity } = get();
    if (activity) set({ activity: { ...activity, done: event.done, total: event.total } });
  } else if (event.event === "update_failed") {
    set({ error: `The last change could not be analyzed: ${event.message}` });
  } else {
    announced = Math.max(announced, event.generation);
    catchUp();
  }
}

export function show(view: View) {
  set({ view });
}

export function select(id: string | null) {
  set({ selected: id });
}

export function toggle(id: string) {
  const { expanded } = get();
  if (expanded.includes(id)) {
    // Closing a container closes everything inside it, too.
    set({ expanded: expanded.filter((e) => e !== id && !isInside(e, id)) });
  } else {
    set({ expanded: [...expanded, id] });
  }
}

/** Groups are left alone: files say nothing about the group they belong to. */
function isInside(inner: string, outer: string): boolean {
  return inner.startsWith(`${outer}#`) || inner.startsWith(`${outer}.`) || inner.startsWith(`${outer}:`);
}

/** Shows a node in the explorer, opening whatever contains it. */
export async function reveal(id: string) {
  try {
    const { ancestors } = await engine().call("inspect", { id });
    const expanded = new Set(get().expanded);
    for (const ancestor of ancestors) expanded.add(ancestor.id);
    set({ selected: id, expanded: [...expanded], focus: null, filters: NO_FILTERS, view: "explorer" });
  } catch (error) {
    report(error);
  }
}

export function focusOn(id: string, depth = 1) {
  set({ selected: id, focus: { id, depth }, view: "explorer" });
}

export function analyzeImpact(id: string) {
  set({ impactTarget: id, view: "impact" });
}

export function setFilters(change: Partial<Filters>) {
  set({ filters: { ...get().filters, ...change } });
}

export function viewSource(source: SourceTarget | null) {
  set({ source });
}

/** For actions of the host that have no result to show. */
export function attempt(action: Promise<void> | undefined) {
  action?.catch(report);
}
