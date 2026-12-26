#![allow(clippy::unwrap_used, clippy::panic)]
//! One benchmark per pipeline stage, on three repository sizes.

use codeatlas_analysis::{DiffReport, ImpactOptions, OpenOptions, Project};
use codeatlas_benchmarks::{SIZES, generate, typescript_path};
use codeatlas_core::RepoPath;
use codeatlas_core::config::{AnalysisConfig, ArchitectureConfig};
use codeatlas_graph::{Grouping, Links, file_graph, symbol_graph};
use codeatlas_index::{CancelToken, Index, Indexer};
use criterion::{
    BenchmarkId, Criterion, SamplingMode, Throughput, criterion_group, criterion_main,
};
use std::hint::black_box;
use std::time::Duration;
use tempfile::TempDir;

struct Case {
    name: &'static str,
    files: usize,
    dir: TempDir,
}

fn cases() -> Vec<Case> {
    SIZES
        .into_iter()
        .map(|(name, files)| {
            let dir = TempDir::new().unwrap();
            generate(dir.path(), files).unwrap();
            Case { name, files, dir }
        })
        .collect()
}

fn engine(c: &mut Criterion) {
    let cases = cases();
    let cancel = CancelToken::default();
    let mut bench = |stage: &str, run: &mut dyn FnMut(&mut criterion::Bencher<'_>, &Case)| {
        let mut group = c.benchmark_group(stage);
        group
            .sampling_mode(SamplingMode::Flat)
            .sample_size(10)
            .warm_up_time(Duration::from_millis(300))
            .measurement_time(Duration::from_millis(1500));
        for case in &cases {
            group.throughput(Throughput::Elements(case.files as u64));
            group.bench_with_input(BenchmarkId::from_parameter(case.name), case, |b, case| {
                run(b, case);
            });
        }
        group.finish();
    };
    let indexer =
        |case: &Case| Indexer::new(case.dir.path(), AnalysisConfig::default(), None).unwrap();
    let index = |case: &Case| indexer(case).refresh(&Index::default(), &cancel).unwrap().0;
    let open = |case: &Case| Project::open(case.dir.path(), OpenOptions::default()).unwrap();

    // The walk is timed inside a refresh that finds every file cached.
    bench("scan", &mut |b, case| {
        let mut indexer = indexer(case);
        let previous = indexer.refresh(&Index::default(), &cancel).unwrap().0;
        b.iter_custom(|iterations| {
            (0..iterations)
                .map(|_| indexer.refresh(&previous, &cancel).unwrap().2.scan)
                .sum()
        });
    });

    let sources = |case: &Case| -> Vec<_> {
        index(case)
            .files
            .iter()
            .map(|(path, entry)| {
                let text = std::fs::read_to_string(path.to_fs(case.dir.path())).unwrap();
                (entry.language, text)
            })
            .collect()
    };
    // Single-threaded, to show the cost of the grammar alone.
    bench("parse_syntax", &mut |b, case| {
        let sources = sources(case);
        b.iter(|| {
            for (language, text) in &sources {
                black_box(codeatlas_parser::syntax_tree(*language, text).unwrap());
            }
        });
    });
    bench("parse_and_extract", &mut |b, case| {
        let sources = sources(case);
        b.iter(|| {
            for (language, text) in &sources {
                black_box(codeatlas_parser::parse(*language, text).unwrap());
            }
        });
    });
    bench("resolve", &mut |b, case| {
        let index = index(case);
        b.iter(|| black_box(Links::build(&index)));
    });
    bench("build_graphs", &mut |b, case| {
        let index = index(case);
        let links = Links::build(&index);
        let grouping = Grouping::new(&ArchitectureConfig::default()).unwrap();
        b.iter(|| {
            black_box(file_graph(&index, &links, &grouping));
            black_box(symbol_graph(&index, &links, &grouping));
        });
    });
    bench("cycles", &mut |b, case| {
        let project = open(case);
        let analysis = project.analysis();
        analysis.files();
        b.iter(|| black_box(analysis.cycles()));
    });
    bench("impact", &mut |b, case| {
        let project = open(case);
        let analysis = project.analysis();
        // The first file sits below most others: close to the worst case.
        let target = [analysis.select("compute0_0").unwrap().id];
        let options = ImpactOptions::default();
        black_box(analysis.impact(&target, &options));
        b.iter(|| black_box(analysis.impact(&target, &options)));
    });
    bench("diff_unchanged", &mut |b, case| {
        let project = open(case);
        let analysis = project.analysis();
        let options = ImpactOptions::default();
        b.iter(|| black_box(DiffReport::compute(analysis, analysis, "a", "b", &options)));
    });
    bench("index_cold", &mut |b, case| {
        b.iter(|| black_box(open(case)))
    });
    bench("update_one_file", &mut |b, case| {
        let mut project = open(case);
        let path = RepoPath::parse(&typescript_path(case.files / 2)).unwrap();
        let file = path.to_fs(case.dir.path());
        let original = std::fs::read_to_string(&file).unwrap();
        let mut revision = 0u64;
        b.iter_custom(|iterations| {
            let mut total = Duration::ZERO;
            for _ in 0..iterations {
                revision += 1;
                let extra = format!("export function edit{revision}() {{ return {revision}; }}\n");
                std::fs::write(&file, format!("{original}{extra}")).unwrap();
                let update = project
                    .update_paths(std::slice::from_ref(&path), &cancel)
                    .unwrap();
                assert_eq!((update.parsed, update.delta.modified.len()), (1, 1));
                total += update.total;
            }
            total
        });
        std::fs::write(&file, original).unwrap();
    });
}

criterion_group!(benches, engine);
criterion_main!(benches);
