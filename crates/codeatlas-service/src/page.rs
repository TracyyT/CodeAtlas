//! A self-contained interactive page, used by `codeatlas visualize` and by
//! editor webviews.

use codeatlas_analysis::Analysis;
use codeatlas_core::Resolution;
use codeatlas_graph::{CodeGraph, EdgeKind, NodeId, NodeKind};
use serde::Serialize;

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

/// Renders the graphs into one HTML document. `nonce` must be alphanumeric.
pub fn render_page(
    analysis: &Analysis,
    name: &str,
    focus: Option<NodeId>,
    nonce: &str,
) -> serde_json::Result<String> {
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
