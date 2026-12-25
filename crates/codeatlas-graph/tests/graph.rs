#![allow(clippy::unwrap_used, clippy::panic)]

use codeatlas_core::{RepoPath, Resolution, SourceRange};
use codeatlas_graph::{CodeGraph, Direction, Edge, EdgeKind, Location, Node, NodeKind};

fn node(id: &str) -> Node {
    Node {
        id: id.into(),
        label: id.into(),
        kind: NodeKind::File,
        language: None,
        location: None,
        parent: None,
        signature: None,
        doc: None,
        visibility: None,
        exported: false,
        metrics: None,
        size: 1,
    }
}

fn edge(source: &str, target: &str, resolution: Resolution) -> Edge {
    Edge {
        source: source.into(),
        target: target.into(),
        kind: EdgeKind::Imports,
        resolution,
        location: Location {
            file: RepoPath::parse(source).unwrap(),
            range: SourceRange::default(),
        },
        explanation: None,
        occurrences: 1,
        type_only: false,
    }
}

fn graph(edges: &[(&str, &str)]) -> CodeGraph {
    let nodes = edges.iter().flat_map(|(a, b)| [node(a), node(b)]).collect();
    let edges = edges
        .iter()
        .map(|(a, b)| edge(a, b, Resolution::Resolved))
        .collect();
    CodeGraph::new(nodes, edges)
}

fn reach(
    g: &CodeGraph,
    seed: &str,
    direction: Direction,
    depth: Option<usize>,
) -> Vec<(String, usize)> {
    g.traverse(&[g.position(seed).unwrap()], direction, depth, |_| true)
        .into_iter()
        .map(|v| (g.nodes()[v.node].id.to_string(), v.depth))
        .collect()
}

#[test]
fn reverse_traversal_handles_cycles_and_depth() {
    let g = graph(&[("a", "b"), ("b", "c"), ("c", "a"), ("d", "b"), ("e", "d")]);
    let names = |v: Vec<(String, usize)>| -> Vec<String> {
        v.into_iter().map(|(n, d)| format!("{n}{d}")).collect()
    };
    assert_eq!(
        names(reach(&g, "b", Direction::Dependents, None)),
        ["b0", "a1", "d1", "c2", "e2"]
    );
    assert_eq!(
        names(reach(&g, "b", Direction::Dependents, Some(1))),
        ["b0", "a1", "d1"]
    );
    assert_eq!(
        names(reach(&g, "e", Direction::Dependencies, None)),
        ["e0", "d1", "b2", "c3", "a4"]
    );
}

#[test]
fn equally_short_paths_prefer_stronger_resolution() {
    let g = CodeGraph::new(
        ["t", "x", "y", "z"].map(node).into(),
        vec![
            edge("x", "t", Resolution::Resolved),
            edge("y", "t", Resolution::Resolved),
            edge("z", "x", Resolution::Ambiguous),
            edge("z", "y", Resolution::Resolved),
        ],
    );
    let visits = g.traverse(
        &[g.position("t").unwrap()],
        Direction::Dependents,
        None,
        |_| true,
    );
    let last = visits.last().unwrap();
    assert_eq!(&*g.edges()[last.via.unwrap()].target, "y");
}

#[test]
fn cycles_report_a_shortest_path() {
    let g = graph(&[
        ("a", "b"),
        ("b", "c"),
        ("c", "d"),
        ("d", "a"),
        ("c", "b"),
        ("x", "x"),
        ("p", "q"),
        ("q", "p"),
        ("a", "p"),
    ]);
    let cycles = g.cycles(|_| true);
    assert_eq!(cycles.len(), 2);
    assert_eq!(cycles[0].members.len(), 4);
    let path: Vec<_> = cycles[0]
        .path
        .iter()
        .map(|e| (&*e.source, &*e.target))
        .collect();
    assert_eq!(path, [("b", "c"), ("c", "b")]);
}

#[test]
fn depth_counts_a_cycle_once() {
    let g = graph(&[("a", "b"), ("b", "c"), ("c", "b"), ("c", "d")]);
    assert_eq!(g.dependency_depths(|_| true), [2, 1, 1, 0]);
}

#[test]
fn very_long_chains_do_not_overflow() {
    let names: Vec<String> = (0..50_000).map(|i| format!("n{i:06}")).collect();
    let edges: Vec<_> = names
        .windows(2)
        .map(|w| (w[0].as_str(), w[1].as_str()))
        .collect();
    let g = graph(&edges);
    assert!(g.cycles(|_| true).is_empty());
    assert_eq!(g.dependency_depths(|_| true)[0], 49_999);
}

/// Built in memory because Windows does not allow quotes in file names.
#[test]
fn exports_are_escaped() {
    let g = graph(&[("a\"b.ts", "c.ts")]);
    let dot = codeatlas_graph::to_dot(&g);
    assert!(
        dot.contains(r#""a\"b.ts" -> "c.ts" [label="imports", style=solid];"#),
        "{dot}"
    );
    let mermaid = codeatlas_graph::to_mermaid(&g);
    assert!(mermaid.contains("n0[\"a&quot;b.ts\"]"), "{mermaid}");
    assert!(mermaid.contains("n0 -->|imports| n1"));
}
