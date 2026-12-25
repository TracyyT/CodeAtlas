//! Repository scanning and the incremental index.
//!
//! The index maps repository-relative paths to per-file facts. Facts are keyed
//! by content hash, so an unchanged file is never parsed twice and a renamed
//! one costs only a hash.

mod cache;
mod index;
mod scan;
mod watch;

pub use cache::{CacheInfo, CacheStatus, FactStore, cache_info, clear_cache, default_cache_dir};
pub use index::{Delta, FileEntry, Index, IndexError, Indexer, Progress, SourceFile, Timings};
pub use scan::{PathFilter, SkipReason, SkippedFile, is_manifest};
pub use watch::RepositoryWatcher;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Cooperative cancellation shared between a request and its work.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}
