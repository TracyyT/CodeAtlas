# CLI reference

```text
codeatlas [OPTIONS] <COMMAND>
```

`codeatlas <COMMAND> --help` prints the details of a command.

## Options for all commands

| Option | Meaning |
| --- | --- |
| `-C`, `--repo <DIR>` | Repository to analyze; default is the current directory |
| `--config <FILE>` | Configuration instead of `codeatlas.toml` in the repository |
| `--no-cache` | Neither read nor write the index cache |
| `--color <auto\|always\|never>` | Colors; `NO_COLOR` is honored in auto mode |
| `-q`, `--quiet` | No progress or informational messages |
| `-v`, `--verbose` | More detail on stderr; repeat for debug output |

Most commands also accept the repository as an argument and
`-f`, `--format <text|json>`. Results go to stdout, everything else to stderr.

## Exit status

| Status | Meaning |
| ---: | --- |
| 0 | Success |
| 1 | A requested check failed |
| 2 | The command could not run, for example because of invalid arguments |

## Commands

### `scan`

Indexes a repository and reports what was found, reused, and skipped.

### `summary`

Size, languages, dependencies, and findings.

### `graph`

Prints a graph as `text`, `json`, `dot`, or `mermaid`.

- `--view <files|symbols|calls|architecture>`, default `files`
- `--focus <TARGET>` keeps only what is connected to a file or symbol, up to
  `--depth <N>` hops (default 1)

### `impact [TARGET]`

Shows what a change may affect. The target is a file, a symbol name, or an
identifier such as `src/a.ts#Class.method`. A name that matches several symbols
is an error that lists them; `--symbol <NAME>` together with a file as the target
narrows it down.

- `--level <auto|file|symbol>`: what to report
- `--depth <N>`: maximum number of hops
- `--relation <KIND>`: only follow these relationships
- `--min-confidence <LEVEL>`: weakest [resolution](symbol-resolution.md) to
  follow
- `--runtime-only`: ignore dependencies that exist only in types

### `cycles`

Finds circular dependencies between files. `--runtime-only` ignores imports that
are erased at runtime. `--fail` exits with 1 when a cycle is found.

### `complexity`

Measures functions, or files with `--files`. Formats are `text`, `json`, and
`csv`. `--limit <N>` sets the number of rows, 0 for all.

### `diagnostics`

Runs all [checks](metrics.md#checks). Exits with 1 when there is a finding of
severity `--fail-on` (default `error`) or worse. `--severity`, `--kind`, and
`--path <GLOB>` select findings.

### `diff [BASE] [HEAD]`

Compares two Git revisions, by default `HEAD` with the working tree. `--staged`
compares with the staging area. `--fail-on-regression` exits with 1 when there
are new cycles or rule violations. The traversal options of `impact` apply.

### `watch`

Keeps the index current and reports each change. With `--format json` it prints
one object per line.

### `export`

Writes complete results as `json` ([schema](json-schema.md)), `dot`, `mermaid`,
or `csv`, to stdout or to `--output <FILE>`.

### `visualize`

Writes one self-contained HTML page with an interactive graph and opens it. No
server is started. `--no-open` only writes the file, `--output <FILE>` chooses
where, and `--focus <TARGET>` selects something initially.

### `cache`

Shows where the cache of a repository is and how large it is. `--clear` deletes
it.

### `serve`

Answers requests on standard input, for editors and other applications. See
[Service protocol](protocol.md).

### `schema`

Prints the JSON schema of `export`, or of the messages of `serve` with
`--protocol`.

## Environment

| Variable | Meaning |
| --- | --- |
| `CODEATLAS_CACHE_DIR` | Directory for index caches |
| `CODEATLAS_LOG` | Log filter, such as `codeatlas_index=debug` |
| `NO_COLOR` | Turns colors off |

## In CI

```sh
codeatlas diagnostics --fail-on warning
codeatlas diff origin/main --fail-on-regression
```
