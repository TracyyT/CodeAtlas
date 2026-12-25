# Benchmarks

## Method

`benchmarks` generates repositories with 80% TypeScript and 20% Python. Files
import earlier files, mostly nearby ones, and one in fifty also imports a later
one, which creates cycles. The same size always gives the same bytes.

`measure` reports the median of five runs of whole operations:

- **Cold index**: everything from finding files to linked results, without a
  cache. The files have been read before, so the system's file cache is warm.
- **Warm index**: the same with a complete cache.
- **One-file update**: a file changed, and its path is known.
- **Graph construction**: building the file and symbol graphs, once.
- **Impact**: dependents of the file that most files depend on, with their number
  in parentheses.

## Results

Apple M5 Pro (15 cores), 48 GB, macOS 27.2, Rust 1.98.1, December 2026:

| Repository | Files | Code lines | Symbols | Edges | Cold index | Warm index | One-file update | Graph construction | Impact (affected) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| small | 100 | 7576 | 1487 | 2236 | 7.16 ms | 2.91 ms | 0.55 ms | 0.58 ms | 0.05 ms (76) |
| medium | 1000 | 79072 | 15346 | 25424 | 52.07 ms | 22.09 ms | 1.01 ms | 5.98 ms | 0.18 ms (199) |
| large | 5000 | 394512 | 76630 | 126248 | 229.24 ms | 102.35 ms | 1.83 ms | 35.39 ms | 1.04 ms (997) |

This repository, with 159 files and 22,805 lines, took 23.19 ms cold and 12.17 ms
warm.

Stages of the large repository, measured with Criterion. Parsing uses one thread
here; the index uses all of them.

| Stage | Time |
| --- | ---: |
| Finding files | 16.0 ms |
| Parsing, syntax only | 764.5 ms |
| Parsing with extraction | 1840 ms |
| Linking | 28.4 ms |
| Building graphs | 41.1 ms |
| Finding cycles | 0.63 ms |
| Impact of a function that most files depend on | 4.5 ms |

## Reading the numbers

Generated code is regular, has few syntax errors, and resolves almost
completely. Real repositories have more varied files, so times per line differ.
The results come from one fast machine and do not compare CodeAtlas with other
tools.

## Repeating them

```sh
cargo run --release --locked -p codeatlas-benchmarks --bin measure
cargo run --release --locked -p codeatlas-benchmarks --bin measure path/to/repository
cargo bench --locked -p codeatlas-benchmarks
```

Repositories given as arguments are only read.
