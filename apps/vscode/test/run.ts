// Runs the suite in a separate VS Code with its own profile, so nothing of an
// installed one is read or changed.
import { runTests } from "@vscode/test-electron";
import { cpSync, existsSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const extension = join(dirname(fileURLToPath(import.meta.url)), "..");
const root = join(extension, "../..");
const name = process.platform === "win32" ? "codeatlas.exe" : "codeatlas";
const engine = join(root, "target/release", name);
if (!existsSync(engine)) throw new Error("Build the engine first: cargo build --release -p codeatlas-cli");

const scratch = realpathSync(mkdtempSync(join(tmpdir(), "atlas-")));
const workspace = join(scratch, "webapp");
cpSync(join(root, "fixtures/typescript/webapp"), workspace, { recursive: true });
try {
  await runTests({
    version: process.env["VSCODE_VERSION"] ?? "stable",
    extensionDevelopmentPath: extension,
    extensionTestsPath: join(extension, "out/suite.js"),
    extensionTestsEnv: { CODEATLAS_TEST_ENGINE: engine },
    launchArgs: [
      workspace,
      "--disable-extensions",
      "--disable-workspace-trust",
      "--skip-welcome",
      `--user-data-dir=${join(scratch, "u")}`,
      `--extensions-dir=${join(scratch, "e")}`,
    ],
  });
} finally {
  rmSync(scratch, { recursive: true, force: true, maxRetries: 5 });
}
