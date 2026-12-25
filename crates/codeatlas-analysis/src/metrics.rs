use crate::Analysis;
use codeatlas_core::{FunctionMetrics, RepoPath};
use codeatlas_graph::{EdgeKind, Location, NodeId};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::HashSet;

/// Position of a file in the dependency graph.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FileMetrics {
    pub file: RepoPath,
    pub group: String,
    pub lines: u32,
    pub symbols: u32,
    /// Import and export statements elsewhere that name this file.
    pub incoming: u32,
    /// Import and export statements in this file that name repository files.
    pub outgoing: u32,
    /// Distinct files that depend on this one.
    pub fan_in: usize,
    /// Distinct files this one depends on.
    pub fan_out: usize,
    /// Longest chain of dependencies below this file.
    pub depth: usize,
    /// Dependencies on files in another directory.
    pub cross_directory: usize,
    /// `fan_out / (fan_in + fan_out)`: 0 is depended upon, 1 only depends.
    pub instability: f64,
    /// Neither depends on nor is used by another file.
    pub isolated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FunctionRow {
    pub id: NodeId,
    pub name: String,
    pub location: Location,
    pub metrics: FunctionMetrics,
}

impl Analysis {
    /// Metrics for every file, most connected first.
    pub fn file_metrics(&self) -> Vec<FileMetrics> {
        let graph = self.files();
        let depths = graph.dependency_depths(|e| e.kind != EdgeKind::DeclaresModule);
        let mut rows: Vec<FileMetrics> = self
            .index
            .files
            .iter()
            .map(|(path, entry)| {
                let incoming = graph.incoming(path.as_str());
                let outgoing = graph.outgoing(path.as_str());
                let fan_in = incoming
                    .iter()
                    .map(|e| &e.source)
                    .collect::<HashSet<_>>()
                    .len();
                let targets: HashSet<&NodeId> = outgoing.iter().map(|e| &e.target).collect();
                let fan_out = targets.len();
                let directory = |p: &str| p.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
                FileMetrics {
                    file: path.clone(),
                    group: self.grouping().group_of(path),
                    lines: entry.facts.lines,
                    symbols: entry.facts.symbols.len() as u32,
                    incoming: incoming.iter().map(|e| e.occurrences).sum(),
                    outgoing: outgoing.iter().map(|e| e.occurrences).sum(),
                    fan_in,
                    fan_out,
                    depth: graph.position(path.as_str()).map_or(0, |i| depths[i]),
                    cross_directory: targets
                        .iter()
                        .filter(|t| directory(t) != path.directory())
                        .count(),
                    instability: if fan_in + fan_out == 0 {
                        0.0
                    } else {
                        fan_out as f64 / (fan_in + fan_out) as f64
                    },
                    isolated: fan_in + fan_out == 0,
                }
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.fan_in + b.fan_out)
                .cmp(&(a.fan_in + a.fan_out))
                .then_with(|| a.file.cmp(&b.file))
        });
        rows
    }

    /// Metrics for every function and method, most complex first.
    pub fn function_metrics(&self) -> Vec<FunctionRow> {
        let mut rows: Vec<FunctionRow> = self
            .symbols()
            .nodes()
            .iter()
            .filter_map(|node| {
                Some(FunctionRow {
                    id: node.id.clone(),
                    name: node.label.clone(),
                    location: node.location.clone()?,
                    metrics: node.metrics?,
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.metrics.cyclomatic, b.metrics.lines)
                .cmp(&(a.metrics.cyclomatic, a.metrics.lines))
                .then_with(|| a.id.cmp(&b.id))
        });
        rows
    }
}
