# Graph model

An edge points from the dependent to its dependency: `a -> b` means that `a`
uses `b`. Impact analysis follows edges backwards.

## Nodes

| Node | Identifier | Example |
| --- | --- | --- |
| File | path from the root, with `/` | `src/auth/token.ts` |
| Symbol | file, `#`, qualified name | `src/services/user-service.ts#UserService.currentUser` |
| Architecture group | `group:` and a name | `group:src/auth` |

Identifiers do not contain line numbers, so they survive edits elsewhere in a
file. A repeated declaration of the same name gets the suffix `~2`, `~3`, and so
on.

## Edges

| Kind | Meaning |
| --- | --- |
| `imports`, `re_exports`, `dynamic_import` | An import or export statement, or `import()` |
| `declares_module` | `mod name;` in Rust |
| `calls`, `instantiates` | A call, or the creation of an object |
| `extends`, `implements` | Inheritance |
| `renders` | A JSX element |
| `uses_type` | A mention in a type |
| `references` | Any other mention, such as passing a callback |

Every edge has the location that creates it, the number of such places, its
[resolution](symbol-resolution.md), and, unless it is direct, an explanation.
`type_only` marks relationships that do not exist at runtime.

## Graphs

- **Files**: imports, exports, and module declarations.
- **Symbols**: references. A file takes part as a node because code at module
  level can depend on symbols, too.
- **Calls**: the calls and instantiations of the symbol graph.
- **Architecture**: files collapsed into configured modules or leading
  directories. Dependencies inside a group are left out.

## Algorithms

Circular dependencies are strongly connected components with more than one file,
found with Kosaraju's algorithm. For each one, a short closed walk is searched as a
readable example. `mod` declarations do not count.
