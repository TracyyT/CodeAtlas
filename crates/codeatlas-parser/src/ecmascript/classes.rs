//! Classes, interfaces, enums, type aliases, and namespaces.

use super::{
    add_function, annotation_hint, callable, construction_hint, doc_comment, has_implementation,
    is_function, name_or_visit, property_name, type_parameters, type_path, unwrap_expression,
    visit, visit_children, visit_field,
};
use crate::builder::{Builder, Context, NewSymbol};
use crate::scope::Decl;
use codeatlas_core::{ReferenceKind, SymbolKind, Visibility};
use tree_sitter::Node;

fn add_type_symbol<'t>(
    b: &mut Builder<'t>,
    name: &str,
    kind: SymbolKind,
    node: Node<'t>,
    body: Option<Node<'t>>,
    cx: Context,
) -> u32 {
    let doc = doc_comment(b, node);
    b.add_symbol(NewSymbol {
        name: name.to_owned(),
        kind,
        node,
        body,
        parent: cx.owner,
        visibility: Visibility::Internal,
        exported: false,
        doc,
        parameters: None,
    })
}

/// Handles class declarations and expressions. `named` carries the variable
/// name and declaration for `const Name = class { … }`.
pub(super) fn class<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    named: Option<(&str, Node<'t>)>,
    cx: Context,
) -> u32 {
    let body = node.child_by_field_name("body");
    let own_name = b.field_text(node, "name");
    let (name, outer) = named.unwrap_or((own_name.unwrap_or("default"), node));
    let symbol = add_type_symbol(b, name, SymbolKind::Class, outer, body, cx);
    if named.is_none() && node.kind() != "class" && own_name.is_some() {
        b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    }
    let inner = cx
        .within_type(symbol)
        .scoped(b.scopes.push(cx.scope, false));
    type_parameters(b, node, inner);

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "class_heritage" => heritage(b, child, inner),
            "decorator" => visit(b, child, inner),
            _ => {}
        }
    }
    if let Some(body) = body {
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            class_member(b, member, symbol, inner);
        }
    }
    symbol
}

fn heritage<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut cursor = node.walk();
    for clause in node.named_children(&mut cursor) {
        match clause.kind() {
            "extends_clause" => {
                if let Some(value) = clause.child_by_field_name("value") {
                    name_or_visit(b, value, ReferenceKind::Extends, value, cx);
                }
                visit_field(b, clause, "type_arguments", cx);
            }
            "implements_clause" => type_list(b, clause, ReferenceKind::Implements, cx),
            // The JavaScript grammar has no clause node.
            _ => name_or_visit(b, clause, ReferenceKind::Extends, clause, cx),
        }
    }
}

fn type_list<'t>(b: &mut Builder<'t>, node: Node<'t>, kind: ReferenceKind, cx: Context) {
    let mut cursor = node.walk();
    for ty in node.named_children(&mut cursor) {
        match type_path(b, ty) {
            Some(path) => {
                b.reference(kind, path, ty, cx);
                visit_field(b, ty, "type_arguments", cx);
            }
            None => visit(b, ty, cx),
        }
    }
}

fn class_member<'t>(b: &mut Builder<'t>, node: Node<'t>, class: u32, cx: Context) {
    let name_node = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("property"));
    match (node.kind(), name_node) {
        (
            "method_definition" | "method_signature" | "abstract_method_signature",
            Some(name_node),
        ) => {
            let name = property_name(b, name_node);
            if node.kind() == "method_signature"
                && has_implementation(b, node, "method_definition", name)
            {
                return callable(b, node, None, cx);
            }
            let symbol = add_function(b, name, node, node, SymbolKind::Method, cx);
            b.facts.symbols[symbol as usize].visibility = member_visibility(b, node, name);
            callable(b, node, Some(symbol), cx);
        }
        ("public_field_definition" | "field_definition", Some(name_node)) => {
            let name = property_name(b, name_node);
            let value = node.child_by_field_name("value").map(unwrap_expression);
            if let Some(function) = value.filter(|v| is_function(*v)) {
                let symbol = add_function(b, name, node, function, SymbolKind::Method, cx);
                b.facts.symbols[symbol as usize].visibility = member_visibility(b, node, name);
                visit_field(b, node, "type", cx.owned(symbol));
                return callable(b, function, Some(symbol), cx);
            }
            let hint = node
                .child_by_field_name("type")
                .and_then(|t| annotation_hint(b, t))
                .or_else(|| value.and_then(|v| construction_hint(b, v, cx)));
            if let Some(hint) = hint {
                b.add_type(class, Some(name), hint, cx.scope);
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child != name_node {
                    visit(b, child, cx);
                }
            }
        }
        _ => visit(b, node, cx),
    }
}

fn member_visibility(b: &Builder<'_>, node: Node<'_>, name: &str) -> Visibility {
    if name.starts_with('#') {
        return Visibility::Private;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|c| c.kind() == "accessibility_modifier")
        .map_or(Visibility::Public, |modifier| match b.text(modifier) {
            "private" => Visibility::Private,
            "protected" => Visibility::Protected,
            _ => Visibility::Public,
        })
}

pub(super) fn interface<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let body = node.child_by_field_name("body");
    let symbol = add_type_symbol(b, name, SymbolKind::Interface, node, body, cx);
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    let inner = cx
        .within_type(symbol)
        .scoped(b.scopes.push(cx.scope, false));
    type_parameters(b, node, inner);
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "extends_type_clause" {
            type_list(b, child, ReferenceKind::Extends, inner);
        }
    }
    let Some(body) = body else { return };
    let mut methods: Vec<&str> = Vec::new();
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        let member_name = member
            .child_by_field_name("name")
            .map(|n| property_name(b, n));
        match (member.kind(), member_name) {
            ("method_signature", Some(name)) if !methods.contains(&name) => {
                methods.push(name);
                let method = add_function(b, name, member, member, SymbolKind::Method, inner);
                b.facts.symbols[method as usize].visibility = Visibility::Public;
                callable(b, member, Some(method), inner);
            }
            ("method_signature" | "call_signature" | "construct_signature", _) => {
                callable(b, member, None, inner);
            }
            ("property_signature", Some(name)) => {
                let ty = member.child_by_field_name("type");
                if let Some(hint) = ty.and_then(|t| annotation_hint(b, t)) {
                    b.add_type(symbol, Some(name), hint, inner.scope);
                }
                visit_field(b, member, "type", inner);
            }
            _ => visit(b, member, inner),
        }
    }
}

pub(super) fn enumeration<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let body = node.child_by_field_name("body");
    let symbol = add_type_symbol(b, name, SymbolKind::Enum, node, body, cx);
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    visit_field(b, node, "body", cx.owned(symbol));
}

pub(super) fn type_alias<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return;
    };
    let value = node.child_by_field_name("value");
    let symbol = add_type_symbol(b, name, SymbolKind::TypeAlias, node, value, cx);
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    let inner = cx.owned(symbol).scoped(b.scopes.push(cx.scope, false));
    type_parameters(b, node, inner);
    visit_field(b, node, "value", inner);
}

pub(super) fn namespace<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let name_node = node.child_by_field_name("name");
    let scope = b.scopes.push(cx.scope, true);
    let inner = match name_node {
        Some(name_node) if name_node.kind() != "string" => {
            let name = b.text(name_node);
            let symbol = add_type_symbol(b, name, SymbolKind::Module, node, Some(body), cx);
            b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
            cx.owned(symbol)
        }
        // `declare module "pkg"` augments a package and declares nothing here.
        _ => cx,
    };
    visit_children(b, body, inner.scoped(scope));
}
