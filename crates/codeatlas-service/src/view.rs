//! Chooses which nodes to show so that clients never receive, lay out, or
//! draw a whole repository at once.

use crate::hierarchy::{Hierarchy, graph_for};
use crate::protocol::{GraphQuery, GraphView, ViewEdge, ViewNode};
use codeatlas_analysis::Analysis;
use codeatlas_core::Resolution;
use codeatlas_graph::{CodeGraph, Direction, Edge, Node, NodeId};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Clients may ask for less, never for more.
const MAX_NODES: usize = 1_500;

pub(crate) fn graph_view(
    analysis: &Analysis,
    hierarchy: &Hierarchy,
    query: &GraphQuery,
) -> GraphView {
    let scope = Scope {
        analysis,
        hierarchy,
        query,
        limit: query.limit.clamp(1, MAX_NODES),
    };
    match &query.focus {
        Some(focus) => scope.neighborhood(focus),
        None => scope.nested(),
    }
}

struct Scope<'a> {
    analysis: &'a Analysis,
    hierarchy: &'a Hierarchy,
    query: &'a GraphQuery,
    limit: usize,
}

impl<'a> Scope<'a> {
    fn accepts_edge(&self, edge: &Edge) -> bool {
        edge.resolution <= self.query.weakest
            && (self.query.include_type_only || !edge.type_only)
            && (self.query.kinds.is_empty() || self.query.kinds.contains(&edge.kind))
    }

    /// Groups have no language of their own and stay as long as one of their
    /// files does.
    fn accepts_node(&self, node: &Node) -> bool {
        self.query.languages.is_empty()
            || match node.language {
                Some(language) => self.query.languages.contains(&language),
                None => self.children(&node.id).next().is_some(),
            }
    }

    fn children(&self, id: &str) -> impl Iterator<Item = &'a Node> {
        let nodes = self.analysis.symbols().nodes();
        self.hierarchy
            .children(id)
            .iter()
            .map(|i| &nodes[*i])
            .filter(|n| {
                self.query.languages.is_empty()
                    || n.language
                        .is_some_and(|l| self.query.languages.contains(&l))
            })
    }

    fn view_node(&self, node: &Node, expanded: bool, container: Option<NodeId>) -> ViewNode {
        ViewNode {
            node: node.clone(),
            children: self.children(&node.id).count(),
            expanded,
            container,
        }
    }

    fn neighborhood(&self, focus: &NodeId) -> GraphView {
        let graph = graph_for(self.analysis, focus);
        let Some(seed) = graph.position(focus) else {
            return GraphView::default();
        };
        let depth = Some(self.query.depth);
        let mut reached: BTreeMap<usize, usize> = BTreeMap::new();
        for direction in [Direction::Dependencies, Direction::Dependents] {
            for visit in graph.traverse(&[seed], direction, depth, |e| self.accepts_edge(e)) {
                let nearest = reached.entry(visit.node).or_insert(visit.depth);
                *nearest = visit.depth.min(*nearest);
            }
        }
        let mut order: Vec<(usize, usize)> = reached
            .into_iter()
            .map(|(node, depth)| (depth, node))
            .filter(|(_, n)| *n == seed || self.accepts_node(&graph.nodes()[*n]))
            .collect();
        order.sort_unstable();
        let hidden = order.len().saturating_sub(self.limit);
        order.truncate(self.limit);
        let nodes: Vec<&Node> = order.iter().map(|(_, n)| &graph.nodes()[*n]).collect();
        let shown: HashSet<&str> = nodes.iter().map(|n| &*n.id).collect();
        let mut edges = Edges::default();
        // Walking the kept nodes avoids a scan of every edge.
        for node in &nodes {
            for edge in graph.outgoing(&node.id) {
                if shown.contains(&*edge.target) && self.accepts_edge(edge) {
                    edges.add(edge.source.clone(), edge.target.clone(), edge);
                }
            }
        }
        GraphView {
            nodes: nodes
                .into_iter()
                .map(|n| self.view_node(n, false, None))
                .collect(),
            edges: edges.finish(),
            not_expanded: Vec::new(),
            hidden,
        }
    }

    fn nested(&self) -> GraphView {
        let mut groups: Vec<&Node> = self
            .analysis
            .architecture()
            .nodes()
            .iter()
            .filter(|n| self.accepts_node(n))
            .collect();
        groups.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.id.cmp(&b.id)));
        let hidden = groups.len().saturating_sub(self.limit);
        groups.truncate(self.limit);
        groups.sort_by(|a, b| a.id.cmp(&b.id));

        // Containers come before their contents.
        let mut shown: Vec<(&Node, Option<NodeId>)> =
            groups.into_iter().map(|n| (n, None)).collect();
        let mut visible: HashSet<NodeId> = shown.iter().map(|(n, _)| n.id.clone()).collect();
        let mut expanded: HashSet<NodeId> = HashSet::new();
        let mut pending: Vec<&NodeId> = self.query.expanded.iter().collect();
        let mut not_expanded = Vec::new();
        loop {
            // An inner node becomes visible only once its container is open.
            let (ready, rest): (Vec<_>, Vec<_>) =
                pending.into_iter().partition(|id| visible.contains(*id));
            pending = rest;
            if ready.is_empty() {
                break;
            }
            for id in ready {
                let children: Vec<&Node> = self.children(id).collect();
                if children.is_empty() || expanded.contains(id) {
                    continue;
                }
                if shown.len() + children.len() > self.limit {
                    not_expanded.push(id.clone());
                    continue;
                }
                expanded.insert(id.clone());
                for child in children {
                    visible.insert(child.id.clone());
                    shown.push((child, Some(id.clone())));
                }
            }
        }

        let edges = self.visible_edges(&visible, &expanded);
        GraphView {
            nodes: shown
                .into_iter()
                .map(|(n, container)| self.view_node(n, expanded.contains(&n.id), container))
                .collect(),
            edges,
            not_expanded,
            hidden,
        }
    }

    /// Lifts relationships to the nodes that stand for their endpoints. Open
    /// files use the precise symbol relationships, closed ones their imports.
    fn visible_edges(
        &self,
        visible: &HashSet<NodeId>,
        expanded: &HashSet<NodeId>,
    ) -> Vec<ViewEdge> {
        let mut stand_ins = StandIns {
            analysis: self.analysis,
            visible,
            known: HashMap::new(),
        };
        let mut edges = Edges::default();
        let is_open = |id: &str| expanded.contains(id.split('#').next().unwrap_or(id));
        // Without this, a file hidden by its language would be represented by
        // the group around it.
        let in_scope = |id: &str| {
            self.query.languages.is_empty()
                || self
                    .analysis
                    .symbols()
                    .node(id)
                    .is_some_and(|n| self.accepts_node(n))
        };
        let mut lift = |graph: &'a CodeGraph, detailed: bool| {
            for edge in graph.edges() {
                if (is_open(&edge.source) || is_open(&edge.target)) != detailed
                    || !self.accepts_edge(edge)
                    || !in_scope(&edge.source)
                    || !in_scope(&edge.target)
                {
                    continue;
                }
                let (Some(source), Some(target)) =
                    (stand_ins.of(&edge.source), stand_ins.of(&edge.target))
                else {
                    continue;
                };
                // A container is not related to what is drawn inside it.
                if source == target || encloses(&source, &target) || encloses(&target, &source) {
                    continue;
                }
                edges.add(source, target, edge);
            }
        };
        lift(self.analysis.files(), false);
        if !expanded.is_empty() {
            lift(self.analysis.symbols(), true);
        }
        edges.finish()
    }
}

/// Whether `inner` is declared inside `outer`. Identifiers of symbols extend
/// those of their owners.
fn encloses(outer: &str, inner: &str) -> bool {
    inner.strip_prefix(outer).is_some_and(|rest| {
        rest.starts_with(if outer.contains('#') {
            &['.', ':'][..]
        } else {
            &['#'][..]
        })
    })
}

struct StandIns<'a> {
    analysis: &'a Analysis,
    visible: &'a HashSet<NodeId>,
    known: HashMap<NodeId, Option<NodeId>>,
}

impl StandIns<'_> {
    /// The innermost visible node that is or contains `id`.
    fn of(&mut self, id: &NodeId) -> Option<NodeId> {
        if self.visible.contains(id) {
            return Some(id.clone());
        }
        if let Some(known) = self.known.get(id) {
            return known.clone();
        }
        let mut current = self.analysis.symbols().node(id);
        let mut found = None;
        while let Some(node) = current {
            let Some(parent) = &node.parent else { break };
            if self.visible.contains(parent) {
                found = Some(parent.clone());
                break;
            }
            current = self.analysis.symbols().node(parent);
        }
        self.known.insert(id.clone(), found.clone());
        found
    }
}

#[derive(Default)]
struct Edges(BTreeMap<(NodeId, NodeId), ViewEdge>);

impl Edges {
    fn add(&mut self, source: NodeId, target: NodeId, edge: &Edge) {
        let merged = self
            .0
            .entry((source.clone(), target.clone()))
            .or_insert_with(|| ViewEdge {
                source,
                target,
                kinds: Vec::new(),
                resolution: Resolution::Unresolved,
                count: 0,
                type_only: true,
            });
        if let Err(at) = merged.kinds.binary_search(&edge.kind) {
            merged.kinds.insert(at, edge.kind);
        }
        merged.resolution = merged.resolution.min(edge.resolution);
        merged.count += edge.occurrences;
        merged.type_only &= edge.type_only;
    }

    fn finish(self) -> Vec<ViewEdge> {
        self.0.into_values().collect()
    }
}
