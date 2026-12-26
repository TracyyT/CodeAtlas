# CodeAtlas for Visual Studio Code

Shows how the files and symbols of a workspace depend on each other, and what a
change may affect. The analysis runs on your computer. It never runs the code
it reads and sends nothing anywhere.

Supported languages: TypeScript, JavaScript (with TSX and JSX), Python, and
Rust.

## Commands

| Command | Result |
| --- | --- |
| CodeAtlas: Analyze Workspace | Indexes the folder and lists findings in the Problems panel |
| CodeAtlas: Open Architecture Graph | Opens an interactive graph beside the editor |
| CodeAtlas: Show File Dependencies | Lists what the current file uses and what uses it |
| CodeAtlas: Analyze Symbol Impact | Lists direct and indirect dependents of the symbol at the cursor |
| CodeAtlas: Detect Circular Dependencies | Lists import cycles |
| CodeAtlas: Refresh Index | Reads changed files now |

The analysis starts with the first command and can be cancelled. Results use
the saved version of each file.

## Settings

- `codeatlas.enginePath`: program to use instead of the bundled one. It can
  only be set for the user, not by a workspace.
- `codeatlas.autoRefresh`: update when files change on disk.
- `codeatlas.diagnostics`: show findings in the Problems panel.

Rules, exclusions, and thresholds come from `codeatlas.toml` in the folder.

The extension stays off in workspaces that are not trusted.
