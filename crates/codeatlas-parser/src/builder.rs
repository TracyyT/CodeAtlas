use crate::metrics::{MetricRules, measure};
use crate::scope::{Decl, Lookup, RawPath, RawRoot, ScopeId, Scopes, TypeHint};
use codeatlas_core::{
    Binding, ExportFact, ExportTarget, FileFacts, FunctionMetrics, ImportFact, ImportKind,
    Language, Position, ReferenceFact, ReferenceKind, Root, SourceRange, SymbolFact, SymbolKind,
    TypeFact, TypeRef, Visibility,
};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

const MAX_DEPTH: usize = 4000;
const MAX_SYNTAX_ERRORS: usize = 50;
const MAX_SIGNATURE: usize = 240;
const MAX_DOC: usize = 400;

/// Where the walk currently is.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    pub(crate) scope: ScopeId,
    /// Innermost enclosing symbol, credited with references.
    pub(crate) owner: Option<u32>,
    /// Type that `this` or `self` denotes.
    pub(crate) receiver: Option<u32>,
}

impl Context {
    pub(crate) fn root() -> Self {
        Self {
            scope: Scopes::ROOT,
            owner: None,
            receiver: None,
        }
    }

    pub(crate) fn scoped(self, scope: ScopeId) -> Self {
        Self { scope, ..self }
    }

    pub(crate) fn owned(self, owner: u32) -> Self {
        Self {
            owner: Some(owner),
            ..self
        }
    }

    pub(crate) fn within_type(self, ty: u32) -> Self {
        Self {
            owner: Some(ty),
            receiver: Some(ty),
            ..self
        }
    }
}

struct PendingReference {
    kind: ReferenceKind,
    path: RawPath,
    scope: ScopeId,
    source: Option<u32>,
    range: SourceRange,
    in_macro: bool,
}

struct PendingType {
    symbol: u32,
    field: Option<String>,
    hint: TypeHint,
    scope: ScopeId,
}

enum PendingExport {
    Ready(ExportFact),
    Path(String, RawPath, ScopeId, SourceRange),
}

pub(crate) struct NewSymbol<'t> {
    pub name: String,
    pub kind: SymbolKind,
    pub node: Node<'t>,
    /// Source text up to this node forms the signature.
    pub body: Option<Node<'t>>,
    pub parent: Option<u32>,
    pub visibility: Visibility,
    pub exported: bool,
    pub doc: Option<String>,
    /// Set for callables only.
    pub parameters: Option<u32>,
}

/// Accumulates facts for one file.
pub struct Builder<'t> {
    pub(crate) source: &'t str,
    language: Language,
    pub(crate) facts: FileFacts,
    pub(crate) scopes: Scopes,
    /// Types declared ahead of the walk, so `impl` blocks can precede them.
    pub(crate) hoisted: HashMap<usize, u32>,
    nodes: Vec<(Node<'t>, Option<u32>)>,
    local_ids: HashMap<String, u32>,
    references: Vec<PendingReference>,
    types: Vec<PendingType>,
    exports: Vec<PendingExport>,
    depth: usize,
}

impl<'t> Builder<'t> {
    pub(crate) fn new(source: &'t str, language: Language) -> Self {
        Self {
            source,
            language,
            facts: FileFacts::default(),
            scopes: Scopes::default(),
            hoisted: HashMap::new(),
            nodes: Vec::new(),
            local_ids: HashMap::new(),
            references: Vec::new(),
            types: Vec::new(),
            exports: Vec::new(),
            depth: 0,
        }
    }

    pub(crate) fn text(&self, node: Node<'_>) -> &'t str {
        &self.source[node.byte_range()]
    }

    pub(crate) fn field_text(&self, node: Node<'_>, field: &str) -> Option<&'t str> {
        node.child_by_field_name(field).map(|n| self.text(n))
    }

    /// Runs a visitor one level deeper. The stack grows on the heap when
    /// needed, and absurdly nested input is cut off rather than followed.
    pub(crate) fn descend(&mut self, visit: impl FnOnce(&mut Self)) {
        if self.depth >= MAX_DEPTH {
            self.facts.truncated = true;
            return;
        }
        self.depth += 1;
        stacker::maybe_grow(128 * 1024, 1024 * 1024, || visit(self));
        self.depth -= 1;
    }

    pub(crate) fn add_symbol(&mut self, new: NewSymbol<'t>) -> u32 {
        let qualified_name = match new.parent {
            Some(parent) => format!(
                "{}{}{}",
                self.facts.symbols[parent as usize].qualified_name,
                self.language.separator(),
                new.name
            ),
            None => new.name.clone(),
        };
        let count = self.local_ids.entry(qualified_name.clone()).or_insert(0);
        *count += 1;
        let local_id = if *count == 1 {
            qualified_name.clone()
        } else {
            format!("{qualified_name}~{count}")
        };
        let end = new.body.map_or(new.node.end_byte(), |b| b.start_byte());
        let signature = &self.source[new.node.start_byte()..end.max(new.node.start_byte())];
        let index = self.facts.symbols.len() as u32;
        self.facts.symbols.push(SymbolFact {
            local_id,
            name: new.name,
            qualified_name,
            kind: new.kind,
            range: range(new.node),
            parent: new.parent,
            visibility: new.visibility,
            exported: new.exported,
            signature: condense(signature, MAX_SIGNATURE)
                .trim_end_matches(['{', ':', '=', '>', ' '])
                .to_owned(),
            doc: new.doc,
            metrics: None,
            fingerprint: String::new(),
        });
        self.nodes.push((new.node, new.parameters));
        index
    }

    pub(crate) fn add_import(
        &mut self,
        specifier: impl Into<String>,
        kind: ImportKind,
        local: Option<&str>,
        node: Node<'_>,
        context: Context,
    ) -> u32 {
        self.facts.imports.push(ImportFact {
            specifier: specifier.into(),
            kind,
            local: local.map(str::to_owned),
            type_only: false,
            reexport: false,
            source: context.owner,
            range: range(node),
        });
        (self.facts.imports.len() - 1) as u32
    }

    pub(crate) fn import_mut(&mut self, index: u32) -> &mut ImportFact {
        &mut self.facts.imports[index as usize]
    }

    pub(crate) fn reference(
        &mut self,
        kind: ReferenceKind,
        path: RawPath,
        node: Node<'_>,
        context: Context,
    ) {
        self.references.push(PendingReference {
            kind,
            path,
            scope: context.scope,
            source: context.owner,
            range: range(node),
            in_macro: false,
        });
    }

    pub(crate) fn macro_reference(
        &mut self,
        kind: ReferenceKind,
        path: RawPath,
        node: Node<'_>,
        context: Context,
    ) {
        self.reference(kind, path, node, context);
        if let Some(last) = self.references.last_mut() {
            last.in_macro = true;
        }
    }

    pub(crate) fn add_type(
        &mut self,
        symbol: u32,
        field: Option<&str>,
        hint: TypeHint,
        scope: ScopeId,
    ) {
        self.types.push(PendingType {
            symbol,
            field: field.map(str::to_owned),
            hint,
            scope,
        });
    }

    pub(crate) fn export(&mut self, name: &str, target: ExportTarget, node: Node<'_>) {
        self.exports.push(PendingExport::Ready(ExportFact {
            name: name.to_owned(),
            target,
            range: range(node),
        }));
    }

    /// Exports whatever the path turns out to be bound to.
    pub(crate) fn export_path(
        &mut self,
        name: &str,
        path: RawPath,
        node: Node<'_>,
        scope: ScopeId,
    ) {
        self.exports.push(PendingExport::Path(
            name.to_owned(),
            path,
            scope,
            range(node),
        ));
    }

    pub(crate) fn finish(mut self, root: Node<'t>, rules: &MetricRules) -> FileFacts {
        self.finish_references();
        self.finish_types();
        self.finish_exports();
        self.finish_metrics(rules);
        self.finish_fingerprints(root);
        collect_errors(root, &mut self.facts.syntax_errors);
        self.facts.lines = self.source.lines().count() as u32;
        self.facts.code_lines = self.source.lines().filter(|l| !l.trim().is_empty()).count() as u32;
        self.facts
    }

    fn finish_references(&mut self) {
        for pending in std::mem::take(&mut self.references) {
            let wants_type = matches!(
                pending.kind,
                ReferenceKind::UsesType | ReferenceKind::Extends | ReferenceKind::Implements
            );
            let root = self.resolve_root(&pending.path.root, pending.scope, wants_type, 0);
            // A plain mention only matters when it can lead to a declaration.
            // Reads of locals and globals would drown out useful data.
            let keep = match (&root, pending.kind) {
                (Root::Bound(_), _) => true,
                (Root::SelfOf(_) | Root::SuperOf(_), ReferenceKind::References) => {
                    !pending.path.members.is_empty()
                }
                (Root::Free { globs, .. }, ReferenceKind::References) => !globs.is_empty(),
                (_, ReferenceKind::References) => false,
                (Root::Opaque, ReferenceKind::UsesType) => false,
                _ => !(pending.in_macro && matches!(root, Root::Free { .. } | Root::Opaque)),
            };
            if !keep {
                continue;
            }
            self.facts.references.push(ReferenceFact {
                kind: pending.kind,
                text: display_path(&pending.path, self.language),
                root,
                members: pending.path.members,
                source: pending.source,
                range: pending.range,
                in_macro: pending.in_macro,
            });
        }
        self.facts
            .references
            .sort_by_key(|r| (r.range.start, r.range.end, r.kind));
    }

    fn finish_types(&mut self) {
        for pending in std::mem::take(&mut self.types) {
            let ty = self.resolve_hint(&pending.hint, pending.scope, 0);
            self.facts.types.push(TypeFact {
                symbol: pending.symbol,
                field: pending.field,
                ty,
            });
        }
    }

    fn finish_exports(&mut self) {
        for pending in std::mem::take(&mut self.exports) {
            let fact = match pending {
                PendingExport::Ready(fact) => fact,
                PendingExport::Path(name, path, scope, range) => {
                    let target = if path.members.is_empty() {
                        // Both the type and the value side of a merged
                        // declaration are exported.
                        match &path.root {
                            RawRoot::Name(n) => match self.scopes.lookup(scope, n) {
                                Lookup::Found(_, decls) => bindings(decls),
                                Lookup::Missing(_) => Vec::new(),
                            },
                            _ => Vec::new(),
                        }
                    } else {
                        Vec::new()
                    };
                    for binding in &target {
                        if let Binding::Symbol(index) = binding {
                            self.facts.symbols[*index as usize].exported = true;
                        }
                    }
                    ExportFact {
                        name,
                        target: if target.is_empty() {
                            ExportTarget::Value
                        } else {
                            ExportTarget::Bound(target)
                        },
                        range,
                    }
                }
            };
            self.facts.exports.push(fact);
        }
    }

    fn finish_metrics(&mut self, rules: &MetricRules) {
        let ids: HashSet<usize> = self.nodes.iter().map(|(n, _)| n.id()).collect();
        for (index, (node, parameters)) in self.nodes.iter().enumerate() {
            let Some(parameters) = *parameters else {
                continue;
            };
            let measured = measure(*node, self.source, rules, &ids);
            let symbol = &mut self.facts.symbols[index];
            symbol.metrics = Some(FunctionMetrics {
                cyclomatic: measured.cyclomatic,
                lines: symbol.range.line_count(),
                max_nesting: measured.max_nesting,
                parameters,
            });
        }
    }

    fn finish_fingerprints(&mut self, root: Node<'t>) {
        let owners: HashMap<usize, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(index, (node, _))| (node.id(), index))
            .collect();
        let module = self.nodes.len();
        let mut hashes = vec![Fnv::new(); module + 1];
        let mut owner_stack = vec![module];
        let mut cursor = root.walk();
        'walk: loop {
            let node = cursor.node();
            let owner = owners
                .get(&node.id())
                .copied()
                .unwrap_or(*owner_stack.last().unwrap_or(&module));
            let kind = node.kind();
            let opaque = kind.contains("string") || kind.contains("comment");
            if kind == "block" {
                // Python blocks have no closing token, so leaves alone would
                // not notice a statement moving out of one.
                hashes[owner].write(b"<block>");
            }
            if !opaque && cursor.goto_first_child() {
                owner_stack.push(owner);
                continue;
            }
            if !kind.contains("comment") {
                hashes[owner].write(self.text(node).as_bytes());
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    break 'walk;
                }
                let owner = owner_stack.pop().unwrap_or(module);
                if cursor.node().kind() == "block" {
                    hashes[owner].write(b"</block>");
                }
            }
        }
        for (symbol, hash) in self.facts.symbols.iter_mut().zip(&hashes) {
            symbol.fingerprint = hash.finish();
        }
        self.facts.module_fingerprint = hashes[module].finish();
    }

    fn resolve_hint(&self, hint: &TypeHint, scope: ScopeId, depth: usize) -> TypeRef {
        TypeRef {
            root: self.resolve_root(&hint.path.root, scope, true, depth + 1),
            members: hint.path.members.clone(),
            evidence: hint.evidence.clone(),
        }
    }

    fn resolve_root(&self, root: &RawRoot, scope: ScopeId, wants_type: bool, depth: usize) -> Root {
        let name = match root {
            RawRoot::Name(name) => name,
            RawRoot::Import(index) => return Root::Bound(vec![Binding::Import(*index)]),
            RawRoot::SelfOf(index) => return Root::SelfOf(*index),
            RawRoot::SuperOf(index) => return Root::SuperOf(*index),
            RawRoot::Opaque => return Root::Opaque,
            RawRoot::Expression => return Root::Expression,
        };
        let (found_in, decls) = match self.scopes.lookup(scope, name) {
            Lookup::Found(id, decls) => (id, decls),
            Lookup::Missing(globs) => {
                return Root::Free {
                    name: name.clone(),
                    globs,
                };
            }
        };
        if let Some(Decl::SelfOf(index)) = decls.iter().find(|d| matches!(d, Decl::SelfOf(_))) {
            return Root::SelfOf(*index);
        }
        let bound = bindings(decls);
        if !bound.is_empty() {
            return Root::Bound(self.prefer_namespace(bound, wants_type));
        }
        match decls {
            [Decl::Local(Some(hint))] if depth < 4 => {
                Root::Typed(Box::new(self.resolve_hint(hint, found_in, depth)))
            }
            _ => Root::Opaque,
        }
    }

    /// A name can denote both a type and a value, as with a TypeScript
    /// interface and a constant. Usage decides which one is meant.
    fn prefer_namespace(&self, bound: Vec<Binding>, wants_type: bool) -> Vec<Binding> {
        if bound.len() < 2 {
            return bound;
        }
        let fits = |binding: &Binding| match binding {
            Binding::Import(_) => true,
            Binding::Symbol(index) => match self.facts.symbols[*index as usize].kind {
                SymbolKind::Interface | SymbolKind::TypeAlias | SymbolKind::Trait => wants_type,
                SymbolKind::Function
                | SymbolKind::Method
                | SymbolKind::Constant
                | SymbolKind::Variable
                | SymbolKind::Module => !wants_type,
                _ => true,
            },
        };
        let filtered: Vec<Binding> = bound.iter().copied().filter(|b| fits(b)).collect();
        if filtered.is_empty() { bound } else { filtered }
    }
}

fn bindings(decls: &[Decl]) -> Vec<Binding> {
    decls
        .iter()
        .filter_map(|decl| match decl {
            Decl::Symbol(index) => Some(Binding::Symbol(*index)),
            Decl::Import(index) => Some(Binding::Import(*index)),
            _ => None,
        })
        .collect()
}

fn display_path(path: &RawPath, language: Language) -> String {
    let root = match &path.root {
        RawRoot::Name(name) => name.as_str(),
        RawRoot::SelfOf(_) | RawRoot::Opaque if language.is_ecmascript() => "this",
        RawRoot::SelfOf(_) | RawRoot::Opaque => "self",
        RawRoot::SuperOf(_) => "super",
        RawRoot::Expression => "(…)",
        RawRoot::Import(_) => "",
    };
    let mut text = root.to_owned();
    for member in &path.members {
        if !text.is_empty() {
            text.push_str(language.separator());
        }
        text.push_str(member);
    }
    text
}

pub(crate) fn range(node: Node<'_>) -> SourceRange {
    let position = |p: tree_sitter::Point| Position {
        line: p.row as u32 + 1,
        column: p.column as u32 + 1,
    };
    SourceRange {
        start: position(node.start_position()),
        end: position(node.end_position()),
    }
}

/// Collapses whitespace and truncates on a character boundary.
pub(crate) fn condense(text: &str, limit: usize) -> String {
    let mut out = String::with_capacity(text.len().min(limit));
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > limit {
            let cut = (0..=limit)
                .rev()
                .find(|i| out.is_char_boundary(*i))
                .unwrap_or(0);
            out.truncate(cut);
            out.push('…');
            break;
        }
    }
    out
}

/// Keeps the first paragraph of a documentation comment.
pub(crate) fn summarize_doc<'a>(lines: impl Iterator<Item = &'a str>) -> Option<String> {
    let paragraph: Vec<&str> = lines
        .map(str::trim)
        .skip_while(|l| l.is_empty())
        .take_while(|l| !l.is_empty() && !l.starts_with('@'))
        .collect();
    let text = condense(&paragraph.join(" "), MAX_DOC);
    (!text.is_empty()).then_some(text)
}

fn collect_errors(root: Node<'_>, errors: &mut Vec<SourceRange>) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if errors.len() >= MAX_SYNTAX_ERRORS {
            break;
        }
        if node.is_error() || node.is_missing() {
            errors.push(range(node));
        } else if node.has_error() {
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
    }
    errors.sort();
}

/// FNV-1a. Fingerprints only signal edits between two versions of the same
/// symbol, so a small non-cryptographic hash is enough.
#[derive(Clone, Copy)]
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes.iter().chain(&[0xff]) {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn finish(self) -> String {
        format!("{:016x}", self.0)
    }
}
