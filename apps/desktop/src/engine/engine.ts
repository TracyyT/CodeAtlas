import type { Event, Method, ParamsOf, ResultOf } from "@codeatlas/shared-types";

/** A failed request, with a code that tells its kind. */
export class EngineError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
    this.name = "EngineError";
  }
}

export type Arguments<M extends Method> = ParamsOf<M> extends null ? [params?: null] : [params: ParamsOf<M>];

/** Everything the interface needs from its host. */
export interface Engine {
  call<M extends Method>(method: M, ...args: [...Arguments<M>, signal?: AbortSignal]): Promise<ResultOf<M>>;
  subscribe(listener: (event: Event) => void): () => void;
  /** Asks for a directory. Hosts without a dialog return `undefined`. */
  pickFolder(): Promise<string | null | undefined>;
  samplePath(): Promise<string | null>;
  reveal?(file: string): Promise<void>;
  openInEditor?(file: string, line: number): Promise<void>;
}

export interface Wire {
  send(id: number, message: { method: string; params?: unknown }): Promise<unknown>;
  cancel(id: number): void;
}

/** Adds numbering and cancellation to a transport. */
export function createCall(wire: Wire): Engine["call"] {
  let last = 0;
  return async (method, ...args) => {
    const [params, signal] = args as unknown as [unknown, AbortSignal | undefined];
    const id = ++last;
    const abort = () => wire.cancel(id);
    signal?.addEventListener("abort", abort, { once: true });
    try {
      if (signal?.aborted) throw new EngineError("cancelled", "The request was cancelled");
      return (await wire.send(id, params == null ? { method } : { method, params })) as never;
    } finally {
      signal?.removeEventListener("abort", abort);
    }
  };
}

export function toEngineError(error: unknown): EngineError {
  if (error instanceof EngineError) return error;
  if (typeof error === "object" && error !== null && "message" in error) {
    const { code, message } = error as { code?: unknown; message: unknown };
    return new EngineError(typeof code === "string" ? code : "internal", String(message));
  }
  return new EngineError("internal", String(error));
}

let current: Engine | undefined;

export function setEngine(engine: Engine) {
  current = engine;
}

export function engine(): Engine {
  if (!current) throw new Error("The engine is not connected");
  return current;
}
