use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// A normalized, `/`-separated path relative to the repository root.
///
/// It doubles as the stable identifier of a file on every platform. Values
/// never contain `.`/`..` segments, a leading slash, or a drive prefix.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct RepoPath(Arc<str>);

impl RepoPath {
    /// Parses an already relative path, rejecting anything that would leave
    /// the repository.
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.starts_with('/') || raw.contains('\0') {
            return None;
        }
        normalize_join("", raw)
            .filter(|p| !p.is_empty())
            .map(|p| Self(p.into()))
    }

    /// Converts a filesystem path that is already relative to the root.
    /// Returns `None` for non-UTF-8 or escaping paths.
    pub fn from_relative(path: &Path) -> Option<Self> {
        let mut parts = Vec::new();
        for component in path.components() {
            match component {
                Component::Normal(part) => parts.push(part.to_str()?),
                Component::CurDir => {}
                _ => return None,
            }
        }
        (!parts.is_empty()).then(|| Self(parts.join("/").into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn directory(&self) -> &str {
        self.0.rsplit_once('/').map_or("", |(dir, _)| dir)
    }

    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// Joins onto a filesystem root using the platform separator.
    pub fn to_fs(&self, root: &Path) -> PathBuf {
        let mut out = root.to_path_buf();
        out.extend(self.0.split('/'));
        out
    }
}

/// Resolves `relative` against the repository-relative directory `base`.
/// Backslashes are treated as separators. Returns `None` when the result
/// would escape the repository root; an empty string denotes the root.
pub fn normalize_join(base: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The usual form of a canonical Windows path: `C:\work` for `\\?\C:\work`, and
/// `\\server\share` for `\\?\UNC\server\share`. Other paths are unchanged.
///
/// Use it to show a path or to pass it to another program. Access to files and
/// checks for containment need the canonical form.
pub fn without_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(rest) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) else {
        return path.to_path_buf();
    };
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else if rest.as_bytes().get(1) == Some(&b':') {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

impl TryFrom<String> for RepoPath {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value).ok_or_else(|| format!("invalid repository path: {value:?}"))
    }
}

impl From<RepoPath> for String {
    fn from(value: RepoPath) -> Self {
        value.0.to_string()
    }
}

impl Borrow<str> for RepoPath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for RepoPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", &*self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_separators_and_dots() {
        assert_eq!(RepoPath::parse("./src//a.ts").unwrap().as_str(), "src/a.ts");
        assert_eq!(
            RepoPath::parse("src\\b\\a.ts").unwrap().as_str(),
            "src/b/a.ts"
        );
        assert_eq!(normalize_join("src/a", "../b/c"), Some("src/b/c".into()));
        assert_eq!(normalize_join("src", ".."), Some(String::new()));
    }

    #[test]
    fn verbatim_paths_get_their_usual_form() {
        for (path, expected) in [
            (r"\\?\C:\work", r"C:\work"),
            (r"\\?\UNC\server\share\a", r"\\server\share\a"),
            (r"\\?\Volume{1}\a", r"\\?\Volume{1}\a"),
            (r"C:\work", r"C:\work"),
            ("/work", "/work"),
        ] {
            let plain = without_verbatim_prefix(Path::new(path));
            assert_eq!(plain.to_str(), Some(expected));
        }
    }

    #[test]
    fn rejects_escaping_paths() {
        assert_eq!(normalize_join("src", "../../etc"), None);
        assert!(RepoPath::parse("../x").is_none());
        assert!(RepoPath::parse("/etc/passwd").is_none());
        assert!(RepoPath::parse("").is_none());
        assert!(RepoPath::from_relative(Path::new("a/../b")).is_none());
    }
}
