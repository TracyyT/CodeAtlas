import { type ChildProcessByStdio, spawn } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import type { Readable, Writable } from "node:stream";
import { fileURLToPath } from "node:url";
import type { Connect, Plugin } from "vite";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const binary = process.platform === "win32" ? "codeatlas.exe" : "codeatlas";

function engineBinary(): string {
  const chosen = process.env["CODEATLAS_BIN"];
  if (chosen) return chosen;
  const modified = (path: string) => statSync(path).mtimeMs;
  const [found] = ["release", "debug"]
    .map((profile) => join(root, "target", profile, binary))
    .filter((path) => existsSync(path))
    .sort((a, b) => modified(b) - modified(a));
  if (!found) throw new Error("Build the engine first: cargo build -p codeatlas-cli");
  return found;
}

/** The policy of the packaged application, so that tests run under it. */
function contentSecurityPolicy(): string {
  const config = JSON.parse(readFileSync(join(here, "src-tauri/tauri.conf.json"), "utf8")) as {
    app: { security: { csp: string } };
  };
  return config.app.security.csp.replace("ipc: http://ipc.localhost", "'self'");
}

interface Session {
  engine: ChildProcessByStdio<Writable, Readable, null>;
  waiting: Map<number, ServerResponse>;
}

/** Gives every page its own engine process, which ends with the page. */
export function engineBridge(): Plugin {
  const sessions = new Map<string, Session>();

  const connect = (id: string, response: ServerResponse) => {
    const engine = spawn(engineBinary(), ["serve", "--no-cache"], { stdio: ["pipe", "pipe", "inherit"] });
    const session: Session = { engine, waiting: new Map() };
    sessions.set(id, session);
    response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
    response.write(": connected\n\n");
    createInterface({ input: engine.stdout }).on("line", (line) => {
      const message = JSON.parse(line) as { id?: number };
      if (message.id === undefined) {
        response.write(`data: ${line}\n\n`);
        return;
      }
      session.waiting.get(message.id)?.end(line);
      session.waiting.delete(message.id);
    });
    engine.on("exit", () => {
      const error = { code: "internal", message: "The engine stopped" };
      for (const pending of session.waiting.values()) pending.end(JSON.stringify({ error }));
      session.waiting.clear();
      sessions.delete(id);
    });
    response.on("close", () => {
      sessions.delete(id);
      engine.kill();
    });
  };

  const handle = (request: IncomingMessage, response: ServerResponse) => {
    const url = new URL(request.url ?? "/", "http://localhost");
    const id = url.searchParams.get("session") ?? "";
    if (url.pathname === "/sample") {
      response.end(JSON.stringify(join(root, "fixtures/typescript/webapp")));
      return;
    }
    if (url.pathname === "/events") {
      connect(id, response);
      return;
    }
    // Other sites cannot send this header without a preflight, which fails.
    if (request.method !== "POST" || request.headers["x-codeatlas"] !== "1") {
      response.writeHead(403).end();
      return;
    }
    let body = "";
    request.on("data", (chunk: Buffer) => (body += chunk.toString()));
    request.on("end", () => {
      const session = sessions.get(id);
      if (!session) {
        response.writeHead(409).end();
        return;
      }
      const message = JSON.parse(body) as { id: number; method: string };
      if (message.method === "cancel") response.end("{}");
      else session.waiting.set(message.id, response);
      session.engine.stdin.write(`${JSON.stringify(message)}\n`);
    });
  };

  const install = (middlewares: Connect.Server) => middlewares.use("/__engine", handle);
  return {
    name: "codeatlas-engine-bridge",
    configureServer: (server) => void install(server.middlewares),
    configurePreviewServer: (server) => {
      const policy = contentSecurityPolicy();
      server.middlewares.use((_request, response, next) => {
        response.setHeader("content-security-policy", policy);
        next();
      });
      install(server.middlewares);
    },
  };
}
