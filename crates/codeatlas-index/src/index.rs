use crate::CancelToken;
use crate::cache::{CacheStatus, ContentHash, FactStore, cache_file};
use crate::scan::{PathFilter, SkippedFile, check_content, is_manifest, read_limited, scan};
use codeatlas_core::config::AnalysisConfig;
use codeatlas_core::{ConfigError, FileFacts, Language, RepoPath, without_verbatim_prefix};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("cannot open repository {path}: {source}")]
    Root {
        path: String,
        source: std::io::Error,
    },
    #[error("{0} is not a directory")]
    NotADirectory(String),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("indexing was cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub language: Language,
    pub hash: ContentHash,
    pub bytes: u64,
    pub facts: Arc<FileFacts>,
}

/// Everything known about a set of source files before linking.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Index {
    pub files: BTreeMap<RepoPath, FileEntry>,
    /// Contents of files that configure module resolution.
    pub manifests: BTreeMap<RepoPath, Arc<str>>,
    pub skipped: Vec<SkippedFile>,
    /// Tells a file that was left out on purpose from one that does not exist.
    pub filter: PathFilter,
    pub total_files: usize,
    pub total_bytes: u64,
}

/// What changed between two index states.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Delta {
    pub added: Vec<RepoPath>,
    pub modified: Vec<RepoPath>,
    pub removed: Vec<RepoPath>,
    pub manifests_changed: bool,
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.modified.is_empty()
            && self.removed.is_empty()
            && !self.manifests_changed
    }

    fn between(old: &Index, new: &Index) -> Self {
        let mut delta = Delta {
            manifests_changed: old.manifests != new.manifests,
            ..Delta::default()
        };
        for (path, entry) in &new.files {
            match old.files.get(path) {
                None => delta.added.push(path.clone()),
                Some(previous)
                    if previous.hash != entry.hash || previous.language != entry.language =>
                {
                    delta.modified.push(path.clone());
                }
                Some(_) => {}
            }
        }
        delta.removed = old
            .files
            .keys()
            .filter(|p| !new.files.contains_key(*p))
            .cloned()
            .collect();
        delta
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Timings {
    pub scan: Duration,
    /// Reading, hashing, and parsing.
    pub extract: Duration,
    pub parsed: usize,
    pub reused: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// A file supplied by a caller instead of the working tree.
pub struct SourceFile {
    pub path: RepoPath,
    pub bytes: Vec<u8>,
}

/// Builds and refreshes the [`Index`] of one repository.
pub struct Indexer {
    root: PathBuf,
    config: AnalysisConfig,
    filter: PathFilter,
    store: FactStore,
    cache_path: Option<PathBuf>,
    cache_status: CacheStatus,
    progress: Option<ProgressFn>,
}

enum Loaded {
    Source(RepoPath, FileEntry, bool),
    Manifest(RepoPath, Arc<str>),
    Skipped(SkippedFile),
}

impl Indexer {
    /// `cache_dir` of `None` disables persistence.
    pub fn new(
        root: &Path,
        config: AnalysisConfig,
        cache_dir: Option<&Path>,
    ) -> Result<Self, IndexError> {
        let root = root.canonicalize().map_err(|source| IndexError::Root {
            path: root.display().to_string(),
            source,
        })?;
        if !root.is_dir() {
            return Err(IndexError::NotADirectory(
                without_verbatim_prefix(&root).display().to_string(),
            ));
        }
        let cache_path = cache_dir.map(|dir| cache_file(dir, &root));
        let (store, cache_status) = match &cache_path {
            Some(path) => FactStore::load(path),
            None => (FactStore::default(), CacheStatus::Disabled),
        };
        Ok(Self {
            filter: PathFilter::new(&config)?,
            root,
            config,
            store,
            cache_path,
            cache_status,
            progress: None,
        })
    }

    pub fn on_progress(&mut self, callback: impl Fn(Progress) + Send + Sync + 'static) {
        self.progress = Some(Arc::new(callback));
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn cache_status(&self) -> CacheStatus {
        self.cache_status
    }

    pub fn filter(&self) -> &PathFilter {
        &self.filter
    }

    /// Replaces the configuration. Cached facts remain valid because they
    /// depend only on file contents.
    pub fn set_config(&mut self, config: AnalysisConfig) -> Result<(), IndexError> {
        self.filter = PathFilter::new(&config)?;
        self.config = config;
        Ok(())
    }

    /// Scans the working tree. Every candidate is read and hashed; timestamps
    /// are not trusted, since tools such as Git can restore old ones.
    pub fn refresh(
        &mut self,
        previous: &Index,
        cancel: &CancelToken,
    ) -> Result<(Index, Delta, Timings), IndexError> {
        let started = Instant::now();
        let scan = scan(&self.root, &self.config, &self.filter);
        let scan_time = started.elapsed();

        let started = Instant::now();
        let candidates: Vec<(RepoPath, Option<Language>)> = scan
            .sources
            .into_iter()
            .map(|(path, language)| (path, Some(language)))
            .chain(scan.manifests.into_iter().map(|path| (path, None)))
            .collect();
        let total = candidates.len();
        let done = AtomicUsize::new(0);
        let loaded: Vec<Loaded> = candidates
            .into_par_iter()
            .map(|(path, language)| {
                if cancel.is_cancelled() {
                    return Err(IndexError::Cancelled);
                }
                let result = self.load(path, language);
                let done = done.fetch_add(1, Ordering::Relaxed) + 1;
                if let Some(progress) = &self.progress {
                    progress(Progress { done, total });
                }
                Ok(result)
            })
            .collect::<Result<_, _>>()?;

        let mut index = Index {
            filter: self.filter.clone(),
            skipped: scan.skipped,
            total_files: scan.files,
            total_bytes: scan.bytes,
            ..Index::default()
        };
        let mut timings = Timings {
            scan: scan_time,
            ..Timings::default()
        };
        self.collect(loaded, &mut index, &mut timings);
        timings.extract = started.elapsed();
        let delta = Delta::between(previous, &index);
        self.persist(&index, timings.parsed);
        Ok((index, delta, timings))
    }

    /// Re-reads specific files without walking the tree. Returns `None` when
    /// the change could affect which files exist or how modules resolve, in
    /// which case a full [`refresh`](Self::refresh) is required.
    pub fn refresh_paths(
        &mut self,
        previous: &Index,
        paths: &[RepoPath],
    ) -> Option<(Index, Delta, Timings)> {
        let started = Instant::now();
        let mut index = previous.clone();
        let mut loaded = Vec::with_capacity(paths.len());
        for path in paths {
            let language = previous.files.get(path)?.language;
            let metadata = std::fs::symlink_metadata(path.to_fs(&self.root)).ok()?;
            if !metadata.is_file() {
                return None;
            }
            match self.load(path.clone(), Some(language)) {
                Loaded::Skipped(_) => return None,
                entry => loaded.push(entry),
            }
        }
        let mut timings = Timings::default();
        self.collect(loaded, &mut index, &mut timings);
        for path in paths {
            let (old, new) = (&previous.files[path], &index.files[path]);
            index.total_bytes = (index.total_bytes + new.bytes).saturating_sub(old.bytes);
        }
        timings.extract = started.elapsed();
        let delta = Delta::between(previous, &index);
        Some((index, delta, timings))
    }

    /// Indexes files that do not come from the working tree, such as the
    /// contents of a Git revision. Unchanged contents reuse cached facts.
    pub fn index_sources(
        &self,
        sources: Vec<SourceFile>,
        cancel: &CancelToken,
    ) -> Result<Index, IndexError> {
        let mut index = Index {
            filter: self.filter.clone(),
            total_files: sources.len(),
            total_bytes: sources.iter().map(|s| s.bytes.len() as u64).sum(),
            ..Index::default()
        };
        let loaded: Vec<Option<Loaded>> = sources
            .into_par_iter()
            .map(|source| {
                if cancel.is_cancelled() {
                    return Err(IndexError::Cancelled);
                }
                let language = self.filter.language(source.path.as_str());
                if self.filter.excludes(source.path.as_str())
                    || (language.is_none() && !is_manifest(source.path.as_str()))
                {
                    return Ok(None);
                }
                let content =
                    check_content(&source.bytes, self.config.max_file_size).map(|()| source.bytes);
                Ok(Some(self.process(source.path, language, content)))
            })
            .collect::<Result<_, _>>()?;
        for item in loaded.into_iter().flatten() {
            insert(item, &mut index);
        }
        index.skipped.sort();
        Ok(index)
    }

    fn load(&self, path: RepoPath, language: Option<Language>) -> Loaded {
        let content = read_limited(&path.to_fs(&self.root), self.config.max_file_size);
        self.process(path, language, content)
    }

    fn process(
        &self,
        path: RepoPath,
        language: Option<Language>,
        content: Result<Vec<u8>, crate::SkipReason>,
    ) -> Loaded {
        let bytes = match content {
            Ok(bytes) => bytes,
            Err(reason) => {
                return Loaded::Skipped(SkippedFile {
                    path: path.to_string(),
                    reason,
                });
            }
        };
        let Some(language) = language else {
            return Loaded::Manifest(path, String::from_utf8_lossy(&bytes).into());
        };
        let hash = *blake3::hash(&bytes).as_bytes();
        let cached = self.store.get(language, &hash);
        let reused = cached.is_some();
        let facts = cached.unwrap_or_else(|| {
            let text = String::from_utf8_lossy(&bytes);
            // Only an incompatible grammar build can fail here. An empty entry
            // keeps the file visible rather than aborting the whole index.
            Arc::new(
                codeatlas_parser::parse(language, &text).unwrap_or_else(|error| {
                    tracing::error!(%path, %error, "could not parse file");
                    FileFacts::default()
                }),
            )
        });
        let entry = FileEntry {
            language,
            hash,
            bytes: bytes.len() as u64,
            facts,
        };
        Loaded::Source(path, entry, reused)
    }

    fn collect(&mut self, loaded: Vec<Loaded>, index: &mut Index, timings: &mut Timings) {
        for item in loaded {
            if let Loaded::Source(_, entry, reused) = &item {
                if *reused {
                    timings.reused += 1;
                } else {
                    timings.parsed += 1;
                    self.store
                        .insert(entry.language, entry.hash, entry.facts.clone());
                }
            }
            insert(item, index);
        }
        index.skipped.sort();
    }

    /// Writes facts for the current files, dropping entries no longer in use.
    fn persist(&mut self, index: &Index, parsed: usize) {
        let mut current = FactStore::default();
        for entry in index.files.values() {
            current.insert(entry.language, entry.hash, entry.facts.clone());
        }
        let changed = parsed > 0 || current.len() != self.store.len();
        self.store = current;
        if let Some(path) = self.cache_path.as_deref().filter(|_| changed)
            && let Err(error) = self.store.save(path)
        {
            // A read-only cache directory only costs speed.
            tracing::warn!(%error, "could not write the index cache");
        }
    }
}

fn insert(item: Loaded, index: &mut Index) {
    match item {
        Loaded::Source(path, entry, _) => {
            index.files.insert(path, entry);
        }
        Loaded::Manifest(path, text) => {
            index.manifests.insert(path, text);
        }
        Loaded::Skipped(file) => index.skipped.push(file),
    }
}
