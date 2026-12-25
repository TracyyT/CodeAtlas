# JSON schema

`codeatlas export --format json` writes the complete analysis.
`codeatlas schema` prints its JSON Schema, which describes every field and is
generated from the types that write the output.

```sh
codeatlas export --format json -o analysis.json
codeatlas schema > analysis.schema.json
```

## Structure

| Field | Contents |
| --- | --- |
| `schema_version` | Version of this format, currently 1 |
| `tool_version` | Version of CodeAtlas |
| `repository` | Name of the repository; no absolute path |
| `summary` | Totals |
| `files` | Path, language, content hash, and size of each file |
| `skipped` | Files that were left out, with the reason |
| `file_graph`, `symbol_graph`, `architecture_graph` | `nodes` and `edges` |
| `unresolved` | References that could not be linked, with the reason |
| `cycles` | Circular dependencies |
| `diagnostics` | Findings |

[Graph model](graph-model.md) explains identifiers and kinds. Lines and columns
start at 1. Columns count UTF-8 bytes. The end of a range is just past its last
character.

## Compatibility

`schema_version` increases when a field is removed or changes its meaning. New
fields and new values of `kind` can appear without that, so readers should ignore
what they do not know.

The output is sorted and contains no timestamps. The same files and configuration
give the same output.

The other commands print parts of these types with `--format json`.
