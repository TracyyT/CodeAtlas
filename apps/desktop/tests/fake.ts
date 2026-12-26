import type { Event, Method, Node, Overview, ResultOf, ViewNode } from "@codeatlas/shared-types";
import { vi } from "vitest";
import { EngineError, setEngine } from "../src/engine/engine";
import { DEFAULTS, usePreferences } from "../src/state/preferences";
import { NO_FILTERS, useWorkspace } from "../src/state/workspace";

type Answers = { [M in Method]?: ResultOf<M> | ((params: never) => ResultOf<M>) };

export const overview: Overview = {
  name: "demo",
  root: "/repos/demo",
  generation: 1,
  analyzed_at: 0,
  duration_ms: 12,
  parsed_files: 2,
  cached_files: 0,
  watching: true,
  has_git: true,
  config_file: null,
  most_connected: [],
  most_complex: [],
  summary: {
    total_files: 3,
    source_files: 2,
    total_bytes: 100,
    lines: 10,
    code_lines: 8,
    languages: [{ language: "typescript", label: "TypeScript", files: 2, code_lines: 8 }],
    symbols: 4,
    file_dependencies: 1,
    symbol_dependencies: 2,
    resolutions: { resolved: 2 },
    unresolved: {},
    skipped_files: 0,
    files_with_syntax_errors: 0,
    cycles: 0,
    diagnostics: {},
  },
};

export function node(id: string, change: Partial<Node> = {}): Node {
  return { id, label: id.split(/[#/]/).at(-1)!, kind: "file", exported: false, size: 1, ...change };
}

export function viewNode(id: string, change: Partial<ViewNode> = {}): ViewNode {
  return { ...node(id), children: 0, expanded: false, container: null, ...change };
}

/** Connects a scripted engine. Unanswered methods fail like the real one. */
export function connect(answers: Answers) {
  let listener: (event: Event) => void = () => undefined;
  const call = vi.fn((method: Method, params: unknown) => {
    const answer = answers[method];
    if (answer === undefined) return Promise.reject(new EngineError("not_found", `${method} is not scripted`));
    try {
      const result: unknown = typeof answer === "function" ? (answer as (p: unknown) => unknown)(params) : answer;
      return Promise.resolve(result);
    } catch (error) {
      return Promise.reject(error as Error);
    }
  });
  setEngine({
    call: call as never,
    subscribe: (next) => {
      listener = next;
      return () => undefined;
    },
    pickFolder: () => Promise.resolve("/repos/demo"),
    samplePath: () => Promise.resolve("/sample"),
  });
  return { call, emit: (event: Event) => listener(event) };
}

export function reset(open = true) {
  usePreferences.setState(DEFAULTS, true);
  useWorkspace.setState({
    overview: open ? overview : null,
    activity: null,
    error: null,
    view: "overview",
    selected: null,
    expanded: [],
    focus: null,
    showImpact: false,
    filters: NO_FILTERS,
    impactTarget: null,
    source: null,
  });
}
