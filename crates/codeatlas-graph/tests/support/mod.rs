#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use codeatlas_core::config::{AnalysisConfig, ArchitectureConfig};
use codeatlas_graph::{CodeGraph, Edge, Grouping, Links, file_graph, symbol_graph};
use codeatlas_index::{CancelToken, Index, Indexer};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

pub struct Project {
    pub index: Index,
    pub links: Links,
    pub files: CodeGraph,
    pub symbols: CodeGraph,
}

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

pub fn index(root: &Path) -> Index {
    Indexer::new(root, AnalysisConfig::default(), None)
        .unwrap()
        .refresh(&Index::default(), &CancelToken::default())
        .unwrap()
        .0
}

pub fn load(root: &Path) -> Project {
    let index = index(root);
    let links = Links::build(&index);
    let grouping = Grouping::new(&ArchitectureConfig::default()).unwrap();
    Project {
        files: file_graph(&index, &links, &grouping),
        symbols: symbol_graph(&index, &links, &grouping),
        index,
        links,
    }
}

pub fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// Analyzes a repository described inline.
pub fn project(files: &[(&str, &str)]) -> Project {
    let dir = TempDir::new().unwrap();
    write(dir.path(), files);
    load(dir.path())
}

pub fn describe(edge: &Edge) -> String {
    format!(
        "{} {} {} [{}]",
        edge.source,
        edge.kind.id(),
        edge.target,
        edge.resolution.label()
    )
}

impl Project {
    pub fn symbol_edges(&self) -> Vec<String> {
        self.symbols.edges().iter().map(describe).collect()
    }

    pub fn file_edges(&self) -> Vec<String> {
        self.files.edges().iter().map(describe).collect()
    }

    #[track_caller]
    pub fn assert_edges(&self, expected: &[&str]) {
        let actual = self.symbol_edges();
        for edge in expected {
            assert!(
                actual.iter().any(|a| a == edge),
                "missing: {edge}\nhave:\n{}",
                actual.join("\n")
            );
        }
    }

    #[track_caller]
    pub fn edge(&self, source: &str, target: &str) -> &Edge {
        self.symbols
            .edges()
            .iter()
            .find(|e| &*e.source == source && &*e.target == target)
            .unwrap_or_else(|| {
                panic!(
                    "no edge {source} -> {target}\n{}",
                    self.symbol_edges().join("\n")
                )
            })
    }

    pub fn unresolved(&self) -> Vec<String> {
        self.links
            .unresolved()
            .map(|u| format!("{}: {} {:?}", u.source, u.name, u.reason))
            .collect()
    }
}
