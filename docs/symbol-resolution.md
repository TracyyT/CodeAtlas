# Symbol resolution

Resolution connects a mention of a name to its declaration. It works from scopes,
imports, and exports, without a type checker.

## Levels

| Level | Meaning |
| --- | --- |
| `resolved` | Follows directly from lexical scope or from import and export declarations |
| `inferred` | One target was found, but through a heuristic that the edge explains |
| `ambiguous` | Several declarations match and none can be preferred; there is an edge to each |
| `unresolved` | No declaration was found; there is no edge |

The levels are ordered. A path is only as certain as its weakest edge.

## Steps

1. The adapter looks up the first part of a path such as `api.users.load` in the
   enclosing scopes. It is a symbol of the file, an import, a local value, or
   unknown.
2. For an import, the module is located by the rules of the
   [language](language-adapters.md), and the name is followed through re-exports
   to its declaration.
3. The remaining parts are looked up as members, including those of base types.

## Heuristics

These make a link `inferred`:

- The receiver's type comes from an annotation or a constructor call.
- A name is provided by a glob import such as `from x import *`.
- A Python import assumes a directory on the import path.
- A package name refers to a package in the same repository.
- A Rust call was found in the arguments of a macro.

## Unresolved references

| Reason | Meaning |
| --- | --- |
| `external` | Provided by a package outside the repository |
| `not_analyzed` | An asset, build output, or excluded file |
| `missing_module` | The import should name a file here, but there is none |
| `missing_name` | The module exists but does not declare the name |
| `dynamic_specifier` | The import is computed at runtime |
| `unknown_name` | Not declared in the file, such as a builtin |
| `unknown_receiver` | The type of the receiver is unknown |
| `unknown_member` | The type has no such member, or the module could not be read completely |

Only `missing_module` and `missing_name` indicate a likely mistake and lead to a
finding. The others are limits of the analysis.
