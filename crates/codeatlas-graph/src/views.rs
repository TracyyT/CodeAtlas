//! Builds the graph views from an index and its links.

use crate::graph::{
    CodeGraph, Edge, EdgeKind, Location, Node, NodeId, NodeKind, file_id, symbol_id,
};
use crate::link::Links;
use codeatlas_core::config::{ArchitectureConfig, glob_set};
use codeatlas_core::{ConfigError, Position, RepoPath, SourceRange, SymbolFact};
use codeatlas_index::{FileEntry, Index};
use globset::GlobSet;
use std::collections::BTreeMap;

/// Assigns files to architecture groups.
pub struct Grouping {
    modules: Vec<(String, GlobSet)>,
    depth: usize,
}

impl Grouping {
    pub fn new(config: &ArchitectureConfig) -> Result<Self, ConfigError> {
        let modules = config
            .modules
            .iter()
            .map(|m| Ok((m.name.clone(), glob_set(&m.paths)?)))
            .collect::<Result<_, ConfigError>>()?;
        Ok(Self {
            modules,
            depth: config.group_depth.max(1),
        })
    }

    /// Configured modules take precedence, then leading directories.
    pub fn group_of(&self, path: &RepoPath) -> String {
        if let Some((name, _)) = self
            .modules
            .iter()
            .find(|(_, globs)| globs.is_match(path.as_str()))
        {
            return name.clone();
        }
        let directory = path.directory();
        if directory.is_empty() {
            return "(root)".to_owned();
        }
        let parts: Vec<&str> = directory.split('/').take(self.depth).collect();
        parts.join("/")
    }
}

fn group_id(name: &str) -> NodeId {
    format!("group:{name}").into()
}

fn file_node(path: &RepoPath, entry: &FileEntry, grouping: &Grouping) -> Node {
    Node {
        id: file_id(path),
        label: path.file_name().to_owned(),
        kind: NodeKind::File,
        language: Some(entry.language),
        location: Some(Location {
            file: path.clone(),
            range: SourceRange {
                start: Position { line: 1, column: 1 },
                end: Position {
                    line: entry.facts.lines.max(1),
                    column: 1,
                },
            },
        }),
        parent: Some(group_id(&grouping.group_of(path))),
        signature: None,
        doc: None,
        visibility: None,
        exported: false,
        metrics: None,
        size: entry.facts.symbols.len() as u32,
    }
}

fn symbol_node(path: &RepoPath, entry: &FileEntry, symbol: &SymbolFact) -> Node {
    let parent = match symbol.parent {
        Some(i) => symbol_id(path, &entry.facts.symbols[i as usize].local_id),
        None => file_id(path),
    };
    Node {
        id: symbol_id(path, &symbol.local_id),
        label: symbol.qualified_name.clone(),
        kind: NodeKind::Symbol(symbol.kind),
        language: Some(entry.language),
        location: Some(Location {
            file: path.clone(),
            range: symbol.range,
        }),
        parent: Some(parent),
        signature: Some(symbol.signature.clone()),
        doc: symbol.doc.clone(),
        visibility: Some(symbol.visibility),
        exported: symbol.exported,
        metrics: symbol.metrics,
        size: 1,
    }
}

/// Files connected by imports, exports, and module declarations.
pub fn file_graph(index: &Index, links: &Links, grouping: &Grouping) -> CodeGraph {
    let nodes = index
        .files
        .iter()
        .map(|(path, entry)| file_node(path, entry, grouping))
        .collect();
    let edges = links
        .files()
        .values()
        .flat_map(|f| f.module_edges.iter().cloned())
        .collect();
    CodeGraph::new(nodes, edges)
}

/// Symbols connected by references. Files take part as nodes because
/// module-level code can depend on symbols too.
pub fn symbol_graph(index: &Index, links: &Links, grouping: &Grouping) -> CodeGraph {
    let mut nodes = Vec::new();
    for (path, entry) in &index.files {
        nodes.push(file_node(path, entry, grouping));
        nodes.extend(
            entry
                .facts
                .symbols
                .iter()
                .map(|s| symbol_node(path, entry, s)),
        );
    }
    let edges = links
        .files()
        .values()
        .flat_map(|f| f.symbol_edges.iter().cloned())
        .collect();
    CodeGraph::new(nodes, edges)
}

/// Calls and instantiations only. Files appear when module-level code makes a
/// call.
pub fn call_graph(symbols: &CodeGraph) -> CodeGraph {
    let is_call = |e: &Edge| matches!(e.kind, EdgeKind::Calls | EdgeKind::Instantiates);
    symbols.filtered(
        |node| match node.kind {
            NodeKind::Symbol(kind) => {
                kind.is_callable()
                    || symbols.incoming(&node.id).into_iter().any(is_call)
                    || symbols.outgoing(&node.id).into_iter().any(is_call)
            }
            NodeKind::File => symbols.outgoing(&node.id).into_iter().any(is_call),
            NodeKind::Group => false,
        },
        is_call,
    )
}

/// Collapses the file graph into groups. Dependencies within a group are
/// omitted.
pub fn architecture_graph(files: &CodeGraph) -> CodeGraph {
    let mut groups: BTreeMap<NodeId, u32> = BTreeMap::new();
    for node in files.nodes() {
        if let Some(parent) = &node.parent {
            *groups.entry(parent.clone()).or_default() += 1;
        }
    }
    let nodes = groups
        .iter()
        .map(|(id, size)| Node {
            id: id.clone(),
            label: id.trim_start_matches("group:").to_owned(),
            kind: NodeKind::Group,
            language: None,
            location: None,
            parent: None,
            signature: None,
            doc: None,
            visibility: None,
            exported: false,
            metrics: None,
            size: *size,
        })
        .collect();

    let parent = |id: &str| files.node(id).and_then(|n| n.parent.clone());
    let mut edges: BTreeMap<(NodeId, NodeId), Edge> = BTreeMap::new();
    for edge in files.edges() {
        let (Some(source), Some(target)) = (parent(&edge.source), parent(&edge.target)) else {
            continue;
        };
        if source == target {
            continue;
        }
        edges
            .entry((source.clone(), target.clone()))
            .and_modify(|existing| {
                existing.occurrences += 1;
                existing.type_only &= edge.type_only;
                existing.resolution = existing.resolution.min(edge.resolution);
            })
            .or_insert_with(|| Edge {
                source,
                target,
                kind: EdgeKind::Imports,
                resolution: edge.resolution,
                location: edge.location.clone(),
                explanation: None,
                occurrences: 1,
                type_only: edge.type_only,
            });
    }
    let edges = edges
        .into_values()
        .map(|mut edge| {
            edge.explanation = Some(match edge.occurrences {
                1 => "1 file dependency".to_owned(),
                n => format!("{n} file dependencies"),
            });
            edge
        })
        .collect();
    CodeGraph::new(nodes, edges)
}
