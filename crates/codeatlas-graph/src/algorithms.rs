use crate::graph::{CodeGraph, Edge, NodeId};
use petgraph::graph::{DiGraph, NodeIndex};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Follow edges: what the seeds depend on.
    Dependencies,
    /// Follow edges backwards: what depends on the seeds.
    Dependents,
}

/// A node reached by a breadth-first traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visit {
    pub node: usize,
    /// Hops from the nearest seed; seeds have depth 0.
    pub depth: usize,
    /// Edge through which the node was first reached.
    pub via: Option<usize>,
}

/// A strongly connected component with more than one node.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Cycle {
    pub members: Vec<NodeId>,
    /// A shortest closed walk through the group. The target of the last edge
    /// is the source of the first.
    pub path: Vec<Edge>,
}

impl CodeGraph {
    /// Breadth-first traversal, safe on cyclic graphs. Among equally short
    /// routes the one with the strongest resolution is recorded.
    pub fn traverse(
        &self,
        seeds: &[usize],
        direction: Direction,
        max_depth: Option<usize>,
        follow: impl Fn(&Edge) -> bool,
    ) -> Vec<Visit> {
        let petgraph_direction = match direction {
            Direction::Dependencies => petgraph::Outgoing,
            Direction::Dependents => petgraph::Incoming,
        };
        let mut seen: HashSet<usize> = seeds.iter().copied().collect();
        let mut order: Vec<Visit> = Vec::new();
        let mut seeds: Vec<usize> = seen.iter().copied().collect();
        seeds.sort_unstable();
        order.extend(seeds.into_iter().map(|node| Visit {
            node,
            depth: 0,
            via: None,
        }));
        let mut start = 0;
        let mut depth = 0;
        while start < order.len() && max_depth.is_none_or(|max| depth < max) {
            depth += 1;
            let level = start..order.len();
            start = order.len();
            let mut candidates: Vec<usize> = level
                .flat_map(|i| self.edge_positions(order[i].node, petgraph_direction))
                .filter(|e| follow(&self.edges()[*e]))
                .collect();
            candidates.sort_by_key(|e| (self.edges()[*e].resolution, *e));
            for edge in candidates {
                let id = match direction {
                    Direction::Dependencies => &self.edges()[edge].target,
                    Direction::Dependents => &self.edges()[edge].source,
                };
                if let Some(node) = self.position(id)
                    && seen.insert(node)
                {
                    order.push(Visit {
                        node,
                        depth,
                        via: Some(edge),
                    });
                }
            }
        }
        order
    }

    /// Finds circular dependencies among the edges accepted by `include`.
    /// Nodes that only reference themselves are not reported.
    pub fn cycles(&self, include: impl Fn(&Edge) -> bool) -> Vec<Cycle> {
        let mut graph: DiGraph<(), usize> =
            DiGraph::with_capacity(self.nodes().len(), self.edges().len());
        for _ in self.nodes() {
            graph.add_node(());
        }
        for (index, edge) in self.edges().iter().enumerate() {
            if include(edge)
                && let (Some(source), Some(target)) =
                    (self.position(&edge.source), self.position(&edge.target))
            {
                graph.add_edge(NodeIndex::new(source), NodeIndex::new(target), index);
            }
        }
        // Kosaraju's algorithm runs without recursion in petgraph, so long
        // dependency chains cannot exhaust the stack.
        let mut cycles: Vec<Cycle> = petgraph::algo::kosaraju_scc(&graph)
            .into_iter()
            .filter(|component| component.len() > 1)
            .map(|mut component| {
                component.sort_unstable();
                let path = shortest_cycle(&graph, &component);
                Cycle {
                    members: component
                        .iter()
                        .map(|n| self.nodes()[n.index()].id.clone())
                        .collect(),
                    path: path.into_iter().map(|e| self.edges()[e].clone()).collect(),
                }
            })
            .collect();
        cycles.sort_by(|a, b| a.members.cmp(&b.members));
        cycles
    }

    /// Longest chain of dependencies below each node. Members of a cycle share
    /// one value because the cycle counts as a single step.
    pub fn dependency_depths(&self, include: impl Fn(&Edge) -> bool) -> Vec<usize> {
        let mut graph: DiGraph<(), ()> = DiGraph::new();
        for _ in self.nodes() {
            graph.add_node(());
        }
        for edge in self.edges().iter().filter(|e| include(e)) {
            if let (Some(source), Some(target)) =
                (self.position(&edge.source), self.position(&edge.target))
            {
                graph.add_edge(NodeIndex::new(source), NodeIndex::new(target), ());
            }
        }
        // Components arrive in postorder: dependencies before dependents.
        let mut depths = vec![0; self.nodes().len()];
        let mut done = vec![false; self.nodes().len()];
        for component in petgraph::algo::kosaraju_scc(&graph) {
            let depth = component
                .iter()
                .flat_map(|n| graph.neighbors(*n))
                .filter(|n| done[n.index()])
                .map(|n| depths[n.index()] + 1)
                .max()
                .unwrap_or(0);
            for node in component {
                depths[node.index()] = depth;
                done[node.index()] = true;
            }
        }
        depths
    }
}

/// Searches from a bounded number of members, which keeps very large
/// components affordable while still finding a readable example.
fn shortest_cycle(graph: &DiGraph<(), usize>, component: &[NodeIndex]) -> Vec<usize> {
    let members: HashSet<NodeIndex> = component.iter().copied().collect();
    let mut best: Vec<usize> = Vec::new();
    for start in component.iter().take(64) {
        if best.len() == 2 {
            break;
        }
        if let Some(path) = cycle_through(graph, &members, *start)
            && (best.is_empty() || path.len() < best.len())
        {
            best = path;
        }
    }
    best
}

fn cycle_through(
    graph: &DiGraph<(), usize>,
    members: &HashSet<NodeIndex>,
    start: NodeIndex,
) -> Option<Vec<usize>> {
    use petgraph::visit::EdgeRef;
    let mut reached: HashMap<NodeIndex, (NodeIndex, usize)> = HashMap::new();
    let mut queue = VecDeque::from([start]);
    while let Some(node) = queue.pop_front() {
        let mut edges: Vec<_> = graph
            .edges(node)
            .filter(|e| members.contains(&e.target()) && e.target() != node)
            .map(|e| (*e.weight(), e.target()))
            .collect();
        edges.sort_unstable();
        for (edge, target) in edges {
            if target == start {
                let mut path = vec![edge];
                let mut current = node;
                while current != start {
                    let (previous, edge) = reached[&current];
                    path.push(edge);
                    current = previous;
                }
                path.reverse();
                return Some(path);
            }
            reached.entry(target).or_insert_with(|| {
                queue.push_back(target);
                (node, edge)
            });
        }
    }
    None
}
