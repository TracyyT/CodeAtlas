#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use codeatlas_analysis::{Analysis, OpenOptions, Project};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tempfile::TempDir;

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

pub fn open(root: &Path) -> Project {
    Project::open(root, OpenOptions::default()).unwrap()
}

pub fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

pub fn analyze(files: &[(&str, &str)]) -> Arc<Analysis> {
    let dir = TempDir::new().unwrap();
    write(dir.path(), files);
    open(dir.path()).analysis().clone()
}

/// A throwaway Git repository that ignores the developer's configuration.
pub struct GitRepo(pub TempDir);

impl GitRepo {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let repo = Self(TempDir::new().unwrap());
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.commit("initial", files);
        repo
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    pub fn git(&self, arguments: &[&str]) {
        let output = Command::new("git")
            .current_dir(self.path())
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    pub fn commit(&self, message: &str, files: &[(&str, &str)]) {
        write(self.path(), files);
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", message]);
    }
}
