// Collects the license texts of everything the programs contain. With --check,
// fails when the committed files are out of date.
//
// A package without a license text, or under a license that is not in ACCEPTED,
// is an error, so that somebody looks at it before it is distributed.
import { execFile } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const run = promisify(execFile);

const PRODUCTS = [
  {
    file: "licenses/command-line.txt",
    title: "the CodeAtlas command line and VS Code extension",
    manifest: "Cargo.toml",
    crate: "codeatlas-cli",
    npm: "apps/vscode",
  },
  {
    file: "licenses/desktop.txt",
    title: "the CodeAtlas desktop application",
    manifest: "apps/desktop/src-tauri/Cargo.toml",
    crate: "codeatlas-desktop",
    npm: "apps/desktop",
  },
];

// One list covers every system, so the result does not depend on this one.
const TARGETS = [
  "aarch64-apple-darwin",
  "x86_64-apple-darwin",
  "aarch64-unknown-linux-gnu",
  "x86_64-unknown-linux-gnu",
  "aarch64-pc-windows-msvc",
  "x86_64-pc-windows-msvc",
];

const ACCEPTED = new Set([
  "0BSD",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "CC0-1.0",
  "EPL-2.0",
  "ISC",
  "MIT",
  "MIT-0",
  "MPL-2.0",
  "Unicode-3.0",
  "Unlicense",
  "Zlib",
]);

/** Texts for packages that were published without one, from `licenses/extra`. */
const MISSING = {
  "alloc-stdlib": "alloc-stdlib.txt",
  block2: "objc2.txt",
  dispatch2: "objc2.txt",
  dlopen2: "dlopen2.txt",
  dlopen2_derive: "dlopen2.txt",
  objc2: "objc2.txt",
  "objc2-app-kit": "objc2.txt",
  "objc2-core-foundation": "objc2.txt",
  "objc2-core-graphics": "objc2.txt",
  "objc2-core-services": "objc2.txt",
  "objc2-encode": "objc2.txt",
  "objc2-exception-helper": "objc2.txt",
  "objc2-foundation": "objc2.txt",
  "objc2-io-surface": "objc2.txt",
  "objc2-web-kit": "objc2.txt",
  "react-compiler-runtime": "react-compiler-runtime.txt",
  "tree-sitter-typescript": "tree-sitter-typescript.txt",
  "unic-char-property": "unic.txt",
  "unic-char-range": "unic.txt",
  "unic-common": "unic.txt",
  "unic-ucd-ident": "unic.txt",
  "unic-ucd-version": "unic.txt",
  "webview2-com": "webview2-com.txt",
  "webview2-com-macros": "webview2-com.txt",
  "webview2-com-sys": "webview2-com.txt",
};

/** Parts of other projects inside a package that does not mention their terms. */
const EMBEDDED = {
  "webview2-com-sys": {
    name: "Microsoft WebView2 SDK loader",
    version: "1.0.3650.58",
    license: "BSD-3-Clause",
    url: "https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3650.58",
    text: "webview2-sdk.txt",
  },
};

const STANDARD_LIBRARY = {
  name: "Rust standard library",
  version: "",
  license: "MIT OR Apache-2.0",
  url: "https://github.com/rust-lang/rust",
  texts: [extra("rust-standard-library.txt")],
};

const problems = [];
const used = new Set(["rust-standard-library.txt"]);

function extra(name) {
  return readFileSync(join(root, "licenses/extra", name), "utf8");
}

/** Evaluates an SPDX expression. AND binds tighter than OR; `/` is an old OR. */
function accepted(expression) {
  const tokens = expression
    .replace(/\s*\/\s*/g, " OR ")
    .replace(/\s+WITH\s+/g, "_WITH_")
    .match(/[()]|[^\s()]+/g);
  let i = 0;
  const atom = () => {
    const token = tokens[i++];
    if (token !== "(") return ACCEPTED.has(token?.replace("_WITH_", " WITH "));
    const result = or();
    i++;
    return result;
  };
  const chain = (operator, next) => () => {
    let results = [next()];
    while (tokens[i] === operator) {
      i++;
      results.push(next());
    }
    return operator === "AND" ? results.every(Boolean) : results.some(Boolean);
  };
  const and = chain("AND", atom);
  const or = chain("OR", and);
  return or() && i === tokens.length;
}

/** License files at the top of a package, and those next to copied sources. */
function licenseTexts(directory) {
  const names = /^(licen[sc]e|copying|copyright|notice|unlicense)/i;
  const found = [];
  const visit = (folder, deep) => {
    for (const entry of readdirSync(folder, { withFileTypes: true })) {
      const path = join(folder, entry.name);
      if (entry.isDirectory()) {
        if (deep || entry.name === "src") visit(path, true);
      } else if (names.test(entry.name) && !/\.(rs|js|ts|spdx)$/.test(entry.name)) {
        found.push(path);
      }
    }
  };
  visit(directory, false);
  const order = (path) => relative(directory, path).replaceAll("\\", "/");
  return found.sort((a, b) => (order(a) < order(b) ? -1 : 1)).map((path) => readFileSync(path, "utf8"));
}

function describe({ name, version, license, url, directory }) {
  if (!license || !accepted(license)) problems.push(`${name} ${version}: license ${license ?? "unknown"} is not accepted`);
  const texts = licenseTexts(directory);
  if (!texts.length) {
    const file = MISSING[name];
    if (file) {
      used.add(file);
      texts.push(extra(file));
    } else {
      problems.push(`${name} ${version}: no license text; add one to licenses/extra`);
    }
  }
  const result = [{ name, version, license, url, texts }];
  const embedded = EMBEDDED[name];
  if (embedded) {
    used.add(embedded.text);
    result.push({ ...embedded, texts: [extra(embedded.text)] });
  }
  return result;
}

/** Crates that are linked into the program: no build tools, macros, or tests. */
async function crates({ manifest, crate }) {
  const cargo = async (...args) => {
    const { stdout } = await run("cargo", [...args, "--locked", "--manifest-path", manifest], { cwd: root, maxBuffer: 256 * 1024 * 1024 });
    return stdout;
  };
  // Only `cargo tree` leaves out features that build tools alone turn on.
  const tree = (target) =>
    cargo("tree", "-p", crate, "--target", target, "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}");
  const [metadata, ...trees] = await Promise.all([cargo("metadata", "--format-version", "1"), ...TARGETS.map(tree)]);
  const linked = new Set(trees.flatMap((text) => text.split(/\r?\n/)).map((line) => line.split(" ").slice(0, 2).join(" ")));
  return JSON.parse(metadata)
    .packages.filter(({ name, version, source }) => source && linked.has(`${name} v${version}`))
    .map(({ name, version, license, manifest_path }) => ({
      name,
      version,
      license,
      url: `https://crates.io/crates/${name}/${version}`,
      directory: dirname(manifest_path),
    }));
}

/** Runtime dependencies of one npm workspace, as recorded in the lock file. */
function npmPackages(workspace) {
  const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")).packages;
  const locate = (from, name) => {
    for (let base = from; ; base = base.includes("/node_modules/") ? base.slice(0, base.lastIndexOf("/node_modules/")) : "") {
      const path = `${base ? `${base}/` : ""}node_modules/${name}`;
      if (lock[path]) return path;
      if (!base) throw new Error(`${name} is not in package-lock.json`);
    }
  };
  const found = new Map();
  const visit = (from) => {
    for (const name of Object.keys(lock[from].dependencies ?? {})) {
      const path = locate(from, name);
      // Type declarations and our own packages leave nothing to license.
      if (found.has(path) || lock[path].link || name.startsWith("@types/")) continue;
      const { version, license } = lock[path];
      const directory = join(root, path);
      if (!existsSync(directory)) throw new Error("Run `npm ci` first.");
      found.set(path, { name, version, license, url: `https://www.npmjs.com/package/${name}/v/${version}`, directory });
      visit(path);
    }
  };
  visit(workspace);
  return [...found.values()];
}

function render(title, packages) {
  const line = "=".repeat(80);
  const texts = new Map();
  for (const item of packages) {
    const label = `${item.name} ${item.version}`.trim();
    for (const raw of item.texts) {
      const text = raw.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(/[ \t]+$/gm, "").replace(/^\n+|\n+$/g, "");
      const key = text.replace(/\s+/g, " ").toLowerCase();
      if (!texts.has(key)) texts.set(key, { text, users: new Set() });
      texts.get(key).users.add(label);
    }
  }
  const list = packages.map((p) => `${p.name} ${p.version}`.trim() + `\n  ${p.license}\n  ${p.url}`);
  const sections = [...texts.values()].map(({ text, users }) => `${line}\nUsed by: ${[...users].join(", ")}\n${line}\n\n${text}\n`);
  return [
    `Third-party software in ${title}\n`,
    "Generated by `npm run licenses`. Do not edit.\n",
    "The programs for Linux, macOS, and Windows contain different parts of this\nlist. The address of each package leads to its source code. The license texts\nfollow the list.\n",
    `${list.join("\n")}\n`,
    ...sections,
  ].join("\n");
}

const check = process.argv.includes("--check");
const outputs = await Promise.all(
  PRODUCTS.map(async (product) => {
    const packages = [...(await crates(product)), ...npmPackages(product.npm)].flatMap(describe);
    packages.push(STANDARD_LIBRARY);
    const key = (p) => `${p.name.toLowerCase()} ${p.version} ${p.url}`;
    packages.sort((a, b) => (key(a) < key(b) ? -1 : 1));
    return { file: product.file, count: packages.length, text: render(product.title, packages) };
  }),
);

for (const name of readdirSync(join(root, "licenses/extra"))) {
  if (!used.has(name)) problems.push(`licenses/extra/${name} is no longer needed`);
}
for (const { file, count, text } of outputs) {
  const path = join(root, file);
  if (problems.length) break;
  if (!check) {
    writeFileSync(path, text);
    console.log(`${file}: ${count} packages`);
  } else if (!existsSync(path) || readFileSync(path, "utf8").replaceAll("\r\n", "\n") !== text) {
    problems.push(`${file} is out of date; run \`npm run licenses\``);
  }
}
for (const problem of problems) console.error(problem);
process.exitCode = problems.length ? 1 : 0;
