# Metrics and checks

## Functions

**Cyclomatic complexity** starts at 1 and grows by one for each

| Language | Counted |
| --- | --- |
| TypeScript, JavaScript | `if`, `for`, `while`, `do`, `case`, `catch`, `?:`, `&&`, `\|\|`, `??` |
| Python | `if`, `elif`, `for`, `while`, `except`, `case`, conditional expressions, `for` and `if` in comprehensions, `and`, `or` |
| Rust | `if`, `for`, `while`, `loop`, `match` arms, `&&`, `\|\|` |

`default:`, `_ =>`, and `case _:` do not count. Anonymous functions count towards
the function that contains them; named ones are measured on their own.

**Nesting depth** is the deepest level of nested conditions, loops, and `try`,
`with`, or `match` blocks. `else if` does not add a level.

**Lines** is the length of the declaration, and **parameters** the number of its
parameters.

## Files

| Metric | Meaning |
| --- | --- |
| `fan_in`, `fan_out` | Distinct files that depend on this one, and that it depends on |
| `incoming`, `outgoing` | The same, counting statements |
| `depth` | Longest chain of dependencies below the file; a cycle counts as one step |
| `cross_directory` | Dependencies on files in another directory |
| `instability` | `fan_out / (fan_in + fan_out)` |
| `isolated` | No dependencies in either direction |

## Checks

| Kind | Severity | Reported when |
| --- | --- | --- |
| `forbidden_dependency` | error | A dependency violates a rule in `codeatlas.toml`; type-only imports count |
| `circular_dependency` | warning | Files depend on each other. Info when a type-only import closes the cycle, and in Rust, where modules may do so |
| `unresolved_import` | warning | An import names a file or name that does not exist |
| `syntax_error` | warning | A file could not be parsed completely |
| `high_coupling` | warning | `fan_in + fan_out` exceeds `max_coupling` |
| `high_complexity` | warning | Complexity exceeds `max_complexity` |
| `long_function` | warning | Lines exceed `max_function_lines` |
| `deep_nesting` | warning | Nesting exceeds `max_nesting` |
| `too_many_parameters` | warning | Parameters exceed `max_parameters` |
| `unused_export` | info | No use outside the file was found |
| `unreachable_module` | info | No analyzed file imports the module |

The last two are candidates, not proof, and are checked for TypeScript and
JavaScript only. Exports may be used by other repositories or loaded dynamically.

[Configuration](configuration.md) sets the limits and turns checks off.
