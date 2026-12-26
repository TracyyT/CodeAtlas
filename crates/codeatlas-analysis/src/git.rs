//! Read-only access to Git through plumbing commands.
//!
//! An untrusted repository can configure programs for Git to run: hooks,
//! filters, external diff tools, and filesystem monitors. Only commands that
//! read objects and the index directly are used here, and the remaining
//! switches are turned off explicitly.

use codeatlas_core::RepoPath;
use codeatlas_index::{PathFilter, SourceFile, is_manifest};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git is not installed or could not be started: {0}")]
    Unavailable(std::io::Error),
    #[error("{0} is not inside a Git repository")]
    NotARepository(String),
    #[error("unknown revision {0:?}")]
    UnknownRevision(String),
    #[error("git {command} failed: {message}")]
    Failed { command: String, message: String },
}

/// A state of the repository that can be analyzed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revision {
    Commit(String),
    /// The staging area.
    Staged,
    WorkingTree,
}

impl Revision {
    pub fn label(&self) -> &str {
        match self {
            Revision::Commit(name) => name,
            Revision::Staged => "staged changes",
            Revision::WorkingTree => "working tree",
        }
    }
}

/// Canonical Windows paths look like `\\?\C:\work`, which Git may refuse as
/// its working directory. Other verbatim paths have no shorter form.
fn without_verbatim_prefix(path: &Path) -> PathBuf {
    path.to_str()
        .and_then(|p| p.strip_prefix(r"\\?\"))
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
        .map_or_else(|| path.to_path_buf(), PathBuf::from)
}

pub struct Repository {
    root: PathBuf,
}

impl Repository {
    /// `root` may be a subdirectory, in which case only that part of each
    /// revision is read.
    pub fn open(root: &Path) -> Result<Self, GitError> {
        let repository = Self {
            root: without_verbatim_prefix(root),
        };
        match repository.run(["rev-parse", "--is-inside-work-tree"]) {
            Ok(output) if output.trim_ascii() == b"true" => Ok(repository),
            Err(error @ GitError::Unavailable(_)) => Err(error),
            // Git explains cases such as an untrusted owner; pass that on.
            Err(GitError::Failed { message, command })
                if !message.contains("not a git repository") =>
            {
                Err(GitError::Failed { message, command })
            }
            _ => Err(GitError::NotARepository(root.display().to_string())),
        }
    }

    fn command<S: AsRef<OsStr>>(&self, arguments: impl IntoIterator<Item = S>) -> Command {
        let mut command = Command::new("git");
        command
            .current_dir(&self.root)
            .args(["--no-pager", "--literal-pathspecs"])
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            // Partial clones would otherwise contact their remote.
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .args(arguments);
        command
    }

    fn run<const N: usize>(&self, arguments: [&str; N]) -> Result<Vec<u8>, GitError> {
        let output = self
            .command(arguments)
            .output()
            .map_err(GitError::Unavailable)?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(GitError::Failed {
                command: arguments[0].to_owned(),
                message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            })
        }
    }

    fn commit(&self, name: &str) -> Result<String, GitError> {
        let spec = format!("{name}^{{commit}}");
        // `--end-of-options` stops a name such as `--output=x` from being
        // read as a switch.
        self.run([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ])
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .map_err(|error| match error {
            GitError::Failed { .. } => GitError::UnknownRevision(name.to_owned()),
            other => other,
        })
    }

    /// Lists regular files with their object identifiers.
    fn list(&self, revision: &Revision) -> Result<BTreeMap<RepoPath, String>, GitError> {
        let output = match revision {
            Revision::Commit(name) => {
                let commit = self.commit(name)?;
                self.run(["ls-tree", "-r", "-z", &commit])?
            }
            _ => self.run(["ls-files", "--stage", "-z"])?,
        };
        let mut files = BTreeMap::new();
        for record in output.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let record = String::from_utf8_lossy(record);
            let Some((head, path)) = record.split_once('\t') else {
                continue;
            };
            let fields: Vec<&str> = head.split(' ').collect();
            // `mode type object` for trees, `mode object stage` for the index.
            let object = match (revision, fields.as_slice()) {
                (Revision::Commit(_), [mode, "blob", object]) if mode.starts_with("100") => object,
                (Revision::Commit(_), _) => continue,
                (_, [mode, object, "0"]) if mode.starts_with("100") => object,
                _ => continue,
            };
            if let Some(path) = RepoPath::parse(path) {
                files.insert(path, (*object).to_owned());
            }
        }
        Ok(files)
    }

    /// Reads the files of a commit or the staging area that take part in
    /// analysis.
    pub(crate) fn sources(
        &self,
        revision: &Revision,
        filter: &PathFilter,
    ) -> Result<Vec<SourceFile>, GitError> {
        let wanted: Vec<(RepoPath, String)> = self
            .list(revision)?
            .into_iter()
            .filter(|(path, _)| {
                let path = path.as_str();
                (filter.language(path).is_some() || is_manifest(path)) && !filter.excludes(path)
            })
            .collect();
        self.read_objects(wanted)
    }

    fn read_objects(&self, wanted: Vec<(RepoPath, String)>) -> Result<Vec<SourceFile>, GitError> {
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let failed = |message: String| GitError::Failed {
            command: "cat-file".into(),
            message,
        };
        let mut child = self
            .command(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(GitError::Unavailable)?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(failed("could not open pipes".into()));
        };
        let request: String = wanted.iter().map(|(_, id)| format!("{id}\n")).collect();
        // A separate writer avoids a deadlock once both pipes fill up.
        let writer = std::thread::spawn(move || stdin.write_all(request.as_bytes()));

        let mut reader = BufReader::new(stdout);
        let mut read = || -> std::io::Result<Vec<SourceFile>> {
            let mut sources = Vec::with_capacity(wanted.len());
            for (path, _) in &wanted {
                let mut header = String::new();
                reader.read_line(&mut header)?;
                let size = match header.split_whitespace().collect::<Vec<_>>().as_slice() {
                    [_, "blob", size] => size.parse::<u64>().map_err(std::io::Error::other)?,
                    // Missing objects occur in shallow or partial clones.
                    _ => continue,
                };
                let mut bytes = Vec::new();
                reader.by_ref().take(size).read_to_end(&mut bytes)?;
                reader.read_exact(&mut [0])?;
                sources.push(SourceFile {
                    path: path.clone(),
                    bytes,
                });
            }
            Ok(sources)
        };
        let result = read();
        drop(reader);
        let _ = writer.join();
        let _ = child.wait();
        result.map_err(|e| failed(e.to_string()))
    }

    /// Branch names, most recently committed first.
    pub fn branches(&self) -> Result<Vec<String>, GitError> {
        let output = self.run([
            "for-each-ref",
            "--sort=-committerdate",
            "--count=100",
            "--format=%(refname:short)",
            "refs/heads",
            "refs/remotes",
        ])?;
        Ok(String::from_utf8_lossy(&output)
            .lines()
            .map(str::to_owned)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_drive_paths_are_shortened() {
        let plain = |p: &str| without_verbatim_prefix(Path::new(p));
        assert_eq!(plain(r"\\?\C:\work"), Path::new(r"C:\work"));
        for same in [r"\\?\UNC\server\share", r"C:\work", "/work"] {
            assert_eq!(plain(same), Path::new(same));
        }
    }
}
