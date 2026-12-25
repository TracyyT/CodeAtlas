//! Connects per-file facts into relationships between files and symbols.
//!
//! Linking one file is a pure function of the files it consults. Those are
//! recorded, so after an edit only the files that looked at the changed one
//! are linked again.

mod resolve;

use crate::graph::{Edge, EdgeKind, Location, NodeId, file_id, symbol_id};
use crate::modules::{ModuleResolver, ModuleTarget};
use crate::tables::Tables;
use codeatlas_core::{
    Binding, FileFacts, ImportFact, ImportKind, Language, ReferenceKind, RepoPath, Resolution,
    Root, SourceRange,
};
use codeatlas_index::{Delta, Index};
use rayon::prelude::*;
use resolve::{Entity, Failure, Found, Outcome, Seen};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnresolvedKind {
    Import,
    #[serde(untagged)]
    Reference(ReferenceKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnresolvedReason {
    /// Provided by a package outside the repository.
    External,
    /// A stylesheet, image, build output, or other file outside the analysis.
    NotAnalyzed,
    /// The specifier should name a file in the repository, but none matches.
    MissingModule,
    /// The module was found but does not declare the name.
    MissingName,
    /// The specifier is computed at runtime.
    DynamicSpecifier,
    /// Not declared in the file, such as a language builtin.
    UnknownName,
    /// The type of the receiver is unknown.
    UnknownReceiver,
    /// The receiver was identified but the member was not found on it.
    UnknownMember,
}

impl UnresolvedReason {
    /// Whether this points at a likely mistake rather than a limit of static
    /// analysis.
    pub fn is_problem(self) -> bool {
        matches!(
            self,
            UnresolvedReason::MissingModule | UnresolvedReason::MissingName
        )
    }
}

/// A reference that could not be connected to a declaration.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
pub struct Unresolved {
    pub source: NodeId,
    pub name: String,
    pub kind: UnresolvedKind,
    pub reason: UnresolvedReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub location: Location,
}

/// Relationships that originate in one file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkedFile {
    pub module_edges: Vec<Edge>,
    pub symbol_edges: Vec<Edge>,
    pub unresolved: Vec<Unresolved>,
    consulted: BTreeSet<RepoPath>,
}

/// Link results for a whole index.
#[derive(Clone)]
pub struct Links {
    files: BTreeMap<RepoPath, Arc<LinkedFile>>,
    tables: BTreeMap<RepoPath, Arc<Tables>>,
    resolver: Arc<ModuleResolver>,
}

impl PartialEq for Links {
    fn eq(&self, other: &Self) -> bool {
        self.files == other.files
    }
}

impl std::fmt::Debug for Links {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(&self.files).finish()
    }
}

impl Links {
    pub fn build(index: &Index) -> Self {
        let tables: BTreeMap<_, _> = index
            .files
            .par_iter()
            .map(|(path, entry)| (path.clone(), Arc::new(Tables::new(&entry.facts))))
            .collect();
        let resolver = Arc::new(ModuleResolver::new(index));
        let files = link_files(index, &tables, &resolver, index.files.keys().collect());
        Self {
            files,
            tables,
            resolver,
        }
    }

    /// Brings the links up to date and returns how many files were relinked.
    ///
    /// When files appear or disappear, or a manifest changes, any import may
    /// resolve differently, so everything is linked again. Parsing is still
    /// skipped for unchanged files.
    pub fn update(&self, index: &Index, delta: &Delta) -> (Self, usize) {
        let rules_changed = self.resolver.rules_changed(index);
        if delta.is_empty() && !rules_changed {
            return (self.clone(), 0);
        }
        if rules_changed
            || !delta.added.is_empty()
            || !delta.removed.is_empty()
            || delta.manifests_changed
        {
            return (Self::build(index), index.files.len());
        }
        let mut next = self.clone();
        for path in &delta.modified {
            if let Some(entry) = index.files.get(path) {
                next.tables
                    .insert(path.clone(), Arc::new(Tables::new(&entry.facts)));
            }
        }
        let modified: HashSet<&RepoPath> = delta.modified.iter().collect();
        let stale: Vec<&RepoPath> = self
            .files
            .iter()
            .filter(|(path, linked)| {
                modified.contains(path) || linked.consulted.iter().any(|c| modified.contains(c))
            })
            .map(|(path, _)| path)
            .collect();
        let count = stale.len();
        next.files
            .extend(link_files(index, &next.tables, &next.resolver, stale));
        (next, count)
    }

    pub fn files(&self) -> &BTreeMap<RepoPath, Arc<LinkedFile>> {
        &self.files
    }

    /// Files that `package.json` manifests publish.
    pub fn package_entry_points(&self) -> BTreeSet<RepoPath> {
        self.resolver.package_entry_points()
    }

    pub fn unresolved(&self) -> impl Iterator<Item = &Unresolved> {
        self.files.values().flat_map(|f| &f.unresolved)
    }
}

fn link_files(
    index: &Index,
    tables: &BTreeMap<RepoPath, Arc<Tables>>,
    resolver: &ModuleResolver,
    paths: Vec<&RepoPath>,
) -> BTreeMap<RepoPath, Arc<LinkedFile>> {
    paths
        .into_par_iter()
        .filter_map(|path| {
            let entry = index.files.get(path)?;
            let linker = Linker {
                index,
                tables,
                resolver,
                path,
                facts: &entry.facts,
                language: entry.language,
                consulted: BTreeSet::new(),
                module_edges: BTreeMap::new(),
                symbol_edges: BTreeMap::new(),
                unresolved: Vec::new(),
            };
            Some((path.clone(), Arc::new(linker.link())))
        })
        .collect()
}

type EdgeKey = (NodeId, NodeId, EdgeKind);

struct Linker<'a> {
    index: &'a Index,
    tables: &'a BTreeMap<RepoPath, Arc<Tables>>,
    resolver: &'a ModuleResolver,
    path: &'a RepoPath,
    facts: &'a FileFacts,
    language: Language,
    consulted: BTreeSet<RepoPath>,
    module_edges: BTreeMap<EdgeKey, Edge>,
    symbol_edges: BTreeMap<EdgeKey, Edge>,
    unresolved: Vec<Unresolved>,
}

impl Linker<'_> {
    fn link(mut self) -> LinkedFile {
        let used = self.used_imports();
        for (i, import) in self.facts.imports.iter().enumerate() {
            self.link_import(i as u32, import, used.contains(&(i as u32)));
        }
        for reference in &self.facts.references {
            self.link_reference(reference);
        }
        self.unresolved.sort();
        LinkedFile {
            module_edges: self.module_edges.into_values().collect(),
            symbol_edges: self.symbol_edges.into_values().collect(),
            unresolved: self.unresolved,
            consulted: self.consulted,
        }
    }

    /// Imports that some reference goes through. Their use is a more precise
    /// dependency than the import statement itself.
    fn used_imports(&self) -> HashSet<u32> {
        fn collect(root: &Root, used: &mut HashSet<u32>) {
            match root {
                Root::Bound(bindings) => used.extend(bindings.iter().filter_map(|b| match b {
                    Binding::Import(i) => Some(*i),
                    Binding::Symbol(_) => None,
                })),
                Root::Typed(ty) => collect(&ty.root, used),
                _ => {}
            }
        }
        let mut used = HashSet::new();
        for reference in &self.facts.references {
            collect(&reference.root, &mut used);
        }
        used
    }

    fn source_id(&self, source: Option<u32>) -> NodeId {
        match source {
            Some(i) => symbol_id(self.path, &self.facts.symbols[i as usize].local_id),
            None => file_id(self.path),
        }
    }

    fn location(&self, range: SourceRange) -> Location {
        Location {
            file: self.path.clone(),
            range,
        }
    }

    fn entity_id(&self, entity: &Entity) -> Option<NodeId> {
        match entity {
            Entity::Module(path) => Some(file_id(path)),
            Entity::Symbol(path, i) => {
                let facts = &self.index.files.get(path)?.facts;
                Some(symbol_id(path, &facts.symbols[*i as usize].local_id))
            }
            Entity::Directory(_) => None,
        }
    }

    fn link_import(&mut self, position: u32, import: &ImportFact, used: bool) {
        let kind = match import.kind {
            ImportKind::Dynamic => EdgeKind::DynamicImport,
            ImportKind::ModuleDeclaration => EdgeKind::DeclaresModule,
            _ if import.reexport => EdgeKind::ReExports,
            _ => EdgeKind::Imports,
        };
        let resolved = self.resolve_import(self.path, position, &mut Seen::new());
        for (module, assumption) in &resolved.modules {
            self.add_module_edge(
                module,
                kind,
                assumption.clone(),
                import.type_only,
                import.range,
            );
        }
        match resolved.result {
            Ok(mut found) => {
                self.prefer_namespace(&mut found, import.type_only);
                let whole_module = matches!(
                    import.kind,
                    ImportKind::SideEffect | ImportKind::Dynamic | ImportKind::Glob
                ) && import.local.is_none();
                if kind == EdgeKind::DeclaresModule || (used && !import.reexport && !whole_module) {
                    return;
                }
                let source = self.source_id(import.source);
                self.add_symbol_edges(source, &found, kind, import.range, import.type_only);
            }
            Err(failure) => {
                let name = match &import.kind {
                    ImportKind::Named(name) if failure.is_about_name() => {
                        format!("{name} from {}", import.specifier)
                    }
                    _ if import.specifier.is_empty() => "import(…)".to_owned(),
                    _ => import.specifier.clone(),
                };
                let source = self.source_id(import.source);
                self.add_unresolved(source, name, UnresolvedKind::Import, failure, import.range);
            }
        }
    }

    fn link_reference(&mut self, reference: &codeatlas_core::ReferenceFact) {
        let source = self.source_id(reference.source);
        let kind = reference.kind;
        let wants_type = matches!(
            kind,
            ReferenceKind::UsesType | ReferenceKind::Extends | ReferenceKind::Implements
        );
        // Calling or mentioning a local value says nothing about its type.
        if matches!(reference.root, Root::Typed(_)) && reference.members.is_empty() {
            return;
        }
        match self.resolve_path(self.path, &reference.root, &reference.members, wants_type) {
            Outcome::Linked(mut found) => {
                if reference.in_macro {
                    found.assume("found in macro arguments, which are not expanded");
                }
                self.link_crate_path(reference, &found);
                self.add_symbol_edges(source, &found, kind.into(), reference.range, false);
            }
            Outcome::Partial(mut found, member) => {
                // `config.get()` still depends on `config`, even when nothing
                // is known about `get`.
                let names_symbol = matches!(reference.root, Root::Bound(_) | Root::Free { .. })
                    && found
                        .entities
                        .iter()
                        .all(|e| matches!(e, Entity::Symbol(..)));
                if names_symbol {
                    found.note(format!(
                        "member `{member}` is not a known declaration, so the receiver is linked"
                    ));
                    let kind = EdgeKind::References;
                    self.add_symbol_edges(source, &found, kind, reference.range, false);
                } else if kind != ReferenceKind::References {
                    let failure = Failure::UnknownMember(member);
                    let kind = UnresolvedKind::Reference(kind);
                    let text = reference.text.clone();
                    self.add_unresolved(source, text, kind, failure, reference.range);
                }
            }
            Outcome::Failed(failure) => {
                if kind != ReferenceKind::References {
                    let kind = UnresolvedKind::Reference(kind);
                    let text = reference.text.clone();
                    self.add_unresolved(source, text, kind, failure, reference.range);
                }
            }
        }
    }

    /// `other_crate::f()` creates a file dependency without any `use`.
    fn link_crate_path(&mut self, reference: &codeatlas_core::ReferenceFact, found: &Found) {
        if self.language != Language::Rust {
            return;
        }
        if let Root::Free { name, .. } = &reference.root
            && self.resolver.rust_crate(name).is_some()
        {
            for entity in &found.entities {
                if let Entity::Symbol(path, _) | Entity::Module(path) = entity {
                    let path = path.clone();
                    self.add_module_edge(&path, EdgeKind::Imports, None, false, reference.range);
                }
            }
        }
    }

    fn add_module_edge(
        &mut self,
        target: &RepoPath,
        kind: EdgeKind,
        assumption: Option<String>,
        type_only: bool,
        range: SourceRange,
    ) {
        if target == self.path {
            return;
        }
        let edge = Edge {
            source: file_id(self.path),
            target: file_id(target),
            kind,
            resolution: if assumption.is_some() {
                Resolution::Inferred
            } else {
                Resolution::Resolved
            },
            location: self.location(range),
            explanation: assumption,
            occurrences: 1,
            type_only,
        };
        merge_edge(&mut self.module_edges, edge);
    }

    fn add_symbol_edges(
        &mut self,
        source: NodeId,
        found: &Found,
        kind: EdgeKind,
        range: SourceRange,
        type_only: bool,
    ) {
        let targets: Vec<(NodeId, EdgeKind)> = found
            .entities
            .iter()
            .filter_map(|entity| {
                let is_type = matches!(entity, Entity::Symbol(path, i)
                    if self.index.files[path].facts.symbols[*i as usize].kind.is_type_like());
                // Python and Rust create instances with plain call syntax.
                let kind = if kind == EdgeKind::Calls && is_type {
                    EdgeKind::Instantiates
                } else {
                    kind
                };
                Some((self.entity_id(entity)?, kind))
            })
            .collect();
        let resolution = found.resolution();
        let mut notes = found.notes.clone();
        if resolution == Resolution::Ambiguous {
            notes.push(format!("{} declarations match", found.entities.len()));
        }
        for (target, kind) in targets {
            // Mentioning yourself is only interesting when it is recursion.
            if target == source && kind != EdgeKind::Calls {
                continue;
            }
            let edge = Edge {
                source: source.clone(),
                target,
                kind,
                resolution,
                location: self.location(range),
                explanation: (!notes.is_empty()).then(|| notes.join("; ")),
                occurrences: 1,
                type_only: type_only || kind == EdgeKind::UsesType,
            };
            merge_edge(&mut self.symbol_edges, edge);
        }
    }

    fn add_unresolved(
        &mut self,
        source: NodeId,
        name: String,
        kind: UnresolvedKind,
        failure: Failure,
        range: SourceRange,
    ) {
        let (reason, detail) = failure.describe();
        self.unresolved.push(Unresolved {
            source,
            name,
            kind,
            reason,
            detail,
            location: self.location(range),
        });
    }

    fn module_target(&mut self, from: &RepoPath, specifier: &str) -> ModuleTarget {
        let is_python = self
            .index
            .files
            .get(from)
            .is_some_and(|f| f.language == Language::Python);
        let target = if is_python {
            self.resolver.python(from, specifier)
        } else {
            self.resolver.ecmascript(from, specifier)
        };
        if let ModuleTarget::File { path, .. } = &target {
            self.consulted.insert(path.clone());
        }
        target
    }
}

/// Folds repeated relationships into one edge, keeping the strongest evidence
/// and the earliest location.
fn merge_edge(edges: &mut BTreeMap<EdgeKey, Edge>, edge: Edge) {
    let key = (edge.source.clone(), edge.target.clone(), edge.kind);
    match edges.entry(key) {
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(edge);
        }
        std::collections::btree_map::Entry::Occupied(mut slot) => {
            let existing = slot.get_mut();
            existing.occurrences += 1;
            existing.type_only &= edge.type_only;
            if edge.resolution < existing.resolution {
                existing.resolution = edge.resolution;
                existing.explanation = edge.explanation;
            }
            existing.location = existing.location.clone().min(edge.location);
        }
    }
}
