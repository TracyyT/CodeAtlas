use crate::hierarchy::{Hierarchy, ancestors, find, graph_for};
use crate::protocol::{Hit, ImpactResult, Inspection, Located, SearchResult};
use codeatlas_analysis::{Analysis, ImpactReport};
use codeatlas_core::RepoPath;
use codeatlas_graph::{Edge, Node, NodeId, NodeKind};
use std::collections::HashSet;

pub(crate) fn hit(node: &Node) -> Hit {
    Hit {
        id: node.id.clone(),
        label: node.label.clone(),
        kind: node.kind,
        location: node.location.clone(),
    }
}

pub(crate) fn inspect(
    analysis: &Analysis,
    hierarchy: &Hierarchy,
    id: &NodeId,
) -> Option<Inspection> {
    let node = find(analysis, id)?;
    let nodes = analysis.symbols().nodes();
    let graph = graph_for(analysis, id);
    let mut inside: Vec<&NodeId> = vec![&node.id];
    // Relationships of a class are those of its methods. Files and groups
    // have aggregated relationships already.
    if matches!(node.kind, NodeKind::Symbol(_)) {
        let mut next = 0;
        while next < inside.len() {
            let children = hierarchy.children(inside[next]);
            inside.extend(children.iter().map(|i| &nodes[*i].id));
            next += 1;
        }
    }
    let set: HashSet<&NodeId> = inside.iter().copied().collect();
    let crossing = |edges: Vec<&Edge>, other: fn(&Edge) -> &NodeId| -> Vec<Edge> {
        edges
            .into_iter()
            .filter(|e| !set.contains(other(e)))
            .cloned()
            .collect()
    };
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    for id in &inside {
        incoming.extend(crossing(graph.incoming(id), |e| &e.source));
        outgoing.extend(crossing(graph.outgoing(id), |e| &e.target));
    }
    let is_file = node.kind == NodeKind::File;
    let unresolved = analysis
        .links
        .unresolved()
        .filter(|u| set.contains(&u.source) || (is_file && u.location.file.as_str() == &**id))
        .cloned()
        .collect();
    let mut chain: Vec<Hit> = ancestors(analysis, id).into_iter().map(hit).collect();
    chain.reverse();
    Some(Inspection {
        node: node.clone(),
        ancestors: chain,
        members: hierarchy
            .children(id)
            .iter()
            .map(|i| hit(&nodes[*i]))
            .collect(),
        incoming,
        outgoing,
        unresolved,
        file_metrics: is_file
            .then(|| analysis.file_metrics())
            .and_then(|rows| rows.into_iter().find(|r| r.file.as_str() == &**id)),
    })
}

/// Ranks exact names first, then prefixes, then other matches.
pub(crate) fn search(analysis: &Analysis, query: &str, limit: usize) -> SearchResult {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return SearchResult {
            hits: Vec::new(),
            total: 0,
        };
    }
    let mut found: Vec<(u8, usize, &Node)> = analysis
        .symbols()
        .nodes()
        .iter()
        .filter_map(|node| {
            let label = node.label.to_lowercase();
            let name = label.rsplit(['.', ':']).next().unwrap_or(&label);
            let rank = if label == query || (name == query && node.kind != NodeKind::File) {
                0
            } else if label.starts_with(&query) || name.starts_with(&query) {
                1
            } else if label.contains(&query) {
                2
            } else if node.id.to_lowercase().contains(&query) {
                3
            } else {
                return None;
            };
            Some((rank, node.label.len(), node))
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1, &a.2.id).cmp(&(b.0, b.1, &b.2.id)));
    SearchResult {
        total: found.len(),
        hits: found
            .into_iter()
            .take(limit)
            .map(|(_, _, n)| hit(n))
            .collect(),
    }
}

pub(crate) fn locate(
    analysis: &Analysis,
    hierarchy: &Hierarchy,
    file: &RepoPath,
    line: u32,
) -> Located {
    let nodes = analysis.symbols().nodes();
    let mut node = analysis.files().node(file.as_str());
    while let Some(outer) = node {
        // Declarations may share a line; the shortest one is most specific.
        let inner = hierarchy
            .children(&outer.id)
            .iter()
            .map(|i| &nodes[*i])
            .filter_map(|n| Some((n, n.location.as_ref()?.range)))
            .filter(|(_, range)| range.contains_line(line))
            .min_by_key(|(_, range)| range.line_count());
        match inner {
            Some((inner, _)) => node = Some(inner),
            None => break,
        }
    }
    Located {
        node: node.map(hit),
    }
}

pub(crate) fn with_containers(analysis: &Analysis, report: ImpactReport) -> ImpactResult {
    let containers = report
        .targets
        .iter()
        .map(|t| &t.id)
        .chain(report.affected.iter().map(|a| &a.id))
        .map(|id| {
            let chain = ancestors(analysis, id);
            (id.clone(), chain.iter().map(|n| n.id.clone()).collect())
        })
        .collect();
    ImpactResult { report, containers }
}
