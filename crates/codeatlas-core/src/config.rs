//! `codeatlas.toml` parsing and validation.

use crate::without_verbatim_prefix;
use globset::{Glob, GlobSet, GlobSetBuilder};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const CONFIG_FILE: &str = "codeatlas.toml";

/// Directory names skipped anywhere in the tree unless
/// `use_default_excludes = false`.
pub const DEFAULT_EXCLUDED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "bower_components",
    "target",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    "coverage",
    ".venv",
    "venv",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
    ".tox",
    "site-packages",
];

/// Generated files recognized by name.
pub const DEFAULT_EXCLUDED_FILES: &[&str] = &[
    "*.min.js",
    "*.bundle.js",
    "*.chunk.js",
    "*.generated.*",
    "*_pb2.py",
    "*_pb2_grpc.py",
];

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid configuration in {path}: {message}")]
    Parse { path: String, message: String },
    #[error("invalid glob pattern {pattern:?}: {message}")]
    Glob { pattern: String, message: String },
    #[error("invalid configuration: {0}")]
    Value(String),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub analysis: AnalysisConfig,
    pub architecture: ArchitectureConfig,
    pub diagnostics: DiagnosticsConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AnalysisConfig {
    /// Files larger than this many bytes are skipped and reported.
    pub max_file_size: u64,
    /// Extra glob patterns to skip, relative to the repository root.
    pub exclude: Vec<String>,
    pub use_default_excludes: bool,
    pub respect_gitignore: bool,
    /// Follow symbolic links whose target stays inside the repository.
    pub follow_symlinks: bool,
    /// Restrict analysis to these language identifiers. Empty means all.
    pub languages: Vec<crate::Language>,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            max_file_size: 1024 * 1024,
            exclude: Vec::new(),
            use_default_excludes: true,
            respect_gitignore: true,
            follow_symlinks: false,
            languages: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ArchitectureConfig {
    /// Number of leading directories that form an architecture group.
    pub group_depth: usize,
    /// Named groups that take precedence over directory grouping.
    pub modules: Vec<ModuleRule>,
    pub forbidden_dependencies: Vec<DependencyRule>,
}

impl Default for ArchitectureConfig {
    fn default() -> Self {
        Self {
            group_depth: 2,
            modules: Vec::new(),
            forbidden_dependencies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModuleRule {
    pub name: String,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DependencyRule {
    pub from: String,
    pub to: String,
    /// Shown with each violation.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DiagnosticsConfig {
    /// Diagnostic kinds to suppress, such as `unused_export`.
    pub disabled: Vec<String>,
    pub max_complexity: u32,
    pub max_function_lines: u32,
    pub max_nesting: u32,
    pub max_parameters: u32,
    /// Fan-in plus fan-out above which a file is reported as highly coupled.
    pub max_coupling: usize,
    /// Files treated as externally consumed. Their exports are never reported
    /// as unused and they are never reported as unreachable.
    pub entry_points: Vec<String>,
}

impl Default for DiagnosticsConfig {
    fn default() -> Self {
        Self {
            disabled: Vec::new(),
            max_complexity: 15,
            max_function_lines: 100,
            max_nesting: 5,
            max_parameters: 6,
            max_coupling: 40,
            entry_points: Vec::new(),
        }
    }
}

impl Config {
    /// Loads `codeatlas.toml` from the root, or an explicit file. A missing
    /// default file yields the default configuration.
    pub fn load(root: &Path, explicit: Option<&Path>) -> Result<Self, ConfigError> {
        let path = explicit.map_or_else(|| root.join(CONFIG_FILE), Path::to_path_buf);
        let shown = || without_verbatim_prefix(&path).display().to_string();
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::from_toml(&text, &shown()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && explicit.is_none() => {
                Ok(Self::default())
            }
            Err(source) => Err(ConfigError::Read {
                path: shown(),
                source,
            }),
        }
    }

    pub fn from_toml(text: &str, origin: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|error| ConfigError::Parse {
            path: origin.to_owned(),
            message: error.to_string(),
        })?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        glob_set(&self.analysis.exclude)?;
        glob_set(&self.diagnostics.entry_points)?;
        for module in &self.architecture.modules {
            glob_set(&module.paths)?;
        }
        for rule in &self.architecture.forbidden_dependencies {
            glob_set([&rule.from, &rule.to])?;
        }
        if self.architecture.group_depth == 0 {
            return Err(ConfigError::Value(
                "architecture.group_depth must be at least 1".into(),
            ));
        }
        if self.analysis.max_file_size == 0 {
            return Err(ConfigError::Value(
                "analysis.max_file_size must be greater than 0".into(),
            ));
        }
        Ok(())
    }
}

/// Compiles patterns in which `*` does not cross directory separators.
pub fn glob_set<S: AsRef<str>>(
    patterns: impl IntoIterator<Item = S>,
) -> Result<GlobSet, ConfigError> {
    let mut builder = GlobSetBuilder::new();
    let glob_error = |pattern: &str, error: globset::Error| ConfigError::Glob {
        pattern: pattern.to_owned(),
        message: error.kind().to_string(),
    };
    for pattern in patterns {
        let pattern = pattern.as_ref();
        let glob: Glob = globset::GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .map_err(|e| glob_error(pattern, e))?;
        builder.add(glob);
    }
    builder.build().map_err(|e| glob_error("", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_documented_example() {
        let config = Config::from_toml(
            r#"
            [analysis]
            max_file_size = 2048
            [architecture]
            forbidden_dependencies = [
              { from = "src/domain/**", to = "src/infrastructure/**" },
            ]
            "#,
            "test",
        )
        .unwrap();
        assert_eq!(config.analysis.max_file_size, 2048);
        assert_eq!(config.architecture.forbidden_dependencies.len(), 1);
        assert!(config.analysis.use_default_excludes);
    }

    #[test]
    fn rejects_unknown_keys_and_bad_globs() {
        let error = Config::from_toml("[analysis]\nmax_size = 1", "f").unwrap_err();
        assert!(error.to_string().contains("max_size"), "{error}");
        assert!(matches!(
            Config::from_toml("[analysis]\nexclude = [\"a[\"]", "f"),
            Err(ConfigError::Glob { .. })
        ));
        assert!(Config::from_toml("[architecture]\ngroup_depth = 0", "f").is_err());
    }

    #[test]
    fn single_star_stays_in_directory() {
        let set = glob_set(["src/*.ts"]).unwrap();
        assert!(set.is_match("src/a.ts"));
        assert!(!set.is_match("src/x/a.ts"));
    }
}
