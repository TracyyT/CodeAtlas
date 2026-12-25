import type { DependencyChange, DiffReport, FileChange, ImpactResult } from "@codeatlas/shared-types";
import { expect, test, vi } from "vitest";
import { createCall, EngineError } from "../src/engine/engine";
import { describe as describeId } from "../src/graph/model";
import { changeGraph } from "../src/views/Changes";
import { markImpact } from "../src/views/Explorer";

const location = { file: "a.ts", range: { start: { line: 1, column: 1 }, end: { line: 1, column: 1 } } };

test("comparison graphs show either side", () => {
  const file = (path: string, status: FileChange["status"]): FileChange => ({ path, status, module_code_changed: true });
  const edge = (source: string, target: string, change: DependencyChange["change"]): DependencyChange => ({
    source,
    target,
    change,
    kind: "imports",
    location,
  });
  const report = {
    files: [file("new.ts", "added"), file("old.ts", "deleted"), file("main.ts", "modified")],
    dependencies: [edge("main.ts", "new.ts", "added"), edge("main.ts", "old.ts", "removed")],
  } as DiffReport;
  const ids = (side: "before" | "both" | "after") => changeGraph(report, side).nodes.map((n) => n.id).sort();
  expect(ids("both")).toEqual(["main.ts", "new.ts", "old.ts"]);
  expect(ids("before")).toEqual(["main.ts", "old.ts"]);
  expect(ids("after")).toEqual(["main.ts", "new.ts"]);
  expect(changeGraph(report, "after").edges.map((e) => e.tone)).toEqual(["added"]);
});

test("impact marks fall back to visible containers", () => {
  const result = {
    report: {
      targets: [{ id: "a.ts#A", label: "A", kind: "class" }],
      affected: [
        { id: "b.ts#one", direct: true, distance: 1, confidence: "resolved" },
        { id: "b.ts#two", direct: false, distance: 2, confidence: "resolved" },
      ],
    },
    containers: { "a.ts#A": ["a.ts", "group:x"], "b.ts#one": ["b.ts", "group:y"], "b.ts#two": ["b.ts", "group:y"] },
  } as unknown as ImpactResult;
  const marks = markImpact(result, new Set(["a.ts", "group:y"]));
  expect([...marks].map(([id, mark]) => [id, mark.tone])).toEqual([
    ["a.ts", "target"],
    ["group:y", "direct"],
  ]);
});

test("identifiers split into name and context", () => {
  expect(describeId("src/a.ts#A.run")).toEqual({ name: "A.run", context: "src/a.ts" });
  expect(describeId("main.ts")).toEqual({ name: "main.ts", context: "" });
  expect(describeId("group:src/auth")).toEqual({ name: "src/auth", context: "" });
});

test("aborting a call cancels the request with its number", async () => {
  const cancel = vi.fn();
  let finish: (result: unknown) => void = () => undefined;
  const call = createCall({ send: () => new Promise((resolve) => (finish = resolve)), cancel });
  const controller = new AbortController();
  const pending = call("refresh", null, controller.signal);
  controller.abort();
  expect(cancel).toHaveBeenCalledWith(1);
  finish({});
  await pending;
  await expect(call("refresh", null, controller.signal)).rejects.toBeInstanceOf(EngineError);
});
