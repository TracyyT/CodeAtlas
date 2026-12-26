import assert from "node:assert/strict";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import * as vscode from "vscode";
import { isOpenRequest } from "../src/graphPanel.ts";
import { toCharacter } from "../src/location.ts";

const root = vscode.workspace.workspaceFolders![0]!.uri.fsPath;
const at = (file: string) => vscode.Uri.file(join(root, file));
const command = <T>(name: string) => vscode.commands.executeCommand<T>(`codeatlas.${name}`);
const problems = () =>
  vscode.languages.getDiagnostics().flatMap(([uri, list]) => list.filter((d) => d.source === "codeatlas").map((d) => ({ uri, d })));

async function until(what: string, check: () => boolean) {
  for (let i = 0; i < 100; i++) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  assert.fail(`timed out waiting for ${what}`);
}

/** Runs a command that asks something and accepts one of the answers. */
async function accept(name: string, downs: number) {
  const finished = command(name);
  await new Promise((resolve) => setTimeout(resolve, 1000));
  for (let i = 0; i < downs; i++) await vscode.commands.executeCommand("workbench.action.quickOpenSelectNext");
  await vscode.commands.executeCommand("workbench.action.acceptSelectedQuickOpenItem");
  await finished;
}

async function edit(file: string, line: number) {
  const editor = await vscode.window.showTextDocument(at(file), { viewColumn: vscode.ViewColumn.One });
  editor.selection = new vscode.Selection(line - 1, 0, line - 1, 0);
}

const position = () => {
  const editor = vscode.window.activeTextEditor!;
  return `${vscode.workspace.asRelativePath(editor.document.uri)}:${editor.selection.start.line + 1}`;
};

const graphTab = () =>
  vscode.window.tabGroups.all
    .flatMap((g) => g.tabs)
    .find((t) => t.input instanceof vscode.TabInputWebview && t.input.viewType.endsWith("codeatlas.graph"));

const tests: Record<string, () => Promise<void> | void> = {
  "converts columns": () => {
    assert.equal(toCharacter("abc", 3), 2);
    assert.equal(toCharacter("é😀x", 7), 3);
  },
  "accepts only well-formed messages": () => {
    assert.ok(isOpenRequest({ type: "open", file: "a.ts", line: 1 }));
    for (const bad of [null, "open", {}, { type: "open", file: 1, line: 1 }, { type: "open", file: "a.ts", line: -1 }]) {
      assert.ok(!isOpenRequest(bad));
    }
  },
  "registers every contributed command": async () => {
    const { packageJSON } = vscode.extensions.getExtension("codeatlas.codeatlas-vscode")! as {
      packageJSON: { contributes: { commands: { command: string }[] } };
    };
    await vscode.extensions.getExtension("codeatlas.codeatlas-vscode")!.activate();
    const known = new Set(await vscode.commands.getCommands(true));
    for (const { command } of packageJSON.contributes.commands) assert.ok(known.has(command), command);
  },
  "analyzes the workspace and reports problems": async () => {
    const summary = await command<{ source_files: number; cycles: number }>("analyzeWorkspace");
    assert.equal(summary.source_files, 13);
    assert.ok(summary.cycles > 0);
    const codes = new Set(problems().map(({ d }) => d.code));
    for (const code of ["circular_dependency", "forbidden_dependency", "syntax_error"]) assert.ok(codes.has(code), code);
  },
  "goes to a dependent of the symbol at the cursor": async () => {
    await edit("src/auth/token.ts", 12);
    await accept("analyzeSymbolImpact", 1);
    assert.match(position(), /^src\/(auth\/middleware|routes\/admin|services\/user-service)\.ts:\d+$/);
  },
  "goes to a dependency of the file": async () => {
    await edit("src/main.ts", 1);
    await accept("showFileDependencies", 1);
    assert.match(position(), /^src\/main\.ts:\d+$/);
  },
  "goes to a circular dependency": async () => {
    await accept("detectCycles", 0);
    const cycles = problems()
      .filter(({ d }) => d.code === "circular_dependency")
      .map(({ uri, d }) => `${vscode.workspace.asRelativePath(uri)}:${d.range.start.line + 1}`);
    assert.ok(cycles.includes(position()), position());
  },
  "opens the graph, also for a symbol": async () => {
    await command("openGraph");
    await until("the graph", () => graphTab() !== undefined);
    await edit("src/auth/token.ts", 12);
    await accept("analyzeSymbolImpact", 0);
    assert.ok(graphTab());
  },
  "follows changes on disk": async () => {
    const file = at("src/broken-now.ts");
    const affected = () => problems().some(({ uri }) => uri.fsPath === file.fsPath);
    writeFileSync(file.fsPath, "export function (");
    await until("a new problem", affected);
    rmSync(file.fsPath);
    await until("the problem to go away", () => !affected());
    await command("refreshIndex");
  },
  "honors the settings": async () => {
    const settings = vscode.workspace.getConfiguration("codeatlas");
    await settings.update("diagnostics", false, vscode.ConfigurationTarget.Global);
    await until("problems to be hidden", () => problems().length === 0);
    await settings.update("diagnostics", undefined, vscode.ConfigurationTarget.Global);
    await until("problems to be shown", () => problems().length > 0);
  },
};

export async function run() {
  await vscode.workspace
    .getConfiguration("codeatlas")
    .update("enginePath", process.env["CODEATLAS_TEST_ENGINE"], vscode.ConfigurationTarget.Global);
  // Lists would otherwise close when another window takes the focus.
  await vscode.workspace
    .getConfiguration("workbench.quickOpen")
    .update("closeOnFocusLost", false, vscode.ConfigurationTarget.Global);
  let failed = 0;
  for (const [name, test] of Object.entries(tests)) {
    try {
      await test();
      console.log(`ok   ${name}`);
    } catch (error) {
      failed++;
      console.error(`FAIL ${name}\n${error instanceof Error ? error.stack : String(error)}`);
    }
  }
  console.log(`${Object.keys(tests).length - failed} passed, ${failed} failed`);
  if (failed) throw new Error(`${failed} tests failed`);
}
