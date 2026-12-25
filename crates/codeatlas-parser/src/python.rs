//! Python.

use crate::LanguageAdapter;
use crate::builder::{Builder, Context, NewSymbol, condense, summarize_doc};
use crate::metrics::MetricRules;
use crate::scope::{Decl, RawPath, RawRoot, Scopes, TypeHint};
use codeatlas_core::{
    Binding, ExportTarget, ImportKind, Language, ReferenceKind, SymbolKind, Visibility,
};
use tree_sitter::Node;

pub struct Python;

static RULES: MetricRules = MetricRules {
    decisions: &[
        "if_statement",
        "elif_clause",
        "for_statement",
        "while_statement",
        "except_clause",
        "conditional_expression",
        "case_clause",
        "for_in_clause",
        "if_clause",
    ],
    logical: &["boolean_operator"],
    logical_operators: &["and", "or"],
    nesting: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "try_statement",
        "with_statement",
        "match_statement",
    ],
    flat: &[],
};

impl LanguageAdapter for Python {
    fn grammar(&self, _: Language) -> tree_sitter::Language {
        tree_sitter_python::LANGUAGE.into()
    }

    fn metric_rules(&self) -> &'static MetricRules {
        &RULES
    }

    fn extract<'t>(&self, root: Node<'t>, b: &mut Builder<'t>) {
        visit_children(b, root, Context::root());
        apply_dunder_all(root, b);
        export_module_names(root, b);
    }
}

/// Every module-level name can be imported from outside, including names that
/// the module itself imported.
fn export_module_names<'t>(root: Node<'t>, b: &mut Builder<'t>) {
    for index in 0..b.facts.symbols.len() {
        if b.facts.symbols[index].parent.is_none() {
            let name = b.facts.symbols[index].name.clone();
            let target = ExportTarget::Bound(vec![Binding::Symbol(index as u32)]);
            b.export(&name, target, root);
        }
    }
    for index in 0..b.facts.imports.len() {
        let import = &b.facts.imports[index];
        if import.source.is_some() {
            continue;
        }
        if import.kind == ImportKind::Glob {
            b.export("*", ExportTarget::AllOf(index as u32), root);
        } else if let Some(local) = import.local.clone() {
            let target = ExportTarget::Bound(vec![Binding::Import(index as u32)]);
            b.export(&local, target, root);
        }
    }
}

/// `__all__` overrides the underscore convention when it is a plain literal.
fn apply_dunder_all(root: Node<'_>, b: &mut Builder<'_>) {
    let mut names: Option<Vec<String>> = None;
    let mut cursor = root.walk();
    for statement in root.named_children(&mut cursor) {
        let Some(assignment) = statement
            .named_child(0)
            .filter(|n| n.kind() == "assignment" && b.field_text(*n, "left") == Some("__all__"))
        else {
            continue;
        };
        if let Some(list) = assignment
            .child_by_field_name("right")
            .filter(|r| matches!(r.kind(), "list" | "tuple"))
        {
            let mut cursor = list.walk();
            names = Some(
                list.named_children(&mut cursor)
                    .filter(|n| n.kind() == "string")
                    .map(|n| b.text(n).trim_matches(['"', '\'']).to_owned())
                    .collect(),
            );
        }
    }
    if let Some(names) = names {
        for symbol in b.facts.symbols.iter_mut().filter(|s| s.parent.is_none()) {
            symbol.exported = names.contains(&symbol.name);
        }
    }
}

fn visit_children<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit(b, child, cx);
    }
}

fn visit_field<'t>(b: &mut Builder<'t>, node: Node<'t>, field: &str, cx: Context) {
    if let Some(child) = node.child_by_field_name(field) {
        visit(b, child, cx);
    }
}

fn visit<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    b.descend(|b| visit_node(b, node, cx));
}

fn visit_node<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    match node.kind() {
        "function_definition" => function(b, node, node, &[], cx),
        "class_definition" => class(b, node, node, cx),
        "decorated_definition" => decorated(b, node, cx),
        "import_statement" => import(b, node, cx),
        "import_from_statement" => import_from(b, node, cx),
        "future_import_statement" | "global_statement" | "nonlocal_statement" => {}
        "assignment" => assignment(b, node, cx),
        "named_expression" => {
            if let Some(name) = node.child_by_field_name("name") {
                let cx = cx.scoped(b.scopes.function_scope(cx.scope));
                bind(b, name, None, cx);
            }
            visit_field(b, node, "value", cx);
        }
        "call" => {
            if let Some(callee) = node.child_by_field_name("function") {
                name_or_visit(b, callee, ReferenceKind::Calls, node, cx);
            }
            visit_field(b, node, "arguments", cx);
        }
        "attribute" => name_or_visit(b, node, ReferenceKind::References, node, cx),
        "identifier" => {
            let path = RawPath::name(b.text(node));
            b.reference(ReferenceKind::References, path, node, cx);
        }
        "keyword_argument" => visit_field(b, node, "value", cx),
        "type" => type_expression(b, node, cx),
        "lambda" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, true));
            if let Some(list) = node.child_by_field_name("parameters") {
                parameters(b, list, false, cx);
            }
            visit_field(b, node, "body", cx);
        }
        "list_comprehension"
        | "set_comprehension"
        | "dictionary_comprehension"
        | "generator_expression" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            visit_children(b, node, cx);
        }
        "for_statement" | "for_in_clause" => {
            let left = node.child_by_field_name("left");
            if let Some(left) = left {
                bind(b, left, None, cx);
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if Some(child) != left {
                    visit(b, child, cx);
                }
            }
        }
        "as_pattern" => {
            let target = node.child_by_field_name("alias");
            let value = node.named_child(0);
            let hint = value.and_then(|v| construction_hint(b, v, cx));
            if let Some(value) = value {
                visit(b, value, cx);
            }
            if let Some(name) = target.and_then(|t| t.named_child(0)) {
                bind(b, name, hint, cx);
            }
        }
        "case_pattern" => case_pattern(b, node, cx),
        _ => visit_children(b, node, cx),
    }
}

/// Bare names in a pattern capture; dotted names and class patterns refer.
fn case_pattern<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut stack = vec![node];
    while let Some(current) = stack.pop() {
        let mut skip = 0;
        match current.kind() {
            "class_pattern" => {
                if let Some(class) = current.named_child(0) {
                    visit_dotted(b, class, cx);
                }
                skip = 1;
            }
            "dotted_name" => {
                if current.named_child_count() == 1 {
                    if let Some(name) = current.named_child(0) {
                        bind(b, name, None, cx);
                    }
                } else {
                    visit_dotted(b, current, cx);
                }
                continue;
            }
            _ => {}
        }
        let mut cursor = current.walk();
        stack.extend(current.named_children(&mut cursor).skip(skip));
    }
}

fn visit_dotted<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let parts = b.text(node).split('.').map(str::to_owned).collect();
    if let Some(path) = RawPath::segments(parts) {
        b.reference(ReferenceKind::References, path, node, cx);
    }
}

fn is_private(name: &str) -> bool {
    name.starts_with('_') && !(name.starts_with("__") && name.ends_with("__"))
}

fn visibility(name: &str) -> Visibility {
    if is_private(name) {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

fn decorated<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(definition) = node.child_by_field_name("definition") else {
        return;
    };
    let mut cursor = node.walk();
    let decorators: Vec<_> = node
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "decorator")
        .collect();
    let names: Vec<&str> = decorators
        .iter()
        .map(|d| b.text(*d).trim_start_matches('@').trim())
        .collect();
    let before = b.facts.symbols.len();
    if definition.kind() == "class_definition" {
        class(b, definition, node, cx);
    } else {
        function(b, definition, node, &names, cx);
    }
    // The decorator wraps the definition, so the dependency is the symbol's.
    let cx = if before < b.facts.symbols.len() {
        cx.owned(before as u32)
    } else {
        cx
    };
    for decorator in decorators {
        visit_children(b, decorator, cx);
    }
}

fn function<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    outer: Node<'t>,
    decorators: &[&str],
    cx: Context,
) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let in_class = cx.owner.is_some() && cx.owner == cx.receiver;
    let body = node.child_by_field_name("body");
    let list = node.child_by_field_name("parameters");
    let has_receiver = in_class && !decorators.contains(&"staticmethod");
    let is_overload = decorators
        .iter()
        .any(|d| *d == "overload" || d.ends_with(".overload"));

    let symbol = (!is_overload).then(|| {
        let count = list.map_or(0, |l| {
            let mut cursor = l.walk();
            l.named_children(&mut cursor)
                .filter(|p| !p.kind().ends_with("separator") && p.kind() != "comment")
                .count() as u32
        });
        let doc = body.and_then(|n| docstring(b, n));
        let symbol = b.add_symbol(NewSymbol {
            name: name.to_owned(),
            kind: if in_class {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            },
            node: outer,
            body,
            parent: cx.owner,
            visibility: visibility(name),
            exported: cx.owner.is_none() && !is_private(name),
            doc,
            // The receiver is not something a caller passes.
            parameters: Some(count.saturating_sub(u32::from(has_receiver))),
        });
        if !in_class {
            b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
        }
        symbol
    });

    let mut inner = cx.scoped(b.scopes.push(cx.scope, true));
    inner.owner = symbol.or(cx.owner);
    if let Some(list) = list {
        parameters(b, list, has_receiver, inner);
    }
    visit_field(b, node, "return_type", inner);
    if let Some(body) = body {
        visit_children(b, body, inner);
    }
}

fn parameters<'t>(b: &mut Builder<'t>, list: Node<'t>, has_receiver: bool, cx: Context) {
    let mut cursor = list.walk();
    for (index, parameter) in list.named_children(&mut cursor).enumerate() {
        let name = match parameter.kind() {
            "typed_parameter" => parameter.named_child(0),
            "default_parameter" | "typed_default_parameter" => {
                parameter.child_by_field_name("name")
            }
            _ => Some(parameter),
        };
        let annotation = parameter.child_by_field_name("type");
        if let Some(name) = name {
            match cx.receiver.filter(|_| index == 0 && has_receiver) {
                Some(class) => {
                    let text = b.text(name);
                    b.scopes.declare(cx.scope, text, Decl::SelfOf(class));
                }
                None => {
                    let hint = annotation.and_then(|t| annotation_hint(b, t));
                    bind(b, name, hint, cx);
                }
            }
        }
        if let Some(annotation) = annotation {
            visit(b, annotation, cx);
        }
        visit_field(b, parameter, "value", cx);
    }
}

fn class<'t>(b: &mut Builder<'t>, node: Node<'t>, outer: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let body = node.child_by_field_name("body");
    let doc = body.and_then(|n| docstring(b, n));
    let symbol = b.add_symbol(NewSymbol {
        name: name.to_owned(),
        kind: SymbolKind::Class,
        node: outer,
        body,
        parent: cx.owner,
        visibility: visibility(name),
        exported: cx.owner.is_none() && !is_private(name),
        doc,
        parameters: None,
    });
    let nested_in_class = cx.owner.is_some() && cx.owner == cx.receiver;
    if !nested_in_class {
        b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    }
    let inner = cx.within_type(symbol);
    if let Some(bases) = node.child_by_field_name("superclasses") {
        let mut cursor = bases.walk();
        for base in bases.named_children(&mut cursor) {
            match base.kind() {
                "identifier" | "attribute" => {
                    name_or_visit(b, base, ReferenceKind::Extends, base, inner);
                }
                // `Generic[T]`, `Base[int]`
                "subscript" => {
                    if let Some(value) = base.child_by_field_name("value") {
                        name_or_visit(b, value, ReferenceKind::Extends, base, inner);
                    }
                    let mut cursor = base.walk();
                    for argument in base.children_by_field_name("subscript", &mut cursor) {
                        type_expression(b, argument, inner);
                    }
                }
                _ => visit(b, base, inner),
            }
        }
    }
    if let Some(body) = body {
        visit_children(b, body, inner);
    }
}

fn docstring(b: &Builder<'_>, body: Node<'_>) -> Option<String> {
    let first = body.named_child(0)?;
    let string = if first.kind() == "string" {
        first
    } else {
        first.named_child(0).filter(|n| n.kind() == "string")?
    };
    let text = b
        .text(string)
        .trim_start_matches(['r', 'R', 'u', 'U'])
        .trim_matches(['"', '\'']);
    summarize_doc(text.lines())
}

fn import<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut cursor = node.walk();
    for item in node.named_children(&mut cursor) {
        match item.kind() {
            "aliased_import" => {
                let (Some(module), Some(alias)) =
                    (b.field_text(item, "name"), b.field_text(item, "alias"))
                else {
                    continue;
                };
                let import = b.add_import(module, ImportKind::Namespace, Some(alias), item, cx);
                mark_type_checking(b, import, node);
                b.scopes.declare(cx.scope, alias, Decl::Import(import));
            }
            "dotted_name" => {
                let module = b.text(item);
                let first = module.split('.').next().unwrap_or(module);
                // `import a.b` loads `a.b` but binds only `a`.
                if first != module {
                    let import = b.add_import(module, ImportKind::SideEffect, None, item, cx);
                    mark_type_checking(b, import, node);
                }
                let import = b.add_import(first, ImportKind::Namespace, Some(first), item, cx);
                mark_type_checking(b, import, node);
                b.scopes.declare(cx.scope, first, Decl::Import(import));
            }
            _ => {}
        }
    }
}

fn import_from<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(module_node) = node.child_by_field_name("module_name") else {
        return;
    };
    let module: String = b.text(module_node).split_whitespace().collect();
    let mut cursor = node.walk();
    for item in node.named_children(&mut cursor) {
        if item == module_node {
            continue;
        }
        let (name, alias) = match item.kind() {
            "wildcard_import" => {
                let import = b.add_import(module.as_str(), ImportKind::Glob, None, item, cx);
                mark_type_checking(b, import, node);
                b.scopes.add_glob(cx.scope, import);
                continue;
            }
            "aliased_import" => (b.field_text(item, "name"), b.field_text(item, "alias")),
            "dotted_name" => (Some(b.text(item)), None),
            _ => continue,
        };
        let Some(name) = name else { continue };
        let local = alias.unwrap_or(name);
        let kind = ImportKind::Named(name.to_owned());
        let import = b.add_import(module.as_str(), kind, Some(local), item, cx);
        mark_type_checking(b, import, node);
        b.scopes.declare(cx.scope, local, Decl::Import(import));
    }
}

fn mark_type_checking(b: &mut Builder<'_>, import: u32, node: Node<'_>) {
    let guarded = node
        .parent()
        .and_then(|block| block.parent())
        .filter(|n| n.kind() == "if_statement")
        .and_then(|n| b.field_text(n, "condition"))
        .is_some_and(|c| c == "TYPE_CHECKING" || c == "typing.TYPE_CHECKING");
    b.import_mut(import).type_only = guarded;
}

fn assignment<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(left) = node.child_by_field_name("left") else {
        return;
    };
    let right = node.child_by_field_name("right");
    let annotation = node.child_by_field_name("type");
    let hint = annotation
        .and_then(|t| annotation_hint(b, t))
        .or_else(|| right.and_then(|r| construction_hint(b, r, cx)));
    let mut inner = cx;

    match left.kind() {
        "identifier" if cx.owner.is_none() && cx.scope == Scopes::ROOT => {
            inner = cx.owned(module_variable(b, node, left, right, hint, cx));
        }
        // Class attributes are reachable through the type, not by bare name.
        "identifier" if cx.owner.is_some() && cx.owner == cx.receiver => {
            if let (Some(class), Some(hint)) = (cx.receiver, hint) {
                let field = b.text(left);
                b.add_type(class, Some(field), hint, cx.scope);
            }
        }
        "attribute" => {
            let path = expression_path(b, left, cx);
            // `self.repo = repo` gives the field the parameter's type.
            let copied = right
                .filter(|r| r.kind() == "identifier")
                .map(|r| TypeHint {
                    path: RawPath::name(b.text(r)),
                    evidence: format!("assigned from `{}`", b.text(r)),
                });
            let hint = hint.or(copied);
            if let (RawRoot::Name(object), [field], Some(hint)) =
                (&path.root, path.members.as_slice(), hint)
            {
                let class = b
                    .scopes
                    .declared(cx.scope, object)
                    .iter()
                    .find_map(|d| match d {
                        Decl::SelfOf(index) => Some(*index),
                        _ => None,
                    });
                if let Some(class) = class {
                    b.add_type(class, Some(field), hint, cx.scope);
                }
            }
            visit(b, left, cx);
        }
        _ => bind(b, left, hint, cx),
    }
    if let Some(annotation) = annotation {
        visit(b, annotation, inner);
    }
    if let Some(right) = right {
        visit(b, right, inner);
    }
}

/// Returns the symbol for a module-level assignment, creating it on the first
/// one.
fn module_variable<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    left: Node<'t>,
    right: Option<Node<'t>>,
    hint: Option<TypeHint>,
    cx: Context,
) -> u32 {
    let name = b.text(left);
    let existing = b
        .scopes
        .declared(cx.scope, name)
        .iter()
        .find_map(|d| match d {
            Decl::Symbol(index) => Some(*index),
            _ => None,
        });
    if let Some(symbol) = existing {
        return symbol;
    }
    let is_constant =
        name.chars().any(char::is_alphabetic) && !name.chars().any(char::is_lowercase);
    let symbol = b.add_symbol(NewSymbol {
        name: name.to_owned(),
        kind: if is_constant {
            SymbolKind::Constant
        } else {
            SymbolKind::Variable
        },
        node,
        body: right,
        parent: None,
        visibility: visibility(name),
        exported: !is_private(name),
        doc: None,
        parameters: None,
    });
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    if let Some(hint) = hint {
        b.add_type(symbol, None, hint, cx.scope);
    }
    symbol
}

/// Declares the names bound by an assignment target or parameter.
fn bind<'t>(b: &mut Builder<'t>, node: Node<'t>, hint: Option<TypeHint>, cx: Context) {
    match node.kind() {
        "identifier" => {
            let name = b.text(node);
            // Rebinding a module-level symbol inside a block keeps the symbol.
            let is_symbol = b
                .scopes
                .declared(cx.scope, name)
                .iter()
                .any(|d| matches!(d, Decl::Symbol(_)));
            if is_symbol {
                return;
            }
            if cx.owner.is_none() && cx.scope == Scopes::ROOT {
                // Unpacking and loops also define importable names.
                module_variable(b, node, node, None, hint, cx);
            } else {
                b.scopes.declare(cx.scope, name, Decl::Local(hint));
            }
        }
        "attribute" | "subscript" => visit(b, node, cx),
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                b.descend(|b| bind(b, child, None, cx));
            }
        }
    }
}

fn expression_path(b: &Builder<'_>, node: Node<'_>, cx: Context) -> RawPath {
    let mut members = Vec::new();
    let mut node = node;
    while node.kind() == "attribute" {
        let (Some(object), Some(attribute)) = (
            node.child_by_field_name("object"),
            node.child_by_field_name("attribute"),
        ) else {
            return RawPath::expression();
        };
        members.push(b.text(attribute).to_owned());
        node = object;
    }
    members.reverse();
    let is_super = node.kind() == "call" && b.field_text(node, "function") == Some("super");
    let root = match node.kind() {
        "identifier" => RawRoot::Name(b.text(node).to_owned()),
        _ if is_super => cx.receiver.map_or(RawRoot::Opaque, RawRoot::SuperOf),
        _ => {
            let last = members.pop();
            return RawPath {
                root: RawRoot::Expression,
                members: last.into_iter().collect(),
            };
        }
    };
    RawPath { root, members }
}

fn name_or_visit<'t>(
    b: &mut Builder<'t>,
    expression: Node<'t>,
    kind: ReferenceKind,
    site: Node<'t>,
    cx: Context,
) {
    let path = expression_path(b, expression, cx);
    if path.root != RawRoot::Expression {
        return b.reference(kind, path, site, cx);
    }
    if !path.members.is_empty() {
        b.reference(kind, path, site, cx);
    }
    let mut inner = expression;
    while inner.kind() == "attribute" {
        match inner.child_by_field_name("object") {
            Some(object) => inner = object,
            None => return,
        }
    }
    visit(b, inner, cx);
}

/// Annotations are ordinary expressions, but the names in them are types, and
/// strings hold forward references.
fn type_expression<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    match node.kind() {
        "identifier" | "attribute" => {
            let path = expression_path(b, node, cx);
            if matches!(path.root, RawRoot::Name(_)) {
                b.reference(ReferenceKind::UsesType, path, node, cx);
            }
        }
        "string" => {
            if let Some(path) = forward_reference(b.text(node)) {
                b.reference(ReferenceKind::UsesType, path, node, cx);
            }
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                b.descend(|b| type_expression(b, child, cx));
            }
        }
    }
}

fn forward_reference(text: &str) -> Option<RawPath> {
    let name = text.trim_matches(['"', '\'']);
    let is_path = !name.is_empty()
        && name
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_'));
    is_path
        .then(|| RawPath::segments(name.split('.').map(str::to_owned).collect()))
        .flatten()
}

/// Finds the single class an annotation denotes, seeing through `Optional[X]`
/// and `X | None`.
fn annotation_path(b: &Builder<'_>, node: Node<'_>) -> Option<RawPath> {
    match node.kind() {
        "type" | "type_parameter" => annotation_path(b, node.named_child(0)?),
        "identifier" | "attribute" => {
            let parts = b.text(node).split('.').map(str::to_owned).collect();
            RawPath::segments(parts)
        }
        "string" => forward_reference(b.text(node)),
        "generic_type" | "subscript" => {
            let base = b.text(node.named_child(0)?);
            if base == "Optional" || base == "typing.Optional" {
                annotation_path(b, node.named_child(1)?)
            } else {
                RawPath::segments(base.split('.').map(str::to_owned).collect())
            }
        }
        "binary_operator" => {
            let left = node.child_by_field_name("left")?;
            let right = node.child_by_field_name("right")?;
            match (b.text(left), b.text(right)) {
                (_, "None") => annotation_path(b, left),
                ("None", _) => annotation_path(b, right),
                _ => None,
            }
        }
        _ => None,
    }
}

fn annotation_hint(b: &Builder<'_>, node: Node<'_>) -> Option<TypeHint> {
    Some(TypeHint {
        path: annotation_path(b, node)?,
        evidence: format!("annotated as `{}`", condense(b.text(node), 60)),
    })
}

/// `x = Name(…)`. The linker confirms that the callee is a class before
/// treating it as the type of `x`.
fn construction_hint(b: &Builder<'_>, value: Node<'_>, cx: Context) -> Option<TypeHint> {
    if value.kind() != "call" {
        return None;
    }
    let callee = value.child_by_field_name("function")?;
    let path = expression_path(b, callee, cx);
    matches!(path.root, RawRoot::Name(_)).then(|| TypeHint {
        path,
        evidence: format!("constructed with `{}(…)`", b.text(callee)),
    })
}
