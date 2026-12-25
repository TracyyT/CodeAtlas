use codeatlas_core::{Config, ConfigError};
use codeatlas_graph::{
    CodeGraph, Cycle, EdgeKind, Grouping, Links, architecture_graph, file_graph, symbol_graph,
};
use codeatlas_index::Index;
use std::sync::OnceLock;

/// An immutable, fully linked snapshot of a repository or Git revision.
/// Graphs are built on first use.
pub struct Analysis {
    pub config: Config,
    pub index: Index,
    pub links: Links,
    grouping: Grouping,
    files: OnceLock<CodeGraph>,
    symbols: OnceLock<CodeGraph>,
    architecture: OnceLock<CodeGraph>,
}

impl Analysis {
    pub fn new(config: Config, index: Index, links: Links) -> Result<Self, ConfigError> {
        Ok(Self {
            grouping: Grouping::new(&config.architecture)?,
            config,
            index,
            links,
            files: OnceLock::new(),
            symbols: OnceLock::new(),
            architecture: OnceLock::new(),
        })
    }

    pub fn grouping(&self) -> &Grouping {
        &self.grouping
    }

    pub fn files(&self) -> &CodeGraph {
        self.files
            .get_or_init(|| file_graph(&self.index, &self.links, &self.grouping))
    }

    pub fn symbols(&self) -> &CodeGraph {
        self.symbols
            .get_or_init(|| symbol_graph(&self.index, &self.links, &self.grouping))
    }

    pub fn architecture(&self) -> &CodeGraph {
        self.architecture
            .get_or_init(|| architecture_graph(self.files()))
    }

    /// Circular dependencies between files. Module declarations are left out:
    /// a Rust parent declaring a child that uses `super` is not a cycle worth
    /// reporting.
    pub fn cycles(&self) -> Vec<Cycle> {
        self.files()
            .cycles(|edge| edge.kind != EdgeKind::DeclaresModule)
    }
}
