//! End-to-end timings for generated or existing repositories.
//!
//! `measure` alone uses the synthetic sizes; `measure DIR...` uses real code,
//! which is only read. Reported values are medians.

use anyhow::Context;
use codeatlas_analysis::{ImpactOptions, OpenOptions, Project};
use codeatlas_benchmarks::{SIZES, generate, typescript_path};
use codeatlas_core::RepoPath;
use codeatlas_index::CancelToken;
use std::path::Path;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const RUNS: usize = 5;

fn median(mut run: impl FnMut() -> anyhow::Result<Duration>) -> anyhow::Result<Duration> {
    let mut times = (0..RUNS).map(|_| run()).collect::<Result<Vec<_>, _>>()?;
    times.sort_unstable();
    Ok(times[RUNS / 2])
}

fn open(root: &Path, cache: Option<&Path>) -> anyhow::Result<Project> {
    Ok(Project::open(
        root,
        OpenOptions {
            cache_dir: cache.map(Path::to_path_buf),
            ..OpenOptions::default()
        },
    )?)
}

fn measure(name: &str, root: &Path, edit: Option<&str>) -> anyhow::Result<()> {
    let cache = TempDir::new()?;
    let cold = median(|| Ok(open(root, None)?.last_update().total))?;
    open(root, Some(cache.path()))?;
    let warm = median(|| Ok(open(root, Some(cache.path()))?.last_update().total))?;

    let mut project = open(root, None)?;
    let analysis = project.analysis().clone();
    let started = Instant::now();
    let (files, symbols) = (analysis.files(), analysis.symbols());
    let graphs = started.elapsed();
    let edges = files.edges().len() + symbols.edges().len();

    // The most depended-on file is the most expensive one to analyze.
    let rows = analysis.file_metrics();
    let busiest = rows.iter().max_by_key(|r| r.fan_in).context("no files")?;
    let target = [analysis.select_file(busiest.file.as_str())?.id];
    let options = ImpactOptions::default();
    let mut affected = 0;
    let impact = median(|| {
        let started = Instant::now();
        affected = analysis.impact(&target, &options).affected.len();
        Ok(started.elapsed())
    })?;

    let update = match edit {
        None => "n/a".to_owned(),
        Some(path) => {
            let path = RepoPath::parse(path).context("invalid path")?;
            let file = path.to_fs(root);
            let original = std::fs::read_to_string(&file)?;
            let mut revision = 0;
            let time = median(|| {
                revision += 1;
                std::fs::write(
                    &file,
                    format!("{original}export const edit{revision} = 1;\n"),
                )?;
                let paths = std::slice::from_ref(&path);
                Ok(project.update_paths(paths, &CancelToken::default())?.total)
            })?;
            millis(time)
        }
    };
    let summary = analysis.summary();
    println!(
        "| {name} | {} | {} | {} | {edges} | {} | {} | {update} | {} | {} ({affected}) |",
        summary.source_files,
        summary.code_lines,
        summary.symbols,
        millis(cold),
        millis(warm),
        millis(graphs),
        millis(impact),
    );
    Ok(())
}

fn millis(time: Duration) -> String {
    format!("{:.2} ms", time.as_secs_f64() * 1000.0)
}

fn main() -> anyhow::Result<()> {
    println!(
        "| Repository | Files | Code lines | Symbols | Edges | Cold index | Warm index | \
         One-file update | Graph construction | Impact (affected) |\n\
         | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.is_empty() {
        for (name, files) in SIZES {
            let dir = TempDir::new()?;
            generate(dir.path(), files)?;
            measure(name, dir.path(), Some(&typescript_path(files / 2)))?;
        }
    }
    for argument in &arguments {
        let root = Path::new(argument).canonicalize()?;
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        measure(&name, &root, None)?;
    }
    Ok(())
}
