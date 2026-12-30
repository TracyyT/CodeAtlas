# CodeAtlas

**Understand your codebase. See the impact.**

CodeAtlas reads a repository on your computer, links its files and symbols, and
shows how they depend on each other and what a change may affect. It has one
analysis engine, written in Rust, behind a command-line tool, a desktop
application, and a Visual Studio Code extension.

It never runs the code it reads, needs no account, and sends nothing over the
network.

![A recording of the desktop interface. It opens the Excalidraw repository, shows the graph of its packages, and lists what a change to the function mutateElement may affect.](docs/images/demo.gif)

The recording shows [Excalidraw](https://github.com/excalidraw/excalidraw), about
250,000 lines of TypeScript. Reading and linking all of it takes about 0.3 seconds
on an Apple M5 Pro. The function `mutateElement` has 28 direct dependents, and
another 1,581 depend on it through others.

## Features

- **Dependency graphs** of directories, files, symbols, and calls
- **Change impact**: direct and indirect dependents of a file or symbol, each
  with the path that connects them
- **Honest links**: every relationship is marked as resolved, inferred, or
  ambiguous, and references that cannot be linked are listed with a reason
- **Checks**: circular dependencies, forbidden dependencies, unresolved imports,
  complexity, coupling, and exports without a known use
- **Git comparison**: changed symbols, their dependents, and new cycles or rule
  violations between two revisions
- **Incremental index**: unchanged files are never parsed twice
- **Exports**: JSON with a published schema, CSV, Graphviz, Mermaid, and a
  self-contained HTML page

## Languages

| Language | Files |
| --- | --- |
| TypeScript | `.ts`, `.tsx`, `.mts`, `.cts` |
| JavaScript | `.js`, `.jsx`, `.mjs`, `.cjs` |
| Python | `.py`, `.pyi` |
| Rust | `.rs` |

What is understood in each language is described in
[Language adapters](docs/language-adapters.md).

## Install

The [Releases](https://github.com/TracyyT/codeatlas/releases) page has the desktop
application, the command line, and the Visual Studio Code extension for macOS
(Apple silicon), Windows, and Linux (Intel and AMD). They have no verified
signature, so macOS and Windows warn before they start them for the first time.
The notes of each release explain what to do.

### From source

This needs [Rust](https://rustup.rs) 1.88 or later and a C compiler. The desktop
application and the extension also need Node.js 22.18 or later.

```sh
git clone https://github.com/TracyyT/codeatlas.git
cd codeatlas
cargo install --locked --path crates/codeatlas-cli
```

#### Desktop application

Install the [system libraries for Tauri](https://tauri.app/start/prerequisites/)
first.

```sh
npm ci
cd apps/desktop
npx tauri build
```

The installer is in `apps/desktop/src-tauri/target/release/bundle`: a disk image
on macOS, a `.deb` package on Linux, and a setup program on Windows.
`npx tauri dev` starts the application without packaging.


#### Visual Studio Code extension

```sh
npm ci
cargo build --release --locked -p codeatlas-cli
npm run package -w apps/vscode
code --install-extension apps/vscode/codeatlas-*.vsix
```

## Quick start

```sh
codeatlas summary path/to/repository
```

The repository comes with a small example. This asks what a change to one of its
functions may affect:

```console
$ codeatlas -C fixtures/typescript/webapp impact validateToken
validateToken()  src/auth/token.ts:11
├── authMiddleware()  calls, src/auth/middleware.ts:6
│   ├── src/auth/index.ts  re-exports, src/auth/index.ts:1
│   └── dashboardRoutes.home()  calls, src/routes/dashboard.ts:10
│       └── registerDashboard()  references, src/routes/dashboard.ts:17
├── adminPanel()  calls, src/routes/admin.ts:14
│   └── registerAdmin()  references, src/routes/admin.ts:18
│       └── src/main.ts  calls, src/main.ts:9
└── UserService.currentUser()  calls, src/services/user-service.ts:9

Potentially affected: 3 direct, 5 indirect
```

More to try:

```sh
codeatlas visualize                    # interactive graph in the browser
codeatlas cycles --fail                # exit with 1 when there is a cycle
codeatlas diagnostics                  # all checks
codeatlas diff main                    # compare main with the working tree
codeatlas export --format json -o analysis.json
```

All commands are listed in the [CLI reference](docs/cli.md). Rules and
thresholds go into [`codeatlas.toml`](docs/configuration.md).

## Applications

The desktop application starts with a map of the repository:

![The desktop interface with an architecture graph. Files that depend on the selected function are marked as direct or indirect dependents.](docs/images/architecture.png)

It shows the same impact as above as a graph:

![The impact view with the dependents of a function, arranged by distance.](docs/images/impact.png)

In Visual Studio Code, the graph opens beside the editor and findings appear in
the Problems panel:

![Visual Studio Code with a source file on the left and the dependency graph on the right.](docs/images/vscode.png)

The desktop pictures and the recording were taken from the application's interface
running in Chromium against the real engine; window borders are therefore missing.
The pictures show the bundled example.

## Architecture

```mermaid
flowchart LR
  core[core: vocabulary] --> parser[parser: adapters]
  parser --> index[index: scan, cache, watch]
  index --> graph_[graph: links, graphs]
  graph_ --> analysis[analysis: impact, checks, Git]
  analysis --> cli[codeatlas CLI]
  analysis --> service[service: requests, snapshots]
  service --> desktop[desktop application]
  service -- standard streams --> vscode[VS Code extension]
```

See [Architecture](docs/architecture.md) for the design and its reasons.

## Performance

Medians on an Apple M5 Pro with macOS 27.2, on generated repositories:

| Files | Code lines | First index | Unchanged, from cache | One file edited |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 7,576 | 7 ms | 3 ms | 0.6 ms |
| 1,000 | 79,072 | 52 ms | 22 ms | 1.0 ms |
| 5,000 | 394,512 | 229 ms | 102 ms | 1.8 ms |

Generated code is more regular than real code. [Benchmarks](docs/benchmarks.md)
explains what was measured and how to repeat it.

## Limitations

The analysis is static and does not type-check. It cannot see calls made through
reflection, dependency injection, or values of unknown type, so an empty impact
result is not proof that a change is safe. The full list is in
[Known limitations](docs/limitations.md).

CI builds and tests the engine, the command line, and the VS Code extension on
Linux, macOS, and Windows. It also builds the desktop application on all three,
but so far the finished application has been opened only on macOS.

## Documentation

- [CLI reference](docs/cli.md)
- [Configuration](docs/configuration.md)
- [Architecture](docs/architecture.md)
- [Language adapters](docs/language-adapters.md)
- [Graph model](docs/graph-model.md)
- [Symbol resolution](docs/symbol-resolution.md)
- [Impact analysis](docs/impact-analysis.md)
- [Incremental indexing](docs/incremental-indexing.md)
- [Metrics and checks](docs/metrics.md)
- [JSON schema](docs/json-schema.md)
- [Service protocol](docs/protocol.md)
- [Benchmarks](docs/benchmarks.md)
- [Known limitations](docs/limitations.md)

## Development

```sh
cargo test --workspace
npm ci && npm run lint && npm run typecheck && npm test
```

[CONTRIBUTING](CONTRIBUTING.md) describes the layout of the repository and all
checks.

## License

[MIT](LICENSE). [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES.md) leads to the
licenses of all bundled packages.
