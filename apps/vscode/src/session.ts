import type { Diagnostic, Event, Method, Overview, ParamsOf, ResultOf, Severity } from "@codeatlas/shared-types";
import { existsSync } from "node:fs";
import { join } from "node:path";
import * as vscode from "vscode";
import { EngineClient, EngineError } from "./client.ts";
import { Locations } from "./location.ts";

const SEVERITY: Record<Severity, vscode.DiagnosticSeverity> = {
  error: vscode.DiagnosticSeverity.Error,
  warning: vscode.DiagnosticSeverity.Warning,
  info: vscode.DiagnosticSeverity.Information,
};

const settings = () => vscode.workspace.getConfiguration("codeatlas");

/** Owns the engine process and the analysis of one workspace folder. */
export class Session implements vscode.Disposable {
  readonly #extension: string;
  readonly #problems = vscode.languages.createDiagnosticCollection("codeatlas");
  readonly #status = vscode.window.createStatusBarItem("codeatlas.status", vscode.StatusBarAlignment.Left);
  readonly #changed = new vscode.EventEmitter<void>();
  /** Fires when there are new results. */
  readonly onChanged = this.#changed.event;
  #client: EngineClient | undefined;
  #folder: string | undefined;
  #overview: Overview | undefined;
  #progress: ((event: Event) => void) | undefined;

  constructor(extension: string) {
    this.#extension = extension;
    this.#status.name = "CodeAtlas";
    this.#status.command = "codeatlas.openGraph";
  }

  get overview() {
    return this.#overview;
  }

  /**
   * The analyzed folder as the editor names it. The engine reports a resolved
   * path instead, which the editor would treat as a different place.
   */
  get folder() {
    return this.#folder;
  }

  #program(): string {
    const chosen = settings().get<string>("enginePath");
    if (chosen) return chosen;
    const bundled = join(this.#extension, "bin", process.platform === "win32" ? "codeatlas.exe" : "codeatlas");
    return existsSync(bundled) ? bundled : "codeatlas";
  }

  #connect(): EngineClient {
    this.#client ??= new EngineClient(
      this.#program(),
      (event) => this.#receive(event),
      () => this.#reset(),
    );
    return this.#client;
  }

  #reset() {
    this.#client = undefined;
    this.#folder = undefined;
    this.#overview = undefined;
    this.#problems.clear();
    this.#status.hide();
  }

  #receive(event: Event) {
    if (event.event === "progress") {
      this.#progress?.(event);
    } else if (event.event === "update_failed") {
      this.#status.text = "$(warning) CodeAtlas";
      this.#status.tooltip = `The last change could not be analyzed: ${event.message}`;
    } else {
      this.call("overview", null).then(
        (overview) => this.#install(overview),
        () => undefined, // The engine stopped, which was handled above.
      );
    }
  }

  call<M extends Method>(method: M, params: ParamsOf<M>, signal?: AbortSignal): Promise<ResultOf<M>> {
    return this.#connect().call(method, params, signal);
  }

  /** Runs one request with a progress notification that can cancel it. */
  #withProgress(title: string, run: (signal: AbortSignal) => Promise<Overview>): Thenable<Overview> {
    return vscode.window.withProgress(
      { location: vscode.ProgressLocation.Notification, title, cancellable: true },
      async (progress, token) => {
        const controller = new AbortController();
        token.onCancellationRequested(() => controller.abort());
        let done = 0;
        this.#progress = (event) => {
          if (event.event !== "progress" || !event.total) return;
          const next = (event.done / event.total) * 100;
          progress.report({ message: `${event.done} of ${event.total} files`, increment: Math.max(0, next - done) });
          done = Math.max(done, next);
        };
        try {
          return await run(controller.signal);
        } finally {
          this.#progress = undefined;
        }
      },
    );
  }

  /** Analyzes a folder unless its results are already there. */
  async open(folder: string): Promise<Overview> {
    if (this.#overview && this.#folder === folder) return this.#overview;
    let overview = await this.#withProgress("CodeAtlas: analyzing", (signal) => this.call("open", { path: folder }, signal));
    this.#folder = folder;
    if (settings().get<boolean>("autoRefresh")) overview = await this.call("watch", { enabled: true });
    await this.#install(overview);
    return overview;
  }

  async refresh(folder: string): Promise<Overview> {
    if (!this.#overview || this.#folder !== folder) return this.open(folder);
    const overview = await this.#withProgress("CodeAtlas: refreshing", (signal) => this.call("refresh", null, signal));
    await this.#install(overview);
    return overview;
  }

  async #install(overview: Overview) {
    // Events and answers may overlap; older results never replace newer ones.
    if (this.#overview?.root === overview.root && this.#overview.generation > overview.generation) return;
    this.#overview = overview;
    this.#status.text = "$(type-hierarchy) CodeAtlas";
    this.#status.tooltip = `${overview.name}: ${overview.summary.source_files} files, ${overview.summary.symbols} symbols. Open the architecture graph.`;
    this.#status.show();
    await this.showProblems();
    this.#changed.fire();
  }

  async showProblems() {
    const folder = this.#folder;
    if (folder === undefined || !settings().get<boolean>("diagnostics")) {
      this.#problems.clear();
      return;
    }
    const { diagnostics } = await this.call("diagnostics", null);
    const locations = new Locations(folder);
    const byFile = new Map<string, vscode.Diagnostic[]>();
    for (const diagnostic of diagnostics) {
      const { file } = diagnostic.location;
      byFile.set(file, [...(byFile.get(file) ?? []), problem(diagnostic, locations)]);
    }
    this.#problems.clear();
    this.#problems.set([...byFile].map(([file, problems]) => [locations.uri(file), problems]));
  }

  async applySettings(event: vscode.ConfigurationChangeEvent) {
    if (event.affectsConfiguration("codeatlas.enginePath")) {
      const client = this.#client;
      this.#reset();
      client?.dispose();
    } else if (this.#overview) {
      if (event.affectsConfiguration("codeatlas.autoRefresh")) {
        await this.call("watch", { enabled: settings().get<boolean>("autoRefresh") ?? true });
      }
      if (event.affectsConfiguration("codeatlas.diagnostics")) await this.showProblems();
    }
  }

  dispose() {
    this.#client?.dispose();
    this.#problems.dispose();
    this.#status.dispose();
    this.#changed.dispose();
  }
}

function problem(diagnostic: Diagnostic, locations: Locations): vscode.Diagnostic {
  const result = new vscode.Diagnostic(
    locations.range(diagnostic.location),
    diagnostic.message,
    SEVERITY[diagnostic.severity],
  );
  result.source = "codeatlas";
  result.code = diagnostic.kind;
  result.relatedInformation = (diagnostic.related ?? []).map(
    ({ location, message }) =>
      new vscode.DiagnosticRelatedInformation(new vscode.Location(locations.uri(location.file), locations.range(location)), message),
  );
  return result;
}

export function isCancelled(error: unknown): boolean {
  return error instanceof EngineError && error.code === "cancelled";
}
