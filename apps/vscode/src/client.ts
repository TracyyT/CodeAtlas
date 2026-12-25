import type { Event, Method, ParamsOf, ResultOf } from "@codeatlas/shared-types";
import { type ChildProcessByStdio, spawn } from "node:child_process";
import { createInterface } from "node:readline";
import type { Readable, Writable } from "node:stream";

export class EngineError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

interface Pending {
  resolve: (result: never) => void;
  reject: (error: EngineError) => void;
}

interface Message {
  id?: number | null;
  result?: unknown;
  error?: { code: string; message: string };
}

/** Talks to one `codeatlas serve` process over its standard streams. */
export class EngineClient {
  readonly #process: ChildProcessByStdio<Writable, Readable, Readable>;
  readonly #pending = new Map<number, Pending>();
  #next = 1;
  #ended: EngineError | undefined;

  constructor(program: string, onEvent: (event: Event) => void, onExit: () => void) {
    this.#process = spawn(program, ["serve"], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    let complaint = "";
    this.#process.stderr.on("data", (chunk: Buffer) => (complaint = (complaint + chunk.toString()).slice(-500)));
    const end = (message: string) => {
      if (this.#ended) return;
      this.#ended = new EngineError("stopped", message);
      for (const { reject } of this.#pending.values()) reject(this.#ended);
      this.#pending.clear();
      onExit();
    };
    this.#process.on("error", (error) => end(`The engine could not be started: ${error.message}`));
    this.#process.on("close", () => end(["The engine stopped.", complaint.trim()].filter(Boolean).join(" ")));
    // Writing to a process that just ended is reported by the events above.
    this.#process.stdin.on("error", () => undefined);
    createInterface({ input: this.#process.stdout }).on("line", (line) => {
      let message: Message;
      try {
        message = JSON.parse(line) as Message;
      } catch {
        end("The engine sent an unreadable answer.");
        this.#process.kill();
        return;
      }
      if ("event" in message) onEvent(message as unknown as Event);
      else this.#settle(message);
    });
  }

  #settle({ id, result, error }: Message) {
    const pending = this.#pending.get(id ?? 0);
    if (!pending) return;
    this.#pending.delete(id ?? 0);
    if (error) pending.reject(new EngineError(error.code, error.message));
    else pending.resolve(result as never);
  }

  call<M extends Method>(method: M, params: ParamsOf<M>, signal?: AbortSignal): Promise<ResultOf<M>> {
    if (this.#ended) return Promise.reject(this.#ended);
    if (signal?.aborted) return Promise.reject(new EngineError("cancelled", "cancelled"));
    const id = this.#next++;
    const cancel = () => this.#send({ id, method: "cancel" });
    signal?.addEventListener("abort", cancel, { once: true });
    return new Promise<ResultOf<M>>((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      this.#send({ id, method, ...(params === null ? {} : { params }) });
    }).finally(() => signal?.removeEventListener("abort", cancel));
  }

  #send(message: object) {
    this.#process.stdin.write(`${JSON.stringify(message)}\n`);
  }

  /** The engine ends by itself when its input closes; this does not wait. */
  dispose() {
    this.#process.stdin.end();
    this.#process.kill();
  }
}
