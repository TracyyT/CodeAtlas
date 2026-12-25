use crate::args::{Format, PathArg};
use crate::output::{bytes, count, json, millis, table};
use crate::{Outcome, Session};
use anyhow::Context;
use codeatlas_analysis::{Severity, SkippedRecord, Summary};
use codeatlas_index::{CacheStatus, cache_info, clear_cache, default_cache_dir};
use serde::Serialize;
use std::fmt::Write;

#[derive(Serialize)]
struct ScanResult {
    repository: String,
    total_files: usize,
    source_files: usize,
    total_bytes: u64,
    code_lines: u64,
    symbols: usize,
    files_with_syntax_errors: usize,
    parsed_files: usize,
    cached_files: usize,
    duration_ms: f64,
    skipped: Vec<SkippedRecord>,
}

pub fn scan(session: &Session, path: &PathArg, format: Format) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let analysis = project.analysis();
    let update = project.last_update();
    let facts = || analysis.index.files.values().map(|f| &f.facts);
    let result = ScanResult {
        repository: project.name(),
        total_files: analysis.index.total_files,
        source_files: analysis.index.files.len(),
        total_bytes: analysis.index.total_bytes,
        code_lines: facts().map(|f| u64::from(f.code_lines)).sum(),
        symbols: facts().map(|f| f.symbols.len()).sum(),
        files_with_syntax_errors: facts().filter(|f| !f.syntax_errors.is_empty()).count(),
        parsed_files: update.parsed,
        cached_files: update.reused,
        duration_ms: update.total.as_secs_f64() * 1000.0,
        skipped: analysis.skipped(),
    };
    if format == Format::Json {
        return Ok(json(&result)?.into());
    }
    let s = session.style;
    let mut out = String::new();
    writeln!(
        out,
        "{} indexed in {}",
        s.bold(&result.repository),
        millis(update.total)
    )?;
    writeln!(
        out,
        "  {} of {} analyzed, {} total",
        count(result.source_files, "file", "files"),
        result.total_files,
        bytes(result.total_bytes)
    )?;
    writeln!(
        out,
        "  {} in {} lines of code",
        count(result.symbols, "symbol", "symbols"),
        result.code_lines
    )?;
    writeln!(
        out,
        "  {} parsed, {} from cache{}",
        update.parsed,
        update.reused,
        match project.cache_status() {
            CacheStatus::Disabled => " (cache disabled)",
            CacheStatus::Discarded => " (previous cache was unusable)",
            _ => "",
        }
    )?;
    if result.files_with_syntax_errors > 0 {
        let files = count(result.files_with_syntax_errors, "file has", "files have");
        writeln!(out, "  {files} syntax errors")?;
    }
    if !result.skipped.is_empty() {
        writeln!(out, "\n{}", s.bold("Skipped"))?;
        for file in result.skipped.iter().take(20) {
            writeln!(out, "  {} {}", file.path, s.dim(&file.reason))?;
        }
        if result.skipped.len() > 20 {
            writeln!(out, "  and {} more", result.skipped.len() - 20)?;
        }
    }
    if result.source_files == 0 {
        session.note("No supported source files were found.");
    }
    Ok(out.into())
}

pub fn summary(session: &Session, path: &PathArg, format: Format) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let summary = project.analysis().summary();
    if format == Format::Json {
        #[derive(Serialize)]
        struct Named<'a> {
            repository: String,
            summary: &'a Summary,
        }
        let named = Named {
            repository: project.name(),
            summary: &summary,
        };
        return Ok(json(&named)?.into());
    }
    let s = session.style;
    let mut out = format!("{}\n\n", s.bold(&project.name()));
    let rows: Vec<Vec<String>> = summary
        .languages
        .iter()
        .map(|l| {
            let lines = l.code_lines.to_string();
            vec![l.label.clone(), l.files.to_string(), lines]
        })
        .collect();
    if !rows.is_empty() {
        out.push_str(&table(s, &["Language", "Files", "Lines"], &rows));
        out.push('\n');
    }
    let resolved = |name: &str| summary.resolutions.get(name).copied().unwrap_or(0);
    let unresolved = |name: &str| summary.unresolved.get(name).copied().unwrap_or(0);
    writeln!(out, "Symbols             {}", summary.symbols)?;
    writeln!(out, "File dependencies   {}", summary.file_dependencies)?;
    writeln!(
        out,
        "Symbol references   {} resolved, {} inferred, {} ambiguous",
        resolved("resolved"),
        resolved("inferred"),
        resolved("ambiguous")
    )?;
    writeln!(
        out,
        "Not linked          {} external, {} unknown receiver or name, {} missing",
        unresolved("external"),
        unresolved("unknown_receiver") + unresolved("unknown_name") + unresolved("unknown_member"),
        unresolved("missing_module") + unresolved("missing_name")
    )?;
    writeln!(out, "Circular groups     {}", summary.cycles)?;
    let findings: Vec<String> = summary
        .diagnostics
        .iter()
        .rev()
        .map(|(severity, n)| match severity {
            Severity::Info => format!("{n} info"),
            other => count(*n, other.label(), &format!("{}s", other.label())),
        })
        .collect();
    let findings = if findings.is_empty() {
        "none".to_owned()
    } else {
        findings.join(", ")
    };
    writeln!(out, "Diagnostics         {findings}")?;
    if summary.skipped_files > 0 {
        writeln!(out, "Skipped files       {}", summary.skipped_files)?;
    }
    Ok(out.into())
}

pub fn cache(session: &Session, path: &PathArg, clear: bool) -> anyhow::Result<Outcome> {
    let root = session.root(path.path.as_deref());
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot open repository {}", root.display()))?;
    let directory = default_cache_dir().context("no cache directory is available")?;
    if clear {
        let removed = clear_cache(&directory, &root)?;
        let text = if removed {
            "Cache removed.\n"
        } else {
            "There was no cache.\n"
        };
        return Ok(text.to_owned().into());
    }
    let info = cache_info(&directory, &root);
    let size = info.bytes.map_or_else(|| "not created".to_owned(), bytes);
    Ok(format!("{}\n{size}\n", info.path.display()).into())
}
