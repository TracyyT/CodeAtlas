use codeatlas_core::{
    FunctionMetrics, Language, ReferenceKind, RepoPath, Resolution, SourceRange, SymbolKind,
    Visibility,
};
use petgraph::graph::{DiGraph, NodeIndex};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Stable identifier: a file's path, `path#Qualified.name` for a symbol, or
/// `group:name` for an architecture group.
pub type NodeId = Arc<str>;

pub fn file_id(path: &RepoPath) -> NodeId {
    path.as_str().into()
}

pub fn symbol_id(path: &RepoPath, local_id: &str) -> NodeId {
    format!("{path}#{local_id}").into()
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Group,
    File,
    #[serde(untagged)]
    Symbol(SymbolKind),
}

impl NodeKind {
    pub fn label(self) -> &'static str {
        match self {
            NodeKind::Group => "group",
            NodeKind::File => "file",
            NodeKind::Symbol(kind) => kind.label(),
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Imports,
    ReExports,
    DynamicImport,
    /// A Rust `mod name;` declaration.
    DeclaresModule,
    Calls,
    Instantiates,
    Extends,
    Implements,
    Renders,
    UsesType,
    References,
}

impl EdgeKind {
    pub const ALL: [EdgeKind; 11] = [
        EdgeKind::Imports,
        EdgeKind::ReExports,
        EdgeKind::DynamicImport,
        EdgeKind::DeclaresModule,
        EdgeKind::Calls,
        EdgeKind::Instantiates,
        EdgeKind::Extends,
        EdgeKind::Implements,
        EdgeKind::Renders,
        EdgeKind::UsesType,
        EdgeKind::References,
    ];

    pub fn id(self) -> &'static str {
        match self {
            EdgeKind::Imports => "imports",
            EdgeKind::ReExports => "re_exports",
            EdgeKind::DynamicImport => "dynamic_import",
            EdgeKind::DeclaresModule => "declares_module",
            EdgeKind::Calls => "calls",
            EdgeKind::Instantiates => "instantiates",
            EdgeKind::Extends => "extends",
            EdgeKind::Implements => "implements",
            EdgeKind::Renders => "renders",
            EdgeKind::UsesType => "uses_type",
            EdgeKind::References => "references",
        }
    }

    /// Reads naturally between the source and the target.
    pub fn verb(self) -> &'static str {
        match self {
            EdgeKind::Imports => "imports",
            EdgeKind::ReExports => "re-exports",
            EdgeKind::DynamicImport => "dynamically imports",
            EdgeKind::DeclaresModule => "declares module",
            EdgeKind::Calls => "calls",
            EdgeKind::Instantiates => "instantiates",
            EdgeKind::Extends => "extends",
            EdgeKind::Implements => "implements",
            EdgeKind::Renders => "renders",
            EdgeKind::UsesType => "uses the type",
            EdgeKind::References => "references",
        }
    }
}

impl From<ReferenceKind> for EdgeKind {
    fn from(kind: ReferenceKind) -> Self {
        match kind {
            ReferenceKind::Calls => EdgeKind::Calls,
            ReferenceKind::Instantiates => EdgeKind::Instantiates,
            ReferenceKind::Extends => EdgeKind::Extends,
            ReferenceKind::Implements => EdgeKind::Implements,
            ReferenceKind::Renders => EdgeKind::Renders,
            ReferenceKind::UsesType => EdgeKind::UsesType,
            ReferenceKind::References => EdgeKind::References,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct Location {
    pub file: RepoPath,
    pub range: SourceRange,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Node {
    pub id: NodeId,
    pub label: String,
    pub kind: NodeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// Absent for groups.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// Enclosing symbol, file, or group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<NodeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    pub exported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<FunctionMetrics>,
    /// Number of files or symbols the node stands for.
    pub size: u32,
}

/// A relationship pointing from the dependent to its dependency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Edge {
    pub source: NodeId,
    pub target: NodeId,
    pub kind: EdgeKind,
    pub resolution: Resolution,
    /// First place in the source that creates the relationship.
    pub location: Location,
    /// Why the target was chosen, present unless the link is direct.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    /// Number of places that create the same relationship.
    pub occurrences: u32,
    /// Erased at runtime, such as `import type`.
    pub type_only: bool,
}

/// An immutable directed graph with constant-time neighbor lookup.
#[derive(Debug, Clone, Default)]
pub struct CodeGraph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    positions: HashMap<NodeId, usize>,
    /// Node and edge weights are their positions in the vectors above.
    topology: DiGraph<(), ()>,
}

impl CodeGraph {
    /// Edges whose endpoints are not among `nodes` are dropped.
    pub fn new(mut nodes: Vec<Node>, mut edges: Vec<Edge>) -> Self {
        nodes.sort_by(|a, b| a.id.cmp(&b.id));
        nodes.dedup_by(|a, b| a.id == b.id);
        let positions: HashMap<NodeId, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        edges.retain(|e| positions.contains_key(&e.source) && positions.contains_key(&e.target));
        edges.sort_by(|a, b| {
            (&a.source, &a.target, a.kind, &a.location).cmp(&(
                &b.source,
                &b.target,
                b.kind,
                &b.location,
            ))
        });
        let mut topology = DiGraph::with_capacity(nodes.len(), edges.len());
        for _ in &nodes {
            topology.add_node(());
        }
        for edge in &edges {
            topology.add_edge(
                NodeIndex::new(positions[&edge.source]),
                NodeIndex::new(positions[&edge.target]),
                (),
            );
        }
        Self {
            nodes,
            edges,
            positions,
            topology,
        }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.positions.get(id).copied()
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.position(id).map(|i| &self.nodes[i])
    }

    pub fn contains(&self, id: &str) -> bool {
        self.positions.contains_key(id)
    }

    /// Edges leaving a node: what it depends on.
    pub fn outgoing(&self, id: &str) -> Vec<&Edge> {
        self.incident(id, petgraph::Outgoing)
    }

    /// Edges arriving at a node: what depends on it.
    pub fn incoming(&self, id: &str) -> Vec<&Edge> {
        self.incident(id, petgraph::Incoming)
    }

    fn incident(&self, id: &str, direction: petgraph::Direction) -> Vec<&Edge> {
        let Some(position) = self.position(id) else {
            return Vec::new();
        };
        let mut positions = self.edge_positions(position, direction);
        positions.sort_unstable();
        positions.into_iter().map(|i| &self.edges[i]).collect()
    }

    pub(crate) fn edge_positions(&self, node: usize, direction: petgraph::Direction) -> Vec<usize> {
        use petgraph::visit::EdgeRef;
        self.topology
            .edges_directed(NodeIndex::new(node), direction)
            .map(|e| e.id().index())
            .collect()
    }

    /// Keeps the nodes and edges accepted by the predicates.
    pub fn filtered(
        &self,
        node: impl Fn(&Node) -> bool,
        edge: impl Fn(&Edge) -> bool,
    ) -> CodeGraph {
        CodeGraph::new(
            self.nodes.iter().filter(|n| node(n)).cloned().collect(),
            self.edges.iter().filter(|e| edge(e)).cloned().collect(),
        )
    }
}
