#![allow(clippy::unwrap_used, clippy::panic)]
//! Runs the built binary the way a shell or a CI job does.

use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

struct Cli {
    root: PathBuf,
    cache: TempDir,
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    #[track_caller]
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|e| panic!("{e}\n{}\n{}", self.stdout, self.stderr))
    }
}

impl From<Output> for Run {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

impl Cli {
    fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            cache: TempDir::new().unwrap(),
        }
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_codeatlas"));
        command
            .current_dir(&self.root)
            .args(arguments)
            .env("CODEATLAS_CACHE_DIR", self.cache.path())
            .env_remove("CODEATLAS_LOG")
            .env_remove("NO_COLOR");
        command
    }

    fn run(&self, arguments: &[&str]) -> Run {
        self.command(arguments).output().unwrap().into()
    }

    #[track_caller]
    fn ok(&self, arguments: &[&str]) -> Run {
        let run = self.run(arguments);
        assert_eq!(run.code, 0, "{arguments:?}: {}", run.stderr);
        run
    }
}

fn webapp() -> Cli {
    Cli::new(fixture("typescript/webapp"))
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn git(root: &Path, arguments: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success(), "git {arguments:?}");
}

#[test]
fn export_matches_the_published_schema() {
    let schema = webapp().ok(&["schema"]).json();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for name in [
        "typescript/webapp",
        "javascript/commonjs-app",
        "python/service",
        "rust/workspace",
    ] {
        let report = Cli::new(fixture(name)).ok(&["export"]).json();
        let errors: Vec<_> = validator
            .iter_errors(&report)
            .map(|e| format!("{e} at {}", e.instance_path))
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:#?}");
        assert!(!report["files"].as_array().unwrap().is_empty());
    }
}

#[test]
fn output_is_identical_with_and_without_cache() {
    let cli = webapp();
    let cold = cli.ok(&["export"]).stdout;
    let warm = cli.ok(&["export"]).stdout;
    let uncached = cli.ok(&["--no-cache", "export"]).stdout;
    assert_eq!(cold, warm);
    assert_eq!(cold, uncached);
}

#[test]
fn every_json_command_prints_only_json() {
    let cli = webapp();
    for arguments in [
        &["scan", "-f", "json"][..],
        &["summary", "-f", "json"],
        &["graph", "-f", "json"],
        &["graph", "--view", "calls", "-f", "json"],
        &["impact", "src/domain/user.ts", "-f", "json"],
        &["cycles", "-f", "json"],
        &["complexity", "-f", "json"],
        &["diagnostics", "--fail-on", "never", "-f", "json"],
    ] {
        cli.ok(arguments).json();
    }
}

#[test]
fn exit_codes_separate_findings_from_errors() {
    let cli = webapp();
    assert_eq!(cli.run(&["diagnostics"]).code, 1);
    assert_eq!(cli.run(&["diagnostics", "--fail-on", "never"]).code, 0);
    assert_eq!(cli.run(&["cycles"]).code, 0);
    assert_eq!(cli.run(&["cycles", "--fail"]).code, 1);
    for arguments in [
        &["impact", "NoSuchSymbol"][..],
        &["scan", "no/such/directory"],
        &["scan", "--format", "yaml"],
        &["--config", "missing.toml", "scan"],
        &["impact"],
    ] {
        let run = cli.run(arguments);
        assert_eq!(run.code, 2, "{arguments:?}");
        assert!(run.stdout.is_empty(), "{arguments:?}: {}", run.stdout);
        assert!(!run.stderr.is_empty());
    }
}

#[test]
fn diagnostics_can_be_filtered() {
    let cli = webapp();
    let run = cli.run(&[
        "diagnostics",
        "-f",
        "json",
        "--kind",
        "circular-dependency",
        "--fail-on",
        "never",
    ]);
    let findings = run.json();
    let findings = findings["diagnostics"]
        .as_array()
        .unwrap_or_else(|| findings.as_array().unwrap());
    assert!(!findings.is_empty());
    assert!(findings.iter().all(|d| d["kind"] == "circular_dependency"));
}

#[test]
fn output_is_plain_when_piped_and_colored_on_request() {
    let cli = webapp();
    assert!(!cli.ok(&["summary"]).stdout.contains('\u{1b}'));
    assert!(
        cli.ok(&["--color", "always", "summary"])
            .stdout
            .contains('\u{1b}')
    );
}

#[test]
fn impact_accepts_paths_relative_to_the_current_directory() {
    let root = fixture("typescript/webapp");
    let cli = Cli::new(root.join("src/domain"));
    let run = cli.ok(&[
        "-C",
        root.to_str().unwrap(),
        "impact",
        "user.ts",
        "-f",
        "json",
    ]);
    assert!(run.stdout.contains("src/domain/user.ts"));
}

/// Windows does not allow quotes in file names.
#[cfg(unix)]
#[test]
fn graph_formats_escape_names() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[
            ("src/we\"ird.ts", "import './plain'; export const a = 1;"),
            ("src/plain.ts", "export {};"),
        ],
    );
    let cli = Cli::new(dir.path());
    let dot = cli.ok(&["graph", "--format", "dot"]).stdout;
    assert!(
        dot.contains(r#""src/we\"ird.ts" -> "src/plain.ts""#),
        "{dot}"
    );
    let mermaid = cli.ok(&["graph", "--format", "mermaid"]).stdout;
    assert!(!mermaid.contains("we\"ird"), "{mermaid}");
}

#[test]
fn visualize_embeds_repository_text_as_inert_data() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[(
            "a.ts",
            "export function f(x = '</script><script>alert(1)</script>') {}",
        )],
    );
    let cli = Cli::new(dir.path());
    let page = cli
        .ok(&["visualize", "-o", "-", "--nonce", "abc123"])
        .stdout;
    assert!(!page.contains("<script>alert(1)"));
    assert!(page.contains("nonce-abc123"));
    assert!(!page.contains("__DATA__") && !page.contains("__NONCE__"));
    assert_eq!(
        cli.run(&["visualize", "-o", "-", "--nonce", "a' *"]).code,
        2
    );

    let file = dir.path().join("out.html");
    cli.ok(&["visualize", "--no-open", "-o", file.to_str().unwrap()]);
    assert!(file.exists());
}

#[test]
fn cache_can_be_shown_and_cleared() {
    let cli = webapp();
    cli.ok(&["scan"]);
    let entries = || std::fs::read_dir(cli.cache.path()).unwrap().count();
    assert_eq!(entries(), 1);
    cli.ok(&["cache"]);
    cli.ok(&["cache", "--clear"]);
    assert_eq!(entries(), 0);
    cli.ok(&["--no-cache", "scan"]);
    assert_eq!(entries(), 0);
}

#[test]
fn diff_reports_regressions() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    git(root, &["init", "--quiet"]);
    write(
        root,
        &[
            (
                "a.ts",
                "import { b } from './b'; export function a() { return b(); }",
            ),
            ("b.ts", "export function b() { return 1; }"),
        ],
    );
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    let cli = Cli::new(root);
    assert_eq!(cli.run(&["diff", "--fail-on-regression"]).code, 0);

    write(
        root,
        &[(
            "b.ts",
            "import { a } from './a'; export function b() { return a; }",
        )],
    );
    let run = cli.run(&["diff", "--fail-on-regression", "-f", "json"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("b.ts#b"));
    assert_eq!(
        cli.run(&["diff", "--staged", "--fail-on-regression"]).code,
        0
    );
    assert_eq!(cli.run(&["diff", "no-such-revision"]).code, 2);
    assert_eq!(cli.run(&["diff", "--output=/tmp/x"]).code, 2);
}

#[test]
fn watch_reports_each_change() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("a.ts", "export const a = 1;")]);
    let cli = Cli::new(dir.path());
    let mut child = cli
        .command(&["watch", "--format", "json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The note on stderr marks the point where watching has begun.
    let mut note = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut note)
        .unwrap();
    assert!(note.contains("Watching"), "{note}");
    assert!(!note.contains(r"\\?\"), "{note}");

    let (send, receive) = std::sync::mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = send.send(line);
        }
    });
    write(dir.path(), &[("b.ts", "import { a } from './a'; a;")]);
    let line = receive.recv_timeout(std::time::Duration::from_secs(20));
    child.kill().unwrap();
    child.wait().unwrap();
    let event: Value = serde_json::from_str(&line.unwrap()).unwrap();
    assert_eq!(event["added"], 1);
}

#[test]
fn serve_answers_over_standard_streams() {
    let cli = webapp();
    let mut child = cli
        .command(&["serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({"id": 1, "method": "open", "params": {"path": cli.root}});
    let mut stdin = child.stdin.take().unwrap();
    std::io::Write::write_all(&mut stdin, format!("{request}\n").as_bytes()).unwrap();
    drop(stdin);
    let run: Run = child.wait_with_output().unwrap().into();
    assert_eq!(run.code, 0);
    let answer: Value = run
        .stdout
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|m| m["id"] == 1)
        .unwrap();
    assert_eq!(answer["result"]["name"], "webapp");
}
