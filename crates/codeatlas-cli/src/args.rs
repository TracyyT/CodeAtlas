use clap::{Args, Parser, Subcommand, ValueEnum};
use codeatlas_analysis::{DiagnosticKind, Severity};
use codeatlas_core::Resolution;
use codeatlas_graph::EdgeKind;
use std::path::PathBuf;

const EXIT_CODES: &str = "\
Exit codes:
  0  success
  1  a requested check failed, such as --fail-on
  2  invalid usage, configuration, or repository

Edges and paths read from the dependent to its dependency. Impact results are
potential effects derived from static analysis, not guaranteed breakage.";

/// Understand your codebase. See the impact.
#[derive(Debug, Parser)]
#[command(name = "codeatlas", version, about, after_long_help = EXIT_CODES)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Args)]
pub struct Global {
    /// Repository to analyze
    #[arg(short = 'C', long, global = true, value_name = "DIR")]
    pub repo: Option<PathBuf>,
    /// Configuration file [default: codeatlas.toml in the repository]
    #[arg(long, global = true, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Neither read nor write the index cache
    #[arg(long, global = true)]
    pub no_cache: bool,
    /// When to use color. NO_COLOR is honored in auto mode
    #[arg(long, global = true, value_enum, default_value_t = ColorMode::Auto, value_name = "WHEN")]
    pub color: ColorMode,
    /// Suppress progress and informational messages
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,
    /// Log more detail to stderr. Repeat for debug output
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TableFormat {
    Text,
    Json,
    Csv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GraphFormat {
    Text,
    Json,
    Dot,
    Mermaid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GraphView {
    /// Imports between files
    Files,
    /// References between symbols
    Symbols,
    /// Calls between functions
    Calls,
    /// Dependencies between directories or configured modules
    Architecture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ExportFormat {
    /// Complete analysis, see docs/json-schema.md
    Json,
    /// File dependency graph for Graphviz
    Dot,
    /// Architecture graph as a Mermaid flowchart
    Mermaid,
    /// Metrics for each file
    Csv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LevelArg {
    Auto,
    File,
    Symbol,
}

#[derive(Debug, Args)]
pub struct PathArg {
    /// Repository to analyze [default: --repo or the current directory]
    pub path: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct Traversal {
    /// Maximum number of hops
    #[arg(long, value_name = "N")]
    pub depth: Option<usize>,
    /// Only follow these relationships
    #[arg(long = "relation", value_name = "KIND", value_delimiter = ',', value_parser = edge_kind)]
    pub relations: Vec<EdgeKind>,
    /// Weakest resolution to follow
    #[arg(long, value_name = "LEVEL", default_value = "ambiguous", value_parser = resolution)]
    pub min_confidence: Resolution,
    /// Ignore dependencies that exist only in types
    #[arg(long)]
    pub runtime_only: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Index a repository and report what was found
    Scan {
        #[command(flatten)]
        path: PathArg,
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Show size, languages, dependencies, and findings
    Summary {
        #[command(flatten)]
        path: PathArg,
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Print a dependency graph
    Graph {
        #[command(flatten)]
        path: PathArg,
        #[arg(long, value_enum, default_value_t = GraphView::Files)]
        view: GraphView,
        #[arg(short, long, value_enum, default_value_t = GraphFormat::Text)]
        format: GraphFormat,
        /// Only show what is connected to this file or symbol
        #[arg(long, value_name = "TARGET")]
        focus: Option<String>,
        /// Hops to include around --focus
        #[arg(long, value_name = "N", default_value_t = 1, requires = "focus")]
        depth: usize,
    },
    /// Show what a change to a file or symbol may affect
    Impact {
        /// File path, symbol name, or identifier such as src/a.ts#Class.method
        #[arg(required_unless_present = "symbol")]
        target: Option<String>,
        /// Symbol name. With TARGET, the file that declares it
        #[arg(long, value_name = "NAME")]
        symbol: Option<String>,
        /// Report affected files or symbols
        #[arg(long, value_enum, default_value_t = LevelArg::Auto)]
        level: LevelArg,
        #[command(flatten)]
        traversal: Traversal,
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Find circular dependencies between files
    Cycles {
        #[command(flatten)]
        path: PathArg,
        /// Ignore imports that are erased at runtime
        #[arg(long)]
        runtime_only: bool,
        /// Exit with status 1 when a cycle is found
        #[arg(long)]
        fail: bool,
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Measure functions, or files with --files
    Complexity {
        #[command(flatten)]
        path: PathArg,
        /// Show coupling metrics for files instead
        #[arg(long)]
        files: bool,
        /// Number of rows, 0 for all. CSV and JSON default to all
        #[arg(short = 'n', long, value_name = "N")]
        limit: Option<usize>,
        #[arg(short, long, value_enum, default_value_t = TableFormat::Text)]
        format: TableFormat,
    },
    /// Check architecture rules, cycles, complexity, and unused exports
    Diagnostics {
        #[command(flatten)]
        path: PathArg,
        /// Exit with status 1 when a finding is at least this severe
        #[arg(long, value_name = "SEVERITY", default_value = "error", value_parser = fail_on)]
        fail_on: FailOn,
        /// Hide findings below this severity
        #[arg(long, value_name = "SEVERITY", default_value = "info", value_parser = severity)]
        severity: Severity,
        /// Only show these kinds
        #[arg(long = "kind", value_name = "KIND", value_delimiter = ',', value_parser = diagnostic_kind)]
        kinds: Vec<DiagnosticKind>,
        /// Only show findings in files matching this glob
        #[arg(long = "path", value_name = "GLOB")]
        glob: Option<String>,
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Compare two Git revisions and the impact of the changes
    Diff {
        /// Older revision
        #[arg(default_value = "HEAD")]
        base: String,
        /// Newer revision [default: the working tree]
        #[arg(conflicts_with = "staged")]
        head: Option<String>,
        /// Compare with the staging area
        #[arg(long)]
        staged: bool,
        /// Exit with status 1 on new cycles or rule violations
        #[arg(long)]
        fail_on_regression: bool,
        #[command(flatten)]
        traversal: Traversal,
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Keep the index current and report each change
    Watch {
        #[command(flatten)]
        path: PathArg,
        /// With json, print one object per line
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Write complete analysis results
    Export {
        #[command(flatten)]
        path: PathArg,
        #[arg(short, long, value_enum, default_value_t = ExportFormat::Json)]
        format: ExportFormat,
        /// Write to a file instead of stdout
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// Open an interactive graph in the browser
    ///
    /// Writes one self-contained HTML file. No server is started and nothing
    /// is loaded from the network.
    Visualize {
        #[command(flatten)]
        path: PathArg,
        /// File to write, or - for stdout [default: a temporary file]
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Do not open the browser
        #[arg(long)]
        no_open: bool,
        /// Select this file or symbol initially
        #[arg(long, value_name = "TARGET")]
        focus: Option<String>,
        /// Nonce for the script tag, for embedding in an editor
        #[arg(long, hide = true, value_parser = nonce)]
        nonce: Option<String>,
    },
    /// Show or remove the cached index of a repository
    Cache {
        #[command(flatten)]
        path: PathArg,
        /// Delete the cache
        #[arg(long)]
        clear: bool,
    },
    /// Answer JSON requests on stdin, for editors and other applications
    ///
    /// One request per line; see docs/protocol.md. Nothing listens on the
    /// network.
    Serve,
    /// Print the JSON schema of the export format
    Schema {
        /// Describe the messages of `serve` instead
        #[arg(long)]
        protocol: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailOn {
    Never,
    At(Severity),
}

/// Parses the serialized name of an enum, accepting `-` for `_`.
fn choice<T: Copy>(
    text: &str,
    options: impl IntoIterator<Item = T>,
    name: impl Fn(T) -> &'static str,
) -> Result<T, String> {
    let wanted = text.replace('-', "_");
    let mut names = Vec::new();
    for option in options {
        if name(option) == wanted {
            return Ok(option);
        }
        names.push(name(option));
    }
    Err(format!("expected one of: {}", names.join(", ")))
}

fn severity(text: &str) -> Result<Severity, String> {
    choice(
        text,
        [Severity::Info, Severity::Warning, Severity::Error],
        Severity::label,
    )
}

fn fail_on(text: &str) -> Result<FailOn, String> {
    if text == "never" {
        return Ok(FailOn::Never);
    }
    severity(text)
        .map(FailOn::At)
        .map_err(|e| format!("{e}, never"))
}

fn resolution(text: &str) -> Result<Resolution, String> {
    choice(
        text,
        [
            Resolution::Resolved,
            Resolution::Inferred,
            Resolution::Ambiguous,
        ],
        Resolution::label,
    )
}

fn edge_kind(text: &str) -> Result<EdgeKind, String> {
    choice(text, EdgeKind::ALL, EdgeKind::id)
}

fn diagnostic_kind(text: &str) -> Result<DiagnosticKind, String> {
    choice(text, DiagnosticKind::ALL, DiagnosticKind::id)
}

fn nonce(text: &str) -> Result<String, String> {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(text.to_owned())
    } else {
        Err("must be alphanumeric".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_definition_is_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
