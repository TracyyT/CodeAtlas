# Third-party notices

CodeAtlas is distributed under the MIT License. It contains open-source packages
that keep their own licenses. These files list them with their versions, the
addresses of their source code, and the full license texts:

- [licenses/command-line.txt](licenses/command-line.txt) for the command line and
  the VS Code extension
- [licenses/desktop.txt](licenses/desktop.txt) for the desktop application

The packaged extension and application include their list as
`THIRD_PARTY_LICENSES.txt`. Whoever passes on the `codeatlas` program by itself
has to include `licenses/command-line.txt`.

Two components have terms that ask for their source code to be available. Both
are included unmodified.

## elkjs

The desktop application uses [elkjs](https://github.com/kieler/elkjs), a build of
the Eclipse Layout Kernel, for arranging graphs.

- Copyright (c) Kiel University and others
- License: Eclipse Public License 2.0, <https://www.eclipse.org/legal/epl-2.0/>
- Source code: <https://github.com/kieler/elkjs> and
  <https://github.com/eclipse/elk>, at the version recorded in
  `package-lock.json`

## option-ext

All programs use [option-ext](https://github.com/soc/option-ext), a small Rust
library, for finding the cache directory.

- License: Mozilla Public License 2.0, <https://mozilla.org/MPL/2.0/>
- Source code: <https://crates.io/crates/option-ext>, at the version recorded in
  `Cargo.lock`
