mod args;
mod commands;
mod output;
mod viewer;

use args::{Cli, Command, Global};
use clap::Parser;
use codeatlas_analysis::{OpenOptions, Project};
use codeatlas_index::{Progress, default_cache_dir};
use output::Style;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tracing_subscriber::EnvFilter;

const CHECK_FAILED: u8 = 1;
const ERROR: u8 = 2;

/// Text for stdout and whether the requested checks passed.
pub struct Outcome {
    pub text: String,
    pub passed: bool,
}

impl From<String> for Outcome {
    fn from(text: String) -> Self {
        Self { text, passed: true }
    }
}

/// Shared settings for running a command.
pub struct Session {
    pub global: Global,
    pub style: Style,
}

impl Session {
    pub fn root(&self, path: Option<&Path>) -> PathBuf {
        path.or(self.global.repo.as_deref())
            .unwrap_or(Path::new("."))
            .to_path_buf()
    }

    pub fn open(&self, path: Option<&Path>) -> anyhow::Result<Project> {
        let show_progress = !self.global.quiet && std::io::stderr().is_terminal();
        let options = OpenOptions {
            config_file: self.global.config.clone(),
            cache_dir: self.cache_dir(),
            progress: show_progress.then(|| Box::new(draw_progress) as _),
            ..OpenOptions::default()
        };
        let result = Project::open(&self.root(path), options);
        if show_progress {
            // Clear the progress line.
            eprint!("\r\x1b[K");
        }
        let project = result?;
        let update = project.last_update();
        tracing::info!(
            parsed = update.parsed,
            reused = update.reused,
            "indexed in {}",
            output::millis(update.total)
        );
        Ok(project)
    }

    pub fn cache_dir(&self) -> Option<PathBuf> {
        if self.global.no_cache {
            None
        } else {
            default_cache_dir()
        }
    }

    pub fn note(&self, text: &str) {
        if !self.global.quiet {
            eprintln!("{text}");
        }
    }
}

fn draw_progress(progress: Progress) {
    // Redrawing for every file would dominate the run time.
    let step = (progress.total / 100).max(25);
    if progress.done.is_multiple_of(step) {
        let mut stderr = std::io::stderr().lock();
        let _ = write!(
            stderr,
            "\rIndexing {}/{} files",
            progress.done, progress.total
        );
        let _ = stderr.flush();
    }
}

fn run(cli: Cli) -> anyhow::Result<Outcome> {
    let session = Session {
        style: Style::detect(cli.global.color),
        global: cli.global,
    };
    match cli.command {
        Command::Scan { path, format } => commands::scan(&session, &path, format),
        Command::Summary { path, format } => commands::summary(&session, &path, format),
        Command::Graph {
            path,
            view,
            format,
            focus,
            depth,
        } => commands::graph(&session, &path, view, format, focus.as_deref(), depth),
        Command::Impact {
            target,
            symbol,
            level,
            traversal,
            format,
        } => commands::impact(
            &session,
            target.as_deref(),
            symbol.as_deref(),
            level,
            &traversal,
            format,
        ),
        Command::Cycles {
            path,
            runtime_only,
            fail,
            format,
        } => commands::cycles(&session, &path, runtime_only, fail, format),
        Command::Complexity {
            path,
            files,
            limit,
            format,
        } => commands::complexity(&session, &path, files, limit, format),
        Command::Diagnostics {
            path,
            fail_on,
            severity,
            kinds,
            glob,
            format,
        } => commands::diagnostics(
            &session,
            &path,
            &commands::DiagnosticFilter {
                fail_on,
                severity,
                kinds,
                glob,
            },
            format,
        ),
        Command::Diff {
            base,
            head,
            staged,
            fail_on_regression,
            traversal,
            format,
        } => commands::diff(
            &session,
            &base,
            head.as_deref(),
            staged,
            fail_on_regression,
            &traversal,
            format,
        ),
        Command::Watch { path, format } => commands::watch(&session, &path, format),
        Command::Export {
            path,
            format,
            output,
        } => commands::export(&session, &path, format, output.as_deref()),
        Command::Visualize {
            path,
            output,
            no_open,
            focus,
            nonce,
        } => viewer::visualize(
            &session,
            &path,
            output.as_deref(),
            no_open,
            focus.as_deref(),
            nonce,
        ),
        Command::Cache { path, clear } => commands::cache(&session, &path, clear),
        Command::Serve => commands::serve(&session),
        Command::Schema { protocol } => commands::schema(protocol),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let level = match (cli.global.quiet, cli.global.verbose) {
        (true, _) => "error",
        (_, 0) => "warn",
        (_, 1) => "info",
        _ => "debug",
    };
    let filter = EnvFilter::try_from_env("CODEATLAS_LOG").unwrap_or_else(|_| EnvFilter::new(level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none())
        .without_time()
        .with_target(false)
        .init();

    let result = run(cli).and_then(|outcome| {
        output::print(&outcome.text)?;
        Ok(outcome.passed)
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(CHECK_FAILED),
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(ERROR)
        }
    }
}
