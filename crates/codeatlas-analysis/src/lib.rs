//! Questions asked of the dependency graphs: what a change may affect, where
//! the architecture has problems, and how two revisions differ.
//!
//! Every interface (CLI, desktop, editor) goes through [`Project`] and the
//! report types in this crate.

mod analysis;
mod diagnostics;
mod diff;
mod git;
mod impact;
mod metrics;
mod project;
mod report;
mod select;

pub use analysis::Analysis;
pub use diagnostics::{Diagnostic, DiagnosticKind, RelatedLocation, Severity};
pub use diff::{
    Change, CycleChange, DependencyChange, DiffImpact, DiffReport, FileChange, FileStatus,
    SymbolChange,
};
pub use git::{GitError, Repository, Revision};
pub use impact::{Affected, ImpactGroup, ImpactLevel, ImpactOptions, ImpactReport, ImpactTarget};
pub use metrics::{FileMetrics, FunctionRow};
pub use project::{ConfigOverrides, OpenOptions, Project, ProjectError, UpdateSummary};
pub use report::{
    AnalysisReport, CycleReport, FileRecord, GraphReport, LanguageStats, RepositoryInfo,
    SCHEMA_VERSION, SkippedRecord, Summary,
};
pub use select::{SelectError, Selection};
