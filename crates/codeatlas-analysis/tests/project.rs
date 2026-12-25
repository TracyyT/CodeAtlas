#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_analysis::{ConfigOverrides, OpenOptions, Project, ProjectError};
use codeatlas_core::{Language, RepoPath};
use codeatlas_index::CancelToken;
use support::{open, write};
use tempfile::TempDir;

#[test]
fn single_file_updates_relink_only_dependents() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[
            ("a.ts", "export function a() {}"),
            ("b.ts", "import {a} from './a'; a();"),
            ("c.ts", "export const c = 1;"),
            ("d.ts", "export const d = 1;"),
        ],
    );
    let mut project = open(dir.path());
    let before = project.analysis().clone();
    write(dir.path(), &[("a.ts", "export function other() {}")]);
    let path = RepoPath::parse("a.ts").unwrap();
    let summary = project
        .update_paths(&[path], &CancelToken::default())
        .unwrap();
    assert_eq!((summary.parsed, summary.relinked), (1, 2));
    // The previous snapshot is unaffected.
    assert!(before.symbols().contains("a.ts#a"));
    assert!(project.analysis().symbols().contains("a.ts#other"));
    let clean = open(dir.path());
    assert!(clean.analysis().links == project.analysis().links);
    assert!(clean.analysis().index == project.analysis().index);
}

#[test]
fn configuration_changes_take_effect_on_refresh() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("src/a.ts", ""), ("legacy/b.ts", "")]);
    let mut project = open(dir.path());
    let token = CancelToken::default();
    write(
        dir.path(),
        &[("codeatlas.toml", "[analysis]\nexclude = [\"legacy/**\"]")],
    );
    let toml = RepoPath::parse("codeatlas.toml").unwrap();
    project.update_paths(&[toml], &token).unwrap();
    assert_eq!(project.analysis().index.files.len(), 1);

    // A broken configuration is reported and the last good state remains.
    write(dir.path(), &[("codeatlas.toml", "[analysis]\nexclud = 1")]);
    assert!(matches!(
        project.refresh(&token),
        Err(ProjectError::Config(_))
    ));
    assert_eq!(project.analysis().index.files.len(), 1);
}

#[test]
fn cancellation_keeps_the_current_snapshot() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("a.ts", "")]);
    let mut project = open(dir.path());
    let token = CancelToken::default();
    token.cancel();
    assert!(project.refresh(&token).unwrap_err().is_cancelled());
    assert_eq!(project.analysis().index.files.len(), 1);
    let options = OpenOptions {
        cancel: token,
        ..OpenOptions::default()
    };
    assert!(
        Project::open(dir.path(), options)
            .err()
            .unwrap()
            .is_cancelled()
    );
}

#[test]
fn overrides_extend_the_repository_configuration() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[
            ("codeatlas.toml", "[analysis]\nexclude = [\"a/**\"]"),
            ("a/a.ts", ""),
            ("b/b.ts", ""),
            ("c/c.ts", ""),
            ("c/c.py", ""),
        ],
    );
    let mut project = open(dir.path());
    let token = CancelToken::default();
    let overrides = ConfigOverrides {
        exclude: vec!["b/**".into()],
        languages: vec![Language::TypeScript],
        ..ConfigOverrides::default()
    };
    project.set_overrides(overrides, &token).unwrap();
    let files = |p: &Project| -> Vec<String> {
        p.analysis()
            .index
            .files
            .keys()
            .map(ToString::to_string)
            .collect()
    };
    assert_eq!(files(&project), ["c/c.ts"]);

    let broken = ConfigOverrides {
        exclude: vec!["[".into()],
        ..ConfigOverrides::default()
    };
    assert!(project.set_overrides(broken, &token).is_err());
    project.refresh(&token).unwrap();
    assert_eq!(files(&project), ["c/c.ts"]);
}
