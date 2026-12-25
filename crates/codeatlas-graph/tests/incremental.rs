#![allow(clippy::unwrap_used, clippy::panic)]
//! Incremental updates must be indistinguishable from a clean analysis.

mod support;

use codeatlas_core::config::AnalysisConfig;
use codeatlas_graph::Links;
use codeatlas_index::{CancelToken, Index, Indexer};
use std::fs;
use std::path::Path;
use support::{fixture, index, write};
use tempfile::TempDir;

struct Session {
    dir: TempDir,
    indexer: Indexer,
    index: Index,
    links: Links,
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

impl Session {
    fn new(name: &str) -> Self {
        let dir = TempDir::new().unwrap();
        copy(&fixture(name), dir.path());
        let mut indexer = Indexer::new(dir.path(), AnalysisConfig::default(), None).unwrap();
        let (index, ..) = indexer
            .refresh(&Index::default(), &CancelToken::default())
            .unwrap();
        let links = Links::build(&index);
        Self {
            dir,
            indexer,
            index,
            links,
        }
    }

    /// Updates incrementally, compares with a clean run, and returns the
    /// number of files that were linked again.
    #[track_caller]
    fn check(&mut self, what: &str) -> usize {
        let (next, delta, _) = self
            .indexer
            .refresh(&self.index, &CancelToken::default())
            .unwrap();
        let (links, relinked) = self.links.update(&next, &delta);
        let clean = index(self.dir.path());
        assert!(next == clean, "index differs after {what}");
        assert!(links == Links::build(&clean), "links differ after {what}");
        self.index = next;
        self.links = links;
        relinked
    }

    fn write(&self, path: &str, text: &str) {
        write(self.dir.path(), &[(path, text)]);
    }

    fn append(&self, path: &str, text: &str) {
        let full = self.dir.path().join(path);
        let old = fs::read_to_string(&full).unwrap();
        fs::write(full, old + text).unwrap();
    }
}

#[test]
fn typescript_edit_scenarios() {
    let mut s = Session::new("typescript/webapp");
    let total = s.index.files.len();

    assert_eq!(s.check("no change"), 0);

    s.append("src/reports/monthly.ts", "\nexport const extra = 1;\n");
    let relinked = s.check("editing a leaf");
    assert!(relinked < total, "{relinked} of {total} files relinked");

    s.write("src/auth/token.ts", "export function checkToken() {}\n");
    s.check("renaming an exported function behind a barrel");

    s.write("src/routes/not-there.ts", "export const gone = () => 1;\n");
    s.check("adding a file that satisfies a missing import");

    fs::remove_file(s.dir.path().join("src/util/audit.ts")).unwrap();
    s.check("deleting an imported file");

    fs::rename(
        s.dir.path().join("src/util/format.ts"),
        s.dir.path().join("src/util/text.ts"),
    )
    .unwrap();
    s.check("renaming a file");

    s.write(
        "tsconfig.json",
        r#"{"compilerOptions":{"paths":{"@/*":["./other/*"]}}}"#,
    );
    s.check("changing path aliases");

    s.write("src/util.ts", "export const shadow = 1;\n");
    s.check("adding a file that shadows a directory");

    s.write(".gitignore", "src/routes\n");
    s.check("ignoring a directory");
}

#[test]
fn python_and_rust_edit_scenarios() {
    let mut s = Session::new("python/service");
    s.append("app/models.py", "\n\nclass Invoice(Order):\n    pass\n");
    s.check("adding a class");
    s.write(
        "app/plugins/__init__.py",
        "from .loader import load as loader\n",
    );
    s.check("turning a directory into a package");
    s.write("app/models.py", "class Order:\n    pass\n");
    s.check("removing a base class");

    let mut s = Session::new("rust/workspace");
    s.write(
        "engine/src/store/memory.rs",
        "pub struct Memory; impl Memory { pub fn put(&mut self) {} }",
    );
    s.check("changing methods of a field type");
    s.write("engine/Cargo.toml", "[package]\nname = \"renamed\"\n");
    s.check("renaming a crate");
}

/// Applies a long pseudo-random series of edits. The generator is seeded, so a
/// failure is reproducible.
#[test]
fn random_edit_sequences() {
    for (seed, name) in [
        (1u64, "typescript/webapp"),
        (2, "javascript/commonjs-app"),
        (3, "python/service"),
        (4, "rust/workspace"),
    ] {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = move |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let mut s = Session::new(name);
        for step in 0..60 {
            let paths: Vec<String> = s.index.files.keys().map(ToString::to_string).collect();
            if paths.len() < 2 {
                break;
            }
            let path = &paths[next(paths.len())];
            let full = s.dir.path().join(path);
            let text = fs::read_to_string(&full).unwrap();
            let action = next(5);
            match action {
                // Dropping a line breaks imports, declarations, or syntax.
                0 | 1 => {
                    let mut lines: Vec<&str> = text.lines().collect();
                    if !lines.is_empty() {
                        lines.remove(next(lines.len()));
                    }
                    fs::write(&full, lines.join("\n")).unwrap();
                }
                // Contents move between files.
                2 => {
                    let other = fs::read_to_string(s.dir.path().join(&paths[next(paths.len())]));
                    fs::write(&full, other.unwrap()).unwrap();
                }
                3 => {
                    let target = full.with_file_name(format!("moved{step}_{}", next(100)));
                    let extension = full.extension().unwrap().to_owned();
                    fs::rename(&full, target.with_extension(extension)).unwrap();
                }
                _ => fs::remove_file(&full).unwrap(),
            }
            s.check(&format!("{name} step {step}: action {action} on {path}"));
        }
    }
}
