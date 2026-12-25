//! Reads the parts of `tsconfig.json`, `package.json`, and `Cargo.toml` that
//! affect module resolution. Nothing in these files is ever executed.

use codeatlas_core::{RepoPath, normalize_join};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

type Manifests = BTreeMap<RepoPath, Arc<str>>;

/// Path mappings that apply to one directory and its descendants.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PathAliases {
    /// Directory that non-relative imports are resolved against, if set.
    pub base_url: Option<String>,
    /// Pattern to repository-relative target patterns.
    pub paths: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Package {
    pub directory: String,
    /// Entry points in order of preference.
    pub entries: Vec<String>,
    /// `exports` subpaths such as `./button`.
    pub subpaths: HashMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ProjectLayout {
    /// Keyed by the directory holding the configuration.
    pub aliases: BTreeMap<String, PathAliases>,
    pub packages: HashMap<String, Package>,
    /// Packages that some manifest declares as a dependency.
    pub dependencies: HashSet<String>,
    /// Crate name as written in code to the path of its root module.
    pub crates: HashMap<String, String>,
}

impl ProjectLayout {
    pub fn read(manifests: &Manifests) -> Self {
        let mut layout = Self::default();
        for (path, text) in manifests {
            match path.file_name() {
                "tsconfig.json" | "jsconfig.json" => {
                    let aliases = read_aliases(manifests, path.as_str(), 0);
                    // `tsconfig.json` sorts after `jsconfig.json` and wins.
                    layout.aliases.insert(path.directory().to_owned(), aliases);
                }
                "package.json" => {
                    layout.dependencies.extend(declared_dependencies(text));
                    if let Some((name, package)) = read_package(path, text) {
                        layout.packages.entry(name).or_insert(package);
                    }
                }
                "Cargo.toml" => {
                    if let Some((name, root)) = read_crate(path, text) {
                        layout.crates.entry(name).or_insert(root);
                    }
                }
                _ => {}
            }
        }
        layout
    }
}

fn parse_json(text: &str) -> Option<Value> {
    // TypeScript configuration allows comments and trailing commas.
    serde_json::from_str(text)
        .ok()
        .or_else(|| json5::from_str(text).ok())
}

fn read_aliases(manifests: &Manifests, path: &str, depth: usize) -> PathAliases {
    let mut result = PathAliases::default();
    let Some(json) = manifests.get(path).and_then(|t| parse_json(t)) else {
        return result;
    };
    if depth > 8 {
        return result;
    }
    let directory = path.rsplit_once('/').map_or("", |(d, _)| d);

    let parents: Vec<&str> = match &json["extends"] {
        Value::String(one) => vec![one],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    for parent in parents.into_iter().filter(|p| p.starts_with('.')) {
        if let Some(target) = locate_config(manifests, directory, parent) {
            let inherited = read_aliases(manifests, &target, depth + 1);
            result.base_url = inherited.base_url.or(result.base_url);
            if !inherited.paths.is_empty() {
                result.paths = inherited.paths;
            }
        }
    }

    let options = &json["compilerOptions"];
    if let Some(base) = options["baseUrl"].as_str() {
        result.base_url = normalize_join(directory, base);
    }
    if let Some(paths) = options["paths"].as_object() {
        let base = result.base_url.as_deref().unwrap_or(directory);
        result.paths = paths
            .iter()
            .map(|(pattern, targets)| {
                let targets = targets
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| normalize_join(base, t.as_str()?))
                    .collect();
                (pattern.clone(), targets)
            })
            .collect();
    }

    // Solution-style configurations keep the real options in referenced files.
    if result == PathAliases::default() {
        for reference in json["references"].as_array().into_iter().flatten() {
            let target = reference["path"]
                .as_str()
                .and_then(|p| locate_config(manifests, directory, p));
            if let Some(target) =
                target.filter(|t| t.rsplit_once('/').map_or("", |(d, _)| d) == directory)
            {
                let referenced = read_aliases(manifests, &target, depth + 1);
                if referenced != PathAliases::default() {
                    return referenced;
                }
            }
        }
    }
    result
}

fn locate_config(manifests: &Manifests, directory: &str, reference: &str) -> Option<String> {
    let path = normalize_join(directory, reference)?;
    [
        path.clone(),
        format!("{path}.json"),
        format!("{path}/tsconfig.json"),
    ]
    .into_iter()
    .find(|p| manifests.contains_key(p.as_str()))
}

fn declared_dependencies(text: &str) -> Vec<String> {
    let Some(json) = parse_json(text) else {
        return Vec::new();
    };
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .filter_map(|field| json[*field].as_object())
    .flat_map(|packages| packages.keys().cloned())
    .collect()
}

fn read_package(path: &RepoPath, text: &str) -> Option<(String, Package)> {
    let json = parse_json(text)?;
    let name = json["name"].as_str()?.to_owned();
    let directory = path.directory().to_owned();
    let mut entries: Vec<String> = Vec::new();
    let mut subpaths = HashMap::new();
    let mut add = |value: Option<&str>| {
        if let Some(entry) = value.and_then(|v| normalize_join(&directory, v)) {
            entries.push(entry);
        }
    };
    add(json["source"].as_str());
    match &json["exports"] {
        Value::Object(map) if map.keys().any(|k| k.starts_with('.')) => {
            for (key, value) in map {
                let target = export_target(value);
                if key == "." {
                    add(target);
                } else if let Some(target) = target.and_then(|t| normalize_join(&directory, t)) {
                    subpaths.insert(key.clone(), target);
                }
            }
        }
        value => add(export_target(value)),
    }
    for field in ["types", "module", "main"] {
        add(json[field].as_str());
    }
    let package = Package {
        directory,
        entries,
        subpaths,
    };
    Some((name, package))
}

/// Picks a path from a conditional export.
fn export_target(value: &Value) -> Option<&str> {
    match value {
        Value::String(path) => Some(path),
        Value::Object(conditions) => ["source", "types", "import", "default", "require"]
            .iter()
            .find_map(|c| conditions.get(*c).and_then(export_target)),
        _ => None,
    }
}

fn read_crate(path: &RepoPath, text: &str) -> Option<(String, String)> {
    let manifest: toml::Table = text.parse().ok()?;
    let package = manifest.get("package")?.get("name")?.as_str()?;
    let library = manifest.get("lib");
    let field = |name: &str| library.and_then(|l| l.get(name)).and_then(|v| v.as_str());
    let name = field("name").unwrap_or(package).replace('-', "_");
    let root = normalize_join(path.directory(), field("path").unwrap_or("src/lib.rs"))?;
    Some((name, root))
}
