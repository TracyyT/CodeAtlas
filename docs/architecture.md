# Architecture

## Stages

```text
files ──scan──▶ contents ──parse──▶ facts ──link──▶ relationships ──▶ graphs ──▶ answers
        index              parser           graph                    graph       analysis
```

| Crate | Responsibility |
| --- | --- |
| `codeatlas-core` | Shared vocabulary. Knows nothing about parsing or graphs. |
| `codeatlas-parser` | Turns the text of one file into facts: symbols, imports, exports, and references with their lexical scope applied. |
| `codeatlas-index` | Finds files, stores facts by content hash, and updates them. |
| `codeatlas-graph` | Links facts across files and builds graphs. |
| `codeatlas-analysis` | Answers questions: impact, checks, metrics, comparison. |
| `codeatlas-service` | Offers the analysis to interactive applications. |
| `codeatlas-cli` | Terminal interface, and host of the service for other programs. |

## Decisions

**Facts do not mention their file's path.** They depend on the content alone, so
a renamed or moved file is found in the cache, and so is a file of another Git
revision.

**Parsing and linking are separate.** Parsing is the expensive part and can run
for every file in parallel. Linking needs other files, records which ones it
looked at, and is repeated only for files affected by a change.

**Uncertainty is part of the result.** Tree-sitter provides syntax, not types.
Where a link rests on an assumption, it says so instead of looking like a fact.
See [Symbol resolution](symbol-resolution.md).

**Results are immutable snapshots.** An update produces a new snapshot while
queries continue with the old one, so no answer mixes two states.

**One engine for all applications.** The desktop application links the service
crate directly. The extension starts `codeatlas serve` and exchanges
[messages](protocol.md) over its standard streams, which needs no network port.
TypeScript declarations are generated from the Rust types and checked in CI.

**Graphs are loaded in pieces.** The interface asks for the directories, files,
and symbols it shows. The size of an answer is limited, so a large repository
does not have to fit on the screen or into the web view.

## Security

Repositories are treated as untrusted input.

- Nothing from a repository is executed: no build, no installation, no
  configuration script. `tsconfig.json`, `package.json`, and `Cargo.toml` are
  read as data.
- Git is used only through commands that read objects. Hooks, filesystem
  monitors, prompts, and fetching missing objects are turned off.
- Paths are normalized and must stay inside the repository. Symbolic links are
  skipped by default. When they are followed, their target must be inside, too.
- File size, nesting depth, and lookup steps are limited, and long operations
  can be cancelled.
- Logs contain no source text.
- There is no telemetry and no network access.

In the desktop application, the web view may only call the application's own
commands. It has no file system or shell access and runs under a content security
policy that allows neither remote content nor inline scripts. Source files are
shown in the system's file manager or in the editor, never opened with their
default application, because for scripts that can mean running them.

The extension stays off in untrusted workspaces, and a workspace cannot choose
the program that it starts. Its graph runs in a web view with a single-use script
nonce and no access to local files.
