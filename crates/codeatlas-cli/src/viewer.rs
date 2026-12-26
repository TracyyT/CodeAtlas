//! `codeatlas visualize`: renders the graphs into one HTML file.

use crate::args::PathArg;
use crate::commands::select;
use crate::{Outcome, Session};
use anyhow::Context;
use codeatlas_analysis::{Analysis, Project};
use codeatlas_core::Resolution;
use codeatlas_graph::{CodeGraph, EdgeKind, NodeId, NodeKind};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const TEMPLATE: &str = include_str!("../assets/viewer.html");

/// Above this many symbols the page only contains files and groups.
const MAX_SYMBOLS: usize = 20_000;

#[derive(Serialize)]
struct Data<'a> {
    name: &'a str,
    nodes: Vec<ViewNode<'a>>,
    #[serde(rename = "fileEdges")]
    file_edges: Vec<ViewEdge<'a>>,
    #[serde(rename = "symbolEdges")]
    symbol_edges: Vec<ViewEdge<'a>>,
    truncated: bool,
    focus: Option<NodeId>,
}

#[derive(Serialize)]
struct ViewNode<'a> {
    id: &'a str,
    label: &'a str,
    kind: NodeKind,
    parent: Option<&'a str>,
    file: Option<&'a str>,
    line: Option<u32>,
    signature: Option<&'a str>,
    complexity: Option<u32>,
    exported: bool,
}

#[derive(Serialize)]
struct ViewEdge<'a> {
    source: &'a str,
    target: &'a str,
    kind: EdgeKind,
    resolution: Resolution,
    explanation: Option<&'a str>,
}

fn nodes(graph: &CodeGraph) -> impl Iterator<Item = ViewNode<'_>> {
    graph.nodes().iter().map(|n| ViewNode {
        id: &n.id,
        label: &n.label,
        kind: n.kind,
        parent: n.parent.as_deref(),
        file: n.location.as_ref().map(|l| l.file.as_str()),
        line: n.location.as_ref().map(|l| l.range.start.line),
        signature: n.signature.as_deref(),
        complexity: n.metrics.map(|m| m.cyclomatic),
        exported: n.exported,
    })
}

fn edges(graph: &CodeGraph) -> Vec<ViewEdge<'_>> {
    graph
        .edges()
        .iter()
        .map(|e| ViewEdge {
            source: &e.source,
            target: &e.target,
            kind: e.kind,
            resolution: e.resolution,
            explanation: e.explanation.as_deref(),
        })
        .collect()
}

fn render(
    analysis: &Analysis,
    name: &str,
    focus: Option<NodeId>,
    nonce: &str,
) -> anyhow::Result<String> {
    let symbols = analysis.symbols();
    let truncated = symbols.nodes().len() > MAX_SYMBOLS;
    let detail = if truncated { analysis.files() } else { symbols };
    let data = Data {
        name,
        nodes: nodes(analysis.architecture())
            .chain(nodes(detail))
            .collect(),
        file_edges: edges(analysis.files()),
        symbol_edges: if truncated {
            Vec::new()
        } else {
            edges(symbols)
        },
        truncated,
        focus: focus.filter(|f| detail.contains(f)),
    };
    // `<` could close the script element early, so it never appears verbatim.
    let json = serde_json::to_string(&data)?.replace('<', "\\u003c");
    Ok(TEMPLATE
        .replace("__NONCE__", nonce)
        .replacen("__DATA__", &json, 1))
}

pub fn visualize(
    session: &Session,
    path: &PathArg,
    output: Option<&Path>,
    no_open: bool,
    focus: Option<&str>,
    nonce: Option<String>,
) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let focus = focus
        .map(|f| select(&project, f))
        .transpose()?
        .map(|s| s.id);
    let nonce = nonce.unwrap_or_else(fresh_nonce);
    let page = render(project.analysis(), &project.name(), focus, &nonce)?;
    if output == Some(Path::new("-")) {
        return Ok(page.into());
    }
    let file = match output {
        Some(file) => file.to_path_buf(),
        None => temporary_file(&project)?,
    };
    std::fs::write(&file, page).with_context(|| format!("could not write {}", file.display()))?;
    if !no_open && let Err(error) = open_in_browser(&file) {
        session.note(&format!("Could not open a browser: {error}"));
    }
    Ok(format!("{}\n", file.display()).into())
}

fn fresh_nonce() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{now:x}{:x}", std::process::id())
}

/// The page contains names and signatures from the repository, so it goes
/// into a directory that other users cannot read.
fn temporary_file(project: &Project) -> anyhow::Result<PathBuf> {
    let directory = std::env::temp_dir().join(format!("codeatlas-{}", fresh_nonce()));
    // Only Unix changes the builder before using it.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&directory)
        .context("could not create a temporary directory")?;
    let name: String = project
        .name()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    Ok(directory.join(format!("{name}.html")))
}

fn open_in_browser(file: &Path) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        // Explorer opens the default handler without involving a shell.
        Command::new("explorer")
    } else {
        Command::new("xdg-open")
    };
    command
        .arg(std::path::absolute(file)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}
