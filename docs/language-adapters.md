# Language adapters

An adapter turns the syntax tree of one file into language-neutral facts. It
applies lexical scoping, so a local variable that shadows an import is not
confused with it.

## What is recognized

| | TypeScript and JavaScript | Python | Rust |
| --- | --- | --- | --- |
| Symbols | functions, classes, methods, interfaces, enums, type aliases, namespaces, module-level constants and variables | functions, classes, methods, module-level variables | functions, methods, structs, enums, traits, type aliases, modules, constants, statics |
| Imports | ES modules, `import type`, `import()`, `require`, `import =` | `import`, `from … import`, relative and `*` imports | `use`, `mod`, paths such as `crate::a::b` |
| Exports | `export`, `export … from`, `export *`, `module.exports`, `exports.x` | module-level names; `__all__` and leading underscores set visibility | `pub`, `pub use` |
| References | calls, `new`, JSX elements, `extends`, `implements`, types, other mentions | calls, base classes, annotations, other mentions | calls, `impl … for`, types, other mentions |
| Receivers | annotations, `new`, `this`, constructor parameters | annotations, constructor calls, `self`, `cls` | annotations, `self`, constructors |

## How imports are mapped to files

**TypeScript and JavaScript**: relative paths with the usual extensions and
`index` files, `.js` specifiers that stand for `.ts` sources, `paths` and
`baseUrl` from `tsconfig.json`, and packages of the same workspace including
their `exports`.

**Python**: relative imports, then the repository root, the parent of the
outermost package, `src`, `lib`, and `python`. Anything but the root is an
assumption about the import path, so those links are `inferred`.

**Rust**: `mod` declarations, `mod.rs` and `name.rs` layouts, and crates of the
same workspace by their name in `Cargo.toml`.

## Not covered

- Rust macros are not expanded. Calls written in macro arguments are recovered
  from the tokens and marked `inferred`.
- `cfg` attributes and `#[path]` are not evaluated.
- Python changes to `sys.path` and dynamically created attributes are not seen.
- `export type * from` is reported as a syntax error, because the grammar does
  not know it yet. The dependency is still found.
- Vue, Svelte, and Astro files are not read, so imports made only there are
  missing.

## Adding a language

1. Add the language and its extensions to `Language` in `codeatlas-core`.
2. Implement `LanguageAdapter` in `codeatlas-parser`: a grammar, rules for
   metrics, and a walk that declares symbols and records references on the
   `Builder`.
3. Add its import rules to `ModuleResolver` in `codeatlas-graph`.
4. Add a repository to `fixtures` and tests for scoping, imports, and links.
5. Increase `CACHE_SCHEMA` in `codeatlas-index`.
