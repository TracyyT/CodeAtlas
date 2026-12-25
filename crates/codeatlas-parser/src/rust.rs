//! Rust.
//!
//! Macros are not expanded. Calls written inside macro arguments are recovered
//! from the raw tokens and flagged as such.

use crate::LanguageAdapter;
use crate::builder::{Builder, Context, NewSymbol, condense, summarize_doc};
use crate::metrics::MetricRules;
use crate::scope::{Decl, Lookup, RawPath, RawRoot, TypeHint};
use codeatlas_core::{
    Binding, ExportTarget, ImportKind, Language, ReferenceKind, SymbolKind, Visibility,
};
use tree_sitter::Node;

pub struct Rust;

static RULES: MetricRules = MetricRules {
    decisions: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "loop_expression",
        "match_arm",
    ],
    logical: &["binary_expression"],
    logical_operators: &["&&", "||"],
    nesting: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "loop_expression",
        "match_expression",
    ],
    flat: &[("if_expression", "else_clause")],
};

impl LanguageAdapter for Rust {
    fn grammar(&self, _: Language) -> tree_sitter::Language {
        tree_sitter_rust::LANGUAGE.into()
    }

    fn metric_rules(&self) -> &'static MetricRules {
        &RULES
    }

    fn extract<'t>(&self, root: Node<'t>, b: &mut Builder<'t>) {
        items(b, root, Context::root());
        for index in 0..b.facts.symbols.len() {
            let symbol = &b.facts.symbols[index];
            if symbol.parent.is_none() {
                let name = symbol.name.clone();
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
                if import.reexport {
                    b.export("*", ExportTarget::AllOf(index as u32), root);
                }
            } else if let Some(local) = import.local.clone() {
                let target = ExportTarget::Bound(vec![Binding::Import(index as u32)]);
                b.export(&local, target, root);
            }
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

/// Visits a module or block body. Types are declared first because `impl`
/// blocks may appear before the type they extend.
fn items<'t>(b: &mut Builder<'t>, container: Node<'t>, cx: Context) {
    let mut cursor = container.walk();
    for item in container.named_children(&mut cursor) {
        let kind = match item.kind() {
            "struct_item" | "union_item" => SymbolKind::Struct,
            "enum_item" => SymbolKind::Enum,
            "trait_item" => SymbolKind::Trait,
            "type_item" => SymbolKind::TypeAlias,
            _ => continue,
        };
        if let Some(name) = b.field_text(item, "name") {
            let body = item
                .child_by_field_name("body")
                .or_else(|| item.child_by_field_name("type"));
            let symbol = declare(b, name, kind, item, body, None, cx);
            b.hoisted.insert(item.id(), symbol);
        }
    }
    visit_children(b, container, cx);
}

fn declare<'t>(
    b: &mut Builder<'t>,
    name: &str,
    kind: SymbolKind,
    node: Node<'t>,
    body: Option<Node<'t>>,
    parameters: Option<u32>,
    cx: Context,
) -> u32 {
    let symbol = add_item(b, name, kind, node, body, parameters, cx);
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    symbol
}

fn add_item<'t>(
    b: &mut Builder<'t>,
    name: &str,
    kind: SymbolKind,
    node: Node<'t>,
    body: Option<Node<'t>>,
    parameters: Option<u32>,
    cx: Context,
) -> u32 {
    let visibility = visibility(b, node);
    let doc = doc_comment(b, node);
    b.add_symbol(NewSymbol {
        name: name.to_owned(),
        kind,
        node,
        body,
        parent: cx.owner,
        visibility,
        exported: visibility == Visibility::Public,
        doc,
        parameters,
    })
}

fn visibility(b: &Builder<'_>, node: Node<'_>) -> Visibility {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|c| c.kind() == "visibility_modifier")
        .map_or(Visibility::Private, |modifier| {
            if b.text(modifier) == "pub" {
                Visibility::Public
            } else {
                Visibility::Internal
            }
        })
}

fn doc_comment(b: &Builder<'_>, node: Node<'_>) -> Option<String> {
    let mut lines = Vec::new();
    let mut previous = node.prev_named_sibling();
    while let Some(sibling) = previous {
        match sibling.kind() {
            "attribute_item" => {}
            "line_comment" => match b.text(sibling).strip_prefix("///") {
                Some(line) => lines.push(line),
                None => break,
            },
            _ => break,
        }
        previous = sibling.prev_named_sibling();
    }
    summarize_doc(lines.into_iter().rev())
}

fn visit_node<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    match node.kind() {
        "function_item" | "function_signature_item" => {
            if let Some(name) = b.field_text(node, "name") {
                let body = node.child_by_field_name("body");
                let count = Some(parameter_count(node));
                let symbol = declare(b, name, SymbolKind::Function, node, body, count, cx);
                callable(b, node, symbol, cx);
            }
        }
        "struct_item" | "union_item" | "enum_item" | "trait_item" | "type_item" => {
            type_item(b, node, cx);
        }
        "impl_item" => implementation(b, node, cx),
        "mod_item" => module(b, node, cx),
        "use_declaration" => use_declaration(b, node, cx),
        "const_item" | "static_item" => constant(b, node, cx),
        "macro_definition" => {
            if let Some(name) = b.field_text(node, "name") {
                let name = format!("{name}!");
                declare(b, &name, SymbolKind::Function, node, None, None, cx);
            }
        }
        "block" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            items(b, node, cx);
        }
        // Bindings from `if let` and `while let` reach the body but not beyond.
        "if_expression" | "while_expression" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            visit_children(b, node, cx);
        }
        "let_declaration" => {
            let value = node.child_by_field_name("value");
            let hint = node
                .child_by_field_name("type")
                .and_then(|t| annotation_hint(b, t, cx))
                .or_else(|| value.and_then(|v| construction_hint(b, v, cx)));
            if let Some(name) = node.child_by_field_name("pattern") {
                pattern(b, name, hint, cx);
            }
            visit_field(b, node, "type", cx);
            visit_field(b, node, "value", cx);
            visit_field(b, node, "alternative", cx);
        }
        "let_condition" => {
            if let Some(target) = node.child_by_field_name("pattern") {
                pattern(b, target, None, cx);
            }
            visit_field(b, node, "value", cx);
        }
        "for_expression" => {
            visit_field(b, node, "value", cx);
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            if let Some(target) = node.child_by_field_name("pattern") {
                pattern(b, target, None, cx);
            }
            visit_field(b, node, "body", cx);
        }
        "match_arm" => match_arm(b, node, cx),
        "closure_expression" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            if let Some(list) = node.child_by_field_name("parameters") {
                parameters(b, list, cx);
            }
            visit_field(b, node, "return_type", cx);
            visit_field(b, node, "body", cx);
        }
        "call_expression" => {
            if let Some(function) = node.child_by_field_name("function") {
                name_or_visit(b, function, ReferenceKind::Calls, node, cx);
            }
            visit_field(b, node, "arguments", cx);
        }
        "generic_function" | "field_expression" => {
            name_or_visit(b, node, ReferenceKind::References, node, cx);
        }
        "struct_expression" => {
            if let Some(name) = node.child_by_field_name("name")
                && let Some(path) = type_path(b, name, cx)
            {
                b.reference(ReferenceKind::Instantiates, path, node, cx);
            }
            visit_field(b, node, "body", cx);
        }
        "field_initializer" => visit_field(b, node, "value", cx),
        "identifier" | "shorthand_field_identifier" => {
            let path = RawPath::name(b.text(node));
            b.reference(ReferenceKind::References, path, node, cx);
        }
        "scoped_identifier" => {
            let path = scoped_path(b, node, node, cx);
            b.reference(ReferenceKind::References, path, node, cx);
        }
        "type_identifier" | "scoped_type_identifier" => {
            if let Some(path) = type_path(b, node, cx)
                && !matches!(path.root, RawRoot::SelfOf(_))
            {
                b.reference(ReferenceKind::UsesType, path, node, cx);
            }
        }
        "macro_invocation" => {
            if let Some(name) = b.field_text(node, "macro") {
                let path = RawPath::name(format!("{name}!"));
                b.reference(ReferenceKind::References, path, node, cx);
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "token_tree" {
                    macro_tokens(b, child, cx);
                }
            }
        }
        "attribute_item" | "inner_attribute_item" | "visibility_modifier" => {}
        _ => visit_children(b, node, cx),
    }
}

fn constant<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let mut inner = cx;
    if name != "_" {
        let value = node.child_by_field_name("value");
        let symbol = declare(b, name, SymbolKind::Constant, node, value, None, cx);
        let hint = node
            .child_by_field_name("type")
            .and_then(|t| annotation_hint(b, t, cx));
        if let Some(hint) = hint {
            b.add_type(symbol, None, hint, cx.scope);
        }
        inner = cx.owned(symbol);
    }
    visit_field(b, node, "type", inner);
    visit_field(b, node, "value", inner);
}

fn match_arm<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let cx = cx.scoped(b.scopes.push(cx.scope, false));
    if let Some(target) = node.child_by_field_name("pattern") {
        let condition = target.child_by_field_name("condition");
        let mut cursor = target.walk();
        for part in target.named_children(&mut cursor) {
            if Some(part) != condition {
                pattern(b, part, None, cx);
            }
        }
        if let Some(condition) = condition {
            visit(b, condition, cx);
        }
    }
    visit_field(b, node, "value", cx);
}

fn parameter_count(function: Node<'_>) -> u32 {
    function
        .child_by_field_name("parameters")
        .map_or(0, |list| {
            let mut cursor = list.walk();
            list.named_children(&mut cursor)
                .filter(|p| p.kind() == "parameter")
                .count() as u32
        })
}

fn callable<'t>(b: &mut Builder<'t>, node: Node<'t>, symbol: u32, outer: Context) {
    let cx = outer.owned(symbol).scoped(b.scopes.push(outer.scope, true));
    type_parameters(b, node, cx);
    if let Some(list) = node.child_by_field_name("parameters") {
        parameters(b, list, cx);
    }
    visit_field(b, node, "return_type", cx);
    visit_field(b, node, "body", cx);
    where_clause(b, node, cx);
}

fn where_clause<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "where_clause" {
            visit(b, child, cx);
        }
    }
}

fn type_parameters<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(list) = node.child_by_field_name("type_parameters") else {
        return;
    };
    let mut cursor = list.walk();
    for parameter in list.named_children(&mut cursor) {
        let name = b
            .field_text(parameter, "name")
            .or_else(|| (parameter.kind() == "type_identifier").then(|| b.text(parameter)));
        if let Some(name) = name {
            b.scopes.declare(cx.scope, name, Decl::Local(None));
        }
        visit_field(b, parameter, "bounds", cx);
        visit_field(b, parameter, "type", cx);
        visit_field(b, parameter, "default_type", cx);
    }
}

fn parameters<'t>(b: &mut Builder<'t>, list: Node<'t>, cx: Context) {
    let mut cursor = list.walk();
    for parameter in list.named_children(&mut cursor) {
        match parameter.kind() {
            "parameter" => {
                let ty = parameter.child_by_field_name("type");
                let hint = ty.and_then(|t| annotation_hint(b, t, cx));
                if let Some(name) = parameter.child_by_field_name("pattern") {
                    pattern(b, name, hint, cx);
                }
                if let Some(ty) = ty {
                    visit(b, ty, cx);
                }
            }
            "self_parameter" | "attribute_item" => {}
            _ => pattern(b, parameter, None, cx),
        }
    }
}

/// Declares names bound by a pattern and records the types it mentions.
fn pattern<'t>(b: &mut Builder<'t>, node: Node<'t>, hint: Option<TypeHint>, cx: Context) {
    match node.kind() {
        "identifier" | "shorthand_field_identifier" => {
            let name = b.text(node);
            // An uppercase identifier in a pattern names a constant or unit
            // variant; the compiler warns about binding one.
            if name.starts_with(char::is_uppercase) {
                visit(b, node, cx);
            } else {
                b.scopes.declare(cx.scope, name, Decl::Local(hint));
            }
        }
        "scoped_identifier" => visit(b, node, cx),
        "tuple_struct_pattern" | "struct_pattern" => {
            let ty = node.child_by_field_name("type");
            if let Some(path) = ty.and_then(|t| type_path(b, t, cx)) {
                b.reference(ReferenceKind::References, path, node, cx);
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if Some(child) != ty {
                    b.descend(|b| pattern(b, child, None, cx));
                }
            }
        }
        "field_pattern" => {
            let inner = node
                .child_by_field_name("pattern")
                .or_else(|| node.child_by_field_name("name"));
            if let Some(inner) = inner {
                b.descend(|b| pattern(b, inner, None, cx));
            }
        }
        "mut_pattern" | "ref_pattern" | "reference_pattern" => {
            let mut cursor = node.walk();
            if let Some(inner) = node.named_children(&mut cursor).last() {
                b.descend(|b| pattern(b, inner, hint, cx));
            }
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                b.descend(|b| pattern(b, child, None, cx));
            }
        }
    }
}

fn type_item<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    // Associated types inside traits and impls are not hoisted or tracked.
    let Some(&symbol) = b.hoisted.get(&node.id()) else {
        return visit_field(b, node, "type", cx);
    };
    let inner = cx
        .within_type(symbol)
        .scoped(b.scopes.push(cx.scope, false));
    type_parameters(b, node, inner);
    where_clause(b, node, inner);
    if let Some(bounds) = node.child_by_field_name("bounds") {
        let mut cursor = bounds.walk();
        for bound in bounds.named_children(&mut cursor) {
            if let Some(path) = type_path(b, bound, inner) {
                b.reference(ReferenceKind::Extends, path, bound, inner);
            }
        }
    }
    visit_field(b, node, "type", inner);
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    if node.kind() == "trait_item" {
        return members(b, body, symbol, true, inner);
    }
    let mut cursor = body.walk();
    for field in body.named_children(&mut cursor) {
        if field.kind() == "field_declaration"
            && let Some(name) = b.field_text(field, "name")
            && let Some(ty) = field.child_by_field_name("type")
            && let Some(hint) = annotation_hint(b, ty, inner)
        {
            b.add_type(symbol, Some(name), hint, inner.scope);
        }
        visit(b, field, inner);
    }
}

fn members<'t>(b: &mut Builder<'t>, body: Node<'t>, owner: u32, public: bool, cx: Context) {
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        let name = b.field_text(member, "name");
        match (member.kind(), name) {
            ("function_item" | "function_signature_item", Some(name)) => {
                let body = member.child_by_field_name("body");
                let count = Some(parameter_count(member));
                let symbol = add_item(b, name, SymbolKind::Method, member, body, count, cx);
                if public {
                    b.facts.symbols[symbol as usize].visibility = Visibility::Public;
                }
                callable(b, member, symbol, cx);
            }
            ("const_item", Some(name)) => {
                let value = member.child_by_field_name("value");
                let symbol = add_item(b, name, SymbolKind::Constant, member, value, None, cx);
                visit_field(b, member, "type", cx.owned(symbol));
                visit_field(b, member, "value", cx.owned(symbol));
            }
            _ => visit(b, member, cx.owned(owner)),
        }
    }
}

fn implementation<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(ty) = node.child_by_field_name("type") else {
        return;
    };
    let local_type = match type_path(b, ty, cx) {
        Some(RawPath {
            root: RawRoot::Name(name),
            members,
        }) if members.is_empty() => match b.scopes.lookup(cx.scope, &name) {
            Lookup::Found(_, decls) => decls.iter().find_map(|d| match d {
                Decl::Symbol(index) => Some(*index),
                _ => None,
            }),
            Lookup::Missing(_) => None,
        },
        _ => None,
    };
    let scope = b.scopes.push(cx.scope, false);
    let inner = local_type
        .map_or(cx, |symbol| cx.within_type(symbol))
        .scoped(scope);
    type_parameters(b, node, inner);
    where_clause(b, node, inner);
    let trait_node = node.child_by_field_name("trait");
    if let Some(trait_node) = trait_node {
        if let Some(path) = type_path(b, trait_node, inner) {
            b.reference(ReferenceKind::Implements, path, trait_node, inner);
        }
        visit_field(b, trait_node, "type_arguments", inner);
    }
    if local_type.is_none() {
        visit(b, ty, inner);
    }
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    if let Some(symbol) = local_type {
        return members(b, body, symbol, trait_node.is_some(), inner);
    }
    // The type lives in another file. Its methods stay navigable under a
    // qualified name but cannot be reached through the type.
    let type_name = condense(b.text(ty), 60);
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match b.field_text(member, "name") {
            Some(name) if member.kind() == "function_item" => {
                let body = member.child_by_field_name("body");
                let count = Some(parameter_count(member));
                let name = format!("{type_name}::{name}");
                let symbol = add_item(b, &name, SymbolKind::Method, member, body, count, inner);
                callable(b, member, symbol, inner);
            }
            _ => visit(b, member, inner),
        }
    }
}

fn module<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let Some(body) = node.child_by_field_name("body") else {
        let mut path = inline_modules(b, cx);
        path.push(name.to_owned());
        let specifier = path.join("::");
        let kind = ImportKind::ModuleDeclaration;
        let import = b.add_import(specifier, kind, Some(name), node, cx);
        b.import_mut(import).reexport = visibility(b, node) == Visibility::Public;
        b.scopes.declare(cx.scope, name, Decl::Import(import));
        return;
    };
    let symbol = declare(b, name, SymbolKind::Module, node, Some(body), None, cx);
    let scope = b.scopes.push_opaque(cx.scope);
    let mut inner = cx.owned(symbol).scoped(scope);
    inner.receiver = None;
    items(b, body, inner);
}

/// Names of the inline modules around the current position.
fn inline_modules(b: &Builder<'_>, cx: Context) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = cx.owner;
    while let Some(index) = current {
        let symbol = &b.facts.symbols[index as usize];
        if symbol.kind == SymbolKind::Module {
            names.push(symbol.name.clone());
        }
        current = symbol.parent;
    }
    names.reverse();
    names
}

/// Rewrites `self` and `super` relative to the file's own module, hiding
/// inline modules from the linker.
fn file_relative(b: &Builder<'_>, mut segments: Vec<String>, cx: Context) -> Vec<String> {
    let mut inline = inline_modules(b, cx);
    let first = segments.first().map(String::as_str);
    if inline.is_empty() || !matches!(first, Some("self" | "super")) {
        return segments;
    }
    if first == Some("self") {
        segments.remove(0);
    }
    while segments.first().is_some_and(|s| s == "super") && inline.pop().is_some() {
        segments.remove(0);
    }
    if segments.first().is_none_or(|s| s != "super") {
        inline.insert(0, "self".into());
    }
    inline.extend(segments);
    inline
}

struct UseItem<'t> {
    segments: Vec<String>,
    alias: Option<&'t str>,
    glob: bool,
    node: Node<'t>,
}

fn use_declaration<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(argument) = node.child_by_field_name("argument") else {
        return;
    };
    let reexport = visibility(b, node) != Visibility::Private;
    let mut found = Vec::new();
    flatten_use(b, argument, &[], &mut found);
    for item in found {
        // `use super::*` in an inline module makes the parent scope visible.
        if item.glob && item.segments == ["super"] && !inline_modules(b, cx).is_empty() {
            let scope = b.scopes.function_scope(cx.scope);
            b.scopes.open(scope);
            continue;
        }
        let mut segments = file_relative(b, item.segments, cx);
        let import = if item.glob {
            let specifier = segments.join("::");
            let import = b.add_import(specifier, ImportKind::Glob, None, item.node, cx);
            b.scopes.add_glob(cx.scope, import);
            import
        } else {
            let Some(name) = segments.pop() else { continue };
            let bound = Some(item.alias.unwrap_or(&name)).filter(|n| *n != "_");
            let (specifier, kind) = if segments.is_empty() {
                (name.clone(), ImportKind::Namespace)
            } else {
                (segments.join("::"), ImportKind::Named(name.clone()))
            };
            let import = b.add_import(specifier, kind, bound, item.node, cx);
            if let Some(local) = bound {
                b.scopes.declare(cx.scope, local, Decl::Import(import));
            }
            import
        };
        b.import_mut(import).reexport = reexport;
    }
}

fn split_path(text: &str) -> impl Iterator<Item = String> {
    text.split("::")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn flatten_use<'t>(b: &Builder<'t>, node: Node<'t>, prefix: &[String], out: &mut Vec<UseItem<'t>>) {
    let joined = |path: Option<Node<'t>>| {
        let mut segments = prefix.to_vec();
        if let Some(path) = path {
            segments.extend(split_path(b.text(path)));
        }
        segments
    };
    match node.kind() {
        "scoped_use_list" => {
            let segments = joined(node.child_by_field_name("path"));
            if let Some(list) = node.child_by_field_name("list") {
                flatten_use(b, list, &segments, out);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                flatten_use(b, child, prefix, out);
            }
        }
        "use_wildcard" => out.push(UseItem {
            segments: joined(node.named_child(0)),
            alias: None,
            glob: true,
            node,
        }),
        "use_as_clause" => out.push(UseItem {
            segments: strip_self(joined(node.child_by_field_name("path"))),
            alias: b.field_text(node, "alias"),
            glob: false,
            node,
        }),
        "identifier" | "scoped_identifier" | "self" | "crate" | "super" => out.push(UseItem {
            segments: strip_self(joined(Some(node))),
            alias: None,
            glob: false,
            node,
        }),
        _ => {}
    }
}

/// `use a::b::{self}` imports `a::b`.
fn strip_self(mut segments: Vec<String>) -> Vec<String> {
    if segments.len() > 1 && segments.last().is_some_and(|s| s == "self") {
        segments.pop();
    }
    segments
}

/// Interprets `a::b::c`. Paths anchored at `crate`, `self`, or `super` do not
/// depend on scope, so they become imports of their own.
fn path_from_segments(
    b: &mut Builder<'_>,
    segments: Vec<String>,
    site: Node<'_>,
    cx: Context,
) -> RawPath {
    match segments.first().map(String::as_str) {
        Some("Self") => RawPath {
            root: cx.receiver.map_or(RawRoot::Opaque, RawRoot::SelfOf),
            members: segments[1..].to_vec(),
        },
        Some("crate" | "self" | "super") if segments.len() > 1 => {
            let mut segments = file_relative(b, segments, cx);
            let last = segments.pop().unwrap_or_default();
            let kind = ImportKind::Named(last);
            let import = b.add_import(segments.join("::"), kind, None, site, cx);
            RawPath {
                root: RawRoot::Import(import),
                members: Vec::new(),
            }
        }
        _ => RawPath::segments(segments).unwrap_or_else(RawPath::expression),
    }
}

/// Collects path segments, dropping generic arguments. Returns `None` for
/// qualified paths such as `<T as Trait>::f`.
fn collect_segments(b: &Builder<'_>, node: Node<'_>, out: &mut Vec<String>) -> Option<()> {
    match node.kind() {
        "scoped_identifier" | "scoped_type_identifier" => {
            if let Some(path) = node.child_by_field_name("path") {
                collect_segments(b, path, out)?;
            }
            out.push(b.field_text(node, "name")?.to_owned());
        }
        "generic_type" => collect_segments(b, node.child_by_field_name("type")?, out)?,
        "bracketed_type" => return None,
        _ => out.push(b.text(node).to_owned()),
    }
    Some(())
}

fn scoped_path<'t>(b: &mut Builder<'t>, node: Node<'t>, site: Node<'t>, cx: Context) -> RawPath {
    let mut segments = Vec::new();
    match collect_segments(b, node, &mut segments) {
        Some(()) => path_from_segments(b, segments, site, cx),
        None => RawPath::expression(),
    }
}

/// Type named by a node, seeing through references and smart pointers that
/// dereference to their contents.
fn type_path<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) -> Option<RawPath> {
    match node.kind() {
        "type_identifier" | "identifier" | "scoped_type_identifier" | "scoped_identifier" => {
            let path = scoped_path(b, node, node, cx);
            (path.root != RawRoot::Expression).then_some(path)
        }
        "reference_type" => type_path(b, node.child_by_field_name("type")?, cx),
        "dynamic_type" | "abstract_type" => type_path(b, node.child_by_field_name("trait")?, cx),
        "generic_type" => {
            let base = node.child_by_field_name("type")?;
            if matches!(b.text(base), "Box" | "Rc" | "Arc") {
                let arguments = node.child_by_field_name("type_arguments")?;
                return type_path(b, arguments.named_child(0)?, cx);
            }
            type_path(b, base, cx)
        }
        _ => None,
    }
}

fn annotation_hint<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) -> Option<TypeHint> {
    let evidence = format!("declared with type `{}`", condense(b.text(node), 60));
    Some(TypeHint {
        path: type_path(b, node, cx)?,
        evidence,
    })
}

fn construction_hint<'t>(b: &mut Builder<'t>, value: Node<'t>, cx: Context) -> Option<TypeHint> {
    match value.kind() {
        "try_expression" | "await_expression" | "reference_expression" => {
            let inner = value
                .child_by_field_name("value")
                .or_else(|| value.named_child(0))?;
            construction_hint(b, inner, cx)
        }
        "struct_expression" => {
            let name = value.child_by_field_name("name")?;
            let evidence = format!("constructed as `{} {{ … }}`", b.text(name));
            Some(TypeHint {
                path: type_path(b, name, cx)?,
                evidence,
            })
        }
        "call_expression" => {
            let function = value.child_by_field_name("function")?;
            if function.kind() != "scoped_identifier" {
                return None;
            }
            let ty = function.child_by_field_name("path")?;
            let mut segments = Vec::new();
            collect_segments(b, ty, &mut segments)?;
            if !segments.last()?.starts_with(char::is_uppercase) {
                return None;
            }
            let evidence = format!(
                "initialized from `{}(…)`, assumed to return `{}`",
                b.text(function),
                b.text(ty)
            );
            Some(TypeHint {
                path: path_from_segments(b, segments, ty, cx),
                evidence,
            })
        }
        _ => None,
    }
}

fn name_or_visit<'t>(
    b: &mut Builder<'t>,
    expression: Node<'t>,
    kind: ReferenceKind,
    site: Node<'t>,
    cx: Context,
) {
    let mut members = Vec::new();
    let mut node = expression;
    loop {
        let next = match node.kind() {
            "generic_function" => {
                visit_field(b, node, "type_arguments", cx);
                node.child_by_field_name("function")
            }
            "field_expression" => {
                if let Some(field) = node.child_by_field_name("field") {
                    members.push(b.text(field).to_owned());
                }
                node.child_by_field_name("value")
            }
            "parenthesized_expression" | "reference_expression" => node
                .child_by_field_name("value")
                .or_else(|| node.named_child(0)),
            _ => break,
        };
        match next {
            Some(inner) => node = inner,
            None => return,
        }
    }
    members.reverse();
    let mut path = match node.kind() {
        "self" => RawPath {
            root: cx.receiver.map_or(RawRoot::Opaque, RawRoot::SelfOf),
            members: Vec::new(),
        },
        "identifier" => RawPath::name(b.text(node)),
        "scoped_identifier" => scoped_path(b, node, site, cx),
        _ => RawPath::expression(),
    };
    if path.root == RawRoot::Expression {
        if let Some(last) = members.pop() {
            b.reference(kind, path.member(last), site, cx);
        }
        // A qualified path has no nameable root; visiting it adds nothing.
        if node.kind() != "scoped_identifier" {
            visit(b, node, cx);
        }
        return;
    }
    path.members.extend(members);
    b.reference(kind, path, site, cx);
}

/// Scans macro arguments for `path(…)` and dotted names.
fn macro_tokens<'t>(b: &mut Builder<'t>, tree: Node<'t>, cx: Context) {
    let mut cursor = tree.walk();
    let tokens: Vec<_> = tree.children(&mut cursor).collect();
    let is_name = |n: Node<'_>| matches!(n.kind(), "identifier" | "self" | "crate" | "super");
    let mut index = 0;
    while index < tokens.len() {
        let start = tokens[index];
        if start.kind() == "token_tree" {
            b.descend(|b| macro_tokens(b, start, cx));
        }
        if !is_name(start) {
            index += 1;
            continue;
        }
        let mut segments = vec![b.text(start).to_owned()];
        let mut fields = Vec::new();
        index += 1;
        while index + 1 < tokens.len() && is_name(tokens[index + 1]) {
            let text = b.text(tokens[index + 1]).to_owned();
            match tokens[index].kind() {
                "::" if fields.is_empty() => segments.push(text),
                "." => fields.push(text),
                _ => break,
            }
            index += 2;
        }
        let is_call = tokens
            .get(index)
            .is_some_and(|t| t.kind() == "token_tree" && b.text(*t).starts_with('('));
        let mut path = if segments == ["self"] {
            RawPath {
                root: cx.receiver.map_or(RawRoot::Opaque, RawRoot::SelfOf),
                members: Vec::new(),
            }
        } else {
            path_from_segments(b, segments, start, cx)
        };
        path.members.extend(fields);
        let kind = if is_call {
            ReferenceKind::Calls
        } else {
            ReferenceKind::References
        };
        b.macro_reference(kind, path, start, cx);
    }
}
