use crate::Analysis;
use codeatlas_core::normalize_join;
use codeatlas_graph::{NodeId, NodeKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub id: NodeId,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SelectError {
    #[error("no analyzed file matches {0:?}")]
    NoFile(String),
    #[error("no symbol matches {name:?}{hint}")]
    NoSymbol { name: String, hint: String },
    #[error("{name:?} is ambiguous; use one of these identifiers:\n  {}", candidates.join("\n  "))]
    Ambiguous {
        name: String,
        candidates: Vec<String>,
    },
}

impl Analysis {
    /// Finds a file by repository-relative path.
    pub fn select_file(&self, path: &str) -> Result<Selection, SelectError> {
        normalize_join("", path)
            .and_then(|p| self.files().node(&p).map(|n| n.id.clone()))
            .map(|id| Selection { id })
            .ok_or_else(|| SelectError::NoFile(path.to_owned()))
    }

    /// Finds a symbol by full identifier, qualified name, or plain name.
    /// `in_file` narrows the search. More than one match is an error rather
    /// than a guess.
    pub fn select_symbol(
        &self,
        name: &str,
        in_file: Option<&str>,
    ) -> Result<Selection, SelectError> {
        let graph = self.symbols();
        if let Some(node) = graph.node(name).filter(|n| n.kind != NodeKind::File) {
            return Ok(Selection {
                id: node.id.clone(),
            });
        }
        let file = in_file.and_then(|p| normalize_join("", p));
        let name = name.trim_end_matches("()");
        let candidates = || {
            graph.nodes().iter().filter(|n| {
                matches!(n.kind, NodeKind::Symbol(_))
                    && file
                        .as_deref()
                        .is_none_or(|f| n.location.as_ref().is_some_and(|l| l.file.as_str() == f))
            })
        };
        let mut matches: Vec<_> = candidates().filter(|n| n.label == name).collect();
        if matches.is_empty() {
            matches = candidates()
                .filter(|n| {
                    n.label
                        .strip_suffix(name)
                        .is_some_and(|rest| rest.ends_with(['.', ':']))
                })
                .collect();
        }
        match matches.as_slice() {
            [one] => Ok(Selection { id: one.id.clone() }),
            [] => {
                let lower = name.to_lowercase();
                let similar: Vec<&str> = candidates()
                    .filter(|n| n.label.to_lowercase().contains(&lower))
                    .take(5)
                    .map(|n| n.label.as_str())
                    .collect();
                Err(SelectError::NoSymbol {
                    name: name.to_owned(),
                    hint: if similar.is_empty() {
                        String::new()
                    } else {
                        format!("; similar names: {}", similar.join(", "))
                    },
                })
            }
            many => Err(SelectError::Ambiguous {
                name: name.to_owned(),
                candidates: many.iter().map(|n| n.id.to_string()).collect(),
            }),
        }
    }

    /// Accepts anything a user might type: a path, an identifier, or a name.
    pub fn select(&self, target: &str) -> Result<Selection, SelectError> {
        if !target.contains('#')
            && let Ok(file) = self.select_file(target)
        {
            return Ok(file);
        }
        let looks_like_path =
            !target.contains('#') && codeatlas_core::Language::from_path(target).is_some();
        match self.select_symbol(target, None) {
            Err(SelectError::NoSymbol { .. }) if looks_like_path => {
                Err(SelectError::NoFile(target.to_owned()))
            }
            other => other,
        }
    }
}
