# Known limitations

## Analysis

- There is no type checker. A method call on a value of unknown type is not
  linked. It is listed as `unknown_receiver`.
- Inferred links can be wrong, for example when a value is reassigned to another
  type.
- Reflection, dependency injection, string-based lookup, and event buses are
  invisible. An empty impact result is not proof that a change is safe.
- Dependencies on packages outside the repository are named, not analyzed.
- Languages are analyzed separately. A TypeScript client and the Python server
  it calls are not connected.
- Rust macros are not expanded, and `cfg` is not evaluated.
- Unused exports and unreachable modules are candidates and are checked only for
  TypeScript and JavaScript.
- [Language adapters](language-adapters.md#not-covered) lists gaps in single
  languages.

## Applications

- The desktop graph and the HTML page show a limited number of nodes at a time.
  The page leaves out symbols in repositories with more than 20,000 of them.
- Results use saved files, not unsaved changes in an editor.
- The extension analyzes one workspace folder at a time.
- Submodules are not followed when comparing Git revisions.

## Platforms

- CI builds and tests the engine, the command line, and the VS Code extension on
  Linux, macOS, and Windows. It also builds an installer for the desktop
  application on all three, installs it, and checks that the application starts.
- Development happened on macOS 27.2 with Apple silicon. On Linux and Windows,
  nobody has worked with the desktop application yet.
- The macOS installer is for Apple silicon and macOS 13.1 or later. The Linux
  package is for 64-bit Intel and AMD computers with glibc 2.39 or later, such as
  Ubuntu 24.04. The Windows installer is for 64-bit Intel and AMD computers.
- The installers and the command line have no verified signature. The extension is
  not in the Marketplace.
- The end-to-end tests drive the desktop interface in Chromium on Linux. In the packaged
  application on macOS, opening a repository and drawing its graph was checked,
  but there is no automated test in the system web view.
