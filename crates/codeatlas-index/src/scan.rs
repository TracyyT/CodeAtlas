use codeatlas_core::config::{
    AnalysisConfig, ConfigError, DEFAULT_EXCLUDED_DIRS, DEFAULT_EXCLUDED_FILES, glob_set,
};
use codeatlas_core::{Language, RepoPath};
use globset::GlobSet;
use ignore::WalkBuilder;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkipReason {
    TooLarge,
    Binary,
    Generated,
    Inaccessible,
    SymbolicLink,
}

impl SkipReason {
    pub fn label(self) -> &'static str {
        match self {
            SkipReason::TooLarge => "too_large",
            SkipReason::Binary => "binary",
            SkipReason::Generated => "generated",
            SkipReason::Inaccessible => "inaccessible",
            SkipReason::SymbolicLink => "symbolic_link",
        }
    }
}

/// A file that would have been analyzed but was not. Files excluded by
/// configuration or ignore rules are not listed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkippedFile {
    pub path: String,
    pub reason: SkipReason,
}

/// Files that influence module resolution without containing code.
pub fn is_manifest(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(name, "package.json" | "jsconfig.json" | "Cargo.toml")
        || (name.starts_with("tsconfig") && name.ends_with(".json"))
}

/// Decides from the path alone whether a file takes part in analysis. Shared
/// by the working-tree walk and by Git revisions, which have no directory to
/// walk.
#[derive(Debug, Clone, Default)]
pub struct PathFilter {
    patterns: Vec<String>,
    custom: GlobSet,
    generated: GlobSet,
    use_defaults: bool,
    languages: Vec<Language>,
}

impl PartialEq for PathFilter {
    fn eq(&self, other: &Self) -> bool {
        self.patterns == other.patterns
            && self.use_defaults == other.use_defaults
            && self.languages == other.languages
    }
}

impl PathFilter {
    pub fn new(config: &AnalysisConfig) -> Result<Self, ConfigError> {
        Ok(Self {
            patterns: config.exclude.clone(),
            custom: glob_set(&config.exclude)?,
            generated: glob_set(DEFAULT_EXCLUDED_FILES.iter().map(|p| format!("**/{p}")))?,
            use_defaults: config.use_default_excludes,
            languages: config.languages.clone(),
        })
    }

    pub fn excludes_directory(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        // Git metadata is never source code, whatever the configuration says.
        name == ".git"
            || (self.use_defaults && DEFAULT_EXCLUDED_DIRS.contains(&name))
            || self.custom.is_match(path)
    }

    pub fn excludes_file(&self, path: &str) -> bool {
        self.custom.is_match(path) || (self.use_defaults && self.generated.is_match(path))
    }

    /// Applies directory and file rules to a full path.
    pub fn excludes(&self, path: &str) -> bool {
        self.excludes_file(path)
            || path
                .match_indices('/')
                .any(|(i, _)| self.excludes_directory(&path[..i]))
    }

    pub fn language(&self, path: &str) -> Option<Language> {
        Language::from_path(path)
            .filter(|l| self.languages.is_empty() || self.languages.contains(l))
    }
}

#[derive(Debug, Default)]
pub(crate) struct Scan {
    pub sources: Vec<(RepoPath, Language)>,
    pub manifests: Vec<RepoPath>,
    pub skipped: Vec<SkippedFile>,
    /// All regular files seen, including those without an adapter.
    pub files: usize,
    pub bytes: u64,
}

pub(crate) fn scan(root: &Path, config: &AnalysisConfig, filter: &PathFilter) -> Scan {
    let mut result = Scan::default();
    let walk_filter = filter.clone();
    let walk_root = root.to_path_buf();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .follow_links(config.follow_symlinks)
        .ignore(config.respect_gitignore)
        .git_ignore(config.respect_gitignore)
        .git_exclude(config.respect_gitignore)
        // Results must depend on the repository alone, not on the machine.
        .git_global(false)
        .parents(false)
        .require_git(false)
        .filter_entry(move |entry| {
            let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
            match relative(&walk_root, entry.path()) {
                Some(path) if is_dir => !walk_filter.excludes_directory(path.as_str()),
                _ => true,
            }
        })
        .build();

    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                result.skipped.push(SkippedFile {
                    path: error_path(root, &error),
                    reason: SkipReason::Inaccessible,
                });
                continue;
            }
        };
        let Some(path) = relative(root, entry.path()) else {
            continue;
        };
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() || filter.excludes_file(path.as_str()) {
            continue;
        }
        let language = filter.language(path.as_str());
        let manifest = is_manifest(path.as_str());
        let skip = |reason| SkippedFile {
            path: path.to_string(),
            reason,
        };
        if entry.path_is_symlink() {
            // Directory loops are detected by the walker. Links that leave the
            // repository are refused here even when following is enabled.
            let inside = config.follow_symlinks
                && entry
                    .path()
                    .canonicalize()
                    .is_ok_and(|target| target.starts_with(root));
            if !inside {
                if language.is_some() {
                    result.skipped.push(skip(SkipReason::SymbolicLink));
                }
                continue;
            }
        } else if config.follow_symlinks
            && !entry
                .path()
                .canonicalize()
                .is_ok_and(|target| target.starts_with(root))
        {
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        result.files += 1;
        result.bytes += entry.metadata().map_or(0, |m| m.len());
        if let Some(language) = language {
            result.sources.push((path, language));
        } else if manifest {
            result.manifests.push(path);
        }
    }
    result.sources.sort();
    result.manifests.sort();
    result.skipped.sort();
    result
}

pub(crate) fn relative(root: &Path, path: &Path) -> Option<RepoPath> {
    RepoPath::from_relative(path.strip_prefix(root).ok()?)
}

fn error_path(root: &Path, error: &ignore::Error) -> String {
    fn find(error: &ignore::Error) -> Option<&PathBuf> {
        match error {
            ignore::Error::WithPath { path, .. } => Some(path),
            ignore::Error::Loop { child, .. } => Some(child),
            ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
                find(err)
            }
            _ => None,
        }
    }
    find(error)
        .and_then(|p| relative(root, p))
        .map_or_else(|| "(unknown)".to_owned(), |p| p.to_string())
}

/// Reads a file, enforcing the size limit even if it grows while being read.
pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, SkipReason> {
    let file = std::fs::File::open(path).map_err(|_| SkipReason::Inaccessible)?;
    let size = file.metadata().map_or(0, |m| m.len());
    if size > limit {
        return Err(SkipReason::TooLarge);
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SkipReason::Inaccessible)?;
    check_content(&bytes, limit)?;
    Ok(bytes)
}

/// Rejects content that is not hand-written source text.
pub(crate) fn check_content(bytes: &[u8], limit: u64) -> Result<(), SkipReason> {
    if bytes.len() as u64 > limit {
        return Err(SkipReason::TooLarge);
    }
    let head = &bytes[..bytes.len().min(8192)];
    if head.contains(&0) {
        return Err(SkipReason::Binary);
    }
    let newlines = bytes.iter().filter(|b| **b == b'\n').count() + 1;
    let looks_minified = bytes.len() > 8192 && bytes.len() / newlines > 500;
    let marked = head
        .split(|b| *b == b'\n')
        .take(5)
        .any(|line| contains(line, b"@generated") || contains(line, b"DO NOT EDIT"));
    if looks_minified || marked {
        return Err(SkipReason::Generated);
    }
    Ok(())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}
