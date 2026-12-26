use super::{impact_options, select};
use crate::args::{Format, LevelArg, PathArg, Traversal};
use crate::output::{Style, count, json, millis, print};
use crate::{Outcome, Session};
use codeatlas_analysis::{
    Affected, Change, DiffReport, FileStatus, ImpactLevel, ImpactReport, ImpactTarget, Revision,
    Severity,
};
use codeatlas_core::{Resolution, SymbolKind, without_verbatim_prefix};
use codeatlas_graph::NodeKind;
use codeatlas_index::CancelToken;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::time::Duration;

pub fn impact(
    session: &Session,
    target: Option<&str>,
    symbol: Option<&str>,
    level: LevelArg,
    traversal: &Traversal,
    format: Format,
) -> anyhow::Result<Outcome> {
    let project = session.open(None)?;
    let analysis = project.analysis();
    let selection = match (target, symbol) {
        (file, Some(name)) => {
            let file = file.map(|f| select(&project, f)).transpose()?;
            analysis.select_symbol(name, file.as_ref().map(|f| &*f.id))?
        }
        (Some(target), None) => select(&project, target)?,
        (None, None) => anyhow::bail!("name a file or symbol"),
    };
    let mut options = impact_options(traversal);
    options.level = match level {
        LevelArg::Auto => ImpactLevel::Auto,
        LevelArg::File => ImpactLevel::File,
        LevelArg::Symbol => ImpactLevel::Symbol,
    };
    let report = analysis.impact(&[selection.id], &options);
    if format == Format::Json {
        return Ok(json(&report)?.into());
    }
    Ok(impact_text(session.style, &report)?.into())
}

fn is_callable(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Symbol(SymbolKind::Function | SymbolKind::Method)
    )
}

fn impact_text(s: Style, report: &ImpactReport) -> anyhow::Result<String> {
    let mut out = String::new();
    // Each component hangs below the next hop towards the target, which makes
    // the shortest paths visible as a tree.
    let known: HashSet<&str> = report.affected.iter().map(|a| &*a.id).collect();
    let mut children: HashMap<&str, Vec<&Affected>> = HashMap::new();
    for item in &report.affected {
        let parent = &*item.via.target;
        children
            .entry(if known.contains(parent) { parent } else { "" })
            .or_default()
            .push(item);
    }
    for target in &report.targets {
        writeln!(out, "{}", s.bold(&title(target)))?;
    }
    let mut stack: Vec<(&Affected, String, bool)> = Vec::new();
    let push = |stack: &mut Vec<_>, id: &str, prefix: &str| {
        if let Some(items) = children.get(id) {
            for (i, item) in items.iter().enumerate().rev() {
                stack.push((*item, prefix.to_owned(), i + 1 == items.len()));
            }
        }
    };
    push(&mut stack, "", "");
    while let Some((item, prefix, is_last)) = stack.pop() {
        let call = if is_callable(item.kind) { "()" } else { "" };
        let mut notes = vec![item.via.kind.verb().to_owned()];
        if item.via.resolution != Resolution::Resolved {
            notes.push(item.via.resolution.label().to_owned());
        }
        notes.push(format!(
            "{}:{}",
            item.via.location.file, item.via.location.range.start.line
        ));
        writeln!(
            out,
            "{prefix}{}{}{call}  {}",
            if is_last { "└── " } else { "├── " },
            item.label,
            s.dim(&notes.join(", "))
        )?;
        let next = format!("{prefix}{}", if is_last { "    " } else { "│   " });
        push(&mut stack, &item.id, &next);
    }
    out.push('\n');
    if report.affected.is_empty() {
        out.push_str("No dependents were found.\n");
        return Ok(out);
    }
    writeln!(
        out,
        "Potentially affected: {} direct, {} indirect",
        report.direct_count, report.indirect_count
    )?;
    for group in &report.groups {
        writeln!(
            out,
            "  {}  {}",
            group.name,
            s.dim(&format!(
                "{} direct, {} indirect",
                group.direct, group.indirect
            ))
        )?;
    }
    Ok(out)
}

fn title(target: &ImpactTarget) -> String {
    match (&target.location, target.kind) {
        (Some(location), kind) if kind != NodeKind::File => {
            let call = if is_callable(kind) { "()" } else { "" };
            format!(
                "{}{call}  {}:{}",
                target.label, location.file, location.range.start.line
            )
        }
        _ => target.id.to_string(),
    }
}

pub fn diff(
    session: &Session,
    base: &str,
    head: Option<&str>,
    staged: bool,
    fail_on_regression: bool,
    traversal: &Traversal,
    format: Format,
) -> anyhow::Result<Outcome> {
    let project = session.open(None)?;
    let base = Revision::Commit(base.to_owned());
    let head = match head {
        Some(name) => Revision::Commit(name.to_owned()),
        None if staged => Revision::Staged,
        None => Revision::WorkingTree,
    };
    let options = impact_options(traversal);
    let report = project.diff(&base, &head, &options, &CancelToken::default())?;
    // Cycles that exist only in types are reported but do not fail the check.
    let regressed = !report.new_violations.is_empty()
        || report
            .cycles
            .introduced
            .iter()
            .any(|c| project.analysis().cycle_diagnostic(c).severity >= Severity::Warning);
    let text = if format == Format::Json {
        json(&report)?
    } else {
        diff_text(session.style, &report)?
    };
    Ok(Outcome {
        text,
        passed: !(fail_on_regression && regressed),
    })
}

fn mark(s: Style, change: Change) -> String {
    match change {
        Change::Added => s.added("+"),
        Change::Removed => s.removed("-"),
        Change::Modified => "~".to_owned(),
    }
}

fn diff_text(s: Style, report: &DiffReport) -> anyhow::Result<String> {
    let mut out = format!("{} -> {}\n", s.bold(&report.base), s.bold(&report.head));
    if report.is_empty() {
        out.push_str("No changes to analyzed files.\n");
        return Ok(out);
    }
    writeln!(out, "\n{}", s.bold("Files"))?;
    for file in &report.files {
        let (sign, note) = match (file.status, &file.previous_path) {
            (FileStatus::Added, _) => (s.added("+"), String::new()),
            (FileStatus::Deleted, _) => (s.removed("-"), String::new()),
            (_, Some(previous)) => (">".to_owned(), format!("  from {previous}")),
            _ => ("~".to_owned(), String::new()),
        };
        writeln!(out, "  {sign} {}{}", file.path, s.dim(&note))?;
    }
    if !report.symbols.is_empty() {
        writeln!(out, "\n{}", s.bold("Symbols"))?;
        for symbol in &report.symbols {
            let note = if symbol.signature_changed {
                ", signature changed"
            } else {
                ""
            };
            writeln!(
                out,
                "  {} {}  {}",
                mark(s, symbol.change),
                symbol.name,
                s.dim(&format!(
                    "{}, {}:{}{note}",
                    symbol.kind.label(),
                    symbol.location.file,
                    symbol.location.range.start.line
                ))
            )?;
        }
    }
    if !report.dependencies.is_empty() {
        writeln!(out, "\n{}", s.bold("File dependencies"))?;
        for edge in &report.dependencies {
            writeln!(
                out,
                "  {} {} {} {}",
                mark(s, edge.change),
                edge.source,
                edge.kind.verb(),
                edge.target
            )?;
        }
    }
    for (label, cycles) in [
        ("New circular dependencies", &report.cycles.introduced),
        ("Resolved circular dependencies", &report.cycles.resolved),
    ] {
        if !cycles.is_empty() {
            writeln!(out, "\n{}", s.bold(label))?;
            for cycle in cycles {
                let members: Vec<&str> = cycle.members.iter().map(|m| &**m).collect();
                writeln!(out, "  {}", members.join(", "))?;
            }
        }
    }
    if !report.new_violations.is_empty() {
        writeln!(out, "\n{}", s.bold("New rule violations"))?;
        for violation in &report.new_violations {
            writeln!(out, "  {}", violation.message)?;
        }
    }
    let impact = &report.impact;
    if impact.affected.is_empty() {
        out.push_str("\nNo other components depend on the changes.\n");
        return Ok(out);
    }
    writeln!(
        out,
        "\n{} {} direct, {} indirect",
        s.bold("Potentially affected"),
        impact.direct_count,
        impact.indirect_count
    )?;
    for item in impact.affected.iter().take(30) {
        writeln!(out, "  {}  {}", item.distance, item.explanation)?;
    }
    if impact.affected.len() > 30 {
        writeln!(out, "  and {} more", impact.affected.len() - 30)?;
    }
    Ok(out)
}

#[derive(Serialize)]
struct WatchEvent {
    added: usize,
    modified: usize,
    removed: usize,
    relinked: usize,
    duration_ms: f64,
    cycles: usize,
    errors: usize,
}

/// Runs until interrupted. Every update is printed as it happens.
pub fn watch(session: &Session, path: &PathArg, format: Format) -> anyhow::Result<Outcome> {
    let mut project = session.open(path.path.as_deref())?;
    let mut watcher = project.watch()?;
    session.note(&format!(
        "Watching {} ({}). Press Ctrl+C to stop.",
        without_verbatim_prefix(project.root()).display(),
        count(project.analysis().index.files.len(), "file", "files")
    ));
    loop {
        let paths = watcher.next_batch(Duration::from_secs(3600));
        if paths.is_empty() {
            continue;
        }
        let config = project.analysis().config.clone();
        let update = match project.update_paths(&paths, &CancelToken::default()) {
            Ok(update) => update.clone(),
            Err(error) => {
                // Usually a half-saved configuration; wait for the next event.
                eprintln!("error: {error}");
                continue;
            }
        };
        if project.analysis().config != config {
            watcher = project.watch()?;
        } else if update.delta.is_empty() {
            continue;
        }
        let analysis = project.analysis();
        let event = WatchEvent {
            added: update.delta.added.len(),
            modified: update.delta.modified.len(),
            removed: update.delta.removed.len(),
            relinked: update.relinked,
            duration_ms: update.total.as_secs_f64() * 1000.0,
            cycles: analysis.cycles().len(),
            errors: analysis
                .diagnostics()
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .count(),
        };
        if format == Format::Json {
            print(&format!("{}\n", serde_json::to_string(&event)?))?;
        } else {
            print(&format!(
                "{} added, {} modified, {} removed in {}; {}, {}\n",
                event.added,
                event.modified,
                event.removed,
                millis(update.total),
                count(event.cycles, "circular group", "circular groups"),
                count(event.errors, "error", "errors"),
            ))?;
        }
    }
}
