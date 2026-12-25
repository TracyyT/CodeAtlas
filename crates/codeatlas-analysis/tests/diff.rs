#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_analysis::{
    Change, DiffReport, FileStatus, GitError, ImpactOptions, ProjectError, Revision,
};
use codeatlas_index::CancelToken;
use support::{GitRepo, open, write};

fn commit(name: &str) -> Revision {
    Revision::Commit(name.into())
}

fn diff(repo: &GitRepo, base: Revision, head: Revision) -> DiffReport {
    open(repo.path())
        .diff(
            &base,
            &head,
            &ImpactOptions::default(),
            &CancelToken::default(),
        )
        .unwrap()
}

fn symbols(report: &DiffReport) -> Vec<String> {
    report
        .symbols
        .iter()
        .map(|s| format!("{:?} {}", s.change, s.id))
        .collect()
}

const BASE: &[(&str, &str)] = &[
    (
        "a.ts",
        "export function keep() { return 1; }\nexport function edit() { return 1; }\nexport function drop() {}\n",
    ),
    (
        "b.ts",
        "import { edit, drop, keep } from './a';\nexport function usesEdit() { edit(); }\nexport function usesDrop() { drop(); }\nexport function usesKeep() { keep(); }\n",
    ),
    (
        "c.ts",
        "import { usesDrop } from './b';\nexport function far() { usesDrop(); }\n",
    ),
];

#[test]
fn maps_changes_to_symbols_and_impact() {
    let repo = GitRepo::new(BASE);
    repo.commit(
        "change",
        &[("a.ts", "// moved down\n\nexport function keep() {\n  return 1;\n}\nexport function edit() { return 2; }\nexport function fresh(x: number) {}\n")],
    );
    let report = diff(&repo, commit("HEAD~1"), commit("HEAD"));
    assert_eq!(
        symbols(&report),
        [
            "Removed a.ts#drop",
            "Modified a.ts#edit",
            "Added a.ts#fresh"
        ]
    );
    let affected: Vec<_> = report
        .impact
        .affected
        .iter()
        .map(|a| format!("{} {}", a.distance, a.id))
        .collect();
    // `usesDrop` is only connected to `drop` in the older revision.
    assert!(
        affected.contains(&"1 b.ts#usesDrop".to_owned()),
        "{affected:?}"
    );
    assert!(affected.contains(&"1 b.ts#usesEdit".to_owned()));
    assert!(affected.contains(&"2 c.ts#far".to_owned()));
    assert!(!affected.iter().any(|a| a.contains("usesKeep")));
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].status, FileStatus::Modified);
}

#[test]
fn renames_do_not_look_like_rewrites() {
    let repo = GitRepo::new(BASE);
    repo.git(&["mv", "a.ts", "lib.ts"]);
    let b = BASE[1].1.replace("./a", "./lib");
    repo.commit("rename", &[("b.ts", &b)]);
    let report = diff(&repo, commit("HEAD~1"), commit("HEAD"));
    assert!(report.symbols.is_empty(), "{:?}", symbols(&report));
    assert!(report.dependencies.is_empty(), "{:?}", report.dependencies);
    let rename = report
        .files
        .iter()
        .find(|f| f.path.as_str() == "lib.ts")
        .unwrap();
    assert_eq!(rename.status, FileStatus::Renamed);
    assert_eq!(rename.previous_path.as_ref().unwrap().as_str(), "a.ts");
}

#[test]
fn reports_introduced_cycles_dependencies_and_violations() {
    let repo = GitRepo::new(&[
        (
            "codeatlas.toml",
            "[architecture]\nforbidden_dependencies = [{ from = \"core/**\", to = \"ui/**\" }]",
        ),
        ("core/x.ts", "export const x = 1;"),
        (
            "ui/y.ts",
            "import { x } from '../core/x'; export const y = x;",
        ),
    ]);
    repo.git(&["switch", "--quiet", "--create", "feature/cycle"]);
    repo.commit(
        "cycle",
        &[(
            "core/x.ts",
            "import { y } from '../ui/y'; export const x = () => y;",
        )],
    );
    let report = diff(&repo, commit("main"), commit("feature/cycle"));
    assert_eq!(report.cycles.introduced.len(), 1);
    assert_eq!(report.new_violations.len(), 1);
    assert_eq!(report.dependencies.len(), 1);
    assert_eq!(report.dependencies[0].change, Change::Added);

    let back = diff(&repo, commit("feature/cycle"), commit("main"));
    assert_eq!(back.cycles.resolved.len(), 1);
    assert!(back.cycles.introduced.is_empty() && back.new_violations.is_empty());
}

#[test]
fn staged_and_working_tree_states_are_distinct() {
    let repo = GitRepo::new(BASE);
    write(repo.path(), &[("a.ts", "export function staged() {}\n")]);
    repo.git(&["add", "a.ts"]);
    write(
        repo.path(),
        &[
            ("a.ts", "export function unstaged() {}\n"),
            ("new.ts", "export const n = 1;\n"),
        ],
    );
    let staged = diff(&repo, commit("HEAD"), Revision::Staged);
    assert!(symbols(&staged).contains(&"Added a.ts#staged".into()));
    assert_eq!(staged.files.len(), 1);
    let working = diff(&repo, commit("HEAD"), Revision::WorkingTree);
    assert!(symbols(&working).contains(&"Added a.ts#unstaged".into()));
    assert!(symbols(&working).contains(&"Added new.ts#n".into()));
}

#[test]
fn deleted_files_and_unusual_names() {
    // Windows does not allow quotes in file names.
    let name = if cfg!(windows) { "ü 'q'" } else { "ü \"q\"" };
    let unusual = format!("dir with space/{name}.ts");
    let repo = GitRepo::new(&[
        (unusual.as_str(), "export const a = 1;"),
        ("gone.ts", "export const g = 1;"),
        ("use.ts", "import { g } from './gone'; export const u = g;"),
    ]);
    std::fs::remove_file(repo.path().join("gone.ts")).unwrap();
    repo.commit("delete", &[]);
    let report = diff(&repo, commit("HEAD~1"), commit("HEAD"));
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].status, FileStatus::Deleted);
    assert_eq!(&*report.impact.affected[0].id, "use.ts#u");
    let base = open(repo.path())
        .analyze_revision(&commit("HEAD~1"), &CancelToken::default())
        .unwrap();
    assert!(base.index.files.keys().any(|p| p.as_str() == unusual));
}

#[test]
fn revision_analysis_matches_the_working_tree() {
    let repo = GitRepo::new(BASE);
    let project = open(repo.path());
    let head = project
        .analyze_revision(&commit("HEAD"), &CancelToken::default())
        .unwrap();
    assert_eq!(head.index.files, project.analysis().index.files);
    assert!(head.links == project.analysis().links);
}

#[test]
fn errors_are_specific() {
    let plain = tempfile::TempDir::new().unwrap();
    let error = open(plain.path()).git().err().unwrap();
    assert!(
        matches!(error, ProjectError::Git(GitError::NotARepository(_))),
        "{error}"
    );

    let repo = GitRepo::new(BASE);
    for name in ["nope", "--output=pwned", "HEAD~99"] {
        let error = open(repo.path())
            .diff(
                &commit(name),
                &commit("HEAD"),
                &ImpactOptions::default(),
                &CancelToken::default(),
            )
            .unwrap_err();
        assert!(
            matches!(error, ProjectError::Git(GitError::UnknownRevision(_))),
            "{error}"
        );
    }
    assert!(!repo.path().join("pwned").exists());
}

/// Repository configuration can name programs for Git to execute.
#[cfg(unix)]
#[test]
fn repository_configured_programs_are_not_run() {
    let repo = GitRepo::new(BASE);
    let marker = repo.path().join("executed");
    let payload = format!("touch '{}'", marker.display());
    for key in [
        "core.fsmonitor",
        "diff.external",
        "diff.evil.textconv",
        "diff.evil.command",
        "filter.evil.smudge",
        "filter.evil.clean",
        "core.pager",
        "core.sshCommand",
    ] {
        repo.git(&["config", key, &payload]);
    }
    write(
        repo.path(),
        &[
            (".gitattributes", "* diff=evil filter=evil\n"),
            ("a.ts", "export const z = 1;\n"),
        ],
    );
    for head in [Revision::Staged, Revision::WorkingTree, commit("HEAD")] {
        diff(&repo, commit("HEAD"), head);
    }
    assert!(!marker.exists());
}
