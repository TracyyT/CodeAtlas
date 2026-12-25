//! Text formats for external graph tools.

use crate::graph::{CodeGraph, Edge, Node, NodeKind};
use codeatlas_core::Resolution;
use std::fmt::Write;

/// Escapes the characters that end or alter a quoted DOT string.
fn dot_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}

fn display_label(node: &Node) -> &str {
    if node.kind == NodeKind::File {
        &node.id
    } else {
        &node.label
    }
}

fn edge_label(edge: &Edge) -> String {
    match edge.resolution {
        Resolution::Resolved => edge.kind.verb().to_owned(),
        other => format!("{} ({})", edge.kind.verb(), other.label()),
    }
}

/// Renders Graphviz DOT. Relationships that are not fully resolved are dashed
/// and labeled.
pub fn to_dot(graph: &CodeGraph) -> String {
    let mut out = String::from(
        "digraph codeatlas {\n  rankdir=LR;\n  node [shape=box, fontname=\"Helvetica\"];\n",
    );
    // Writing to a String cannot fail.
    for node in graph.nodes() {
        let shape = match node.kind {
            NodeKind::Group => "folder",
            NodeKind::File => "note",
            NodeKind::Symbol(kind) if kind.is_callable() => "box",
            NodeKind::Symbol(_) => "component",
        };
        let _ = writeln!(
            out,
            "  \"{}\" [label=\"{}\", shape={shape}];",
            dot_text(&node.id),
            dot_text(display_label(node)),
        );
    }
    for edge in graph.edges() {
        let style = match edge.resolution {
            Resolution::Resolved => "solid",
            Resolution::Inferred => "dashed",
            _ => "dotted",
        };
        let _ = writeln!(
            out,
            "  \"{}\" -> \"{}\" [label=\"{}\", style={style}];",
            dot_text(&edge.source),
            dot_text(&edge.target),
            edge_label(edge),
        );
    }
    out.push_str("}\n");
    out
}

/// Renders a Mermaid flowchart. Mermaid restricts identifiers, so nodes are
/// numbered and carry their names as labels.
pub fn to_mermaid(graph: &CodeGraph) -> String {
    let mut out = String::from("flowchart LR\n");
    let label = |text: &str| {
        text.replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    for (i, node) in graph.nodes().iter().enumerate() {
        let _ = writeln!(out, "  n{i}[\"{}\"]", label(display_label(node)));
    }
    for edge in graph.edges() {
        if let (Some(source), Some(target)) =
            (graph.position(&edge.source), graph.position(&edge.target))
        {
            let arrow = if edge.resolution == Resolution::Resolved {
                "-->"
            } else {
                "-.->"
            };
            let _ = writeln!(out, "  n{source} {arrow}|{}| n{target}", edge_label(edge));
        }
    }
    out
}
