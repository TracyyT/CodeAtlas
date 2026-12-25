use super::graphs::file_csv;
use crate::args::{FailOn, Format, PathArg, TableFormat};
use crate::output::{count, csv_field, json, place, table};
use crate::{Outcome, Session};
use codeatlas_analysis::{CycleReport, Diagnostic, DiagnosticKind, Severity};
use codeatlas_core::config::glob_set;
use codeatlas_graph::EdgeKind;
use serde::Serialize;
use std::fmt::Write;

pub fn cycles(
    session: &Session,
    path: &PathArg,
    runtime_only: bool,
    fail: bool,
    format: Format,
) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let analysis = project.analysis();
    let cycles = if runtime_only {
        analysis
            .files()
            .cycles(|e| e.kind != EdgeKind::DeclaresModule && !e.type_only)
    } else {
        analysis.cycles()
    };
    let passed = !fail || cycles.is_empty();
    if format == Format::Json {
        let text = json(&CycleReport { cycles })?;
        return Ok(Outcome { text, passed });
    }
    let s = session.style;
    let mut out = String::new();
    if cycles.is_empty() {
        out.push_str("No circular dependencies found.\n");
    }
    for (i, cycle) in cycles.iter().enumerate() {
        writeln!(
            out,
            "{}",
            s.bold(&format!(
                "Group {} ({})",
                i + 1,
                count(cycle.members.len(), "file", "files")
            ))
        )?;
        for edge in &cycle.path {
            let type_only = if edge.type_only { ", types only" } else { "" };
            writeln!(
                out,
                "  {} {} {}  {}",
                edge.source,
                edge.kind.verb(),
                edge.target,
                s.dim(&format!("{}{type_only}", place(&edge.location)))
            )?;
        }
        if cycle.members.len() > cycle.path.len() {
            let on_path = |m: &str| cycle.path.iter().any(|e| &*e.source == m);
            let rest: Vec<&str> = cycle
                .members
                .iter()
                .map(|m| &**m)
                .filter(|m| !on_path(m))
                .collect();
            writeln!(out, "  also in this group: {}", rest.join(", "))?;
        }
    }
    Ok(Outcome { text: out, passed })
}

pub fn complexity(
    session: &Session,
    path: &PathArg,
    files: bool,
    limit: Option<usize>,
    format: TableFormat,
) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let analysis = project.analysis();
    let limit = match (limit, format) {
        (Some(0), _) | (None, TableFormat::Json | TableFormat::Csv) => usize::MAX,
        (Some(n), _) => n,
        (None, TableFormat::Text) => 20,
    };
    if files {
        let mut rows = analysis.file_metrics();
        rows.truncate(limit);
        return Ok(match format {
            TableFormat::Csv => file_csv(analysis)
                .lines()
                .take(limit.saturating_add(1))
                .map(|l| format!("{l}\n"))
                .collect(),
            TableFormat::Json => {
                #[derive(Serialize)]
                struct Files<T> {
                    files: T,
                }
                json(&Files { files: rows })?
            }
            TableFormat::Text => {
                let cells: Vec<_> = rows
                    .iter()
                    .map(|r| {
                        vec![
                            r.file.to_string(),
                            r.fan_in.to_string(),
                            r.fan_out.to_string(),
                            r.depth.to_string(),
                            format!("{:.2}", r.instability),
                            r.lines.to_string(),
                        ]
                    })
                    .collect();
                let header = ["File", "Fan-in", "Fan-out", "Depth", "Instability", "Lines"];
                table(session.style, &header, &cells)
            }
        }
        .into());
    }

    let mut rows = analysis.function_metrics();
    rows.truncate(limit);
    Ok(match format {
        TableFormat::Csv => {
            let mut out =
                String::from("function,file,line,cyclomatic,lines,max_nesting,parameters\n");
            for row in &rows {
                writeln!(
                    out,
                    "{},{},{},{},{},{},{}",
                    csv_field(&row.name),
                    csv_field(row.location.file.as_str()),
                    row.location.range.start.line,
                    row.metrics.cyclomatic,
                    row.metrics.lines,
                    row.metrics.max_nesting,
                    row.metrics.parameters
                )?;
            }
            out
        }
        TableFormat::Json => {
            #[derive(Serialize)]
            struct Functions<T> {
                functions: T,
            }
            json(&Functions { functions: rows })?
        }
        TableFormat::Text => {
            let cells: Vec<_> = rows
                .iter()
                .map(|r| {
                    vec![
                        r.name.clone(),
                        r.metrics.cyclomatic.to_string(),
                        r.metrics.lines.to_string(),
                        r.metrics.max_nesting.to_string(),
                        r.metrics.parameters.to_string(),
                        format!("{}:{}", r.location.file, r.location.range.start.line),
                    ]
                })
                .collect();
            let header = [
                "Function",
                "Complexity",
                "Lines",
                "Nesting",
                "Params",
                "Location",
            ];
            table(session.style, &header, &cells)
        }
    }
    .into())
}

pub struct DiagnosticFilter {
    pub fail_on: FailOn,
    pub severity: Severity,
    pub kinds: Vec<DiagnosticKind>,
    pub glob: Option<String>,
}

pub fn diagnostics(
    session: &Session,
    path: &PathArg,
    filter: &DiagnosticFilter,
    format: Format,
) -> anyhow::Result<Outcome> {
    let globs = glob_set(filter.glob.iter())?;
    let project = session.open(path.path.as_deref())?;
    let mut found = project.analysis().diagnostics();
    found.retain(|d| {
        (filter.kinds.is_empty() || filter.kinds.contains(&d.kind))
            && (globs.is_empty() || globs.is_match(d.location.file.as_str()))
    });
    // Hiding a finding from the output does not make the check pass.
    let passed = match filter.fail_on {
        FailOn::Never => true,
        FailOn::At(severity) => found.iter().all(|d| d.severity < severity),
    };
    found.retain(|d| d.severity >= filter.severity);
    if format == Format::Json {
        #[derive(Serialize)]
        struct Diagnostics {
            diagnostics: Vec<Diagnostic>,
        }
        let text = json(&Diagnostics { diagnostics: found })?;
        return Ok(Outcome { text, passed });
    }
    let s = session.style;
    let mut out = String::new();
    for item in &found {
        writeln!(
            out,
            "{} {} {}\n  {}",
            place(&item.location),
            s.severity(item.severity),
            s.dim(item.kind.id()),
            item.message
        )?;
        for related in &item.related {
            writeln!(
                out,
                "  {}",
                s.dim(&format!("{} {}", place(&related.location), related.message))
            )?;
        }
    }
    let tally = |severity| found.iter().filter(|d| d.severity == severity).count();
    writeln!(
        out,
        "{}, {}, {} info",
        count(tally(Severity::Error), "error", "errors"),
        count(tally(Severity::Warning), "warning", "warnings"),
        tally(Severity::Info)
    )?;
    Ok(Outcome { text: out, passed })
}
