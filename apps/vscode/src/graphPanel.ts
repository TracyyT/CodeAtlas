import { randomBytes } from "node:crypto";
import * as vscode from "vscode";
import type { Session } from "./session.ts";

/** What the page may ask for. */
export function isOpenRequest(message: unknown): message is { type: "open"; file: string; line: number } {
  const { type, file, line } = (message ?? {}) as Record<string, unknown>;
  return type === "open" && typeof file === "string" && Number.isSafeInteger(line) && (line as number) > 0;
}

export class GraphPanel implements vscode.Disposable {
  readonly #session: Session;
  readonly #openFile: (file: string, line: number) => Promise<void>;
  readonly #subscription: vscode.Disposable;
  #panel: vscode.WebviewPanel | undefined;

  constructor(session: Session, openFile: (file: string, line: number) => Promise<void>) {
    this.#session = session;
    this.#openFile = openFile;
    this.#subscription = session.onChanged(() => {
      if (this.#panel) this.#render(null).catch(() => undefined);
    });
  }

  async show(focus: string | null = null) {
    if (!this.#panel) {
      const panel = vscode.window.createWebviewPanel("codeatlas.graph", "CodeAtlas", vscode.ViewColumn.Beside, {
        enableScripts: true,
        localResourceRoots: [],
      });
      panel.onDidDispose(() => (this.#panel = undefined));
      panel.webview.onDidReceiveMessage((message: unknown) => {
        if (isOpenRequest(message)) void this.#openFile(message.file, message.line);
      });
      this.#panel = panel;
    }
    this.#panel.reveal(undefined, true);
    await this.#render(focus);
  }

  /** The page restores its own state unless something is to be focused. */
  async #render(focus: string | null) {
    const { html } = await this.#session.call("page", { nonce: randomBytes(16).toString("hex"), focus });
    if (this.#panel) this.#panel.webview.html = html;
  }

  dispose() {
    this.#subscription.dispose();
    this.#panel?.dispose();
  }
}
