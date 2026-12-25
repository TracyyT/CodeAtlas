import assert from "node:assert/strict";
import { existsSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { EngineClient, type EngineError } from "../src/client.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const name = process.platform === "win32" ? "codeatlas.exe" : "codeatlas";
const engine = ["release", "debug"]
  .map((profile) => join(root, "target", profile, name))
  .filter((path) => existsSync(path))
  .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
assert.ok(engine, "Build the engine first: cargo build -p codeatlas-cli");

const code = (expected: string) => (error: EngineError) => error.code === expected;

test("answers requests, reports errors, and cancels", async () => {
  let stopped = () => {};
  const exit = new Promise<void>((resolve) => (stopped = resolve));
  const client = new EngineClient(engine, () => undefined, stopped);
  await assert.rejects(client.call("overview", null), code("no_repository"));
  const overview = await client.call("open", { path: join(root, "fixtures/typescript/webapp") });
  assert.equal(overview.summary.source_files, 13);
  await assert.rejects(client.call("overview", null, AbortSignal.abort()), code("cancelled"));
  client.dispose();
  await exit;
  await assert.rejects(client.call("overview", null), code("stopped"));
});

test("a missing program fails every request", async () => {
  const client = new EngineClient(join(root, "no-such-program"), () => undefined, () => undefined);
  await assert.rejects(client.call("overview", null), code("stopped"));
});
