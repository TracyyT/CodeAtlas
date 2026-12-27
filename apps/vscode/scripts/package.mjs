// Builds a package for this computer, with the engine inside. Nothing is
// published. Build the engine first: cargo build --release -p codeatlas-cli
import { createVSIX } from "@vscode/vsce";
import { copyFileSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import "./build.mjs";

const extension = join(dirname(fileURLToPath(import.meta.url)), "..");
const repository = join(extension, "../..");
const binary = process.platform === "win32" ? "codeatlas.exe" : "codeatlas";
const engine = join(repository, "target/release", binary);
if (!existsSync(engine)) throw new Error("Build the engine first: cargo build --release -p codeatlas-cli");

const target = `${process.platform}-${process.arch}`;
const packagePath = join(extension, `codeatlas-${target}.vsix`);
rmSync(join(extension, "bin"), { recursive: true, force: true });
mkdirSync(join(extension, "bin"));
copyFileSync(engine, join(extension, "bin", binary));
copyFileSync(join(repository, "LICENSE"), join(extension, "LICENSE"));
copyFileSync(join(repository, "licenses/command-line.txt"), join(extension, "THIRD_PARTY_LICENSES.txt"));
await createVSIX({ cwd: extension, target, packagePath, dependencies: false });
console.log(packagePath);
