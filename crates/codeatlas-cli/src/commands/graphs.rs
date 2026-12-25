use super::select;
use crate::args::{ExportFormat, GraphFormat, GraphView, PathArg};
use crate::output::{csv_field, json, place};
use crate::{Outcome, Session};
use anyhow::Context;
use codeatlas_analysis::{Analysis, AnalysisReport, GraphReport, Project};
use codeatlas_core::Resolution;
use codeatlas_graph::{CodeGraph, Direction, call_graph, to_dot, to_mermaid};
use schemars::generate::SchemaSettings;
use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

pub fn graph(
    session: &Session,
    path: &PathArg,
    view: GraphView,
    format: GraphFormat,
    focus: Option<&str>,
    depth: usize,
) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let analysis = project.analysis();
    let calls;
    let full = match view {
        GraphView::Files => analysis.files(),
        GraphView::Symbols => analysis.symbols(),
        GraphView::Architecture => analysis.architecture(),
        GraphView::Calls => {
            calls = call_graph(analysis.symbols());
            &calls
        }
    };
    let focused;
    let graph = match focus {
        Some(target) => {
            focused = neighborhood(&project, full, target, depth)?;
            &focused
        }
        None => full,
    };
    Ok(match format {
        GraphFormat::Json => json(&GraphReport::from(graph))?,
        GraphFormat::Dot => to_dot(graph),
        GraphFormat::Mermaid => to_mermaid(graph),
        GraphFormat::Text => text(session, graph)?,
    }
    .into())
}

fn neighborhood(
    project: &Project,
    graph: &CodeGraph,
    target: &str,
    depth: usize,
) -> anyhow::Result<CodeGraph> {
    // Architecture groups are not files or symbols, so match them by name.
    let group = format!("group:{target}");
    let id = if graph.contains(&group) {
        group.into()
    } else {
        select(project, target)?.id
    };
    let seed = graph
        .position(&id)
        .with_context(|| format!("{id} is not part of this view"))?;
    let keep: HashSet<usize> = [Direction::Dependencies, Direction::Dependents]
        .into_iter()
        .flat_map(|d| graph.traverse(&[seed], d, Some(depth), |_| true))
        .map(|v| v.node)
        .collect();
    let ids: HashSet<&str> = keep.iter().map(|i| &*graph.nodes()[*i].id).collect();
    Ok(graph.filtered(|n| ids.contains(&*n.id), |_| true))
}

fn text(session: &Session, graph: &CodeGraph) -> anyhow::Result<String> {
    let s = session.style;
    let mut out = String::new();
    for node in graph.nodes() {
        let edges = graph.outgoing(&node.id);
        if edges.is_empty() {
            continue;
        }
        writeln!(out, "{}", s.bold(node.id.trim_start_matches("group:")))?;
        for edge in edges {
            let mut notes = vec![edge.kind.verb().to_owned()];
            if edge.resolution != Resolution::Resolved {
                notes.push(edge.resolution.label().to_owned());
            }
            if edge.occurrences > 1 {
                notes.push(format!("{}x", edge.occurrences));
            }
            writeln!(
                out,
                "  -> {}  {}",
                edge.target.trim_start_matches("group:"),
                s.dim(&format!(
                    "{} at {}",
                    notes.join(", "),
                    place(&edge.location)
                ))
            )?;
        }
    }
    writeln!(
        out,
        "{} nodes, {} edges",
        graph.nodes().len(),
        graph.edges().len()
    )?;
    Ok(out)
}

pub fn export(
    session: &Session,
    path: &PathArg,
    format: ExportFormat,
    output: Option<&Path>,
) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let analysis = project.analysis();
    let text = match format {
        ExportFormat::Json => {
            let mut text = serde_json::to_string_pretty(&analysis.report(&project.name()))?;
            text.push('\n');
            text
        }
        ExportFormat::Dot => to_dot(analysis.files()),
        ExportFormat::Mermaid => to_mermaid(analysis.architecture()),
        ExportFormat::Csv => file_csv(analysis),
    };
    match output {
        Some(file) => {
            std::fs::write(file, text)
                .with_context(|| format!("could not write {}", file.display()))?;
            session.note(&format!("Wrote {}", file.display()));
            Ok(String::new().into())
        }
        None => Ok(text.into()),
    }
}

pub fn file_csv(analysis: &Analysis) -> String {
    let mut out = String::from(
        "file,group,lines,symbols,incoming,outgoing,fan_in,fan_out,depth,cross_directory,instability\n",
    );
    for row in analysis.file_metrics() {
        // Writing to a String cannot fail.
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{},{},{},{:.3}",
            csv_field(row.file.as_str()),
            csv_field(&row.group),
            row.lines,
            row.symbols,
            row.incoming,
            row.outgoing,
            row.fan_in,
            row.fan_out,
            row.depth,
            row.cross_directory,
            row.instability
        );
    }
    out
}

pub fn serve(session: &Session) -> anyhow::Result<Outcome> {
    codeatlas_service::serve(
        std::io::stdin().lock(),
        std::io::stdout(),
        session.cache_dir(),
    )?;
    Ok(String::new().into())
}

pub fn schema(protocol: bool) -> anyhow::Result<Outcome> {
    if protocol {
        let schema = codeatlas_service::protocol::schema();
        return Ok(format!("{}\n", serde_json::to_string_pretty(&schema)?).into());
    }
    // Fields left out when empty are optional only from the reader's side.
    let schema = SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<AnalysisReport>();
    let mut text = serde_json::to_string_pretty(&schema)?;
    text.push('\n');
    Ok(text.into())
}
