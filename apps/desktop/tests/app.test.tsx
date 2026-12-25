import type { Diagnostic, GraphQuery, ImpactResult, Inspection } from "@codeatlas/shared-types";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test } from "vitest";
import { App } from "../src/App";
import { EngineError } from "../src/engine/engine";
import { usePreferences } from "../src/state/preferences";
import { handleEvent, useWorkspace } from "../src/state/workspace";
import { connect, node, overview, reset, viewNode } from "./fake";

const files = {
  files: [
    { path: "src/a.ts", language: "typescript" as const, symbols: 1, syntax_errors: 0 },
    { path: "src/deep/b.ts", language: "typescript" as const, symbols: 1, syntax_errors: 1 },
  ],
  skipped: [],
};

const inspection = ({ id }: { id: string }): Inspection => ({
  node: node(id, { kind: "function", signature: "function run()" }),
  ancestors: [{ id: "group:src", label: "src", kind: "group", location: null }],
  members: [],
  incoming: [],
  outgoing: [],
  unresolved: [],
  file_metrics: null,
});

const go = (name: string) =>
  userEvent.click(within(screen.getByRole("navigation", { name: "Views" })).getByRole("button", { name }));

beforeEach(() => reset());

test("opens a repository and remembers it", async () => {
  reset(false);
  const { call } = connect({ open: overview, watch: overview, files });
  render(<App />);
  await userEvent.type(screen.getByLabelText("Repository"), "/repos/demo{Enter}");
  expect(await screen.findByRole("heading", { name: "demo" })).toBeTruthy();
  expect(call).toHaveBeenCalledWith("open", { path: "/repos/demo", overrides: {} }, expect.anything());
  expect(usePreferences.getState().recent).toEqual([{ path: "/repos/demo", name: "demo" }]);
});

test("reports a repository that cannot be opened", async () => {
  reset(false);
  connect({
    open: () => {
      throw new EngineError("repository", "cannot open repository /nope");
    },
  });
  render(<App />);
  await userEvent.type(screen.getByLabelText("Repository"), "/nope{Enter}");
  expect((await screen.findByRole("alert")).textContent).toContain("cannot open repository /nope");
  await userEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("explains an empty repository", () => {
  connect({ files: { files: [], skipped: [] } });
  useWorkspace.setState({ overview: { ...overview, summary: { ...overview.summary, source_files: 0 } } });
  render(<App />);
  expect(screen.getByText(/No supported source files were found among/)).toBeTruthy();
});

test("filters reach the engine and opening a node expands it", async () => {
  const { call } = connect({
    files,
    inspect: inspection,
    graph: ({ expanded }: GraphQuery) => ({
      nodes: [
        viewNode("group:src", { kind: "group", children: 1, expanded: !!expanded?.length }),
        ...(expanded?.length ? [viewNode("src/a.ts", { container: "group:src" })] : []),
      ],
      edges: [],
      not_expanded: [],
      hidden: 0,
    }),
  });
  render(<App />);
  await go("Architecture");
  const graph = await screen.findByRole("list", { name: "Architecture graph" });
  await userEvent.dblClick(await within(graph).findByRole("button", { name: "src" }));
  expect(await within(graph).findByText("a.ts")).toBeTruthy();
  await userEvent.selectOptions(screen.getByLabelText("Certainty"), "resolved");
  await userEvent.click(screen.getByLabelText("Type-only dependencies"));
  await waitFor(() =>
    expect(call).toHaveBeenCalledWith(
      "graph",
      expect.objectContaining({ weakest: "resolved", include_type_only: false }),
      expect.anything(),
    ),
  );
});

test("search reveals a symbol and the inspector describes it", async () => {
  connect({
    files,
    inspect: inspection,
    graph: { nodes: [viewNode("src/a.ts#run", { kind: "function" })], edges: [], not_expanded: [], hidden: 0 },
    search: { hits: [{ id: "src/a.ts#run", label: "run", kind: "function", location: null }], total: 1 },
  });
  render(<App />);
  await userEvent.keyboard("/");
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("searchbox")));
  await userEvent.keyboard("run");
  await userEvent.click(within(await screen.findByRole("list", { name: "Search results" })).getByRole("button"));
  expect(await screen.findByText("function run()")).toBeTruthy();
  expect(useWorkspace.getState()).toMatchObject({ view: "explorer", selected: "src/a.ts#run", expanded: ["group:src"] });
});

test("impact separates direct from indirect dependents", async () => {
  const affected = (id: string, via: string, distance: number): ImpactResult["report"]["affected"][number] => ({
    id,
    label: id.split("#")[1]!,
    kind: "function",
    group: "src",
    distance,
    direct: distance === 1,
    confidence: distance === 1 ? "resolved" : "ambiguous",
    path: [],
    explanation: `\`${id}\` calls`,
    via: {
      source: id,
      target: via,
      kind: "calls",
      resolution: "resolved",
      occurrences: 1,
      type_only: false,
      location: { file: "src/a.ts", range: { start: { line: 1, column: 1 }, end: { line: 1, column: 2 } } },
    },
  });
  connect({
    files,
    inspect: inspection,
    impact: {
      report: {
        targets: [{ id: "src/a.ts#run", label: "run", kind: "function" }],
        level: "symbol",
        max_depth: null,
        affected: [affected("src/a.ts#near", "src/a.ts#run", 1), affected("src/a.ts#far", "src/a.ts#near", 2)],
        groups: [],
        direct_count: 1,
        indirect_count: 1,
      },
      containers: {},
    },
  });
  render(<App />);
  await go("Impact");
  await userEvent.type(screen.getByLabelText("Changed component"), "run{Enter}");
  const graph = await screen.findByRole("list", { name: "Impact graph" });
  const tones = [...graph.querySelectorAll("li")].map((li) => li.dataset["tone"]);
  expect(tones).toEqual(["target", "direct", "uncertain"]);
  expect(graph.dataset["edges"]).toBe("2");
  expect(screen.getByRole("heading", { name: "1 direct dependent, 1 indirect" })).toBeTruthy();
});

test("diagnostics can be narrowed down", async () => {
  const finding = (kind: Diagnostic["kind"], severity: Diagnostic["severity"], file: string): Diagnostic => ({
    kind,
    severity,
    message: `about ${file}`,
    nodes: [file],
    location: { file, range: { start: { line: 1, column: 1 }, end: { line: 1, column: 1 } } },
  });
  connect({
    files,
    diagnostics: {
      diagnostics: [
        finding("forbidden_dependency", "error", "src/a.ts"),
        finding("unused_export", "info", "src/a.ts"),
        finding("unused_export", "info", "lib/b.ts"),
      ],
    },
  });
  render(<App />);
  await go("Diagnostics");
  expect(await screen.findByText("3 findings")).toBeTruthy();
  await userEvent.selectOptions(screen.getByLabelText("Severity"), "info");
  await userEvent.type(screen.getByLabelText("File"), "LIB");
  expect(screen.getByText("1 of 3 findings")).toBeTruthy();
  await userEvent.selectOptions(screen.getByLabelText("Type"), "forbidden_dependency");
  expect(screen.getByText("No finding matches the filters.")).toBeTruthy();
});

test("comparisons need a Git repository", async () => {
  connect({ files });
  useWorkspace.setState({ overview: { ...overview, has_git: false } });
  render(<App />);
  await go("Changes");
  expect(screen.getByText(/is not in a Git repository/)).toBeTruthy();
});

test("theme and exclusions are applied and kept", async () => {
  const { call } = connect({
    files,
    configure: { ...overview, generation: 2 },
    cache_info: { path: null, bytes: null },
  });
  render(<App />);
  await go("Settings");
  await userEvent.selectOptions(screen.getByLabelText("Theme"), "dark");
  expect(document.documentElement.dataset["theme"]).toBe("dark");
  await userEvent.type(screen.getByLabelText(/Exclude files/), "old/**");
  await userEvent.click(screen.getByLabelText("Unused export"));
  await userEvent.click(screen.getByRole("button", { name: "Apply and analyze again" }));
  const expected = { exclude: ["old/**"], languages: [], disabled_diagnostics: ["unused_export"] };
  await waitFor(() => expect(usePreferences.getState().overrides).toEqual({ "/repos/demo": expected }));
  expect(call).toHaveBeenCalledWith("configure", expected, expect.anything());
});

test("shortcuts switch views and the sidebar", async () => {
  connect({ files, diagnostics: { diagnostics: [] } });
  render(<App />);
  await userEvent.keyboard("{Control>}5{/Control}");
  expect(await screen.findByText("No findings.")).toBeTruthy();
  await userEvent.keyboard("{Control>}b{/Control}");
  expect(screen.queryByRole("navigation", { name: "Views" })).toBeNull();
});

test("a change on disk loads new results", async () => {
  const { call } = connect({ files, overview: { ...overview, generation: 2 } });
  render(<App />);
  await waitFor(() => expect(call).toHaveBeenCalledTimes(1));
  act(() =>
    handleEvent({ event: "updated", generation: 2, added: 1, modified: 0, removed: 0, duration_ms: 1 }),
  );
  await waitFor(() => expect(call.mock.calls.filter(([m]) => m === "files")).toHaveLength(2));
  act(() => handleEvent({ event: "update_failed", message: "bad config" }));
  expect(screen.getByRole("alert").textContent).toContain("bad config");
});
