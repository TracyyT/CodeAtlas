# Contributing

## Layout

| Path | Contents |
| --- | --- |
| `crates/codeatlas-core` | Languages, symbols, per-file facts, paths, configuration |
| `crates/codeatlas-parser` | Language adapters |
| `crates/codeatlas-index` | Scanning, cache, incremental updates, watching |
| `crates/codeatlas-graph` | Module and symbol resolution, graphs, algorithms |
| `crates/codeatlas-analysis` | Impact, checks, metrics, Git comparison, reports |
| `crates/codeatlas-service` | Requests and events for interactive applications |
| `crates/codeatlas-cli` | The `codeatlas` program |
| `packages/shared-types` | TypeScript declarations generated from the Rust types |
| `apps/desktop` | Desktop application: `src` is the interface, `src-tauri` the host |
| `apps/vscode` | Visual Studio Code extension |
| `benchmarks` | Generated repositories and measurements |
| `fixtures` | Small repositories used by tests |

Files in `fixtures` contain deliberate mistakes. Do not fix them.

## Checks

CI runs all of these.

```sh
# Engine and command line
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# Interface and extension; needs Node.js 22.18 or later
npm ci
npm run types -- --check
npm run licenses -- --check
npm run lint
npm run typecheck
npm test                                  # needs a built engine

# In a browser, against the real engine
cargo build --release --locked -p codeatlas-cli
npx playwright install chromium-headless-shell
npm run test:e2e -w apps/desktop

# In a separate copy of Visual Studio Code with its own profile
npm run test:host -w apps/vscode

# Desktop host; the interface has to be built first
npm run build -w apps/desktop
cd apps/desktop/src-tauri && cargo clippy --all-targets -- -D warnings && cargo test

# Installer; on Linux and Windows this installs and removes the application
cd apps/desktop && npx tauri build && npm run check:installer
```

CI keeps the installers of each run for 14 days, under "Artifacts" on the page of
the run.

`VSCODE_VERSION=1.100.0 npm run test:host -w apps/vscode` tests the oldest
supported editor.

## Working on the interface

`npm run dev:browser -w apps/desktop` serves the interface to an ordinary
browser on the loopback address, with a `codeatlas serve` process behind it. For
the application itself, run `npx tauri dev` in `apps/desktop`.

After changing the types in `crates/codeatlas-service/src/protocol.rs`, run
`npm run types`.

## Changing dependencies

Run `npm run licenses` after changing a dependency that ends up in one of the
programs. It updates the lists in `licenses`, and stops at packages that need a
decision:

- No license text: add the text from the package's repository to `licenses/extra`
  and name the file in `scripts/licenses.mjs`.
- A license that is not accepted yet: read its terms before adding it to the list
  in the script.

`licenses/extra/rust-standard-library.txt` covers the library that is part of
every Rust program. Review it when moving to a newer Rust version.

## Releasing

1. Set the version in `Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml`,
   `apps/desktop/src-tauri/tauri.conf.json`, and `apps/vscode/package.json`, and
   describe the release in `docs/releases/<version>.md`.
2. Push a tag such as `v0.1.0`. A workflow builds everything and creates a draft
   release with the files and their checksums.
3. Try the files, then publish the draft on GitHub.

## Guidelines

- Results have to be deterministic. Sort what comes out of a hash map.
- Never guess silently. A link that rests on an assumption is `inferred` and
  says why.
- Increase `CACHE_SCHEMA` when an adapter extracts something new or different.
- Never execute anything from an analyzed repository, and do not log its source.
- Add a test that fails without the change.
