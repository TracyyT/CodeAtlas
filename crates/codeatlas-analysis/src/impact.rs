//! Change impact: walks dependencies backwards from the changed components.

use crate::Analysis;
use codeatlas_core::Resolution;
use codeatlas_graph::{CodeGraph, Direction, Edge, EdgeKind, Location, Node, NodeId, NodeKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImpactLevel {
    /// Files for a file target, symbols for a symbol target.
    #[default]
    Auto,
    File,
    Symbol,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ImpactOptions {
    pub level: ImpactLevel,
    /// Maximum number of hops. `None` is unlimited.
    pub max_depth: Option<usize>,
    /// Relationship kinds to follow. Empty follows all.
    pub kinds: Vec<EdgeKind>,
    /// Weakest resolution to follow.
    pub weakest: Resolution,
    /// Follow relationships that are erased at runtime.
    pub include_type_only: bool,
}

impl Default for ImpactOptions {
    fn default() -> Self {
        Self {
            level: ImpactLevel::Auto,
            max_depth: None,
            kinds: Vec::new(),
            weakest: Resolution::Ambiguous,
            include_type_only: true,
        }
    }
}

impl ImpactOptions {
    fn follows(&self, edge: &Edge) -> bool {
        edge.resolution <= self.weakest
            && (self.include_type_only || !edge.type_only)
            && (self.kinds.is_empty() || self.kinds.contains(&edge.kind))
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ImpactTarget {
    pub id: NodeId,
    pub label: String,
    pub kind: NodeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
}

impl ImpactTarget {
    pub(crate) fn of(node: &Node) -> Self {
        Self {
            id: node.id.clone(),
            label: node.label.clone(),
            kind: node.kind,
            location: node.location.clone(),
        }
    }
}

/// A component that depends on a target, directly or through others.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Affected {
    pub id: NodeId,
    pub label: String,
    pub kind: NodeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    pub group: String,
    /// Hops to the nearest target; 1 is a direct dependent.
    pub distance: usize,
    pub direct: bool,
    /// Weakest resolution along the path.
    pub confidence: Resolution,
    /// Shortest dependency path, from this component to the target.
    pub path: Vec<NodeId>,
    /// First relationship on that path.
    pub via: Edge,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ImpactGroup {
    pub name: String,
    pub direct: usize,
    pub indirect: usize,
}

/// Components that may be affected by a change. This is a statement about
/// static dependencies, not a prediction of runtime failure.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ImpactReport {
    pub targets: Vec<ImpactTarget>,
    pub level: ImpactLevel,
    pub max_depth: Option<usize>,
    /// Nearest first.
    pub affected: Vec<Affected>,
    pub groups: Vec<ImpactGroup>,
    pub direct_count: usize,
    pub indirect_count: usize,
}

impl Analysis {
    pub fn impact(&self, targets: &[NodeId], options: &ImpactOptions) -> ImpactReport {
        let all_files = targets.iter().all(|t| !t.contains('#'));
        let level = match options.level {
            ImpactLevel::Auto if all_files => ImpactLevel::File,
            ImpactLevel::Auto => ImpactLevel::Symbol,
            level => level,
        };
        let (graph, seeds) = if level == ImpactLevel::File {
            let graph = self.files();
            // A symbol is represented by its file at this level.
            let seeds = targets
                .iter()
                .filter_map(|t| graph.position(t.split('#').next().unwrap_or(t)))
                .collect();
            (graph, seeds)
        } else {
            let graph = self.symbols();
            (graph, with_members(graph, targets))
        };
        let affected = self.collect_affected(graph, &seeds, options);
        ImpactReport {
            targets: targets
                .iter()
                .filter_map(|t| self.symbols().node(t))
                .map(ImpactTarget::of)
                .collect(),
            level,
            max_depth: options.max_depth,
            groups: group(&affected),
            direct_count: affected.iter().filter(|a| a.direct).count(),
            indirect_count: affected.iter().filter(|a| !a.direct).count(),
            affected,
        }
    }

    pub(crate) fn collect_affected(
        &self,
        graph: &CodeGraph,
        seeds: &[usize],
        options: &ImpactOptions,
    ) -> Vec<Affected> {
        let visits = graph.traverse(seeds, Direction::Dependents, options.max_depth, |e| {
            options.follows(e)
        });
        let mut confidence: HashMap<usize, Resolution> = HashMap::new();
        let mut next_hop: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut affected = Vec::new();
        for visit in &visits {
            let Some(via) = visit.via else { continue };
            let edge = &graph.edges()[via];
            let Some(next) = graph.position(&edge.target) else {
                continue;
            };
            next_hop.insert(visit.node, (next, via));
            // Visits arrive nearest first, so the next hop is already known.
            let weakest = confidence
                .get(&next)
                .copied()
                .unwrap_or(Resolution::Resolved)
                .max(edge.resolution);
            confidence.insert(visit.node, weakest);

            let node = &graph.nodes()[visit.node];
            let mut path = vec![node.id.clone()];
            let mut explanation = format!("`{}`", display(node));
            let mut current = visit.node;
            while let Some((next, via)) = next_hop.get(&current) {
                let node = &graph.nodes()[*next];
                let joiner = if path.len() > 1 { ", which" } else { "" };
                // Long chains stay readable; `path` always has every hop.
                if path.len() <= 6 {
                    explanation.push_str(&format!(
                        "{joiner} {} `{}`",
                        graph.edges()[*via].kind.verb(),
                        display(node)
                    ));
                } else if path.len() == 7 {
                    explanation.push_str(", and so on");
                }
                path.push(node.id.clone());
                current = *next;
            }
            affected.push(Affected {
                id: node.id.clone(),
                label: display(node).to_owned(),
                kind: node.kind,
                group: node
                    .location
                    .as_ref()
                    .map(|l| self.grouping().group_of(&l.file))
                    .unwrap_or_default(),
                location: node.location.clone(),
                distance: visit.depth,
                direct: visit.depth == 1,
                confidence: weakest,
                path,
                via: edge.clone(),
                explanation,
            });
        }
        affected.sort_by(|a, b| (a.distance, &a.id).cmp(&(b.distance, &b.id)));
        affected
    }
}

fn display(node: &Node) -> &str {
    if node.kind == NodeKind::File {
        &node.id
    } else {
        &node.label
    }
}

/// Changing a class or file changes everything declared inside it.
pub(crate) fn with_members(graph: &CodeGraph, targets: &[NodeId]) -> Vec<usize> {
    let selected: HashSet<&NodeId> = targets.iter().collect();
    graph
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            let mut current = Some(*node);
            while let Some(node) = current {
                if selected.contains(&node.id) {
                    return true;
                }
                current = node.parent.as_ref().and_then(|p| graph.node(p));
            }
            false
        })
        .map(|(i, _)| i)
        .collect()
}

pub(crate) fn group(affected: &[Affected]) -> Vec<ImpactGroup> {
    let mut groups: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for item in affected {
        let counts = groups.entry(&item.group).or_default();
        if item.direct {
            counts.0 += 1;
        } else {
            counts.1 += 1;
        }
    }
    let mut groups: Vec<ImpactGroup> = groups
        .into_iter()
        .map(|(name, (direct, indirect))| ImpactGroup {
            name: name.to_owned(),
            direct,
            indirect,
        })
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.direct + g.indirect));
    groups
}

/// The symbol and everything nested in it. Relies on nodes being sorted by
/// identifier, which keeps members next to their owner's prefix.
pub(crate) fn with_members_of(graph: &CodeGraph, id: &NodeId) -> Vec<usize> {
    let Some(start) = graph.position(id) else {
        return Vec::new();
    };
    let mut members = vec![start];
    for (i, node) in graph.nodes().iter().enumerate().skip(start + 1) {
        let Some(rest) = node.id.strip_prefix(&**id) else {
            break;
        };
        if rest.starts_with(['.', ':']) {
            members.push(i);
        }
    }
    members
}
