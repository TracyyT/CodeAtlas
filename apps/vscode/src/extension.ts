import type { Edge, Hit, Location, Overview } from "@codeatlas/shared-types";
import { realpathSync } from "node:fs";
import { relative, sep } from "node:path";
import * as vscode from "vscode";
import { GraphPanel } from "./graphPanel.ts";
import { Locations } from "./location.ts";
import { isCancelled, Session } from "./session.ts";

interface Choice extends vscode.QuickPickItem {
  location?: Location | null;
  focus?: string;
}

const separator = (label: string): Choice => ({ label, kind: vscode.QuickPickItemKind.Separator });
const count = (n: number, noun: string) => `${n} ${noun}${n === 1 ? "" : "s"}`;
const words = (id: string) => id.replaceAll("_", " ");

/** Something the user has to do first. Shown as information, not a failure. */
class Hint extends Error {}

export function activate(context: vscode.ExtensionContext) {
  const session = new Session(context.extensionPath);

  async function openFile(file: string, line: number) {
    const root = session.overview?.root;
    // The page only knows analyzed files; anything else is ignored.
    if (root === undefined || !(await session.call("files", null)).files.some((f) => f.path === file)) return;
    const position = new vscode.Position(line - 1, 0);
    await vscode.window.showTextDocument(new Locations(root).uri(file), {
      viewColumn: vscode.ViewColumn.One,
      selection: new vscode.Range(position, position),
    });
  }
  const panel = new GraphPanel(session, openFile);

  async function choose(title: string, items: Choice[]) {
    const root = session.overview?.root;
    const choice = await vscode.window.showQuickPick(items, { title, matchOnDescription: true, matchOnDetail: true });
    if (choice?.focus !== undefined) await panel.show(choice.focus);
    if (!choice?.location || root === undefined) return;
    const locations = new Locations(root);
    await vscode.window.showTextDocument(locations.uri(choice.location.file), { selection: locations.range(choice.location) });
  }

  async function pickFolder(): Promise<string> {
    const folders = (vscode.workspace.workspaceFolders ?? []).filter((f) => f.uri.scheme === "file");
    const active = vscode.window.activeTextEditor?.document.uri;
    const owner = active && vscode.workspace.getWorkspaceFolder(active);
    const folder =
      folders.length > 1 && !(owner && folders.includes(owner))
        ? await vscode.window.showWorkspaceFolderPick({ placeHolder: "Folder to analyze" })
        : (owner ?? folders[0]);
    if (!folder) throw new Hint(folders.length ? "No folder was chosen." : "Open a folder to analyze it.");
    return folder.uri.fsPath;
  }

  /** The file in the active editor as the engine names it. */
  function activeFile(overview: Overview, editor: vscode.TextEditor | undefined) {
    if (editor?.document.uri.scheme !== "file") throw new Hint("Open a source file first.");
    let path = editor.document.uri.fsPath;
    try {
      path = realpathSync.native(path);
    } catch {
      // Not saved yet, which is reported below.
    }
    const file = relative(realpathSync.native(overview.root), path).split(sep).join("/");
    if (!file || file.startsWith("../")) throw new Hint("This file is outside the analyzed folder.");
    return { file, line: editor.selection.active.line + 1 };
  }

  async function locate(editor: vscode.TextEditor | undefined, overview: Overview, wholeFile: boolean): Promise<Hit> {
    const { file, line } = activeFile(overview, editor);
    if (editor?.document.isDirty) {
      void vscode.window.setStatusBarMessage("CodeAtlas uses the saved version of this file.", 5000);
    }
    const { node } = await session.call("locate", { file, line });
    if (!node) throw new Hint(`${file} is not part of the analysis.`);
    return wholeFile ? { ...node, id: file, label: file } : node;
  }

  const commands: Record<string, () => Promise<unknown>> = {
    async analyzeWorkspace() {
      const { summary } = await session.refresh(await pickFolder());
      const text = `CodeAtlas: ${count(summary.source_files, "file")}, ${count(summary.symbols, "symbol")}, ${count(summary.cycles, "circular dependency").replace("dependencys", "dependencies")}.`;
      void vscode.window.showInformationMessage(text, "Open Graph").then((answer) => {
        if (answer) void vscode.commands.executeCommand("codeatlas.openGraph");
      });
      return summary;
    },

    async openGraph() {
      await session.open(await pickFolder());
      await panel.show();
    },

    async showFileDependencies() {
      const editor = vscode.window.activeTextEditor;
      const overview = await session.open(await pickFolder());
      const { id } = await locate(editor, overview, true);
      const { incoming, outgoing } = await session.call("inspect", { id });
      const row = (edge: Edge, end: "source" | "target"): Choice => ({
        label: edge[end],
        description: words(edge.kind) + (edge.resolution === "resolved" ? "" : ` (${edge.resolution})`),
        detail: `${edge.location.file}:${edge.location.range.start.line}`,
        location: edge.location,
      });
      await choose(`Dependencies of ${id}`, [
        { label: "$(type-hierarchy) Show in graph", focus: id },
        separator(`Depends on ${outgoing.length}`),
        ...outgoing.map((e) => row(e, "target")),
        separator(`Used by ${incoming.length}`),
        ...incoming.map((e) => row(e, "source")),
      ]);
    },

    async analyzeSymbolImpact() {
      const editor = vscode.window.activeTextEditor;
      const overview = await session.open(await pickFolder());
      const target = await locate(editor, overview, false);
      const { report } = await session.call("impact", { target: target.id });
      const rows = (direct: boolean): Choice[] =>
        report.affected
          .filter((a) => a.direct === direct)
          .map((a) => ({
            label: a.label,
            description: `${words(a.kind)}, ${a.group}${a.confidence === "resolved" ? "" : `, ${a.confidence}`}`,
            detail: a.explanation,
            location: a.location ?? null,
          }));
      await choose(`May be affected by a change to ${target.label}`, [
        { label: "$(type-hierarchy) Show in graph", focus: target.id },
        separator(count(report.direct_count, "direct dependent")),
        ...rows(true),
        separator(count(report.indirect_count, "indirect dependent")),
        ...rows(false),
      ]);
    },

    async detectCycles() {
      await session.open(await pickFolder());
      const { diagnostics } = await session.call("diagnostics", null);
      const cycles = diagnostics.filter((d) => d.kind === "circular_dependency");
      if (!cycles.length) {
        void vscode.window.showInformationMessage("CodeAtlas: no circular dependencies were found.");
        return;
      }
      await choose(
        "Circular dependencies",
        cycles.map((c) => ({
          label: c.message.replace(/^Circular dependency: /, ""),
          detail: `${c.location.file}:${c.location.range.start.line}`,
          location: c.location,
        })),
      );
    },

    async refreshIndex() {
      const { summary } = await session.refresh(await pickFolder());
      void vscode.window.setStatusBarMessage(`CodeAtlas: ${count(summary.source_files, "file")} up to date.`, 5000);
    },
  };

  const run = (command: () => Promise<unknown>) => async () => {
    try {
      return await command();
    } catch (error) {
      if (isCancelled(error)) return;
      const message = error instanceof Error ? error.message : String(error);
      if (error instanceof Hint) void vscode.window.showInformationMessage(`CodeAtlas: ${message}`);
      else void vscode.window.showErrorMessage(`CodeAtlas: ${message}`);
    }
  };

  context.subscriptions.push(
    session,
    panel,
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("codeatlas")) void run(() => session.applySettings(event))();
    }),
    ...Object.entries(commands).map(([name, command]) => vscode.commands.registerCommand(`codeatlas.${name}`, run(command))),
  );
}
