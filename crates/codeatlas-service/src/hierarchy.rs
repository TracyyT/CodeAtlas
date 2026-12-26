use codeatlas_analysis::Analysis;
use codeatlas_graph::{CodeGraph, Node, NodeId};
use std::collections::HashMap;

/// Containment: groups hold files, files hold symbols, symbols hold members.
pub(crate) struct Hierarchy {
    children: HashMap<NodeId, Vec<usize>>,
}

impl Hierarchy {
    pub fn new(analysis: &Analysis) -> Self {
        let mut children: HashMap<NodeId, Vec<usize>> = HashMap::new();
        for (i, node) in analysis.symbols().nodes().iter().enumerate() {
            if let Some(parent) = &node.parent {
                children.entry(parent.clone()).or_default().push(i);
            }
        }
        Self { children }
    }

    /// Positions in the symbol graph.
    pub fn children(&self, id: &str) -> &[usize] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }
}

/// Finds a node of any kind.
pub(crate) fn find<'a>(analysis: &'a Analysis, id: &str) -> Option<&'a Node> {
    analysis
        .symbols()
        .node(id)
        .or_else(|| analysis.architecture().node(id))
}

/// Enclosing nodes, innermost first.
pub(crate) fn ancestors<'a>(analysis: &'a Analysis, id: &str) -> Vec<&'a Node> {
    let mut chain = Vec::new();
    let mut current = find(analysis, id);
    while let Some(parent) = current
        .and_then(|n| n.parent.as_deref())
        .and_then(|p| find(analysis, p))
    {
        chain.push(parent);
        current = Some(parent);
    }
    chain
}

/// The graph in which a node of this kind has its relationships.
pub(crate) fn graph_for<'a>(analysis: &'a Analysis, id: &str) -> &'a CodeGraph {
    if analysis.architecture().contains(id) {
        analysis.architecture()
    } else if analysis.files().contains(id) {
        analysis.files()
    } else {
        analysis.symbols()
    }
}
