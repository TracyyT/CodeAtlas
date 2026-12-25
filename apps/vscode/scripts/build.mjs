import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const common = { bundle: true, platform: "node", target: "node20", format: "cjs", external: ["vscode"], absWorkingDir: root };

await Promise.all([
  build({ ...common, entryPoints: ["src/extension.ts"], outfile: "dist/extension.js", minify: true }),
  build({ ...common, entryPoints: ["test/suite.ts"], outfile: "out/suite.js", sourcemap: "inline" }),
]);
