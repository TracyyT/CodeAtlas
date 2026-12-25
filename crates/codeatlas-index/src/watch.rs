use crate::scan::{PathFilter, is_manifest, relative};
use codeatlas_core::{Language, RepoPath, config::CONFIG_FILE};
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// Quiet period that ends a batch. Editors and Git often touch a file several
/// times in quick succession.
const DEBOUNCE: Duration = Duration::from_millis(120);
const MAX_BATCH: Duration = Duration::from_secs(2);

/// Reports batches of relevant filesystem changes under a repository.
pub struct RepositoryWatcher {
    // Dropping the watcher stops delivery, so it lives as long as the channel.
    _watcher: notify::RecommendedWatcher,
    events: Receiver<notify::Result<notify::Event>>,
    root: PathBuf,
    filter: PathFilter,
}

impl RepositoryWatcher {
    pub fn new(root: &Path, filter: PathFilter) -> notify::Result<Self> {
        let root = root.canonicalize().map_err(notify::Error::io)?;
        let (sender, events) = channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            // The receiver disappears only during shutdown.
            let _ = sender.send(event);
        })?;
        watcher.watch(&root, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: watcher,
            events,
            root,
            filter,
        })
    }

    /// Waits up to `timeout` for a change, then gathers the rest of the burst.
    /// An empty result means nothing relevant happened.
    pub fn next_batch(&self, timeout: Duration) -> Vec<RepoPath> {
        let mut paths = BTreeSet::new();
        let started = Instant::now();
        let mut wait = timeout;
        loop {
            match self.events.recv_timeout(wait) {
                Ok(Ok(event)) => self.collect(&event, &mut paths),
                Ok(Err(error)) => tracing::warn!(%error, "filesystem watcher error"),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => break,
            }
            wait = if paths.is_empty() {
                timeout.saturating_sub(started.elapsed())
            } else {
                DEBOUNCE
            };
            if started.elapsed() > timeout + MAX_BATCH {
                break;
            }
        }
        paths.into_iter().collect()
    }

    fn collect(&self, event: &notify::Event, out: &mut BTreeSet<RepoPath>) {
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        for path in &event.paths {
            let Some(path) = relative(&self.root, path) else {
                continue;
            };
            if self.filter.excludes(path.as_str()) || self.filter.excludes_directory(path.as_str())
            {
                continue;
            }
            let name = path.file_name();
            // Paths without an extension may be directories that moved.
            let relevant = Language::from_path(path.as_str()).is_some()
                || is_manifest(path.as_str())
                || matches!(name, CONFIG_FILE | ".gitignore" | ".ignore")
                || !name.contains('.');
            if relevant {
                out.insert(path);
            }
        }
    }
}
