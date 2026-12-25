//! On-disk storage for extracted facts.
//!
//! One file per repository lives in the user's cache directory. It is replaced
//! atomically, and any mismatch in schema, version, or checksum discards it.

use codeatlas_core::{FileFacts, Language};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Bump whenever extraction output or the layout of [`FileFacts`] changes.
const CACHE_SCHEMA: u32 = 1;
const MAGIC: &[u8; 8] = b"CATLASv1";

pub(crate) type ContentHash = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheStatus {
    Disabled,
    Missing,
    /// Present but unusable: damaged or written by another version.
    Discarded,
    Loaded,
}

/// Facts addressed by language and content hash.
#[derive(Debug, Clone, Default)]
pub struct FactStore(HashMap<(Language, ContentHash), Arc<FileFacts>>);

#[derive(Serialize)]
struct RecordRef<'a>(Language, ContentHash, &'a FileFacts);

#[derive(Deserialize)]
struct Record(Language, ContentHash, FileFacts);

impl FactStore {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn get(&self, language: Language, hash: &ContentHash) -> Option<Arc<FileFacts>> {
        self.0.get(&(language, *hash)).cloned()
    }

    pub(crate) fn insert(&mut self, language: Language, hash: ContentHash, facts: Arc<FileFacts>) {
        self.0.insert((language, hash), facts);
    }

    pub(crate) fn load(path: &Path) -> (Self, CacheStatus) {
        let Ok(bytes) = std::fs::read(path) else {
            return (Self::default(), CacheStatus::Missing);
        };
        match decode(&bytes) {
            Some(store) => (store, CacheStatus::Loaded),
            None => {
                tracing::warn!("discarding an incompatible or damaged index cache");
                (Self::default(), CacheStatus::Discarded)
            }
        }
    }

    pub(crate) fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut keys: Vec<_> = self.0.keys().collect();
        keys.sort();
        let records: Vec<_> = keys
            .into_iter()
            .map(|key| RecordRef(key.0, key.1, &self.0[key]))
            .collect();
        let payload = postcard::to_stdvec(&records).map_err(std::io::Error::other)?;
        let directory = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(directory)?;
        // Writing beside the target keeps the rename on one filesystem, so an
        // interrupted run leaves the previous cache intact.
        let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
        let result = (|| {
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(&header())?;
            file.write_all(blake3::hash(&payload).as_bytes())?;
            file.write_all(&payload)?;
            file.sync_all()?;
            std::fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }
}

fn header() -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(CACHE_SCHEMA.to_le_bytes());
    let version = blake3::hash(env!("CARGO_PKG_VERSION").as_bytes());
    out.extend(&version.as_bytes()[..8]);
    out
}

fn decode(bytes: &[u8]) -> Option<FactStore> {
    let rest = bytes.strip_prefix(header().as_slice())?;
    let (checksum, payload) = rest.split_at_checked(32)?;
    if blake3::hash(payload).as_bytes() != checksum {
        return None;
    }
    let records: Vec<Record> = postcard::from_bytes(payload).ok()?;
    Some(FactStore(
        records
            .into_iter()
            .map(|Record(language, hash, facts)| ((language, hash), Arc::new(facts)))
            .collect(),
    ))
}

/// Directory for cache files: `CODEATLAS_CACHE_DIR`, or the platform's
/// per-user cache location.
pub fn default_cache_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CODEATLAS_CACHE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    directories::ProjectDirs::from("", "", "codeatlas").map(|d| d.cache_dir().to_path_buf())
}

pub(crate) fn cache_file(directory: &Path, root: &Path) -> PathBuf {
    let hash = blake3::hash(root.to_string_lossy().as_bytes()).to_hex();
    directory.join(format!("{}.index", &hash[..24]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheInfo {
    pub path: PathBuf,
    pub bytes: Option<u64>,
}

pub fn cache_info(directory: &Path, root: &Path) -> CacheInfo {
    let path = cache_file(directory, root);
    let bytes = std::fs::metadata(&path).ok().map(|m| m.len());
    CacheInfo { path, bytes }
}

/// Deletes the cache of one repository. Returns whether there was one.
pub fn clear_cache(directory: &Path, root: &Path) -> std::io::Result<bool> {
    match std::fs::remove_file(cache_file(directory, root)) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}
