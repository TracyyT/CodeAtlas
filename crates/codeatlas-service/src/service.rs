use crate::hierarchy::Hierarchy;
use crate::inspect::{inspect, locate, search, with_containers};
use crate::page::render_page;
use crate::protocol::{
    Branches, CacheDetails, DiagnosticList, Event, FileList, FileRow, Metrics, OpenParams,
    Overview, Page, PageParams, Request, Source,
};
use crate::view::graph_view;
use codeatlas_analysis::{
    Analysis, OpenOptions, Project, ProjectError, SelectError, UpdateSummary,
};
use codeatlas_core::{ConfigError, RepoPath, without_verbatim_prefix};
use codeatlas_index::{CancelToken, Progress, cache_info, clear_cache};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type EventSink = Arc<dyn Fn(Event) + Send + Sync>;

/// Rows of each ranking in the overview.
const TOP: usize = 8;
const WATCH_POLL: Duration = Duration::from_millis(250);

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("no repository is open")]
    NoRepository,
    #[error("{0:?} is not part of the analysis")]
    NotFound(String),
    #[error(transparent)]
    Select(#[from] SelectError),
    #[error(transparent)]
    Project(#[from] ProjectError),
    #[error("could not read {0}")]
    Read(String),
    #[error("{0}")]
    Invalid(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl ServiceError {
    /// Stable identifier for programs.
    pub fn code(&self) -> &'static str {
        match self {
            ServiceError::NoRepository => "no_repository",
            ServiceError::NotFound(_) => "not_found",
            ServiceError::Select(SelectError::Ambiguous { .. }) => "ambiguous",
            ServiceError::Select(_) => "not_found",
            ServiceError::Project(error) if error.is_cancelled() => "cancelled",
            ServiceError::Project(ProjectError::Config(_)) => "invalid_config",
            ServiceError::Project(ProjectError::Git(_)) => "git",
            ServiceError::Project(_) => "repository",
            ServiceError::Read(_) => "read",
            ServiceError::Invalid(_) => "invalid_request",
            ServiceError::Internal(_) => "internal",
        }
    }
}

impl From<ConfigError> for ServiceError {
    fn from(error: ConfigError) -> Self {
        ServiceError::Project(error.into())
    }
}

/// What queries read. Replacing it as a whole keeps every answer consistent
/// while an update is running.
struct Snapshot {
    analysis: Arc<Analysis>,
    hierarchy: OnceLock<Hierarchy>,
    root: PathBuf,
    name: String,
    config_file: Option<PathBuf>,
    has_git: bool,
    update: UpdateSummary,
    generation: u64,
    analyzed_at: u64,
}

impl Snapshot {
    fn hierarchy(&self) -> &Hierarchy {
        self.hierarchy
            .get_or_init(|| Hierarchy::new(&self.analysis))
    }
}

struct Watch {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

struct Shared {
    /// Held during updates and comparisons, never by queries.
    project: Mutex<Option<Project>>,
    snapshot: RwLock<Option<Arc<Snapshot>>>,
    generation: AtomicU64,
    cache_dir: Option<PathBuf>,
    events: EventSink,
}

/// One open repository and the operations on it. Calls may come from any
/// thread; queries do not wait for updates.
pub struct Service {
    shared: Arc<Shared>,
    watch: Mutex<Option<Watch>>,
}

/// A panic in one request must not make the service unusable. Values behind
/// these locks are replaced as a whole, so they are never half-written.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn snapshot(&self) -> Result<Arc<Snapshot>, ServiceError> {
        self.snapshot
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(ServiceError::NoRepository)
    }

    fn publish(&self, project: &Project) -> u64 {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let analyzed_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let snapshot = Snapshot {
            analysis: project.analysis().clone(),
            hierarchy: OnceLock::new(),
            root: project.root().to_path_buf(),
            name: project.name(),
            config_file: project.config_path(),
            has_git: project.git().is_ok(),
            update: project.last_update().clone(),
            generation,
            analyzed_at,
        };
        *self
            .snapshot
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(snapshot));
        generation
    }

    fn with_project<T>(
        &self,
        action: impl FnOnce(&mut Project) -> Result<T, ProjectError>,
    ) -> Result<T, ServiceError> {
        let mut guard = lock(&self.project);
        let project = guard.as_mut().ok_or(ServiceError::NoRepository)?;
        let result = action(project)?;
        self.publish(project);
        Ok(result)
    }
}

impl Service {
    /// `cache_dir` of `None` keeps the index in memory.
    pub fn new(cache_dir: Option<PathBuf>, events: EventSink) -> Self {
        Self {
            shared: Arc::new(Shared {
                project: Mutex::new(None),
                snapshot: RwLock::new(None),
                generation: AtomicU64::new(0),
                cache_dir,
                events,
            }),
            watch: Mutex::new(None),
        }
    }

    pub fn handle(&self, request: Request, cancel: &CancelToken) -> Result<Value, ServiceError> {
        match request {
            Request::Open(params) => self.open(params, cancel),
            Request::Refresh => {
                self.shared
                    .with_project(|p| p.refresh(cancel).map(|_| ()))?;
                self.overview()
            }
            Request::Configure(overrides) => {
                self.shared
                    .with_project(|p| p.set_overrides(overrides, cancel).map(|_| ()))?;
                self.restart_watch()?;
                self.overview()
            }
            Request::Watch(params) => {
                self.stop_watch();
                if params.enabled {
                    self.start_watch()?;
                }
                self.overview()
            }
            Request::Overview => self.overview(),
            Request::Diff(params) => {
                let guard = lock(&self.shared.project);
                let project = guard.as_ref().ok_or(ServiceError::NoRepository)?;
                json(&project.diff(
                    &params.base.into(),
                    &params.head.into(),
                    &params.options,
                    cancel,
                )?)
            }
            Request::Branches => {
                let root = self.shared.snapshot()?.root.clone();
                let names = codeatlas_analysis::Repository::open(&root)
                    .and_then(|r| r.branches())
                    .map_err(ProjectError::from)?;
                json(&Branches { names })
            }
            Request::CacheInfo => json(&self.cache_details()?),
            Request::ClearCache => {
                let snapshot = self.shared.snapshot()?;
                if let Some(directory) = &self.shared.cache_dir {
                    clear_cache(directory, &snapshot.root)
                        .map_err(|e| ServiceError::Invalid(e.to_string()))?;
                }
                json(&self.cache_details()?)
            }
            query => self.query(query),
        }
    }

    /// Requests that only read the current snapshot.
    fn query(&self, request: Request) -> Result<Value, ServiceError> {
        let snapshot = self.shared.snapshot()?;
        let analysis = &*snapshot.analysis;
        match request {
            Request::Files => json(&FileList {
                files: analysis
                    .index
                    .files
                    .iter()
                    .map(|(path, entry)| FileRow {
                        path: path.clone(),
                        language: entry.language,
                        symbols: entry.facts.symbols.len(),
                        syntax_errors: entry.facts.syntax_errors.len(),
                    })
                    .collect(),
                skipped: analysis.skipped(),
            }),
            Request::Search(params) => {
                json(&search(analysis, &params.query, params.limit.min(500)))
            }
            Request::Graph(query) => json(&graph_view(analysis, snapshot.hierarchy(), &query)),
            Request::Inspect(params) => {
                let found = inspect(analysis, snapshot.hierarchy(), &params.id);
                json(&found.ok_or_else(|| ServiceError::NotFound(params.id.to_string()))?)
            }
            Request::Locate(params) => {
                let file = RepoPath::parse(&params.file)
                    .ok_or_else(|| ServiceError::NotFound(params.file.clone()))?;
                json(&locate(analysis, snapshot.hierarchy(), &file, params.line))
            }
            Request::Source(params) => json(&source(&snapshot, params.file)?),
            Request::Impact(params) => {
                // Groups cannot be typed as a target, only selected, and stand
                // for the files inside them.
                let targets = if params.target.starts_with("group:") {
                    let nodes = analysis.symbols().nodes();
                    let files = snapshot.hierarchy().children(&params.target);
                    files.iter().map(|i| nodes[*i].id.clone()).collect()
                } else {
                    vec![analysis.select(&params.target)?.id]
                };
                if targets.is_empty() {
                    return Err(ServiceError::NotFound(params.target));
                }
                let report = analysis.impact(&targets, &params.options);
                json(&with_containers(analysis, report))
            }
            Request::Diagnostics => json(&DiagnosticList {
                diagnostics: analysis.diagnostics(),
            }),
            Request::Metrics => json(&Metrics {
                files: analysis.file_metrics(),
                functions: analysis.function_metrics(),
            }),
            Request::Page(params) => page(&snapshot, &params),
            _ => Err(ServiceError::Invalid("not a query".into())),
        }
    }

    fn open(&self, params: OpenParams, cancel: &CancelToken) -> Result<Value, ServiceError> {
        let events = self.shared.events.clone();
        let project = Project::open(
            &params.path,
            OpenOptions {
                config_file: params.config,
                cache_dir: self.shared.cache_dir.clone(),
                overrides: params.overrides,
                cancel: cancel.clone(),
                progress: Some(Box::new(move |Progress { done, total }| {
                    // One message per file would cost more than parsing it.
                    if done == total || done.is_multiple_of((total / 50).max(20)) {
                        events(Event::Progress { done, total });
                    }
                })),
            },
        )?;
        // Joining the watcher first keeps it from updating the new project
        // with paths of the old one.
        self.stop_watch();
        let mut current = lock(&self.shared.project);
        self.shared.publish(&project);
        *current = Some(project);
        drop(current);
        self.overview()
    }

    fn overview(&self) -> Result<Value, ServiceError> {
        let snapshot = self.shared.snapshot()?;
        let analysis = &snapshot.analysis;
        let mut most_connected = analysis.file_metrics();
        most_connected.truncate(TOP);
        most_connected.retain(|r| !r.isolated);
        let mut most_complex = analysis.function_metrics();
        most_complex.truncate(TOP);
        json(&Overview {
            name: snapshot.name.clone(),
            root: without_verbatim_prefix(&snapshot.root)
                .display()
                .to_string(),
            summary: analysis.summary(),
            generation: snapshot.generation,
            analyzed_at: snapshot.analyzed_at,
            duration_ms: snapshot.update.total.as_secs_f64() * 1000.0,
            parsed_files: snapshot.update.parsed,
            cached_files: snapshot.update.reused,
            watching: lock(&self.watch).is_some(),
            has_git: snapshot.has_git,
            config_file: snapshot
                .config_file
                .as_ref()
                .map(|p| without_verbatim_prefix(p).display().to_string()),
            most_connected,
            most_complex,
        })
    }

    fn cache_details(&self) -> Result<CacheDetails, ServiceError> {
        let snapshot = self.shared.snapshot()?;
        let info = self
            .shared
            .cache_dir
            .as_ref()
            .map(|dir| cache_info(dir, &snapshot.root));
        Ok(CacheDetails {
            bytes: info.as_ref().and_then(|i| i.bytes),
            path: info.map(|i| i.path.display().to_string()),
        })
    }

    /// Path of an analyzed file, for revealing it in other applications.
    /// Anything outside the analysis is refused.
    pub fn file_path(&self, file: &RepoPath) -> Result<PathBuf, ServiceError> {
        existing_file(&*self.shared.snapshot()?, file)
    }

    fn start_watch(&self) -> Result<(), ServiceError> {
        let mut watcher = lock(&self.shared.project)
            .as_ref()
            .ok_or(ServiceError::NoRepository)?
            .watch()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped) = (self.shared.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            // Files may have changed after the analysis and before the watcher
            // existed, so the first round looks at everything.
            let mut paths = None;
            while !stopped.load(Ordering::Relaxed) {
                let result = shared.apply(paths.as_deref());
                match result {
                    Ok(Some(next)) => watcher = next,
                    Ok(None) => {}
                    Err(error) => (shared.events)(Event::UpdateFailed {
                        message: error.to_string(),
                    }),
                }
                let mut batch = Vec::new();
                while batch.is_empty() && !stopped.load(Ordering::Relaxed) {
                    batch = watcher.next_batch(WATCH_POLL);
                }
                paths = Some(batch);
            }
        });
        *lock(&self.watch) = Some(Watch { stop, thread });
        Ok(())
    }

    fn stop_watch(&self) {
        let watch = lock(&self.watch).take();
        if let Some(watch) = watch {
            watch.stop.store(true, Ordering::Relaxed);
            let _ = watch.thread.join();
        }
    }

    /// Picks up changed exclusions.
    fn restart_watch(&self) -> Result<(), ServiceError> {
        let active = lock(&self.watch).is_some();
        if active {
            self.stop_watch();
            self.start_watch()?;
        }
        Ok(())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop_watch();
    }
}

impl Shared {
    /// Handles changed paths, or checks every file without any. Returns a new
    /// watcher when the configuration changed and the old one filters by
    /// outdated rules.
    fn apply(
        &self,
        paths: Option<&[RepoPath]>,
    ) -> Result<Option<codeatlas_index::RepositoryWatcher>, ServiceError> {
        let mut guard = lock(&self.project);
        let project = guard.as_mut().ok_or(ServiceError::NoRepository)?;
        let previous = project.analysis().clone();
        let cancel = CancelToken::default();
        let update = match paths {
            Some(paths) => project.update_paths(paths, &cancel)?,
            None => project.refresh(&cancel)?,
        }
        .clone();
        if Arc::ptr_eq(&previous, project.analysis()) {
            return Ok(None);
        }
        let generation = self.publish(project);
        let watcher = (project.analysis().config != previous.config)
            .then(|| project.watch())
            .transpose()?;
        drop(guard);
        (self.events)(Event::Updated {
            generation,
            added: update.delta.added.len(),
            modified: update.delta.modified.len(),
            removed: update.delta.removed.len(),
            duration_ms: update.total.as_secs_f64() * 1000.0,
        });
        Ok(watcher)
    }
}

fn json(value: &impl Serialize) -> Result<Value, ServiceError> {
    serde_json::to_value(value).map_err(|e| ServiceError::Internal(e.to_string()))
}

/// The file may have been replaced by a link since it was indexed, so the
/// resolved location is checked again.
fn existing_file(snapshot: &Snapshot, file: &RepoPath) -> Result<PathBuf, ServiceError> {
    if !snapshot.analysis.index.files.contains_key(file) {
        return Err(ServiceError::NotFound(file.to_string()));
    }
    file.to_fs(&snapshot.root)
        .canonicalize()
        .ok()
        .filter(|p| p.starts_with(&snapshot.root) && Path::is_file(p))
        .ok_or_else(|| ServiceError::Read(file.to_string()))
}

fn source(snapshot: &Snapshot, file: RepoPath) -> Result<Source, ServiceError> {
    use std::io::Read;
    let path = existing_file(snapshot, &file)?;
    let limit = snapshot.analysis.config.analysis.max_file_size;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit).read_to_end(&mut bytes))
        .map_err(|_| ServiceError::Read(file.to_string()))?;
    Ok(Source {
        language: snapshot.analysis.index.files[&file].language,
        text: String::from_utf8_lossy(&bytes).into_owned(),
        file,
    })
}

fn page(snapshot: &Snapshot, params: &PageParams) -> Result<Value, ServiceError> {
    if params.nonce.is_empty() || !params.nonce.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ServiceError::Invalid(
            "the nonce must be alphanumeric".into(),
        ));
    }
    let analysis = &snapshot.analysis;
    let focus = params
        .focus
        .as_deref()
        .map(|f| analysis.select(f))
        .transpose()?
        .map(|s| s.id);
    let html = render_page(analysis, &snapshot.name, focus, &params.nonce)
        .map_err(|e| ServiceError::Internal(e.to_string()))?;
    json(&Page { html })
}
