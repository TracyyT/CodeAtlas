//! Name resolution across files.

use super::{Linker, UnresolvedReason};
use crate::modules::ModuleTarget;
use codeatlas_core::{
    Binding, EXPORT_ASSIGNMENT, ExportTarget, ImportKind, Language, RepoPath, Resolution, Root,
    SymbolKind, TypeRef,
};
use std::collections::HashSet;

/// Something a name can denote.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Entity {
    Symbol(RepoPath, u32),
    Module(RepoPath),
    /// A Python directory without `__init__.py`.
    Directory(String),
}

#[derive(Debug, Clone, Default)]
pub(super) struct Found {
    pub entities: Vec<Entity>,
    pub notes: Vec<String>,
    pub inferred: bool,
}

impl Found {
    fn one(entity: Entity) -> Self {
        Self {
            entities: vec![entity],
            ..Self::default()
        }
    }

    pub fn note(&mut self, note: impl Into<String>) {
        let note = note.into();
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Records a heuristic the result depends on.
    pub fn assume(&mut self, note: impl Into<String>) {
        self.inferred = true;
        self.note(note);
    }

    fn absorb(&mut self, other: Found) {
        for entity in other.entities {
            if !self.entities.contains(&entity) {
                self.entities.push(entity);
            }
        }
        self.inherit(&other.notes, other.inferred);
    }

    fn inherit(&mut self, notes: &[String], inferred: bool) {
        for note in notes {
            self.note(note.clone());
        }
        self.inferred |= inferred;
    }

    pub fn resolution(&self) -> Resolution {
        if self.entities.len() > 1 {
            Resolution::Ambiguous
        } else if self.inferred {
            Resolution::Inferred
        } else {
            Resolution::Resolved
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Failure {
    External(String),
    NotAnalyzed,
    MissingModule,
    MissingName(String),
    DynamicSpecifier,
    UnknownName,
    UnknownReceiver,
    UnknownMember(String),
}

impl Failure {
    pub fn describe(self) -> (UnresolvedReason, Option<String>) {
        match self {
            Failure::External(package) => (UnresolvedReason::External, Some(package)),
            Failure::NotAnalyzed => (UnresolvedReason::NotAnalyzed, None),
            Failure::MissingModule => (UnresolvedReason::MissingModule, None),
            Failure::MissingName(module) => (
                UnresolvedReason::MissingName,
                Some(format!("not exported by {module}")),
            ),
            Failure::DynamicSpecifier => (UnresolvedReason::DynamicSpecifier, None),
            Failure::UnknownName => (UnresolvedReason::UnknownName, None),
            Failure::UnknownReceiver => (UnresolvedReason::UnknownReceiver, None),
            Failure::UnknownMember(member) => (
                UnresolvedReason::UnknownMember,
                Some(format!("no declaration found for member `{member}`")),
            ),
        }
    }

    pub fn is_about_name(&self) -> bool {
        matches!(self, Failure::MissingName(_) | Failure::UnknownMember(_))
    }
}

pub(super) enum Outcome {
    Linked(Found),
    /// The path resolved up to a member that is not declared anywhere.
    Partial(Found, String),
    Failed(Failure),
}

pub(super) struct ResolvedImport {
    pub result: Result<Found, Failure>,
    /// Files the import statement itself names, with any assumption made.
    pub modules: Vec<(RepoPath, Option<String>)>,
}

/// Upper bound on the work of one lookup. Diamonds of `export *` would
/// otherwise multiply the number of routes to the same module.
const MAX_LOOKUP_STEPS: u32 = 4096;

/// Guards a single lookup against import cycles. Only names that are still
/// being resolved are blocked: `crate::flags::Mode` may legitimately pass
/// through `crate::flags` again while following a re-export.
#[derive(Default)]
pub(super) struct Seen {
    active: HashSet<(RepoPath, String)>,
    steps: u32,
}

impl Seen {
    pub fn new() -> Self {
        Self::default()
    }

    fn enter(&mut self, file: &RepoPath, name: String) -> bool {
        self.steps += 1;
        self.steps <= MAX_LOOKUP_STEPS && self.active.insert((file.clone(), name))
    }

    fn leave(&mut self, file: &RepoPath, name: String) {
        self.active.remove(&(file.clone(), name));
    }
}

type Lookup = Result<Found, Failure>;

/// Combines alternative results. One success is enough; otherwise the most
/// specific failure is kept.
fn combine(results: impl IntoIterator<Item = Lookup>, fallback: Failure) -> Lookup {
    let mut found = Found::default();
    let mut failure = None;
    for result in results {
        match result {
            Ok(other) => found.absorb(other),
            Err(external @ Failure::External(_)) => failure = Some(external),
            Err(other) => {
                failure.get_or_insert(other);
            }
        }
    }
    if found.entities.is_empty() {
        Err(failure.unwrap_or(fallback))
    } else {
        Ok(found)
    }
}

impl Linker<'_> {
    fn language_of(&self, path: &RepoPath) -> Language {
        self.index.files[path].language
    }

    fn symbol_kind(&self, path: &RepoPath, symbol: u32) -> SymbolKind {
        self.index.files[path].facts.symbols[symbol as usize].kind
    }

    pub(super) fn resolve_path(
        &mut self,
        file: &RepoPath,
        root: &Root,
        members: &[String],
        wants_type: bool,
    ) -> Outcome {
        let mut current = match self.resolve_root(file, root, 0) {
            Ok(found) => found,
            Err(failure) => return Outcome::Failed(failure),
        };
        for (i, member) in members.iter().enumerate() {
            let is_last = i + 1 == members.len();
            match self.step(&current, member, is_last, 0) {
                Ok(mut next) => {
                    next.inherit(&current.notes, current.inferred);
                    current = next;
                }
                Err(failure @ Failure::External(_)) => return Outcome::Failed(failure),
                Err(failure @ Failure::MissingName(_)) => {
                    // A namespace import with an undeclared member.
                    return Outcome::Failed(failure);
                }
                Err(_) => {
                    self.prefer_namespace(&mut current, false);
                    return Outcome::Partial(current, member.clone());
                }
            }
        }
        self.prefer_namespace(&mut current, wants_type);
        Outcome::Linked(current)
    }

    /// Merged declarations share a name between a type and a value.
    pub(super) fn prefer_namespace(&self, found: &mut Found, wants_type: bool) {
        if found.entities.len() < 2 {
            return;
        }
        let is_namespace = |entity: &Entity| match entity {
            Entity::Symbol(path, i) => self.symbol_kind(path, *i) == SymbolKind::Module,
            Entity::Module(_) | Entity::Directory(_) => true,
        };
        let fits = |entity: &Entity| match entity {
            Entity::Symbol(path, i) => match self.symbol_kind(path, *i) {
                SymbolKind::Interface | SymbolKind::TypeAlias | SymbolKind::Trait => wants_type,
                SymbolKind::Function
                | SymbolKind::Method
                | SymbolKind::Constant
                | SymbolKind::Variable
                | SymbolKind::Module => !wants_type,
                _ => true,
            },
            _ => true,
        };
        if found.entities.iter().any(fits) {
            found.entities.retain(fits);
        }
        // A namespace that extends a class or function adds members to it; the
        // class or function is what the bare name means.
        if found.entities.iter().any(|e| !is_namespace(e)) {
            found.entities.retain(|e| !is_namespace(e));
        }
        // Repeated TypeScript declarations in one file are parts of a whole.
        if let [Entity::Symbol(first, _), rest @ ..] = found.entities.as_slice()
            && self.language_of(first).is_ecmascript()
            && rest
                .iter()
                .all(|e| matches!(e, Entity::Symbol(path, _) if path == first))
        {
            found.entities.truncate(1);
        }
    }

    fn resolve_root(&mut self, file: &RepoPath, root: &Root, depth: usize) -> Lookup {
        match root {
            Root::Bound(bindings) => {
                let results: Vec<Lookup> = bindings
                    .iter()
                    .map(|b| self.resolve_binding(file, *b, &mut Seen::new()))
                    .collect();
                combine(results, Failure::UnknownName)
            }
            Root::SelfOf(i) => Ok(Found::one(Entity::Symbol(file.clone(), *i))),
            Root::SuperOf(i) => self.bases(file, *i, depth),
            Root::Typed(ty) => {
                let mut found = self.resolve_type(file, ty, depth + 1)?;
                found.assume(format!("receiver is {}", ty.evidence));
                Ok(found)
            }
            Root::Free { name, globs } => self.resolve_free(file, name, globs),
            Root::Opaque | Root::Expression => Err(Failure::UnknownReceiver),
        }
    }

    fn resolve_binding(&mut self, file: &RepoPath, binding: Binding, seen: &mut Seen) -> Lookup {
        match binding {
            Binding::Symbol(i) => Ok(Found::one(Entity::Symbol(file.clone(), i))),
            Binding::Import(i) => self.resolve_import(file, i, seen).result,
        }
    }

    /// A name that the file does not declare can still come from a glob import
    /// or, in Rust, from another crate.
    fn resolve_free(&mut self, file: &RepoPath, name: &str, globs: &[u32]) -> Lookup {
        let index = self.index;
        let mut results = Vec::new();
        for glob in globs {
            let specifier = &index.files[file].facts.imports[*glob as usize].specifier;
            let result = self
                .resolve_import(file, *glob, &mut Seen::new())
                .result
                .and_then(|module| self.step(&module, name, true, 0))
                .map(|mut found| {
                    found.assume(format!("provided by the glob import of `{specifier}`"));
                    found
                });
            // An external glob may define anything, which proves nothing about
            // this particular name.
            if !matches!(result, Err(Failure::External(_))) {
                results.push(result);
            }
        }
        if self.language_of(file) == Language::Rust
            && let Some(root) = self.resolver.rust_crate(name)
        {
            self.consulted.insert(root.clone());
            results.push(Ok(Found::one(Entity::Module(root))));
        }
        combine(results, Failure::UnknownName).map_err(|_| Failure::UnknownName)
    }

    /// Resolves an annotation or constructor to a type declaration.
    fn resolve_type(&mut self, file: &RepoPath, ty: &TypeRef, depth: usize) -> Lookup {
        if depth > 8 {
            return Err(Failure::UnknownReceiver);
        }
        let mut found = self.resolve_root(file, &ty.root, depth)?;
        for member in &ty.members {
            let mut next = self.step(&found, member, true, depth)?;
            next.inherit(&found.notes, found.inferred);
            found = next;
        }
        self.prefer_namespace(&mut found, true);
        found.entities.retain(|entity| {
            matches!(entity, Entity::Symbol(path, i)
                if self.index.files[path].facts.symbols[*i as usize].kind.is_type_like())
        });
        if found.entities.is_empty() {
            return Err(Failure::UnknownReceiver);
        }
        Ok(found)
    }

    fn step(&mut self, from: &Found, name: &str, is_last: bool, depth: usize) -> Lookup {
        let results: Vec<Lookup> = from
            .entities
            .iter()
            .map(|entity| self.member(entity, name, is_last, depth, &mut Seen::new()))
            .collect();
        combine(results, Failure::UnknownMember(name.to_owned()))
    }

    fn member(
        &mut self,
        entity: &Entity,
        name: &str,
        is_last: bool,
        depth: usize,
        seen: &mut Seen,
    ) -> Lookup {
        match entity {
            Entity::Module(path) => self.module_member(path, name, seen),
            Entity::Directory(path) => self
                .python_submodule(path, name)
                .ok_or_else(|| Failure::MissingName(path.clone())),
            Entity::Symbol(path, i) => {
                let key = format!("{i}.{name}");
                if depth > 16 || !seen.enter(path, key.clone()) {
                    return Err(Failure::UnknownMember(name.to_owned()));
                }
                let result = self.symbol_member(path, *i, name, is_last, depth, seen);
                seen.leave(path, key);
                result
            }
        }
    }

    fn symbol_member(
        &mut self,
        path: &RepoPath,
        symbol: u32,
        name: &str,
        is_last: bool,
        depth: usize,
        seen: &mut Seen,
    ) -> Lookup {
        self.consulted.insert(path.clone());
        let index = self.index;
        let facts = &index.files[path].facts;
        let tables = &self.tables[path];
        let unknown = || Err(Failure::UnknownMember(name.to_owned()));
        let kind = facts.symbols[symbol as usize].kind;
        if kind.is_callable() {
            // Nested functions are not reachable through their parent.
            return unknown();
        }

        let mut matching: Vec<u32> = tables.children[symbol as usize]
            .iter()
            .copied()
            .filter(|c| facts.symbols[*c as usize].name == name)
            .collect();
        if !matching.is_empty() {
            if self.language_of(path) != Language::Rust {
                // Accessor pairs and redefinitions share one member.
                matching.truncate(1);
            }
            let entities = matching
                .into_iter()
                .map(|c| Entity::Symbol(path.clone(), c))
                .collect();
            return Ok(Found {
                entities,
                ..Found::default()
            });
        }

        let type_facts = tables.types.get(&symbol).cloned().unwrap_or_default();
        // Passing through a field reveals its type; a field on its own is not
        // a symbol.
        if !is_last {
            for i in &type_facts {
                let fact = &facts.types[*i as usize];
                if fact.field.as_deref() == Some(name)
                    && let Ok(mut found) = self.resolve_type(path, &fact.ty, depth + 1)
                {
                    found.assume(format!("field `{name}` is {}", fact.ty.evidence));
                    return Ok(found);
                }
            }
        }
        for i in &type_facts {
            let fact = &facts.types[*i as usize];
            if fact.field.is_none()
                && let Ok(ty) = self.resolve_type(path, &fact.ty, depth + 1)
            {
                let results: Vec<Lookup> = ty
                    .entities
                    .iter()
                    .map(|e| self.member(e, name, is_last, depth + 1, seen))
                    .collect();
                if let Ok(mut found) = combine(results, Failure::UnknownReceiver) {
                    let value = &facts.symbols[symbol as usize].name;
                    found.assume(format!("`{value}` is {}", fact.ty.evidence));
                    return Ok(found);
                }
            }
        }

        if kind.is_type_like()
            && let Ok(bases) = self.bases(path, symbol, depth + 1)
        {
            for base in &bases.entities {
                if let Ok(mut found) = self.member(base, name, is_last, depth + 1, seen) {
                    if let Entity::Symbol(base_path, i) = base {
                        let base = &index.files[base_path].facts.symbols[*i as usize].name;
                        found.note(format!("inherited from `{base}`"));
                    }
                    found.inherit(&bases.notes, bases.inferred);
                    return Ok(found);
                }
            }
        }
        unknown()
    }

    /// Types that the given one extends or implements, in source order.
    fn bases(&mut self, path: &RepoPath, symbol: u32, depth: usize) -> Lookup {
        if depth > 16 {
            return Err(Failure::UnknownReceiver);
        }
        let index = self.index;
        let facts = &index.files[path].facts;
        let references = self.tables[path]
            .heritage
            .get(&symbol)
            .cloned()
            .unwrap_or_default();
        let mut bases = Found::default();
        let mut failure = Failure::UnknownReceiver;
        for i in references {
            let reference = &facts.references[i as usize];
            let ty = TypeRef {
                root: reference.root.clone(),
                members: reference.members.clone(),
                evidence: String::new(),
            };
            match self.resolve_type(path, &ty, depth + 1) {
                Ok(found) => bases.absorb(found),
                Err(external @ Failure::External(_)) => failure = external,
                Err(_) => {}
            }
        }
        if bases.entities.is_empty() {
            Err(failure)
        } else {
            Ok(bases)
        }
    }

    /// Finds an exported or, for Python and Rust, any module-level name.
    fn module_member(&mut self, module: &RepoPath, name: &str, seen: &mut Seen) -> Lookup {
        self.consulted.insert(module.clone());
        let result = if seen.enter(module, name.to_owned()) {
            let result = self.declared_member(module, name, seen);
            seen.leave(module, name.to_owned());
            result
        } else {
            Err(Failure::MissingName(module.to_string()))
        };
        // Submodules come last: a declared name takes precedence, and
        // `from . import json` inside a package refers to its own submodule.
        match (result, self.language_of(module)) {
            (Err(failure), Language::Python) if module.file_name().starts_with("__init__.") => self
                .python_submodule(module.directory(), name)
                .ok_or(failure),
            (Err(failure), Language::Rust) => match self.resolver.rust_child(module, name) {
                Some(child) => {
                    self.consulted.insert(child.clone());
                    Ok(Found::one(Entity::Module(child)))
                }
                None => Err(match failure {
                    // Items may come from macro expansion, so absence proves
                    // nothing.
                    Failure::MissingName(_) => Failure::UnknownMember(name.to_owned()),
                    other => other,
                }),
            },
            (result, _) => result,
        }
    }

    fn declared_member(&mut self, module: &RepoPath, name: &str, seen: &mut Seen) -> Lookup {
        let index = self.index;
        let facts = &index.files[module].facts;
        let language = self.language_of(module);
        let tables = self.tables[module].clone();
        let macro_name = (language == Language::Rust).then(|| format!("{name}!"));
        let direct = tables
            .exports
            .get(name)
            .or_else(|| macro_name.and_then(|n| tables.exports.get(&n)));

        let mut results = Vec::new();
        for i in direct.into_iter().flatten() {
            match &facts.exports[*i as usize].target {
                ExportTarget::Bound(bindings) => {
                    for binding in bindings {
                        let mut result = self.resolve_binding(module, *binding, seen);
                        if let (Ok(found), Binding::Import(_)) = (&mut result, binding) {
                            found.note(format!("re-exported through `{module}`"));
                        }
                        results.push(result);
                    }
                }
                ExportTarget::Value => {
                    results.push(Ok(Found::one(Entity::Module(module.clone()))));
                }
                ExportTarget::AllOf(_) => {}
            }
        }
        if !results.is_empty() {
            return combine(results, Failure::MissingName(module.to_string()));
        }

        // `export *` never forwards the default export.
        let mut through_external = None;
        // Absence proves nothing where a part of the declarations is unknown.
        let mut incomplete = !facts.syntax_errors.is_empty();
        if name != "default" {
            for star in &tables.stars {
                let result = self
                    .resolve_import(module, *star, seen)
                    .result
                    .and_then(|target| {
                        let results: Vec<Lookup> = target
                            .entities
                            .iter()
                            .map(|e| self.member(e, name, true, 1, seen))
                            .collect();
                        combine(results, Failure::MissingName(module.to_string()))
                    });
                match result {
                    Ok(mut found) => {
                        found.note(format!("re-exported through `{module}`"));
                        results.push(Ok(found));
                    }
                    Err(external @ Failure::External(_)) => through_external = Some(external),
                    Err(Failure::NotAnalyzed | Failure::UnknownMember(_)) => incomplete = true,
                    Err(_) => {}
                }
            }
        }
        if !results.is_empty() {
            return combine(results, Failure::MissingName(module.to_string()));
        }

        if module.as_str().ends_with(".d.ts") {
            // Declaration files export their top level without saying so.
            let entities: Vec<Entity> = facts
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, s)| s.parent.is_none() && s.name == name)
                .map(|(i, _)| Entity::Symbol(module.clone(), i as u32))
                .collect();
            if !entities.is_empty() {
                return Ok(Found {
                    entities,
                    ..Found::default()
                });
            }
        } else if let Some(declarations) = self.resolver.declarations_of(module) {
            // Types of a hand-written `x.js` live in `x.d.ts`.
            return self.module_member(&declarations, name, seen);
        }

        if tables.exports.contains_key(EXPORT_ASSIGNMENT) {
            let value = self.module_member(module, "default", seen)?;
            let results: Vec<Lookup> = value
                .entities
                .iter()
                .map(|e| self.member(e, name, true, 1, seen))
                .collect();
            return combine(results, Failure::UnknownMember(name.to_owned()))
                .map_err(|_| Failure::UnknownMember(name.to_owned()));
        }

        match language {
            Language::JavaScript | Language::Jsx
                if tables.exports.is_empty() || tables.exports.contains_key("default") =>
            {
                // CommonJS modules can attach exports in ways that are not
                // visible statically.
                return Err(Failure::UnknownMember(name.to_owned()));
            }
            _ => {}
        }
        Err(match through_external {
            Some(external) => external,
            None if incomplete => Failure::UnknownMember(name.to_owned()),
            None => Failure::MissingName(module.to_string()),
        })
    }

    fn python_submodule(&mut self, directory: &str, name: &str) -> Option<Found> {
        let path = if directory.is_empty() {
            name.to_owned()
        } else {
            format!("{directory}/{name}")
        };
        let entity = match self.resolver.probe_python(&path, None)? {
            ModuleTarget::File { path, .. } => {
                self.consulted.insert(path.clone());
                Entity::Module(path)
            }
            ModuleTarget::Directory(path) => Entity::Directory(path),
            _ => return None,
        };
        Some(Found::one(entity))
    }

    pub(super) fn resolve_import(
        &mut self,
        file: &RepoPath,
        position: u32,
        seen: &mut Seen,
    ) -> ResolvedImport {
        let failed = |failure| ResolvedImport {
            result: Err(failure),
            modules: Vec::new(),
        };
        let key = format!("import {position}");
        if !seen.enter(file, key.clone()) {
            return failed(Failure::MissingName(file.to_string()));
        }
        let resolved = self.follow_import(file, position, seen);
        seen.leave(file, key);
        resolved
    }

    fn follow_import(&mut self, file: &RepoPath, position: u32, seen: &mut Seen) -> ResolvedImport {
        let failed = |failure| ResolvedImport {
            result: Err(failure),
            modules: Vec::new(),
        };
        self.consulted.insert(file.clone());
        let index = self.index;
        let import = &index.files[file].facts.imports[position as usize];
        if self.language_of(file) == Language::Rust {
            return self.resolve_rust_import(file, position, seen);
        }
        if import.kind == ImportKind::Dynamic && import.specifier.is_empty() {
            return failed(Failure::DynamicSpecifier);
        }
        let mut modules = Vec::new();
        let mut base = match self.module_target(file, &import.specifier) {
            ModuleTarget::File { path, assumption } => {
                modules.push((path.clone(), assumption.clone()));
                let mut found = Found::one(Entity::Module(path));
                if let Some(assumption) = assumption {
                    found.assume(assumption);
                }
                found
            }
            ModuleTarget::Directory(path) => Found::one(Entity::Directory(path)),
            ModuleTarget::External(package) => return failed(Failure::External(package)),
            ModuleTarget::NotAnalyzed => return failed(Failure::NotAnalyzed),
            ModuleTarget::Missing => return failed(Failure::MissingModule),
        };
        let result = match &import.kind {
            ImportKind::Named(name) => {
                let entity = base.entities.remove(0);
                self.member(&entity, name, true, 0, seen).map(|mut found| {
                    found.inherit(&base.notes, base.inferred);
                    found
                })
            }
            _ => Ok(base),
        };
        // `from package import module` loads both.
        if let Ok(found) = &result {
            for entity in &found.entities {
                if let Entity::Module(path) = entity
                    && modules.iter().all(|(m, _)| m != path)
                    && self.language_of(file) == Language::Python
                {
                    modules.push((path.clone(), None));
                }
            }
        }
        ResolvedImport { result, modules }
    }

    fn resolve_rust_import(
        &mut self,
        file: &RepoPath,
        position: u32,
        seen: &mut Seen,
    ) -> ResolvedImport {
        let index = self.index;
        let import = &index.files[file].facts.imports[position as usize];
        let mut segments: Vec<&str> = import.specifier.split("::").collect();
        if let ImportKind::Named(name) = &import.kind {
            segments.push(name);
        }
        if import.kind == ImportKind::ModuleDeclaration {
            let child = match segments.as_slice() {
                [name] => self.resolver.rust_child(file, name),
                _ => None,
            };
            return match child {
                Some(path) => ResolvedImport {
                    result: Ok(Found::one(Entity::Module(path.clone()))),
                    modules: vec![(path, None)],
                },
                // Commonly `#[path]` or a file produced by a build script.
                None => ResolvedImport {
                    result: Err(Failure::UnknownMember(import.specifier.clone())),
                    modules: Vec::new(),
                },
            };
        }

        let (first, rest) = (segments[0], &segments[1..]);
        let starts = match first {
            "crate" => self.resolver.rust_crate_roots(file),
            "self" => vec![file.clone()],
            "super" => match self.resolver.rust_parent(file) {
                Some(parent) => vec![parent],
                None => Vec::new(),
            },
            name => {
                // A name in this module shadows an external crate.
                let local = self.module_member(file, name, seen).ok();
                let start = local.or_else(|| {
                    let root = self.resolver.rust_crate(name)?;
                    self.consulted.insert(root.clone());
                    Some(Found::one(Entity::Module(root)))
                });
                return match start {
                    Some(start) => self.walk_rust(start, rest, seen),
                    None => ResolvedImport {
                        result: Err(Failure::External(name.to_owned())),
                        modules: Vec::new(),
                    },
                };
            }
        };
        let mut last = ResolvedImport {
            result: Err(Failure::UnknownMember(import.specifier.clone())),
            modules: Vec::new(),
        };
        for start in starts {
            self.consulted.insert(start.clone());
            last = self.walk_rust(Found::one(Entity::Module(start)), rest, seen);
            if last.result.is_ok() {
                break;
            }
        }
        last
    }

    /// Follows path segments from a starting module and remembers the deepest
    /// file named along the way.
    fn walk_rust(&mut self, start: Found, segments: &[&str], seen: &mut Seen) -> ResolvedImport {
        let module_of = |found: &Found| match found.entities.as_slice() {
            [Entity::Module(path)] => Some((path.clone(), None)),
            _ => None,
        };
        let mut current = start;
        let mut module = module_of(&current);
        for (i, segment) in segments.iter().enumerate() {
            let next = if *segment == "super" {
                match module
                    .as_ref()
                    .and_then(|(m, _)| self.resolver.rust_parent(m))
                {
                    Some(parent) => Ok(Found::one(Entity::Module(parent))),
                    None => Err(Failure::UnknownMember("super".into())),
                }
            } else {
                let results: Vec<Lookup> = current
                    .entities
                    .iter()
                    .map(|e| self.member(e, segment, i + 1 == segments.len(), 0, seen))
                    .collect();
                combine(results, Failure::UnknownMember((*segment).to_owned()))
            };
            match next {
                Ok(mut found) => {
                    found.inherit(&current.notes, current.inferred);
                    current = found;
                    module = module_of(&current).or(module);
                }
                Err(failure) => {
                    // `use crate::Kind::Variant` depends on `Kind`.
                    let is_member = matches!(current.entities.as_slice(), [Entity::Symbol(..)]);
                    return ResolvedImport {
                        result: if is_member { Ok(current) } else { Err(failure) },
                        modules: module.into_iter().collect(),
                    };
                }
            }
        }
        ResolvedImport {
            result: Ok(current),
            modules: module.into_iter().collect(),
        }
    }
}
