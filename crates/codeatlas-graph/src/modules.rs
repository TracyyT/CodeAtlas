//! Maps import specifiers to files, following each language's lookup rules.

use crate::manifest::{Package, ProjectLayout};
use codeatlas_core::{RepoPath, normalize_join};
use codeatlas_index::{Index, PathFilter};
use std::collections::{BTreeSet, HashSet};

const ECMASCRIPT_EXTENSIONS: &[&str] = &[
    ".ts", ".tsx", ".d.ts", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs",
];

/// Extensions bundlers accept as imports but that hold no analyzable code.
const ASSET_EXTENSIONS: &[&str] = &[
    "css", "scss", "sass", "less", "styl", "svg", "png", "jpg", "jpeg", "gif", "webp", "avif",
    "ico", "json", "json5", "yaml", "yml", "txt", "md", "mdx", "html", "wasm", "woff", "woff2",
    "ttf", "sh", "ps1", "graphql", "gql", "glsl", "vue", "svelte", "astro", "node",
];

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ModuleTarget {
    File {
        path: RepoPath,
        /// Set when the mapping rests on an assumption.
        assumption: Option<String>,
    },
    /// A Python directory without `__init__.py`.
    Directory(String),
    External(String),
    /// Exists for bundlers or after a build, but is not source code.
    NotAnalyzed,
    Missing,
}

pub(crate) struct ModuleResolver {
    files: HashSet<RepoPath>,
    directories: HashSet<String>,
    /// Source files that exist but were left out, such as generated code.
    skipped: HashSet<String>,
    filter: PathFilter,
    layout: ProjectLayout,
}

impl ModuleResolver {
    pub fn new(index: &Index) -> Self {
        let mut directories = HashSet::new();
        for path in index.files.keys() {
            let mut directory = path.directory();
            while !directory.is_empty() && directories.insert(directory.to_owned()) {
                directory = directory.rsplit_once('/').map_or("", |(d, _)| d);
            }
        }
        Self {
            files: index.files.keys().cloned().collect(),
            directories,
            skipped: index.skipped.iter().map(|s| s.path.clone()).collect(),
            filter: index.filter.clone(),
            layout: ProjectLayout::read(&index.manifests),
        }
    }

    pub fn rules_changed(&self, index: &Index) -> bool {
        self.filter != index.filter
            || self.skipped.len() != index.skipped.len()
            || index
                .skipped
                .iter()
                .any(|s| !self.skipped.contains(&s.path))
    }

    fn file(&self, path: &str) -> Option<RepoPath> {
        self.files.get(path).cloned()
    }

    // --- TypeScript and JavaScript ---

    pub fn ecmascript(&self, from: &RepoPath, specifier: &str) -> ModuleTarget {
        // Bundler suffixes such as `./worker?url` select a loader, not a file.
        let specifier = specifier.split(['?']).next().unwrap_or(specifier);
        if specifier.is_empty() {
            return ModuleTarget::Missing;
        }
        if specifier.starts_with('.') {
            let Some(path) = normalize_join(from.directory(), specifier) else {
                return ModuleTarget::Missing;
            };
            return match self.probe_ecmascript(&path) {
                Some(path) => resolved(path),
                None if is_asset(specifier) || self.is_left_out(&path) => ModuleTarget::NotAnalyzed,
                None => self
                    .package_directory(&path)
                    .unwrap_or(ModuleTarget::Missing),
            };
        }
        if let Some(target) = self.aliased(from, specifier) {
            return target;
        }
        if let Some(target) = self.workspace_package(specifier) {
            return target;
        }
        if specifier.starts_with('/') || specifier.starts_with('#') {
            return ModuleTarget::Missing;
        }
        ModuleTarget::External(package_name(specifier).to_owned())
    }

    pub fn declarations_of(&self, module: &RepoPath) -> Option<RepoPath> {
        self.file(&format!("{}.d.ts", module.as_str().strip_suffix(".js")?))
    }

    fn probe_ecmascript(&self, path: &str) -> Option<RepoPath> {
        Self::probe(path, |p| self.file(p))
    }

    /// Whether configuration or content rules keep `path` out of the analysis.
    fn is_left_out(&self, path: &str) -> bool {
        let left_out = |p: &str| self.skipped.contains(p) || self.filter.excludes(p);
        Self::probe(path, |p| left_out(p).then_some(())).is_some()
    }

    /// Tries the file names that `path` may stand for.
    fn probe<T>(path: &str, find: impl Fn(&str) -> Option<T>) -> Option<T> {
        if let Some(file) = find(path) {
            return Some(file);
        }
        // TypeScript sources import siblings by their emitted `.js` name.
        for (emitted, sources) in [
            (".js", &[".ts", ".tsx", ".d.ts"][..]),
            (".jsx", &[".tsx"]),
            (".mjs", &[".mts"]),
            (".cjs", &[".cts"]),
        ] {
            if let Some(stem) = path.strip_suffix(emitted) {
                let found = sources.iter().find_map(|s| find(&format!("{stem}{s}")));
                if found.is_some() {
                    return found;
                }
            }
        }
        let index = if path.is_empty() {
            "index".to_owned()
        } else {
            format!("{path}/index")
        };
        [path, &index].into_iter().find_map(|base| {
            ECMASCRIPT_EXTENSIONS
                .iter()
                .find_map(|extension| find(&format!("{base}{extension}")))
        })
    }

    fn aliased(&self, from: &RepoPath, specifier: &str) -> Option<ModuleTarget> {
        let aliases = ancestors(from.directory()).find_map(|d| self.layout.aliases.get(d))?;
        // The longest literal prefix wins, as in the TypeScript compiler.
        let mut matches: Vec<_> = aliases
            .paths
            .iter()
            .filter_map(|(pattern, targets)| {
                let (prefix, captured) = match pattern.split_once('*') {
                    Some((prefix, suffix)) => {
                        let rest = specifier.strip_prefix(prefix)?;
                        (prefix, rest.strip_suffix(suffix)?)
                    }
                    None if pattern == specifier => (pattern.as_str(), ""),
                    None => return None,
                };
                Some((prefix.len(), captured, targets))
            })
            .collect();
        matches.sort_by_key(|(length, ..)| std::cmp::Reverse(*length));
        for (_, captured, targets) in &matches {
            for target in *targets {
                let path = target.replacen('*', captured, 1);
                if let Some(path) = self.probe_ecmascript(&path) {
                    return Some(resolved(path));
                }
            }
        }
        if let Some(base) = &aliases.base_url
            && let Some(path) = normalize_join(base, specifier)
            && let Some(path) = self.probe_ecmascript(&path)
        {
            return Some(resolved(path));
        }
        // Packages of a repository declare each other as dependencies, too.
        if let Some(target) = self.workspace_package(specifier) {
            return Some(target);
        }
        // A pattern such as `@scope/*` can overlap with published packages.
        if self.layout.dependencies.contains(package_name(specifier)) {
            return Some(ModuleTarget::External(package_name(specifier).to_owned()));
        }
        if is_asset(specifier) && !matches.is_empty() {
            return Some(ModuleTarget::NotAnalyzed);
        }
        // A catch-all pattern says nothing about whether a package exists.
        matches
            .iter()
            .any(|(prefix, ..)| *prefix > 0)
            .then_some(ModuleTarget::Missing)
    }

    pub fn package_entry_points(&self) -> BTreeSet<RepoPath> {
        self.layout
            .packages
            .values()
            .flat_map(|p| p.entries.iter().chain(p.subpaths.values()))
            .filter_map(|p| self.probe_ecmascript(p))
            .collect()
    }

    fn workspace_package(&self, specifier: &str) -> Option<ModuleTarget> {
        let name = package_name(specifier);
        let package = self.layout.packages.get(name)?;
        let subpath = specifier[name.len()..].trim_start_matches('/');
        self.package_file(name, package, subpath)
    }

    /// A relative import of a directory that holds a `package.json`.
    fn package_directory(&self, path: &str) -> Option<ModuleTarget> {
        let (name, package) = self
            .layout
            .packages
            .iter()
            .filter(|(_, package)| package.directory == path)
            .min_by_key(|(name, _)| name.as_str())?;
        self.package_file(name, package, "")
    }

    fn package_file(&self, name: &str, package: &Package, subpath: &str) -> Option<ModuleTarget> {
        let join = |p: &str| normalize_join(&package.directory, p);
        let candidates: Vec<String> = if subpath.is_empty() {
            // Built entry points are usually ignored, so fall back to sources.
            package
                .entries
                .iter()
                .cloned()
                .chain(
                    ["src/index", "index", "src/main", "lib/index"]
                        .iter()
                        .filter_map(|p| join(p)),
                )
                .collect()
        } else {
            package
                .subpaths
                .get(&format!("./{subpath}"))
                .cloned()
                .into_iter()
                .chain(join(subpath))
                .chain(join(&format!("src/{subpath}")))
                .collect()
        };
        candidates
            .iter()
            .find_map(|c| self.probe_ecmascript(c))
            .map(|path| ModuleTarget::File {
                assumption: Some(format!("`{name}` is a package in this repository")),
                path,
            })
    }

    // --- Python ---

    pub fn python(&self, from: &RepoPath, specifier: &str) -> ModuleTarget {
        let dots = specifier.len() - specifier.trim_start_matches('.').len();
        let segments: Vec<&str> = specifier[dots..]
            .split('.')
            .filter(|s| !s.is_empty())
            .collect();
        let relative = segments.join("/");
        if dots > 0 {
            let up = "../".repeat(dots - 1);
            let Some(path) = normalize_join(from.directory(), &format!("{up}{relative}")) else {
                return ModuleTarget::Missing;
            };
            return self
                .probe_python(&path, None)
                .unwrap_or(ModuleTarget::Missing);
        }
        // The directory holding the importing file's outermost package.
        let mut top = from.directory();
        while !top.is_empty() && self.files.contains(format!("{top}/__init__.py").as_str()) {
            top = top.rsplit_once('/').map_or("", |(d, _)| d);
        }
        let mut known_locally = false;
        for base in ["", top, "src", "lib", "python"] {
            let assumption = (!base.is_empty())
                .then(|| format!("assumes `{base}` is on the Python import path"));
            let Some(path) = normalize_join(base, &relative) else {
                continue;
            };
            if let Some(found) = self.probe_python(&path, assumption) {
                return found;
            }
            if let Some(first) = segments.first().and_then(|s| normalize_join(base, s)) {
                known_locally |= self.probe_python(&first, None).is_some();
            }
        }
        if known_locally && segments.len() > 1 {
            ModuleTarget::Missing
        } else {
            ModuleTarget::External(segments.first().copied().unwrap_or_default().to_owned())
        }
    }

    pub fn probe_python(&self, path: &str, assumption: Option<String>) -> Option<ModuleTarget> {
        let prefix = if path.is_empty() {
            String::new()
        } else {
            format!("{path}/")
        };
        let found = [
            format!("{prefix}__init__.py"),
            format!("{path}.py"),
            format!("{path}.pyi"),
            format!("{prefix}__init__.pyi"),
        ]
        .iter()
        .find_map(|p| self.file(p));
        match found {
            Some(path) => Some(ModuleTarget::File { path, assumption }),
            None if self.directories.contains(path) => {
                Some(ModuleTarget::Directory(path.to_owned()))
            }
            None => None,
        }
    }

    // --- Rust ---

    pub fn rust_crate(&self, name: &str) -> Option<RepoPath> {
        self.file(self.layout.crates.get(name)?)
    }

    /// File of the module `name` declared by `parent`.
    pub fn rust_child(&self, parent: &RepoPath, name: &str) -> Option<RepoPath> {
        let directory = parent.directory();
        let owns_directory = self.is_rust_root(parent) || parent.file_name() == "mod.rs";
        let base = if owns_directory {
            directory.to_owned()
        } else {
            parent.as_str().trim_end_matches(".rs").to_owned()
        };
        [format!("{name}.rs"), format!("{name}/mod.rs")]
            .iter()
            .find_map(|p| self.file(&normalize_join(&base, p)?))
    }

    pub fn rust_parent(&self, file: &RepoPath) -> Option<RepoPath> {
        if matches!(file.file_name(), "lib.rs" | "main.rs") {
            return None;
        }
        let directory = if file.file_name() == "mod.rs" {
            file.directory().rsplit_once('/').map_or("", |(d, _)| d)
        } else {
            file.directory()
        };
        ["mod.rs", "lib.rs", "main.rs"]
            .iter()
            .filter_map(|name| normalize_join(directory, name))
            .chain((!directory.is_empty()).then(|| format!("{directory}.rs")))
            .filter_map(|p| self.file(&p))
            .find(|p| p != file)
    }

    /// A file that no other module declares, such as `main.rs` or an
    /// integration test.
    fn is_rust_root(&self, file: &RepoPath) -> bool {
        self.rust_parent(file).is_none()
    }

    /// Roots of the crate containing `file`. A package with both a library and
    /// a binary has two.
    pub fn rust_crate_roots(&self, file: &RepoPath) -> Vec<RepoPath> {
        let mut root = file.clone();
        for _ in 0..64 {
            match self.rust_parent(&root) {
                Some(parent) => root = parent,
                None => break,
            }
        }
        let mut roots = vec![root.clone()];
        if root.file_name() == "lib.rs" && &root != file {
            let main = normalize_join(root.directory(), "main.rs");
            roots.extend(main.and_then(|p| self.file(&p)));
        }
        roots
    }
}

fn resolved(path: RepoPath) -> ModuleTarget {
    ModuleTarget::File {
        path,
        assumption: None,
    }
}

fn is_asset(specifier: &str) -> bool {
    specifier
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(_, extension)| ASSET_EXTENSIONS.contains(&extension))
}

fn package_name(specifier: &str) -> &str {
    let slashes = if specifier.starts_with('@') { 2 } else { 1 };
    specifier
        .match_indices('/')
        .nth(slashes - 1)
        .map_or(specifier, |(i, _)| &specifier[..i])
}

/// `a/b/c`, `a/b`, `a`, and the root.
fn ancestors(directory: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(directory), |d| {
        (!d.is_empty()).then(|| d.rsplit_once('/').map_or("", |(parent, _)| parent))
    })
}
