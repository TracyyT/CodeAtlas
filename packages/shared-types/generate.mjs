// Generates declarations from the schema that the engine prints. With --check,
// fails when the committed files are out of date.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "json-schema-to-typescript";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const output = execFileSync("cargo", ["run", "--quiet", "--locked", "-p", "codeatlas-cli", "--", "schema", "--protocol"], {
  cwd: root,
  encoding: "utf8",
  maxBuffer: 64 * 1024 * 1024,
});
const schema = JSON.parse(output);
const check = process.argv.includes("--check");
let stale = false;

for (const [name, part] of Object.entries(schema)) {
  const text = await compile(part, name, {
    additionalProperties: false,
    bannerComment: "// Generated from the Rust protocol types by `npm run types`. Do not edit.",
    strictIndexSignatures: true,
  });
  const file = join(here, `${name}.d.ts`);
  if (!check) {
    writeFileSync(file, text);
  } else if (readFileSync(file, "utf8").replaceAll("\r\n", "\n") !== text) {
    console.error(`${name}.d.ts is out of date. Run \`npm run types\`.`);
    stale = true;
  }
}
process.exitCode = stale ? 1 : 0;
