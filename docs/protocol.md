# Service protocol

`codeatlas serve` answers requests of one client on its standard streams. Every
line is one JSON object. It opens no port and ends when its input ends. The
Visual Studio Code extension uses it.

`codeatlas schema --protocol` prints the schema of all parameters and results.

## Messages

```text
→ {"id": 1, "method": "open", "params": {"path": "/work/shop"}}
← {"event": "progress", "done": 120, "total": 300}
← {"id": 1, "result": {"name": "shop", "generation": 1, …}}
→ {"id": 2, "method": "impact", "params": {"target": "validateToken"}}
← {"id": 2, "result": {"report": {…}, "containers": {…}}}
```

The client chooses the `id`, a non-negative integer. Requests run at the same
time, so answers can arrive in another order. A failure has `error` instead of
`result`:

```json
{"id": 3, "error": {"code": "not_found", "message": "…"}}
```

Codes are `no_repository`, `not_found`, `ambiguous`, `cancelled`,
`invalid_config`, `invalid_request`, `git`, `repository`, `read`, and `internal`.

To cancel a request, send `{"id": 2, "method": "cancel"}` with its `id`. The
request then fails with `cancelled` unless it finished first. The cancellation
itself has no answer.

## Methods

| Method | Result |
| --- | --- |
| `open` | Analyzes a repository, replacing the current one |
| `refresh` | Checks all files again |
| `configure` | Applies personal settings and analyzes again |
| `watch` | Starts or stops following changes on disk |
| `overview` | Summary of the current state |
| `files` | Analyzed and skipped files |
| `search` | Files and symbols by name |
| `graph` | The part of the graph that is opened, up to a limit |
| `inspect` | One node with its members, relationships, and metrics |
| `locate` | The innermost symbol at a line of a file |
| `source` | Text of an analyzed file |
| `impact` | Dependents of a file or symbol |
| `diagnostics`, `metrics` | Findings and measurements |
| `branches`, `diff` | Git branches, and a comparison of two revisions |
| `page` | The interactive graph as one HTML document |
| `cache_info`, `clear_cache` | The index cache of the repository |

## Events

| Event | Sent when |
| --- | --- |
| `progress` | Files are being read |
| `updated` | Changes on disk led to a new state; `generation` is its number |
| `update_failed` | Changes could not be analyzed; the previous state remains |

Results that carry a `generation` belong to that state. An event can overtake an
answer, so compare the numbers rather than relying on the order.
