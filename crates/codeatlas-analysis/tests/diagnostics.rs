#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_analysis::{Analysis, DiagnosticKind, Severity};
use support::{analyze, fixture, open};

fn messages(analysis: &Analysis, kind: DiagnosticKind) -> Vec<String> {
    analysis
        .diagnostics()
        .into_iter()
        .filter(|d| d.kind == kind)
        .map(|d| d.message)
        .collect()
}

#[test]
fn webapp_findings() {
    let project = open(&fixture("typescript/webapp"));
    let analysis = project.analysis();
    let all = analysis.diagnostics();
    assert_eq!(all[0].kind, DiagnosticKind::ForbiddenDependency);
    assert_eq!(all[0].severity, Severity::Error);
    assert_eq!(all[0].location.range.start.line, 1);
    assert!(all[0].message.contains("must stay independent"));
    assert_eq!(
        all.iter().filter(|d| d.severity == Severity::Error).count(),
        1
    );

    assert_eq!(
        messages(analysis, DiagnosticKind::CircularDependency),
        [
            "Circular dependency: src/util/audit.ts -> src/util/format.ts -> src/util/audit.ts",
            "Circular dependency: src/domain/user.ts -> src/infrastructure/user-store.ts -> src/domain/user.ts (closed by a type-only import)",
        ]
    );
    assert_eq!(
        messages(analysis, DiagnosticKind::UnresolvedImport).len(),
        2
    );
    assert_eq!(messages(analysis, DiagnosticKind::SyntaxError).len(), 1);
    let unused = messages(analysis, DiagnosticKind::UnusedExport);
    assert!(
        unused.iter().any(|m| m.contains("`unusedExport`")),
        "{unused:?}"
    );
    assert!(!unused.iter().any(|m| m.contains("`validateToken`")));
    let unreachable = messages(analysis, DiagnosticKind::UnreachableModule);
    assert_eq!(unreachable.len(), 1, "{unreachable:?}");
    assert!(unreachable[0].contains("broken.ts"));
}

#[test]
fn unused_exports_respect_indirect_use() {
    let analysis = analyze(&[
        (
            "main.ts",
            "import * as ns from './ns'; import {K} from './k'; import './star'; ns; new K().m(); import('./dyn');",
        ),
        ("ns.ts", "export const viaNamespace = 1;"),
        ("dyn.ts", "export const viaDynamic = 1;"),
        (
            "k.ts",
            "export class K { m() {} } export const dead = 1; export const selfUsed = 2; const x = selfUsed;",
        ),
        ("star.ts", "export * from './starred';"),
        ("starred.ts", "export const viaStar = 1;"),
    ]);
    let unused = messages(&analysis, DiagnosticKind::UnusedExport);
    assert_eq!(
        unused,
        [
            "No use of the export `dead` was found outside its file",
            "No use of the export `selfUsed` was found outside its file, where it is used",
        ]
    );
}

#[test]
fn thresholds_and_suppression_are_configurable() {
    let source = "export function f(a,b,c) { if (a) { if (b) { if (c) {} } } }";
    let limits = "[diagnostics]\nmax_complexity = 3\nmax_nesting = 2\nmax_parameters = 2\nmax_function_lines = 1\n";
    let analysis = analyze(&[("index.ts", source), ("codeatlas.toml", limits)]);
    let kinds: Vec<_> = analysis.diagnostics().iter().map(|d| d.kind).collect();
    assert_eq!(
        kinds,
        [
            DiagnosticKind::HighComplexity,
            DiagnosticKind::DeepNesting,
            DiagnosticKind::TooManyParameters,
        ]
    );
    let disabled = format!("{limits}disabled = [\"high_complexity\", \"deep_nesting\"]\n");
    let analysis = analyze(&[("index.ts", source), ("codeatlas.toml", &disabled)]);
    assert_eq!(analysis.diagnostics().len(), 1);
}

#[test]
fn metrics_and_summary() {
    let project = open(&fixture("typescript/webapp"));
    let analysis = project.analysis();
    let rows = analysis.file_metrics();
    let user = rows
        .iter()
        .find(|r| r.file.as_str() == "src/domain/user.ts")
        .unwrap();
    assert_eq!((user.fan_in, user.fan_out, user.cross_directory), (3, 1, 1));
    let broken = rows
        .iter()
        .find(|r| r.file.as_str() == "src/reports/broken.ts")
        .unwrap();
    assert!(broken.isolated);
    let main = rows
        .iter()
        .find(|r| r.file.as_str() == "src/main.ts")
        .unwrap();
    // main > dashboard > user-service > auth/index > middleware > token > cycle
    assert_eq!(main.depth, 6);

    let summary = analysis.summary();
    assert_eq!(summary.source_files, 13);
    assert_eq!(summary.cycles, 2);
    assert_eq!(summary.files_with_syntax_errors, 1);
    assert_eq!(summary.resolutions["ambiguous"], 0);
}

#[test]
fn architecture_groups_and_named_modules() {
    let analysis = analyze(&[
        (
            "codeatlas.toml",
            "[architecture]\nmodules = [{ name = \"Data\", paths = [\"src/db/**\", \"src/cache.ts\"] }]",
        ),
        ("src/db/x/deep.ts", "export const d = 1;"),
        ("src/cache.ts", "export const c = 1;"),
        (
            "src/ui/a.ts",
            "import {d} from '../db/x/deep'; import {c} from '../cache'; d; c;",
        ),
        ("top.ts", "import './src/ui/a';"),
    ]);
    let graph = analysis.architecture();
    let nodes: Vec<_> = graph
        .nodes()
        .iter()
        .map(|n| (n.label.as_str(), n.size))
        .collect();
    assert_eq!(nodes, [("(root)", 1), ("Data", 2), ("src/ui", 1)]);
    let edges: Vec<_> = graph
        .edges()
        .iter()
        .map(|e| (&*e.source, &*e.target, e.occurrences))
        .collect();
    assert_eq!(
        edges,
        [
            ("group:(root)", "group:src/ui", 1),
            ("group:src/ui", "group:Data", 2),
        ]
    );
}

#[test]
fn reports_are_deterministic() {
    let run = || {
        let project = open(&fixture("typescript/webapp"));
        serde_json::to_string(&project.analysis().report("webapp")).unwrap()
    };
    assert_eq!(run(), run());
}

#[test]
fn empty_repositories_produce_empty_reports() {
    let analysis = analyze(&[]);
    assert!(analysis.diagnostics().is_empty());
    assert_eq!(analysis.summary().source_files, 0);
    assert!(analysis.report("x").files.is_empty());
}
