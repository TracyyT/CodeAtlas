mod changes;
mod checks;
mod graphs;
mod overview;

pub use changes::{diff, impact, watch};
pub use checks::{DiagnosticFilter, complexity, cycles, diagnostics};
pub use graphs::{export, graph, schema, serve};
pub use overview::{cache, scan, summary};

use crate::args::Traversal;
use codeatlas_analysis::{Analysis, ImpactOptions, Project, Selection};
use codeatlas_index::is_manifest;
use std::path::Path;

/// Resolves a target the way a shell user types it: paths may be absolute or
/// relative to the current directory as well as to the repository.
pub fn select(project: &Project, target: &str) -> anyhow::Result<Selection> {
    let analysis = project.analysis();
    match analysis.select(target) {
        Ok(selection) => Ok(selection),
        Err(error) => match relative_to_root(project, target) {
            Some(path) => Ok(analysis.select_file(&path)?),
            None => Err(explain(analysis, target, error)),
        },
    }
}

fn relative_to_root(project: &Project, target: &str) -> Option<String> {
    let path = Path::new(target).canonicalize().ok()?;
    let relative = path.strip_prefix(project.root()).ok()?;
    codeatlas_core::RepoPath::from_relative(relative).map(|p| p.to_string())
}

/// A file that exists but was left out deserves a better message than
/// "not found".
fn explain(
    analysis: &Analysis,
    target: &str,
    error: codeatlas_analysis::SelectError,
) -> anyhow::Error {
    let skipped = analysis.index.skipped.iter().find(|s| s.path == target);
    if let Some(skipped) = skipped {
        return anyhow::anyhow!("{target} was skipped: {}", skipped.reason.label());
    }
    if is_manifest(target) {
        return anyhow::anyhow!("{target} configures module resolution and is not a source file");
    }
    error.into()
}

pub fn impact_options(traversal: &Traversal) -> ImpactOptions {
    ImpactOptions {
        max_depth: traversal.depth,
        kinds: traversal.relations.clone(),
        weakest: traversal.min_confidence,
        include_type_only: !traversal.runtime_only,
        ..ImpactOptions::default()
    }
}
