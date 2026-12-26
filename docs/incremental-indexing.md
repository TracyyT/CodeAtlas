# Incremental indexing

## Cache

The facts of a file are stored under its language and the BLAKE3 hash of its
content. An unchanged file is read and hashed, but not parsed again. Timestamps
are not trusted, because tools such as Git can restore old ones.

There is one cache file per repository, in the cache directory of the user or in
`CODEATLAS_CACHE_DIR`, never inside the repository. It is written to a temporary
file and then renamed, so an interrupted run leaves the previous one intact. A
cache with another version or a wrong checksum is discarded and rebuilt.

The cache contains names, signatures, and the beginning of documentation
comments, so it deserves the same protection as the source.
`codeatlas cache --clear` deletes it; `--no-cache` avoids it.

## Linking

Linking a file records which other files were consulted. After an edit, only the
edited file and the files that consulted it are linked again. When files appear or
disappear, or `tsconfig.json`, `package.json`, or `Cargo.toml` changes, any import
might resolve differently, so everything is linked again, still without parsing
unchanged files.

Tests compare the result of incremental updates with that of a fresh index.

## Watching

`codeatlas watch`, the desktop application, and the extension listen for changes
of the file system. Changes that arrive in quick succession are handled together.
When only the contents of known files changed, just those are read. Otherwise the
repository is scanned again.

When watching starts, every file is checked once, so that changes made in the
meantime are not lost. When an update fails, for example because of an invalid
`codeatlas.toml`, the last good result stays available.
