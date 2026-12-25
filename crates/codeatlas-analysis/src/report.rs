//! Versioned, serializable results. `docs/json-schema.md` documents the
//! compatibility policy.

use crate::{Analysis, Diagnostic, Severity};
use codeatlas_core::{Language, RepoPath, Resolution};
use codeatlas_graph::{CodeGraph, Cycle, Edge, Node, Unresolved};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

/// Increased when a field is removed or changes meaning. Added fields do not
/// change it.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RepositoryInfo {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LanguageStats {
    pub language: Language,
    pub label: String,
    pub files: usize,
    pub code_lines: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Summary {
    /// Every regular file that is not ignored or excluded.
    pub total_files: usize,
    pub source_files: usize,
    pub total_bytes: u64,
    pub lines: u64,
    /// Lines that are not blank. Comments are included.
    pub code_lines: u64,
    pub languages: Vec<LanguageStats>,
    pub symbols: usize,
    pub file_dependencies: usize,
    pub symbol_dependencies: usize,
    /// Symbol relationships by resolution.
    pub resolutions: BTreeMap<String, usize>,
    /// References by the reason they could not be resolved.
    pub unresolved: BTreeMap<String, usize>,
    pub skipped_files: usize,
    pub files_with_syntax_errors: usize,
    pub cycles: usize,
    pub diagnostics: BTreeMap<Severity, usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FileRecord {
    pub path: RepoPath,
    pub language: Language,
    /// BLAKE3 hash of the contents.
    pub hash: String,
    pub bytes: u64,
    pub lines: u32,
    pub code_lines: u32,
    pub symbols: usize,
    pub syntax_errors: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SkippedRecord {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct GraphReport {
    pub nodes: Vec<Node>,
    /// Edges point from the dependent to its dependency.
    pub edges: Vec<Edge>,
}

impl From<&CodeGraph> for GraphReport {
    fn from(graph: &CodeGraph) -> Self {
        Self {
            nodes: graph.nodes().to_vec(),
            edges: graph.edges().to_vec(),
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct CycleReport {
    pub cycles: Vec<Cycle>,
}

/// Complete analysis results. The output is deterministic for a given
/// repository state and configuration.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct AnalysisReport {
    pub schema_version: u32,
    pub tool_version: String,
    pub repository: RepositoryInfo,
    pub summary: Summary,
    pub files: Vec<FileRecord>,
    pub skipped: Vec<SkippedRecord>,
    pub file_graph: GraphReport,
    pub symbol_graph: GraphReport,
    pub architecture_graph: GraphReport,
    pub unresolved: Vec<Unresolved>,
    pub cycles: Vec<Cycle>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Serialized name of a unit enum variant, used as a map key.
fn key(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

impl Analysis {
    pub fn summary(&self) -> Summary {
        self.summarize(&self.diagnostics())
    }

    fn summarize(&self, diagnostics: &[Diagnostic]) -> Summary {
        let mut languages: BTreeMap<Language, LanguageStats> = BTreeMap::new();
        let (mut lines, mut code_lines, mut symbols, mut damaged) = (0u64, 0u64, 0, 0);
        for entry in self.index.files.values() {
            let facts = &entry.facts;
            lines += u64::from(facts.lines);
            code_lines += u64::from(facts.code_lines);
            symbols += facts.symbols.len();
            damaged += usize::from(!facts.syntax_errors.is_empty());
            let stats = languages
                .entry(entry.language)
                .or_insert_with(|| LanguageStats {
                    language: entry.language,
                    label: entry.language.label().to_owned(),
                    files: 0,
                    code_lines: 0,
                });
            stats.files += 1;
            stats.code_lines += u64::from(facts.code_lines);
        }
        let mut languages: Vec<_> = languages.into_values().collect();
        languages.sort_by_key(|l| std::cmp::Reverse(l.code_lines));

        let mut resolutions: BTreeMap<String, usize> = [
            Resolution::Resolved,
            Resolution::Inferred,
            Resolution::Ambiguous,
            Resolution::Unresolved,
        ]
        .into_iter()
        .map(|r| (r.label().to_owned(), 0))
        .collect();
        for edge in self.symbols().edges() {
            *resolutions
                .entry(edge.resolution.label().to_owned())
                .or_default() += 1;
        }
        let mut unresolved: BTreeMap<String, usize> = BTreeMap::new();
        for item in self.links.unresolved() {
            *unresolved.entry(key(item.reason)).or_default() += 1;
        }
        resolutions.insert(
            Resolution::Unresolved.label().to_owned(),
            unresolved.values().sum(),
        );

        let mut by_severity: BTreeMap<Severity, usize> = BTreeMap::new();
        for diagnostic in diagnostics {
            *by_severity.entry(diagnostic.severity).or_default() += 1;
        }
        Summary {
            total_files: self.index.total_files,
            source_files: self.index.files.len(),
            total_bytes: self.index.total_bytes,
            lines,
            code_lines,
            languages,
            symbols,
            file_dependencies: self.files().edges().len(),
            symbol_dependencies: self.symbols().edges().len(),
            resolutions,
            unresolved,
            skipped_files: self.index.skipped.len(),
            files_with_syntax_errors: damaged,
            cycles: self.cycles().len(),
            diagnostics: by_severity,
        }
    }

    pub fn skipped(&self) -> Vec<SkippedRecord> {
        self.index
            .skipped
            .iter()
            .map(|s| SkippedRecord {
                path: s.path.clone(),
                reason: s.reason.label().to_owned(),
            })
            .collect()
    }

    pub fn report(&self, name: &str) -> AnalysisReport {
        let diagnostics = self.diagnostics();
        AnalysisReport {
            schema_version: SCHEMA_VERSION,
            tool_version: env!("CARGO_PKG_VERSION").to_owned(),
            repository: RepositoryInfo {
                name: name.to_owned(),
            },
            summary: self.summarize(&diagnostics),
            files: self
                .index
                .files
                .iter()
                .map(|(path, entry)| FileRecord {
                    path: path.clone(),
                    language: entry.language,
                    hash: entry.hash.iter().map(|b| format!("{b:02x}")).collect(),
                    bytes: entry.bytes,
                    lines: entry.facts.lines,
                    code_lines: entry.facts.code_lines,
                    symbols: entry.facts.symbols.len(),
                    syntax_errors: entry.facts.syntax_errors.len(),
                })
                .collect(),
            skipped: self.skipped(),
            file_graph: self.files().into(),
            symbol_graph: self.symbols().into(),
            architecture_graph: self.architecture().into(),
            unresolved: self.links.unresolved().cloned().collect(),
            cycles: self.cycles(),
            diagnostics,
        }
    }
}
