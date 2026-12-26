# Impact analysis

`codeatlas impact` answers which components depend on a file or symbol, directly
or through others. That makes them candidates for being affected by a change. It
does not predict that they break.

## Method

The search starts at the target and follows edges backwards, breadth first. A
class or file stands for everything declared inside it. For each component, the
result contains

- the distance: 1 for a direct dependent, more for an indirect one,
- a shortest path to the target, preferring stronger links among equally short
  ones,
- the confidence, which is the weakest resolution on that path,
- an explanation in words.

Cycles are handled; every component appears once.

## Level

For a file, affected files are reported. For a symbol, affected symbols are.
The symbol level is more precise: a file that imports a module but uses another
of its functions is not affected. `--level` overrides the choice.

## Narrowing the result

- `--depth 1` shows direct dependents only.
- `--min-confidence resolved` ignores inferred and ambiguous links.
- `--runtime-only` ignores types.
- `--relation calls` follows calls only.

Each of these can hide real dependents.

## Comparing revisions

`codeatlas diff` analyzes both revisions with the current configuration and
compares symbols by a fingerprint of their tokens. Changes to whitespace and
comments do not count. The impact includes dependents of added and modified code
in the newer revision and of removed code in the older one. Renamed files are
matched by identical content first, then by the symbols they have in common.

The working tree is never modified; the files of a revision are read directly
from Git's object database.
