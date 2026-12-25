use crate::Analysis;
use codeatlas_core::config::glob_set;
use codeatlas_core::{Language, Position, RepoPath, SourceRange};
use codeatlas_graph::{Cycle, EdgeKind, Location, NodeId, UnresolvedKind, UnresolvedReason};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticKind {
    ForbiddenDependency,
    CircularDependency,
    UnresolvedImport,
    SyntaxError,
    HighCoupling,
    HighComplexity,
    LongFunction,
    DeepNesting,
    TooManyParameters,
    UnusedExport,
    UnreachableModule,
}

impl DiagnosticKind {
    pub const ALL: [DiagnosticKind; 11] = [
        DiagnosticKind::ForbiddenDependency,
        DiagnosticKind::CircularDependency,
        DiagnosticKind::UnresolvedImport,
        DiagnosticKind::SyntaxError,
        DiagnosticKind::HighCoupling,
        DiagnosticKind::HighComplexity,
        DiagnosticKind::LongFunction,
        DiagnosticKind::DeepNesting,
        DiagnosticKind::TooManyParameters,
        DiagnosticKind::UnusedExport,
        DiagnosticKind::UnreachableModule,
    ];

    pub fn id(self) -> &'static str {
        match self {
            DiagnosticKind::ForbiddenDependency => "forbidden_dependency",
            DiagnosticKind::CircularDependency => "circular_dependency",
            DiagnosticKind::UnresolvedImport => "unresolved_import",
            DiagnosticKind::SyntaxError => "syntax_error",
            DiagnosticKind::HighCoupling => "high_coupling",
            DiagnosticKind::HighComplexity => "high_complexity",
            DiagnosticKind::LongFunction => "long_function",
            DiagnosticKind::DeepNesting => "deep_nesting",
            DiagnosticKind::TooManyParameters => "too_many_parameters",
            DiagnosticKind::UnusedExport => "unused_export",
            DiagnosticKind::UnreachableModule => "unreachable_module",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RelatedLocation {
    pub message: String,
    pub location: Location,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub severity: Severity,
    pub message: String,
    pub location: Location,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<RelatedLocation>,
    /// Graph nodes the finding is about.
    pub nodes: Vec<NodeId>,
}

/// Files that are run or loaded by convention rather than imported.
const CONVENTIONAL_ENTRY_POINTS: &[&str] = &[
    "**/index.*",
    "**/main.*",
    "**/*.config.*",
    "**/*.test.*",
    "**/*.spec.*",
    "**/*.stories.*",
    "**/*.d.ts",
    "**/{test,tests,__tests__,__mocks__,e2e,scripts,bin,examples,benchmarks,benches}/**",
    // File-system routing in Next.js, Nuxt, SvelteKit, and Remix.
    "**/{pages,routes}/**",
    "**/{page,layout,route,loading,error,not-found,template,default,middleware}.*",
];

impl Analysis {
    /// Runs every enabled check, most severe first.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        self.check_rules(&mut out);
        out.extend(self.cycles().iter().map(|c| self.cycle_diagnostic(c)));
        self.check_imports(&mut out);
        self.check_syntax(&mut out);
        self.check_coupling(&mut out);
        self.check_functions(&mut out);
        self.check_unused(&mut out);
        let disabled = &self.config.diagnostics.disabled;
        out.retain(|d| !disabled.iter().any(|name| name == d.kind.id()));
        out.sort_by(|a, b| {
            b.severity.cmp(&a.severity).then_with(|| {
                (a.kind, &a.location, &a.message).cmp(&(b.kind, &b.location, &b.message))
            })
        });
        out
    }

    /// Violations of `forbidden_dependencies`. Type-only imports count: they
    /// still couple the modules.
    pub(crate) fn check_rules(&self, out: &mut Vec<Diagnostic>) {
        for rule in &self.config.architecture.forbidden_dependencies {
            let (Ok(from), Ok(to)) = (glob_set([&rule.from]), glob_set([&rule.to])) else {
                continue;
            };
            for edge in self.files().edges() {
                if !from.is_match(&*edge.source) || !to.is_match(&*edge.target) {
                    continue;
                }
                let mut message = format!(
                    "`{}` must not depend on `{}` (rule: `{}` -> `{}`)",
                    edge.source, edge.target, rule.from, rule.to
                );
                if let Some(reason) = &rule.reason {
                    message.push_str(&format!(". {reason}"));
                }
                out.push(Diagnostic {
                    kind: DiagnosticKind::ForbiddenDependency,
                    severity: Severity::Error,
                    message,
                    location: edge.location.clone(),
                    related: Vec::new(),
                    nodes: vec![edge.source.clone(), edge.target.clone()],
                });
            }
        }
    }

    /// Describes a cycle and how serious it is.
    pub fn cycle_diagnostic(&self, cycle: &Cycle) -> Diagnostic {
        let route: Vec<&str> = cycle
            .path
            .iter()
            .map(|e| &*e.source)
            .chain(cycle.path.first().map(|e| &*e.source))
            .collect();
        let is_rust = cycle
            .path
            .first()
            .is_some_and(|e| Language::from_path(&e.source) == Some(Language::Rust));
        let type_only = cycle.path.iter().any(|e| e.type_only);
        // Rust modules may refer to each other freely, and a cycle closed by a
        // type-only import does not exist at runtime.
        let (severity, note) = if is_rust {
            (Severity::Info, "; allowed between Rust modules")
        } else if type_only {
            (Severity::Info, "; closed by a type-only import")
        } else {
            (Severity::Warning, "")
        };
        let size = match cycle.members.len() {
            n if n > cycle.path.len() => format!(" ({n} files in the group{note})"),
            _ if note.is_empty() => String::new(),
            _ => format!(" ({})", note.trim_start_matches("; ")),
        };
        Diagnostic {
            kind: DiagnosticKind::CircularDependency,
            severity,
            message: format!("Circular dependency: {}{size}", route.join(" -> ")),
            location: cycle.path[0].location.clone(),
            related: cycle
                .path
                .iter()
                .skip(1)
                .map(|edge| RelatedLocation {
                    message: format!("`{}` {} `{}`", edge.source, edge.kind.verb(), edge.target),
                    location: edge.location.clone(),
                })
                .collect(),
            nodes: cycle.members.clone(),
        }
    }

    fn check_imports(&self, out: &mut Vec<Diagnostic>) {
        for item in self.links.unresolved() {
            if item.kind != UnresolvedKind::Import || !item.reason.is_problem() {
                continue;
            }
            let message = if item.reason == UnresolvedReason::MissingModule {
                format!("Cannot find module `{}`", item.name)
            } else {
                format!("Cannot find `{}`", item.name)
            };
            out.push(Diagnostic {
                kind: DiagnosticKind::UnresolvedImport,
                severity: Severity::Warning,
                message,
                location: item.location.clone(),
                related: Vec::new(),
                nodes: vec![item.source.clone()],
            });
        }
    }

    fn check_syntax(&self, out: &mut Vec<Diagnostic>) {
        for (path, entry) in &self.index.files {
            let errors = &entry.facts.syntax_errors;
            if let Some(first) = errors.first() {
                let count = errors.len();
                let plural = if count == 1 { "" } else { "s" };
                out.push(Diagnostic {
                    kind: DiagnosticKind::SyntaxError,
                    severity: Severity::Warning,
                    message: format!(
                        "{count} syntax error{plural}; results for this file may be incomplete"
                    ),
                    location: Location {
                        file: path.clone(),
                        range: *first,
                    },
                    related: Vec::new(),
                    nodes: vec![path.as_str().into()],
                });
            }
        }
    }

    fn check_coupling(&self, out: &mut Vec<Diagnostic>) {
        let limit = self.config.diagnostics.max_coupling;
        for row in self.file_metrics() {
            if row.fan_in + row.fan_out <= limit {
                break;
            }
            out.push(Diagnostic {
                kind: DiagnosticKind::HighCoupling,
                severity: Severity::Warning,
                message: format!(
                    "`{}` is connected to {} files ({} dependents, {} dependencies; limit {limit})",
                    row.file,
                    row.fan_in + row.fan_out,
                    row.fan_in,
                    row.fan_out,
                ),
                location: whole_file(&row.file),
                related: Vec::new(),
                nodes: vec![row.file.as_str().into()],
            });
        }
    }

    fn check_functions(&self, out: &mut Vec<Diagnostic>) {
        let limits = &self.config.diagnostics;
        for row in self.function_metrics() {
            let m = row.metrics;
            let checks = [
                (
                    DiagnosticKind::HighComplexity,
                    m.cyclomatic,
                    limits.max_complexity,
                    "has cyclomatic complexity",
                ),
                (
                    DiagnosticKind::LongFunction,
                    m.lines,
                    limits.max_function_lines,
                    "is long: line count",
                ),
                (
                    DiagnosticKind::DeepNesting,
                    m.max_nesting,
                    limits.max_nesting,
                    "nests deeply: level",
                ),
                (
                    DiagnosticKind::TooManyParameters,
                    m.parameters,
                    limits.max_parameters,
                    "has many parameters:",
                ),
            ];
            for (kind, value, limit, text) in checks {
                if value > limit {
                    out.push(Diagnostic {
                        kind,
                        severity: Severity::Warning,
                        message: format!("`{}` {text} {value} (limit {limit})", row.name),
                        location: row.location.clone(),
                        related: Vec::new(),
                        nodes: vec![row.id.clone()],
                    });
                }
            }
        }
    }

    /// Candidates only. Checked for TypeScript and JavaScript, where exports
    /// are explicit; Python has no such marker and rustc already reports dead
    /// private code.
    fn check_unused(&self, out: &mut Vec<Diagnostic>) {
        let patterns = CONVENTIONAL_ENTRY_POINTS.iter().copied().chain(
            self.config
                .diagnostics
                .entry_points
                .iter()
                .map(String::as_str),
        );
        let Ok(entry_globs) = glob_set(patterns) else {
            return;
        };
        let published = self.links.package_entry_points();
        let symbols = self.symbols();
        for (path, entry) in &self.index.files {
            if !entry.language.is_ecmascript()
                || entry_globs.is_match(path.as_str())
                || published.contains(path)
            {
                continue;
            }
            if self.files().incoming(path.as_str()).is_empty() {
                out.push(Diagnostic {
                    kind: DiagnosticKind::UnreachableModule,
                    severity: Severity::Info,
                    message: format!(
                        "No analyzed file imports `{path}`. It may be an entry point or loaded dynamically."
                    ),
                    location: whole_file(path),
                    related: Vec::new(),
                    nodes: vec![path.as_str().into()],
                });
                continue;
            }
            // `import * as`, `export *`, and `import()` can reach any export.
            let used_as_a_whole = symbols
                .incoming(path.as_str())
                .iter()
                .any(|e| e.location.file != *path);
            if used_as_a_whole {
                continue;
            }
            for symbol in &entry.facts.symbols {
                if !symbol.exported || symbol.parent.is_some() {
                    continue;
                }
                let id = codeatlas_graph::symbol_id(path, &symbol.local_id);
                if self.is_used_outside(&id, path) {
                    continue;
                }
                let local = !symbols.incoming(&id).is_empty();
                out.push(Diagnostic {
                    kind: DiagnosticKind::UnusedExport,
                    severity: Severity::Info,
                    message: format!(
                        "No use of the export `{}` was found outside its file{}",
                        symbol.name,
                        if local { ", where it is used" } else { "" }
                    ),
                    location: Location {
                        file: path.clone(),
                        range: symbol.range,
                    },
                    related: Vec::new(),
                    nodes: vec![id],
                });
            }
        }
    }

    /// Using a member, such as a method, counts as using its owner.
    fn is_used_outside(&self, id: &NodeId, path: &RepoPath) -> bool {
        let symbols = self.symbols();
        crate::impact::with_members_of(symbols, id)
            .into_iter()
            .any(|i| {
                symbols
                    .incoming(&symbols.nodes()[i].id)
                    .iter()
                    .any(|e| e.location.file != *path && e.kind != EdgeKind::DeclaresModule)
            })
    }
}

fn whole_file(path: &RepoPath) -> Location {
    let start = Position { line: 1, column: 1 };
    Location {
        file: path.clone(),
        range: SourceRange { start, end: start },
    }
}
