use crate::git::{GitError, Repository, Revision};
use crate::{Analysis, DiagnosticKind, DiffReport, ImpactOptions};
use codeatlas_core::{
    Config, ConfigError, Language, RepoPath, config::CONFIG_FILE, without_verbatim_prefix,
};
use codeatlas_graph::Links;
use codeatlas_index::{
    CacheStatus, CancelToken, Delta, Index, IndexError, Indexer, Progress, RepositoryWatcher,
    Timings,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("could not watch the repository: {0}")]
    Watch(String),
}

impl ProjectError {
    pub fn is_cancelled(&self) -> bool {
        matches!(self, ProjectError::Index(IndexError::Cancelled))
    }
}

type ProgressFn = Box<dyn Fn(Progress) + Send + Sync>;

/// Personal preferences applied on top of the repository's configuration, for
/// applications that must not write into the repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigOverrides {
    /// Added to `analysis.exclude`.
    pub exclude: Vec<String>,
    /// Replaces `analysis.languages` unless empty.
    pub languages: Vec<Language>,
    /// Added to `diagnostics.disabled`.
    pub disabled_diagnostics: Vec<DiagnosticKind>,
}

impl ConfigOverrides {
    fn load(&self, root: &Path, file: Option<&Path>) -> Result<Config, ConfigError> {
        let mut config = Config::load(root, file)?;
        config.analysis.exclude.extend(self.exclude.iter().cloned());
        if !self.languages.is_empty() {
            config.analysis.languages.clone_from(&self.languages);
        }
        let disabled = self.disabled_diagnostics.iter().map(|k| k.id().to_owned());
        config.diagnostics.disabled.extend(disabled);
        config.validate()?;
        Ok(config)
    }
}

#[derive(Default)]
pub struct OpenOptions {
    /// Configuration file to use instead of `codeatlas.toml` in the root.
    pub config_file: Option<PathBuf>,
    /// Directory for the persistent index. `None` keeps it in memory.
    pub cache_dir: Option<PathBuf>,
    pub overrides: ConfigOverrides,
    pub cancel: CancelToken,
    pub progress: Option<ProgressFn>,
}

/// What an update did, for progress reporting and benchmarks.
#[derive(Debug, Clone, Default)]
pub struct UpdateSummary {
    pub delta: Delta,
    pub parsed: usize,
    pub reused: usize,
    pub relinked: usize,
    pub scan: Duration,
    pub extract: Duration,
    pub link: Duration,
    pub total: Duration,
}

/// A repository opened for analysis.
pub struct Project {
    indexer: Indexer,
    config_file: Option<PathBuf>,
    overrides: ConfigOverrides,
    analysis: Arc<Analysis>,
    summary: UpdateSummary,
}

impl Project {
    pub fn open(root: &Path, options: OpenOptions) -> Result<Self, ProjectError> {
        let started = Instant::now();
        let config = options
            .overrides
            .load(root, options.config_file.as_deref())?;
        let mut indexer =
            Indexer::new(root, config.analysis.clone(), options.cache_dir.as_deref())?;
        if let Some(progress) = options.progress {
            indexer.on_progress(progress);
        }
        let (index, delta, timings) = indexer.refresh(&Index::default(), &options.cancel)?;
        let linking = Instant::now();
        let links = Links::build(&index);
        let relinked = index.files.len();
        let summary = summarize(delta, timings, relinked, linking, started);
        Ok(Self {
            analysis: Arc::new(Analysis::new(config, index, links)?),
            config_file: options.config_file,
            overrides: options.overrides,
            indexer,
            summary,
        })
    }

    pub fn root(&self) -> &Path {
        self.indexer.root()
    }

    pub fn name(&self) -> String {
        self.root().file_name().map_or_else(
            || without_verbatim_prefix(self.root()).display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    /// The current snapshot. It stays valid while the project is updated.
    pub fn analysis(&self) -> &Arc<Analysis> {
        &self.analysis
    }

    pub fn last_update(&self) -> &UpdateSummary {
        &self.summary
    }

    pub fn cache_status(&self) -> CacheStatus {
        self.indexer.cache_status()
    }

    /// Rescans the repository, reusing everything that did not change.
    pub fn refresh(&mut self, cancel: &CancelToken) -> Result<&UpdateSummary, ProjectError> {
        let started = Instant::now();
        let config = self
            .overrides
            .load(self.root(), self.config_file.as_deref())?;
        let previous = self.analysis.clone();
        let config_changed = config != previous.config;
        if config_changed {
            self.indexer.set_config(config.analysis.clone())?;
        }
        let refreshed = self.indexer.refresh(&previous.index, cancel);
        let (index, delta, timings) = match refreshed {
            Ok(result) => result,
            Err(error) => {
                // Stay consistent with the snapshot that is still current.
                self.indexer.set_config(previous.config.analysis.clone())?;
                return Err(error.into());
            }
        };
        self.install(config, index, delta, timings, started)?;
        Ok(&self.summary)
    }

    /// Applies new preferences. The previous ones stay in effect on failure.
    pub fn set_overrides(
        &mut self,
        overrides: ConfigOverrides,
        cancel: &CancelToken,
    ) -> Result<&UpdateSummary, ProjectError> {
        let previous = std::mem::replace(&mut self.overrides, overrides);
        if let Err(error) = self.refresh(cancel) {
            self.overrides = previous;
            return Err(error);
        }
        Ok(&self.summary)
    }

    /// Handles a batch of changed paths, re-reading only those files when the
    /// change cannot have wider effects.
    pub fn update_paths(
        &mut self,
        paths: &[RepoPath],
        cancel: &CancelToken,
    ) -> Result<&UpdateSummary, ProjectError> {
        let started = Instant::now();
        let previous = self.analysis.clone();
        match self.indexer.refresh_paths(&previous.index, paths) {
            Some((index, delta, timings)) => {
                let config = previous.config.clone();
                self.install(config, index, delta, timings, started)?;
                Ok(&self.summary)
            }
            None => self.refresh(cancel),
        }
    }

    fn install(
        &mut self,
        config: Config,
        index: Index,
        delta: Delta,
        timings: Timings,
        started: Instant,
    ) -> Result<(), ProjectError> {
        let linking = Instant::now();
        let (links, relinked) = self.analysis.links.update(&index, &delta);
        self.summary = summarize(delta, timings, relinked, linking, started);
        if index != self.analysis.index || config != self.analysis.config {
            self.analysis = Arc::new(Analysis::new(config, index, links)?);
        }
        Ok(())
    }

    pub fn watch(&self) -> Result<RepositoryWatcher, ProjectError> {
        RepositoryWatcher::new(self.root(), self.indexer.filter().clone())
            .map_err(|e| ProjectError::Watch(e.to_string()))
    }

    pub fn git(&self) -> Result<Repository, ProjectError> {
        Ok(Repository::open(self.root())?)
    }

    /// Analyzes a revision without touching the working tree. The current
    /// configuration applies to every revision, so differences come from code
    /// alone.
    pub fn analyze_revision(
        &self,
        revision: &Revision,
        cancel: &CancelToken,
    ) -> Result<Arc<Analysis>, ProjectError> {
        if *revision == Revision::WorkingTree {
            return Ok(self.analysis.clone());
        }
        let sources = self.git()?.sources(revision, self.indexer.filter())?;
        let index = self.indexer.index_sources(sources, cancel)?;
        let links = Links::build(&index);
        let config = self.analysis.config.clone();
        Ok(Arc::new(Analysis::new(config, index, links)?))
    }

    pub fn diff(
        &self,
        base: &Revision,
        head: &Revision,
        options: &ImpactOptions,
        cancel: &CancelToken,
    ) -> Result<DiffReport, ProjectError> {
        let before = self.analyze_revision(base, cancel)?;
        let after = self.analyze_revision(head, cancel)?;
        Ok(DiffReport::compute(
            &before,
            &after,
            base.label(),
            head.label(),
            options,
        ))
    }

    /// Path of the configuration file in effect, if there is one.
    pub fn config_path(&self) -> Option<PathBuf> {
        let path = self
            .config_file
            .clone()
            .unwrap_or_else(|| self.root().join(CONFIG_FILE));
        path.is_file().then_some(path)
    }
}

fn summarize(
    delta: Delta,
    timings: Timings,
    relinked: usize,
    linking: Instant,
    started: Instant,
) -> UpdateSummary {
    UpdateSummary {
        delta,
        parsed: timings.parsed,
        reused: timings.reused,
        relinked,
        scan: timings.scan,
        extract: timings.extract,
        link: linking.elapsed(),
        total: started.elapsed(),
    }
}
