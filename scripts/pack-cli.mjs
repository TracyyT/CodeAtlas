// Packs the command line with its licenses into `target/packages`. Build it
// first: cargo build --release -p codeatlas-cli
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const windows = process.platform === "win32";
const program = windows ? "codeatlas.exe" : "codeatlas";

const reported = execFileSync(join(root, "target/release", program), ["--version"], { encoding: "utf8" }).trim();
const version = reported.split(" ")[1];
for (const file of ["apps/desktop/src-tauri/tauri.conf.json", "apps/vscode/package.json"]) {
  const other = JSON.parse(readFileSync(join(root, file), "utf8")).version;
  if (other !== version) throw new Error(`${file} has version ${other}, but the engine has ${version}`);
}
const tag = process.env["GITHUB_REF_TYPE"] === "tag" ? process.env["GITHUB_REF_NAME"] : undefined;
if (tag && tag !== `v${version}`) throw new Error(`The tag ${tag} does not match version ${version}`);

const system = { darwin: "macos", linux: "linux", win32: "windows" }[process.platform];
const name = `codeatlas-${version}-${system}-${process.arch}`;
const packages = join(root, "target/packages");
rmSync(packages, { recursive: true, force: true });
mkdirSync(join(packages, name), { recursive: true });
for (const [from, to] of [
  [`target/release/${program}`, program],
  ["LICENSE", "LICENSE.txt"],
  ["THIRD_PARTY_NOTICES.md", "THIRD_PARTY_NOTICES.md"],
  ["licenses/command-line.txt", "THIRD_PARTY_LICENSES.txt"],
]) {
  copyFileSync(join(root, from), join(packages, name, to));
}
const archive = `${name}.${windows ? "zip" : "tar.gz"}`;
// The tar of Windows chooses the format from the name; another one may be on the path.
const tar = windows ? join(process.env["SystemRoot"], "System32/tar.exe") : "tar";
execFileSync(tar, windows ? ["-a", "-cf", archive, name] : ["-czf", archive, name], { cwd: packages, stdio: "inherit" });
rmSync(join(packages, name), { recursive: true });
console.log(archive);
