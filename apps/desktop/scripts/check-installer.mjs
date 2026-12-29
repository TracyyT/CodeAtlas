// Installs what `tauri build` produced, checks its files, and starts it.
//
// On Linux and Windows this really installs the application, so it runs only in
// CI there. On macOS it uses a temporary copy.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const desktop = join(dirname(fileURLToPath(import.meta.url)), "..");
const bundles = join(desktop, "src-tauri/target/release/bundle");
const screenshot = join(desktop, "test-results/installed.png");
const FILES = ["LICENSE.txt", "THIRD_PARTY_LICENSES.txt", "THIRD_PARTY_NOTICES.md", "sample/src/main.ts"];

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const run = (program, args) => execFileSync(program, args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });

function installer(folder, extension) {
  const names = readdirSync(join(bundles, folder)).filter((name) => name.endsWith(extension));
  if (names.length !== 1) throw new Error(`expected one ${extension} file, found ${names.length}`);
  const path = join(bundles, folder, names[0]);
  console.log(`${names[0]}: ${(statSync(path).size / 1e6).toFixed(1)} MB`);
  return path;
}

function requireFiles(folder) {
  for (const file of FILES) if (!existsSync(join(folder, file))) throw new Error(`${file} is not installed`);
}

/**
 * Starts the application and stops it again. `webView` tells whether the process
 * that draws the interface exists, and `capture` takes a picture of the screen.
 */
async function start(program, { webView, capture, processes } = {}) {
  let output = "";
  let early;
  const child = spawn(program, [], { stdio: ["ignore", "ignore", "pipe"] });
  child.stderr.on("data", (data) => (output += data));
  const ended = new Promise((resolve) => {
    child.on("error", (error) => resolve(error.message));
    child.on("exit", (code, signal) => resolve(`exited with ${code ?? signal}`));
  }).then((reason) => (early = reason));
  const wait = async (ms) => {
    await Promise.race([ended, sleep(ms)]);
    if (early) throw new Error(`The application did not keep running: ${early}\n${output}`);
  };
  const picture = () => {
    mkdirSync(dirname(screenshot), { recursive: true });
    capture?.();
  };
  try {
    const started = Date.now();
    while (webView && !webView()) {
      if (Date.now() - started > 60_000) {
        picture();
        throw new Error(`The web view did not start.\n${output}\n${processes?.() ?? ""}`);
      }
      await wait(500);
    }
    if (webView) console.log(`The web view started after ${((Date.now() - started) / 1000).toFixed(1)} s.`);
    await wait(8_000); // Time to draw, or to fail.
    picture();
  } finally {
    child.kill();
    await Promise.race([ended, sleep(5_000)]);
  }
  if (output) console.log(`Messages of the application:\n${output.trim()}`);
  console.log("The application starts.");
}

async function macos() {
  const image = installer("dmg", ".dmg");
  const scratch = mkdtempSync(join(tmpdir(), "atlas-"));
  const volume = join(scratch, "volume");
  const app = join(scratch, "CodeAtlas.app");
  try {
    mkdirSync(volume);
    run("hdiutil", ["attach", "-nobrowse", "-readonly", "-mountpoint", volume, image]);
    try {
      cpSync(join(volume, "CodeAtlas.app"), app, { recursive: true, verbatimSymlinks: true });
    } finally {
      run("hdiutil", ["detach", volume, "-force"]);
    }
    // Without a complete signature, macOS calls a downloaded copy damaged.
    run("codesign", ["--verify", "--deep", "--strict", app]);
    requireFiles(join(app, "Contents/Resources"));
    await start(join(app, "Contents/MacOS/codeatlas-desktop"));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

async function linux() {
  const file = installer("deb", ".deb");
  const name = run("dpkg-deb", ["--field", file, "Package"]).trim();
  const needs = run("dpkg-deb", ["--field", file, "Depends"]).trim();
  for (const library of ["libc6", "libwebkit2gtk-4.1-0"]) {
    if (!needs.includes(library)) throw new Error(`the package does not ask for ${library}: ${needs}`);
  }
  run("sudo", ["apt-get", "install", "-y", file]);
  const files = run("dpkg", ["--listfiles", name]).trim().split("\n");
  const license = files.find((path) => path.endsWith("/THIRD_PARTY_LICENSES.txt"));
  const program = files.find((path) => path.startsWith("/usr/bin/"));
  if (!license || !program) throw new Error(`unexpected contents:\n${files.join("\n")}`);
  requireFiles(dirname(license));
  if (!files.some((path) => path.endsWith(".desktop"))) throw new Error("there is no menu entry");
  const processes = () => run("ps", ["-ww", "-eo", "pid,ppid,etime,stat,wchan:24,args"]);
  await start(program, {
    webView: () => processes().includes("WebKitWebProcess"),
    capture: () => run("import", ["-window", "root", screenshot]),
    processes,
  });
  const colors = Number(run("identify", ["-format", "%k", screenshot]));
  if (colors < 20) throw new Error(`the window is empty: the screen has ${colors} colors`);
  run("sudo", ["apt-get", "remove", "-y", name]);
  if (existsSync(program)) throw new Error("the application was not removed");
}

async function windows() {
  const folder = join(process.env["LOCALAPPDATA"], "CodeAtlas");
  const program = join(folder, "codeatlas-desktop.exe");
  run(installer("nsis", ".exe"), ["/S"]);
  if (!existsSync(program)) throw new Error(`${program} was not installed`);
  requireFiles(folder);
  const capture = `
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save('${screenshot}')`;
  await start(program, {
    webView: () => run("tasklist", ["/FI", "IMAGENAME eq msedgewebview2.exe"]).includes("msedgewebview2.exe"),
    capture: () => run("powershell", ["-NoProfile", "-Command", capture]),
  });
  run(join(folder, "uninstall.exe"), ["/S"]);
  // The uninstaller continues in a copy of itself.
  for (let i = 0; i < 30 && existsSync(program); i++) await sleep(1000);
  if (existsSync(program)) throw new Error("the application was not removed");
}

const check = { darwin: macos, linux, win32: windows }[process.platform];
if (!check) throw new Error(`no installer is built for ${process.platform}`);
if (process.platform !== "darwin" && !process.env["CI"]) {
  throw new Error("This installs and removes CodeAtlas. Set CI=true to run it anyway.");
}
await check();
