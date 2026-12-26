//! Shared vocabulary of the CodeAtlas engine: languages, symbols, per-file
//! facts, repository-relative paths, and configuration.
//!
//! This crate has no knowledge of parsing, the filesystem walk, or graphs.

pub mod config;
mod facts;
mod language;
mod path;
mod symbol;

pub use config::{Config, ConfigError};
pub use facts::{
    Binding, EXPORT_ASSIGNMENT, ExportFact, ExportTarget, FileFacts, ImportFact, ImportKind,
    ReferenceFact, ReferenceKind, Root, SymbolFact, TypeFact, TypeRef,
};
pub use language::Language;
pub use path::{RepoPath, normalize_join, without_verbatim_prefix};
pub use symbol::{FunctionMetrics, Position, Resolution, SourceRange, SymbolKind, Visibility};
