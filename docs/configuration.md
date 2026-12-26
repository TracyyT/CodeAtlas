# Configuration

CodeAtlas works without configuration. A file named `codeatlas.toml` in the root
of a repository changes the defaults. Unknown keys and invalid patterns are
errors.

```toml
[analysis]
max_file_size = 1048576       # bytes; larger files are skipped and reported
exclude = ["vendor/**"]       # in addition to the defaults
use_default_excludes = true
respect_gitignore = true
follow_symlinks = false       # targets outside the repository are never read
languages = []                # empty means all

[architecture]
group_depth = 2               # leading directories that form a group
forbidden_dependencies = [
  { from = "src/domain/**", to = "src/infrastructure/**", reason = "The domain must stay independent of storage." },
]

[[architecture.modules]]      # named groups, before grouping by directory
name = "billing"
paths = ["src/billing/**", "src/invoices/**"]

[diagnostics]
disabled = ["unused_export"]
max_complexity = 15
max_function_lines = 100
max_nesting = 5
max_parameters = 6
max_coupling = 40
entry_points = ["src/main.ts"]
```

Apart from the examples in `exclude`, `forbidden_dependencies`, `modules`,
`disabled`, and `entry_points`, which are empty by default, these are the default
values.

## Patterns

Patterns are relative to the root and use `/` on every system. `*` stays within
one directory; `**` crosses directories. `src/*.ts` matches `src/a.ts` but not
`src/x/a.ts`.

## What is skipped

Unless `use_default_excludes` is `false`, these are left out:

- directories: `.git`, `node_modules`, `bower_components`, `target`, `dist`,
  `build`, `out`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `coverage`, `.venv`,
  `venv`, `__pycache__`, `.mypy_cache`, `.pytest_cache`, `.tox`, `site-packages`
- files: `*.min.js`, `*.bundle.js`, `*.chunk.js`, `*.generated.*`, `*_pb2.py`,
  `*_pb2_grpc.py`

Binary, minified, and generated files are recognized by their content and
reported as skipped.

## Languages

`typescript`, `tsx`, `javascript`, `jsx`, `python`, `rust`.

## Entry points

Exports of files in `entry_points` are never reported as unused, and the files
are never reported as unreachable. Tests, configuration files, file-based routes,
and the entry points in `package.json` are recognized without being listed.

## Personal settings

The desktop application keeps additional exclusions, languages, and disabled
checks for each repository in its own storage. They add to `codeatlas.toml` and
are never written into the repository.
