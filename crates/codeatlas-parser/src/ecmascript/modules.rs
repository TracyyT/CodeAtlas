//! ES module and CommonJS imports and exports.

use super::{
    add_function, callable, classes, declare_pattern, expression_path, is_function, object_members,
    property_name, unwrap_expression, visit, visit_field,
};
use crate::builder::{Builder, Context, NewSymbol};
use crate::scope::Lookup;
use crate::scope::{Decl, RawPath, RawRoot, Scopes};
use codeatlas_core::{
    Binding, EXPORT_ASSIGNMENT, ExportTarget, ImportKind, ReferenceKind, SymbolKind, Visibility,
};
use tree_sitter::Node;

fn string_value<'t>(b: &Builder<'t>, node: Node<'t>) -> Option<&'t str> {
    let text = b.text(node);
    match node.kind() {
        "string" => text.get(1..text.len().saturating_sub(1)),
        // A template without substitutions is as static as a string.
        "template_string" if !text.contains("${") => text.get(1..text.len().saturating_sub(1)),
        _ => None,
    }
}

fn has_token(node: Node<'_>, token: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| c.kind() == token)
}

pub(super) fn import_statement<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut cursor = node.walk();
    let children: Vec<_> = node.named_children(&mut cursor).collect();
    let type_only = has_token(node, "type");
    if let Some(clause) = children
        .iter()
        .find(|c| c.kind() == "import_require_clause")
    {
        let name = clause.named_child(0).map(|n| b.text(n));
        let source = clause
            .child_by_field_name("source")
            .and_then(|s| string_value(b, s));
        if let (Some(name), Some(source)) = (name, source) {
            let import = b.add_import(source, ImportKind::Namespace, Some(name), node, cx);
            b.scopes.declare(cx.scope, name, Decl::Import(import));
        }
        return;
    }
    let Some(source) = node
        .child_by_field_name("source")
        .and_then(|s| string_value(b, s))
    else {
        return;
    };
    let Some(clause) = children.iter().find(|c| c.kind() == "import_clause") else {
        b.add_import(source, ImportKind::SideEffect, None, node, cx);
        return;
    };
    let bind = |b: &mut Builder<'t>, kind, local: &str, at, type_only| {
        let import = b.add_import(source, kind, Some(local), at, cx);
        b.import_mut(import).type_only = type_only;
        b.scopes.declare(cx.scope, local, Decl::Import(import));
    };
    let mut bound = false;
    let mut cursor = clause.walk();
    for part in clause.named_children(&mut cursor) {
        match part.kind() {
            "identifier" => {
                let kind = ImportKind::Named("default".into());
                bind(b, kind, b.text(part), part, type_only);
                bound = true;
            }
            "namespace_import" => {
                if let Some(name) = part.named_child(0) {
                    bind(b, ImportKind::Namespace, b.text(name), part, type_only);
                    bound = true;
                }
            }
            "named_imports" => {
                let mut cursor = part.walk();
                for specifier in part.named_children(&mut cursor) {
                    let Some(name) = specifier.child_by_field_name("name") else {
                        continue;
                    };
                    let imported = property_name(b, name);
                    let local = b.field_text(specifier, "alias").unwrap_or(imported);
                    let type_only = type_only || has_token(specifier, "type");
                    let kind = ImportKind::Named(imported.to_owned());
                    bind(b, kind, local, specifier, type_only);
                    bound = true;
                }
            }
            _ => {}
        }
    }
    if !bound {
        // `import {} from "x"` still evaluates the module.
        b.add_import(source, ImportKind::SideEffect, None, node, cx);
    }
}

/// `import Name = Other` and `import Name = namespace.Member`.
pub(super) fn import_alias<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context, exported: bool) {
    let (Some(name), Some(value)) = (node.named_child(0), node.named_child(1)) else {
        return;
    };
    let name = b.text(name);
    let segments = b
        .text(value)
        .split('.')
        .map(|s| s.trim().to_owned())
        .collect();
    let Some(path) = RawPath::segments(segments) else {
        return;
    };
    let exported = exported && cx.scope == Scopes::ROOT;
    let RawRoot::Name(root) = &path.root else {
        return;
    };
    let declared = match b.scopes.lookup(cx.scope, root) {
        Lookup::Found(_, declared) => declared.to_vec(),
        Lookup::Missing(_) => Vec::new(),
    };
    if path.members.is_empty() && !declared.is_empty() {
        for declaration in declared {
            b.scopes.declare(cx.scope, name, declaration);
        }
        if exported {
            b.export_path(name, path, node, cx.scope);
        }
        return;
    }
    // Taking one member of a namespace import equals importing it by name.
    if let ([member], [Decl::Import(namespace)]) = (path.members.as_slice(), declared.as_slice()) {
        let namespace = b.import_mut(*namespace);
        if namespace.kind == ImportKind::Namespace {
            let specifier = namespace.specifier.clone();
            let kind = ImportKind::Named(member.clone());
            let import = b.add_import(specifier, kind, Some(name), node, cx);
            b.scopes.declare(cx.scope, name, Decl::Import(import));
            if exported {
                let target = ExportTarget::Bound(vec![Binding::Import(import)]);
                b.export(name, target, node);
            }
            return;
        }
    }
    let symbol = b.add_symbol(NewSymbol {
        name: name.to_owned(),
        kind: SymbolKind::Constant,
        node,
        body: None,
        parent: cx.owner,
        visibility: if exported {
            Visibility::Public
        } else {
            Visibility::Private
        },
        exported,
        doc: None,
        parameters: None,
    });
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    b.reference(ReferenceKind::References, path, value, cx.owned(symbol));
    if exported {
        let target = ExportTarget::Bound(vec![Binding::Symbol(symbol)]);
        b.export(name, target, node);
    }
}

pub(super) fn export_statement<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let file_level = cx.scope == Scopes::ROOT;
    let source = node
        .child_by_field_name("source")
        .and_then(|s| string_value(b, s));
    // The text matters where the grammar does not know the keyword.
    let type_only =
        has_token(node, "type") || super::repair::type_of_star_export(b.text(node)).is_some();
    let mut cursor = node.walk();
    let children: Vec<_> = node.named_children(&mut cursor).collect();
    for decorator in children.iter().filter(|c| c.kind() == "decorator") {
        visit(b, *decorator, cx);
    }

    if let Some(source) = source {
        return reexport(b, node, &children, source, type_only, cx);
    }
    if let Some(declaration) = node.child_by_field_name("declaration") {
        if declaration.kind() == "import_alias" {
            return import_alias(b, declaration, cx, true);
        }
        let first = b.facts.symbols.len();
        let first_import = b.facts.imports.len();
        let is_default = has_token(node, "default");
        visit(b, declaration, cx);
        for index in first..b.facts.symbols.len() {
            if b.facts.symbols[index].parent != cx.owner {
                continue;
            }
            let symbol = &mut b.facts.symbols[index];
            symbol.exported = true;
            symbol.visibility = Visibility::Public;
            let name = if is_default {
                "default".to_owned()
            } else {
                symbol.name.clone()
            };
            if file_level {
                let target =
                    ExportTarget::Bound(vec![codeatlas_core::Binding::Symbol(index as u32)]);
                b.export(&name, target, declaration);
            }
        }
        // `export const x = require("m")` binds a module, not a symbol.
        for index in first_import..b.facts.imports.len() {
            let import = &b.facts.imports[index];
            if let Some(name) = import.local.clone()
                && file_level
                && import.source == cx.owner
            {
                let target = ExportTarget::Bound(vec![Binding::Import(index as u32)]);
                b.export(&name, target, declaration);
            }
        }
        return;
    }
    if let Some(clause) = children.iter().find(|c| c.kind() == "export_clause") {
        let mut cursor = clause.walk();
        for specifier in clause.named_children(&mut cursor) {
            let Some(name) = b.field_text(specifier, "name") else {
                continue;
            };
            let exported = b.field_text(specifier, "alias").unwrap_or(name);
            if file_level {
                b.export_path(exported, RawPath::name(name), specifier, cx.scope);
            }
        }
        return;
    }
    // `export default expression` and `export = expression`.
    let value = node
        .child_by_field_name("value")
        .or_else(|| children.iter().copied().find(|c| c.kind() != "decorator"));
    if let Some(value) = value {
        if has_token(node, "=") {
            b.export(EXPORT_ASSIGNMENT, ExportTarget::Value, node);
        }
        export_value(b, "default", value, node, cx);
    }
}

fn reexport<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    children: &[Node<'t>],
    source: &str,
    type_only: bool,
    cx: Context,
) {
    let add = |b: &mut Builder<'t>, kind, at: Node<'t>| {
        let import = b.add_import(source, kind, None, at, cx);
        let fact = b.import_mut(import);
        fact.reexport = true;
        fact.type_only = type_only;
        import
    };
    let bound = |import| ExportTarget::Bound(vec![codeatlas_core::Binding::Import(import)]);
    if let Some(clause) = children.iter().find(|c| c.kind() == "export_clause") {
        let mut cursor = clause.walk();
        for specifier in clause.named_children(&mut cursor) {
            let Some(name) = specifier.child_by_field_name("name") else {
                continue;
            };
            let name = property_name(b, name);
            let exported = b.field_text(specifier, "alias").unwrap_or(name);
            let import = add(b, ImportKind::Named(name.to_owned()), specifier);
            b.export(exported, bound(import), specifier);
        }
    } else if let Some(namespace) = children.iter().find(|c| c.kind() == "namespace_export") {
        let import = add(b, ImportKind::Namespace, node);
        if let Some(name) = namespace.named_child(0) {
            b.export(property_name(b, name), bound(import), node);
        }
    } else {
        let import = add(b, ImportKind::Glob, node);
        b.export("*", ExportTarget::AllOf(import), node);
    }
}

/// Exports an arbitrary expression under `name`, creating a symbol when the
/// expression declares something worth navigating to.
fn export_value<'t>(
    b: &mut Builder<'t>,
    name: &str,
    value: Node<'t>,
    outer: Node<'t>,
    cx: Context,
) {
    let value = unwrap_expression(value);
    let bound = |s| ExportTarget::Bound(vec![codeatlas_core::Binding::Symbol(s)]);
    let symbol = if is_function(value) {
        let symbol = add_function(b, name, outer, value, SymbolKind::Function, cx);
        callable(b, value, Some(symbol), cx);
        symbol
    } else if value.kind() == "class" {
        let label = b.field_text(value, "name").unwrap_or(name);
        classes::class(b, value, Some((label, outer)), cx)
    } else if value.kind() == "identifier" {
        b.export_path(name, RawPath::name(b.text(value)), outer, cx.scope);
        visit(b, value, cx);
        return;
    } else {
        let symbol = b.add_symbol(NewSymbol {
            name: name.to_owned(),
            kind: SymbolKind::Constant,
            node: outer,
            body: Some(value),
            parent: cx.owner,
            visibility: Visibility::Public,
            exported: true,
            doc: None,
            parameters: None,
        });
        if value.kind() == "object" {
            object_members(b, value, symbol, cx.owned(symbol));
        } else {
            visit(b, value, cx.owned(symbol));
        }
        symbol
    };
    b.facts.symbols[symbol as usize].exported = true;
    b.facts.symbols[symbol as usize].visibility = Visibility::Public;
    b.export(name, bound(symbol), outer);
}

/// Recognizes `import("x")` and `require("x")` used as plain expressions.
pub(super) fn module_call<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    callee: Node<'t>,
    cx: Context,
) -> bool {
    let kind = match callee.kind() {
        "import" => ImportKind::Dynamic,
        "identifier" if b.text(callee) == "require" => ImportKind::Namespace,
        _ => return false,
    };
    match static_argument(b, node) {
        Some(specifier) => {
            b.add_import(specifier, kind, None, node, cx);
        }
        None if kind == ImportKind::Dynamic => {
            // Keep a trace of the module that cannot be determined.
            b.add_import("", kind, None, node, cx);
        }
        None => {}
    }
    true
}

fn static_argument<'t>(b: &Builder<'t>, call: Node<'t>) -> Option<&'t str> {
    let arguments = call.child_by_field_name("arguments")?;
    string_value(b, arguments.named_child(0)?)
}

/// Binds `const x = require("m")`, `const { a } = require("m")`, and
/// `const m = await import("m")`. Returns whether the declarator was handled.
pub(super) fn bind_module_value<'t>(
    b: &mut Builder<'t>,
    target: Node<'t>,
    value: Node<'t>,
    cx: Context,
    declare_cx: Context,
) -> bool {
    let awaited = value.kind() == "await_expression";
    let call = if awaited {
        match value.named_child(0) {
            Some(inner) => unwrap_expression(inner),
            None => return false,
        }
    } else {
        value
    };
    if call.kind() != "call_expression" {
        return false;
    }
    let Some(callee) = call.child_by_field_name("function") else {
        return false;
    };
    let is_module = match callee.kind() {
        "import" => awaited,
        "identifier" => b.text(callee) == "require",
        _ => false,
    };
    let Some(specifier) = static_argument(b, call).filter(|_| is_module) else {
        return false;
    };
    match target.kind() {
        "identifier" => {
            let name = b.text(target);
            let kind = if awaited {
                ImportKind::Dynamic
            } else {
                ImportKind::Namespace
            };
            let import = b.add_import(specifier, kind, Some(name), call, cx);
            b.scopes
                .declare(declare_cx.scope, name, Decl::Import(import));
        }
        "object_pattern" => {
            let mut cursor = target.walk();
            for part in target.named_children(&mut cursor) {
                let (imported, local) = match part.kind() {
                    "shorthand_property_identifier_pattern" => (b.text(part), b.text(part)),
                    "pair_pattern" => {
                        let key = part.child_by_field_name("key");
                        let value = part.child_by_field_name("value");
                        match (key, value) {
                            (Some(key), Some(value)) if value.kind() == "identifier" => {
                                (property_name(b, key), b.text(value))
                            }
                            _ => {
                                declare_pattern(b, part, None, declare_cx);
                                continue;
                            }
                        }
                    }
                    _ => {
                        declare_pattern(b, part, None, declare_cx);
                        continue;
                    }
                };
                let kind = ImportKind::Named(imported.to_owned());
                let import = b.add_import(specifier, kind, Some(local), part, cx);
                b.scopes
                    .declare(declare_cx.scope, local, Decl::Import(import));
            }
            if target.named_child_count() == 0 {
                b.add_import(specifier, ImportKind::SideEffect, None, call, cx);
            }
        }
        _ => return false,
    }
    true
}

/// Handles `module.exports = …` and `exports.name = …` at file level.
pub(super) fn commonjs_export<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    left: Node<'t>,
    right: Node<'t>,
    cx: Context,
) -> bool {
    if cx.scope != Scopes::ROOT || left.kind() != "member_expression" {
        return false;
    }
    let path = expression_path(b, left, cx);
    let RawRoot::Name(root) = &path.root else {
        return false;
    };
    let members: Vec<&str> = path.members.iter().map(String::as_str).collect();
    let name = match (root.as_str(), members.as_slice()) {
        ("module", ["exports"]) => "default",
        ("module", ["exports", name]) | ("exports", [name]) => name,
        _ => return false,
    };
    if name == "default" && right.kind() == "object" {
        let mut cursor = right.walk();
        for property in right.named_children(&mut cursor) {
            match property.kind() {
                "shorthand_property_identifier" => {
                    let name = b.text(property);
                    b.export_path(name, RawPath::name(name), property, cx.scope);
                    visit(b, property, cx);
                }
                "pair" => {
                    let key = property
                        .child_by_field_name("key")
                        .map(|k| property_name(b, k));
                    let value = property.child_by_field_name("value");
                    if let (Some(key), Some(value)) = (key, value) {
                        if is_function(value) || value.kind() == "identifier" {
                            export_value(b, key, value, property, cx);
                        } else {
                            b.export(key, ExportTarget::Value, property);
                            visit(b, value, cx);
                        }
                    }
                }
                "method_definition" => {
                    if let Some(name) = b.field_text(property, "name") {
                        let symbol =
                            add_function(b, name, property, property, SymbolKind::Function, cx);
                        b.facts.symbols[symbol as usize].exported = true;
                        let target =
                            ExportTarget::Bound(vec![codeatlas_core::Binding::Symbol(symbol)]);
                        b.export(name, target, property);
                        callable(b, property, Some(symbol), cx);
                    }
                }
                _ => visit(b, property, cx),
            }
        }
        b.export("default", ExportTarget::Value, node);
    } else if right.kind() == "assignment_expression" {
        // `module.exports = exports.x = value`
        visit_field(b, node, "right", cx);
        b.export(name, ExportTarget::Value, node);
    } else {
        export_value(b, name, right, node, cx);
    }
    true
}
