//! Compares two analyzed states of a repository.

use crate::impact::{Affected, ImpactGroup, ImpactOptions, group, with_members};
use crate::{Analysis, Diagnostic, DiagnosticKind};
use codeatlas_core::{FileFacts, RepoPath, SymbolKind};
use codeatlas_graph::{Cycle, EdgeKind, Location, NodeId, file_id, symbol_id};
use codeatlas_index::FileEntry;
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Added,
    Deleted,
    Modified,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FileChange {
    pub path: RepoPath,
    pub status: FileStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_path: Option<RepoPath>,
    /// Code outside of any symbol changed, including import statements.
    pub module_code_changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SymbolChange {
    pub id: NodeId,
    pub name: String,
    pub kind: SymbolKind,
    pub change: Change,
    pub signature_changed: bool,
    pub exported: bool,
    /// In the newer state, or the older one for removed symbols.
    pub location: Location,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DependencyChange {
    pub source: NodeId,
    pub target: NodeId,
    pub kind: EdgeKind,
    pub change: Change,
    pub location: Location,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CycleChange {
    pub introduced: Vec<Cycle>,
    pub resolved: Vec<Cycle>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DiffImpact {
    /// Dependents of added and modified code in the newer state, and of
    /// removed code in the older one. Changed components are not repeated.
    pub affected: Vec<Affected>,
    pub groups: Vec<ImpactGroup>,
    pub direct_count: usize,
    pub indirect_count: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DiffReport {
    pub base: String,
    pub head: String,
    pub files: Vec<FileChange>,
    pub symbols: Vec<SymbolChange>,
    /// Changed relationships between files.
    pub dependencies: Vec<DependencyChange>,
    pub cycles: CycleChange,
    /// Architecture rule violations that the older state did not have.
    pub new_violations: Vec<Diagnostic>,
    pub impact: DiffImpact,
}

impl DiffReport {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.dependencies.is_empty()
    }

    pub fn compute(
        base: &Analysis,
        head: &Analysis,
        base_label: &str,
        head_label: &str,
        options: &ImpactOptions,
    ) -> Self {
        let files = file_changes(base, head);
        let renames: HashMap<&str, &RepoPath> = files
            .iter()
            .filter_map(|f| Some((f.previous_path.as_ref()?.as_str(), &f.path)))
            .collect();
        let symbols = symbol_changes(base, head, &files);
        Self {
            base: base_label.to_owned(),
            head: head_label.to_owned(),
            dependencies: dependency_changes(base, head, &renames),
            cycles: cycle_changes(base, head, &renames),
            new_violations: new_violations(base, head, &renames),
            impact: impact(base, head, &files, &symbols, &renames, options),
            files,
            symbols,
        }
    }
}

/// Rewrites an identifier from the older state to the path it has now.
fn translate(id: &str, renames: &HashMap<&str, &RepoPath>) -> NodeId {
    let (path, rest) = id.find('#').map_or((id, ""), |i| id.split_at(i));
    match renames.get(path) {
        Some(new) => format!("{new}{rest}").into(),
        None => id.into(),
    }
}

fn file_changes(base: &Analysis, head: &Analysis) -> Vec<FileChange> {
    let (old, new) = (&base.index.files, &head.index.files);
    let mut added: BTreeSet<&RepoPath> = new.keys().filter(|p| !old.contains_key(*p)).collect();
    let mut changes = Vec::new();
    for (path, entry) in old {
        let (status, previous_path, current) = match new.get(path) {
            Some(current) if current.hash == entry.hash => continue,
            Some(current) => (FileStatus::Modified, None, Some((path, current))),
            None => match find_rename(entry, &added, new) {
                Some(target) => {
                    added.remove(target);
                    let current = Some((target, &new[target]));
                    (FileStatus::Renamed, Some(path.clone()), current)
                }
                None => (FileStatus::Deleted, None, None),
            },
        };
        changes.push(FileChange {
            path: current.map_or(path, |(p, _)| p).clone(),
            status,
            previous_path,
            module_code_changed: current
                .is_some_and(|(_, c)| c.facts.module_fingerprint != entry.facts.module_fingerprint),
        });
    }
    changes.extend(added.into_iter().map(|path| FileChange {
        path: path.clone(),
        status: FileStatus::Added,
        previous_path: None,
        module_code_changed: true,
    }));
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

/// Matches identical content first, then files that kept most of their
/// symbols.
fn find_rename<'a>(
    old: &FileEntry,
    added: &BTreeSet<&'a RepoPath>,
    new: &BTreeMap<RepoPath, FileEntry>,
) -> Option<&'a RepoPath> {
    if old.bytes == 0 {
        return None;
    }
    if let Some(path) = added.iter().find(|p| new[**p].hash == old.hash) {
        return Some(path);
    }
    let prints = |facts: &FileFacts| -> HashSet<(String, String)> {
        facts
            .symbols
            .iter()
            .map(|s| (s.local_id.clone(), s.fingerprint.clone()))
            .collect()
    };
    let before = prints(&old.facts);
    if before.len() < 2 {
        return None;
    }
    added
        .iter()
        .filter(|p| new[**p].language == old.language)
        .map(|p| {
            let after = prints(&new[*p].facts);
            let shared = before.intersection(&after).count();
            (shared as f64 / before.len().max(after.len()) as f64, *p)
        })
        .filter(|(similarity, _)| *similarity >= 0.6)
        .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(a.1)))
        .map(|(_, path)| path)
}

fn symbol_changes(base: &Analysis, head: &Analysis, files: &[FileChange]) -> Vec<SymbolChange> {
    let mut changes = Vec::new();
    for file in files {
        let old_path = file.previous_path.as_ref().unwrap_or(&file.path);
        let old = base.index.files.get(old_path).map(|e| &e.facts.symbols);
        let new = head.index.files.get(&file.path).map(|e| &e.facts.symbols);
        let old: BTreeMap<_, _> = old
            .into_iter()
            .flatten()
            .map(|s| (s.local_id.as_str(), s))
            .collect();
        let new: BTreeMap<_, _> = new
            .into_iter()
            .flatten()
            .map(|s| (s.local_id.as_str(), s))
            .collect();
        let ids: BTreeSet<&str> = old.keys().chain(new.keys()).copied().collect();
        for id in ids {
            let (before, after) = (old.get(id), new.get(id));
            let (symbol, path, change) = match (before, after) {
                (None, Some(s)) => (*s, &file.path, Change::Added),
                (Some(s), None) => (*s, old_path, Change::Removed),
                (Some(b), Some(a))
                    if b.fingerprint != a.fingerprint
                        || b.exported != a.exported
                        || b.kind != a.kind =>
                {
                    (*a, &file.path, Change::Modified)
                }
                _ => continue,
            };
            changes.push(SymbolChange {
                id: symbol_id(path, id),
                name: symbol.qualified_name.clone(),
                kind: symbol.kind,
                change,
                signature_changed: matches!((before, after), (Some(b), Some(a))
                    if b.signature != a.signature),
                exported: symbol.exported,
                location: Location {
                    file: path.clone(),
                    range: symbol.range,
                },
            });
        }
    }
    changes
}

fn dependency_changes(
    base: &Analysis,
    head: &Analysis,
    renames: &HashMap<&str, &RepoPath>,
) -> Vec<DependencyChange> {
    type Key = (NodeId, NodeId, EdgeKind);
    let mut old: BTreeMap<Key, &Location> = BTreeMap::new();
    for edge in base.files().edges() {
        let source = translate(&edge.source, renames);
        let target = translate(&edge.target, renames);
        old.insert((source, target, edge.kind), &edge.location);
    }
    let new: BTreeMap<Key, &Location> = head
        .files()
        .edges()
        .iter()
        .map(|e| ((e.source.clone(), e.target.clone(), e.kind), &e.location))
        .collect();
    let describe = |(key, location): (&Key, &&Location), change| DependencyChange {
        source: key.0.clone(),
        target: key.1.clone(),
        kind: key.2,
        change,
        location: (*location).clone(),
    };
    let added = new
        .iter()
        .filter(|(k, _)| !old.contains_key(*k))
        .map(|e| describe(e, Change::Added));
    let removed = old
        .iter()
        .filter(|(k, _)| !new.contains_key(*k))
        .map(|e| describe(e, Change::Removed));
    let mut changes: Vec<_> = added.chain(removed).collect();
    changes.sort_by(|a, b| {
        (&a.source, &a.target, a.kind, a.change).cmp(&(&b.source, &b.target, b.kind, b.change))
    });
    changes
}

/// A cycle is new when some of its members were not already in one cycle
/// together, so a growing cycle is reported and a shrinking one is not.
fn cycle_changes(
    base: &Analysis,
    head: &Analysis,
    renames: &HashMap<&str, &RepoPath>,
) -> CycleChange {
    let (old, new) = (base.cycles(), head.cycles());
    let sets = |cycles: &[Cycle], renames: &HashMap<&str, &RepoPath>| -> Vec<HashSet<NodeId>> {
        cycles
            .iter()
            .map(|c| c.members.iter().map(|m| translate(m, renames)).collect())
            .collect()
    };
    let old_sets = sets(&old, renames);
    let new_sets = sets(&new, &HashMap::new());
    let unmatched = |cycles: Vec<Cycle>, own: &[HashSet<NodeId>], other: &[HashSet<NodeId>]| {
        cycles
            .into_iter()
            .zip(own)
            .filter(|(_, set)| !other.iter().any(|o| set.is_subset(o)))
            .map(|(cycle, _)| cycle)
            .collect()
    };
    CycleChange {
        introduced: unmatched(new, &new_sets, &old_sets),
        resolved: unmatched(old, &old_sets, &new_sets),
    }
}

fn new_violations(
    base: &Analysis,
    head: &Analysis,
    renames: &HashMap<&str, &RepoPath>,
) -> Vec<Diagnostic> {
    if head
        .config
        .diagnostics
        .disabled
        .iter()
        .any(|d| d == DiagnosticKind::ForbiddenDependency.id())
    {
        return Vec::new();
    }
    let (mut old, mut new) = (Vec::new(), Vec::new());
    base.check_rules(&mut old);
    head.check_rules(&mut new);
    let known: HashSet<Vec<NodeId>> = old
        .into_iter()
        .map(|d| d.nodes.iter().map(|n| translate(n, renames)).collect())
        .collect();
    new.retain(|d| !known.contains(&d.nodes));
    new
}

fn impact(
    base: &Analysis,
    head: &Analysis,
    files: &[FileChange],
    symbols: &[SymbolChange],
    renames: &HashMap<&str, &RepoPath>,
    options: &ImpactOptions,
) -> DiffImpact {
    let mut current: Vec<NodeId> = Vec::new();
    let mut removed: Vec<NodeId> = Vec::new();
    for change in symbols {
        if change.change == Change::Removed {
            removed.push(change.id.clone());
        } else {
            current.push(change.id.clone());
        }
    }
    // Only the module's own code is a seed here, not every symbol in it.
    let mut current_files: Vec<NodeId> = Vec::new();
    for file in files {
        if file.status == FileStatus::Deleted {
            removed.push(file_id(&file.path));
        } else if file.module_code_changed {
            current_files.push(file_id(&file.path));
        }
    }
    let changed: HashSet<NodeId> = current
        .iter()
        .chain(&current_files)
        .cloned()
        .chain(removed.iter().map(|id| translate(id, renames)))
        .collect();

    let mut merged: BTreeMap<NodeId, Affected> = BTreeMap::new();
    let mut merge = |mut item: Affected| {
        item.id = translate(&item.id, renames);
        if changed.contains(&item.id) {
            return;
        }
        match merged.get(&item.id) {
            Some(existing) if existing.distance <= item.distance => {}
            _ => {
                merged.insert(item.id.clone(), item);
            }
        }
    };
    let graph = head.symbols();
    // Members of a modified class carry their own fingerprints, so an
    // unchanged method is not treated as changed.
    let seeds: Vec<usize> = current
        .iter()
        .chain(&current_files)
        .filter_map(|id| graph.position(id))
        .collect();
    head.collect_affected(graph, &seeds, options)
        .into_iter()
        .for_each(&mut merge);
    let graph = base.symbols();
    let seeds = with_members(graph, &removed);
    base.collect_affected(graph, &seeds, options)
        .into_iter()
        .for_each(&mut merge);

    let mut affected: Vec<Affected> = merged.into_values().collect();
    affected.sort_by(|a, b| (a.distance, &a.id).cmp(&(b.distance, &b.id)));
    DiffImpact {
        groups: group(&affected),
        direct_count: affected.iter().filter(|a| a.direct).count(),
        indirect_count: affected.iter().filter(|a| !a.direct).count(),
        affected,
    }
}
