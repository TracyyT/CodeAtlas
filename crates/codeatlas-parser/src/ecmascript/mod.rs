//! TypeScript, TSX, JavaScript, and JSX.
//!
//! The JavaScript grammar's node kinds are nearly a subset of the TypeScript
//! grammar's, so one walker serves all four.

mod classes;
mod modules;
mod repair;

use crate::LanguageAdapter;
use crate::builder::{Builder, Context, NewSymbol, summarize_doc};
use crate::metrics::MetricRules;
use crate::scope::{Decl, RawPath, RawRoot, TypeHint};
use codeatlas_core::{Language, ReferenceKind, SymbolKind, Visibility};
use tree_sitter::Node;

pub struct EcmaScript;

static RULES: MetricRules = MetricRules {
    decisions: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "do_statement",
        "switch_case",
        "catch_clause",
        "ternary_expression",
    ],
    logical: &["binary_expression"],
    logical_operators: &["&&", "||", "??"],
    nesting: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "do_statement",
        "switch_statement",
        "try_statement",
    ],
    flat: &[("if_statement", "else_clause")],
};

impl LanguageAdapter for EcmaScript {
    fn grammar(&self, language: Language) -> tree_sitter::Language {
        match language {
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            _ => tree_sitter_javascript::LANGUAGE.into(),
        }
    }

    fn metric_rules(&self) -> &'static MetricRules {
        &RULES
    }

    fn extract<'t>(&self, root: Node<'t>, builder: &mut Builder<'t>) {
        visit_children(builder, root, Context::root());
    }

    fn rewrite(&self, language: Language, source: &str) -> Option<String> {
        matches!(language, Language::TypeScript | Language::Tsx)
            .then(|| repair::rewrite(source))
            .flatten()
    }
}

pub(super) fn visit_children<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit(b, child, cx);
    }
}

pub(super) fn visit_field<'t>(b: &mut Builder<'t>, node: Node<'t>, field: &str, cx: Context) {
    if let Some(child) = node.child_by_field_name(field) {
        visit(b, child, cx);
    }
}

pub(super) fn visit<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    b.descend(|b| visit_node(b, node, cx));
}

fn visit_node<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    match node.kind() {
        "import_statement" => modules::import_statement(b, node, cx),
        "import_alias" => modules::import_alias(b, node, cx, false),
        "export_statement" => modules::export_statement(b, node, cx),
        "function_declaration" | "generator_function_declaration" | "function_signature" => {
            function_declaration(b, node, cx);
        }
        "class_declaration" | "abstract_class_declaration" | "class" => {
            classes::class(b, node, None, cx);
        }
        "interface_declaration" => classes::interface(b, node, cx),
        "enum_declaration" => classes::enumeration(b, node, cx),
        "type_alias_declaration" => classes::type_alias(b, node, cx),
        "internal_module" | "module" => classes::namespace(b, node, cx),
        "lexical_declaration" | "variable_declaration" => variables(b, node, cx),
        "arrow_function" | "function_expression" | "generator_function" => {
            callable(b, node, None, cx);
        }
        "method_definition" => callable(b, node, None, cx),
        "statement_block" => {
            let scope = b.scopes.push(cx.scope, false);
            visit_children(b, node, cx.scoped(scope));
        }
        "for_statement" => {
            let scope = b.scopes.push(cx.scope, false);
            visit_children(b, node, cx.scoped(scope));
        }
        "for_in_statement" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            if let Some(left) = node.child_by_field_name("left") {
                if node.child_by_field_name("kind").is_some() {
                    declare_pattern(b, left, None, cx);
                } else {
                    visit(b, left, cx);
                }
            }
            visit_field(b, node, "right", cx);
            visit_field(b, node, "body", cx);
        }
        "catch_clause" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            if let Some(parameter) = node.child_by_field_name("parameter") {
                declare_pattern(b, parameter, None, cx);
            }
            visit_field(b, node, "body", cx);
        }
        "call_expression" => call(b, node, cx),
        "new_expression" => {
            if let Some(constructor) = node.child_by_field_name("constructor") {
                name_or_visit(b, constructor, ReferenceKind::Instantiates, node, cx);
            }
            visit_field(b, node, "type_arguments", cx);
            visit_field(b, node, "arguments", cx);
        }
        "member_expression" => {
            name_or_visit(b, node, ReferenceKind::References, node, cx);
        }
        "identifier" | "shorthand_property_identifier" => {
            let path = RawPath::name(b.text(node));
            b.reference(ReferenceKind::References, path, node, cx);
        }
        "type_identifier" | "nested_type_identifier" => {
            if let Some(path) = type_path(b, node) {
                b.reference(ReferenceKind::UsesType, path, node, cx);
            }
        }
        "jsx_opening_element" | "jsx_self_closing_element" => jsx_element(b, node, cx),
        "jsx_closing_element" => {}
        "assignment_expression" => assignment(b, node, cx),
        // Parameter names inside function types bind nothing.
        "required_parameter" | "optional_parameter" => {
            visit_field(b, node, "type", cx);
            visit_field(b, node, "value", cx);
        }
        "type_predicate" => visit_field(b, node, "type", cx),
        "index_signature" => visit_field(b, node, "type", cx),
        "function_type" | "constructor_type" => {
            let cx = cx.scoped(b.scopes.push(cx.scope, false));
            type_parameters(b, node, cx);
            visit_children(b, node, cx);
        }
        _ => visit_children(b, node, cx),
    }
}

/// Whether a declaration here is part of the module or namespace surface
/// rather than local to a function or block.
pub(super) fn at_module_level(b: &Builder<'_>, cx: Context) -> bool {
    let owner_is_module = cx
        .owner
        .is_none_or(|o| b.facts.symbols[o as usize].kind == SymbolKind::Module);
    owner_is_module && b.scopes.function_scope(cx.scope) == cx.scope
}

fn visibility(module_level: bool) -> Visibility {
    // Module-level declarations become public when an export names them.
    if module_level {
        Visibility::Internal
    } else {
        Visibility::Private
    }
}

fn function_declaration<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(name) = b.field_text(node, "name") else {
        return callable(b, node, None, cx);
    };
    // Overload signatures describe the implementation next to them; keep one
    // symbol per function.
    if node.kind() == "function_signature" {
        let already = b
            .scopes
            .declared(cx.scope, name)
            .iter()
            .any(|d| matches!(d, Decl::Symbol(_)));
        if already || has_implementation(b, node, "function_declaration", name) {
            return callable(b, node, None, cx);
        }
    }
    let symbol = add_function(b, name, node, node, SymbolKind::Function, cx);
    b.scopes.declare(cx.scope, name, Decl::Symbol(symbol));
    callable(b, node, Some(symbol), cx);
}

/// Looks for a later sibling that implements an overload signature.
pub(super) fn has_implementation(b: &Builder<'_>, node: Node<'_>, kind: &str, name: &str) -> bool {
    let mut next = node.next_named_sibling();
    // Exported overloads are each wrapped in their own export statement.
    if next.is_none() {
        next = node
            .parent()
            .filter(|p| p.kind() == "export_statement")
            .and_then(|p| p.next_named_sibling());
    }
    while let Some(sibling) = next {
        let candidate = if sibling.kind() == "export_statement" {
            sibling.child_by_field_name("declaration")
        } else {
            Some(sibling)
        };
        if candidate.is_some_and(|c| c.kind() == kind && b.field_text(c, "name") == Some(name)) {
            return true;
        }
        next = sibling.next_named_sibling();
    }
    false
}

/// Adds a callable symbol. `outer` is the full declaration and `function` the
/// node carrying parameters and body.
pub(super) fn add_function<'t>(
    b: &mut Builder<'t>,
    name: &str,
    outer: Node<'t>,
    function: Node<'t>,
    kind: SymbolKind,
    cx: Context,
) -> u32 {
    let module_level = at_module_level(b, cx);
    b.add_symbol(NewSymbol {
        name: name.to_owned(),
        kind,
        node: outer,
        body: function.child_by_field_name("body"),
        parent: cx.owner,
        visibility: visibility(module_level),
        exported: false,
        doc: doc_comment(b, outer),
        parameters: Some(parameter_count(function)),
    })
}

fn parameter_count(function: Node<'_>) -> u32 {
    if function.child_by_field_name("parameter").is_some() {
        return 1;
    }
    function
        .child_by_field_name("parameters")
        .map_or(0, |parameters| {
            let mut cursor = parameters.walk();
            parameters
                .named_children(&mut cursor)
                .filter(|p| p.kind() != "comment")
                .count() as u32
        })
}

/// Walks a function's parameters and body in a fresh scope. Without a symbol,
/// references are credited to the enclosing one.
pub(super) fn callable<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    symbol: Option<u32>,
    outer: Context,
) {
    let mut cx = outer.scoped(b.scopes.push(outer.scope, true));
    cx.owner = symbol.or(outer.owner);
    if matches!(
        node.kind(),
        "function_declaration" | "generator_function_declaration" | "function_expression"
    ) {
        // Plain functions rebind `this` to something unknown.
        cx.receiver = None;
        if symbol.is_none()
            && let Some(name) = b.field_text(node, "name")
        {
            b.scopes.declare(cx.scope, name, Decl::Local(None));
        }
    }
    type_parameters(b, node, cx);
    if let Some(parameter) = node.child_by_field_name("parameter") {
        declare_pattern(b, parameter, None, cx);
    }
    if let Some(parameters) = node.child_by_field_name("parameters") {
        let mut cursor = parameters.walk();
        for parameter in parameters.named_children(&mut cursor) {
            declare_parameter(b, parameter, cx);
        }
    }
    visit_field(b, node, "return_type", cx);
    visit_field(b, node, "body", cx);
}

pub(super) fn type_parameters<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let Some(parameters) = node.child_by_field_name("type_parameters") else {
        return;
    };
    let mut cursor = parameters.walk();
    for parameter in parameters.named_children(&mut cursor) {
        if let Some(name) = b.field_text(parameter, "name") {
            b.scopes.declare(cx.scope, name, Decl::Local(None));
        }
        visit_field(b, parameter, "constraint", cx);
        visit_field(b, parameter, "value", cx);
    }
}

fn declare_parameter<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    if !matches!(node.kind(), "required_parameter" | "optional_parameter") {
        return declare_pattern(b, node, None, cx);
    }
    let hint = node
        .child_by_field_name("type")
        .and_then(|t| annotation_hint(b, t));
    if let Some(pattern) = node.child_by_field_name("pattern") {
        // `constructor(private readonly api: Api)` also declares a field.
        let mut cursor = node.walk();
        let is_property = node
            .children(&mut cursor)
            .any(|c| matches!(c.kind(), "accessibility_modifier" | "readonly"));
        if let (true, Some(class), Some(hint)) = (is_property, cx.receiver, &hint) {
            let field = b.text(pattern);
            b.add_type(class, Some(field), hint.clone(), cx.scope);
        }
        if pattern.kind() != "this" {
            declare_pattern(b, pattern, hint, cx);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "decorator" {
            visit(b, child, cx);
        }
    }
    visit_field(b, node, "type", cx);
    visit_field(b, node, "value", cx);
}

/// Declares every name bound by a destructuring pattern as a local.
pub(super) fn declare_pattern<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    hint: Option<TypeHint>,
    cx: Context,
) {
    let mut names = Vec::new();
    pattern_names(b, node, cx, &mut names);
    let direct = node.kind() == "identifier";
    for name in names {
        let text = b.text(name);
        let hint = hint.clone().filter(|_| direct);
        b.scopes.declare(cx.scope, text, Decl::Local(hint));
    }
}

/// Collects bound identifiers and visits default values and computed keys.
fn pattern_names<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context, out: &mut Vec<Node<'t>>) {
    match node.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => out.push(node),
        "assignment_pattern" | "object_assignment_pattern" => {
            if let Some(left) = node.child_by_field_name("left") {
                pattern_names(b, left, cx, out);
            }
            visit_field(b, node, "right", cx);
        }
        "pair_pattern" => {
            if let Some(value) = node.child_by_field_name("value") {
                pattern_names(b, value, cx, out);
            }
        }
        "object_pattern" | "array_pattern" | "rest_pattern" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                pattern_names(b, child, cx, out);
            }
        }
        _ => {}
    }
}

fn variables<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let is_const = node
        .child(0)
        .is_some_and(|keyword| keyword.kind() == "const");
    // `var` belongs to the enclosing function rather than the block.
    let declare_cx = if node.kind() == "variable_declaration" {
        cx.scoped(b.scopes.function_scope(cx.scope))
    } else {
        cx
    };
    let mut cursor = node.walk();
    let declarators: Vec<_> = node
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "variable_declarator")
        .collect();
    let single = declarators.len() == 1;
    for declarator in declarators {
        let outer = if single { node } else { declarator };
        variable(b, declarator, outer, is_const, cx, declare_cx);
    }
}

fn variable<'t>(
    b: &mut Builder<'t>,
    node: Node<'t>,
    outer: Node<'t>,
    is_const: bool,
    cx: Context,
    declare_cx: Context,
) {
    let Some(target) = node.child_by_field_name("name") else {
        return;
    };
    let value = node.child_by_field_name("value").map(unwrap_expression);
    if let Some(value) = value
        && modules::bind_module_value(b, target, value, cx, declare_cx)
    {
        return;
    }
    if target.kind() == "identifier" {
        let name = b.text(target);
        if let Some(value) = value {
            if is_function(value) {
                let symbol = add_function(b, name, outer, value, SymbolKind::Function, cx);
                b.scopes
                    .declare(declare_cx.scope, name, Decl::Symbol(symbol));
                visit_field(b, node, "type", cx.owned(symbol));
                return callable(b, value, Some(symbol), cx);
            }
            if value.kind() == "class" {
                let symbol = classes::class(b, value, Some((name, outer)), cx);
                b.scopes
                    .declare(declare_cx.scope, name, Decl::Symbol(symbol));
                return;
            }
        }
    }

    let hint = node
        .child_by_field_name("type")
        .and_then(|t| annotation_hint(b, t))
        .or_else(|| value.and_then(|v| construction_hint(b, v, cx)));

    if !at_module_level(b, declare_cx) {
        declare_pattern(b, target, hint, declare_cx);
        visit_field(b, node, "type", cx);
        visit_field(b, node, "value", cx);
        return;
    }

    let mut names = Vec::new();
    pattern_names(b, target, cx, &mut names);
    let mut owner = None;
    for name_node in &names {
        let name = b.text(*name_node);
        let symbol = b.add_symbol(NewSymbol {
            name: name.to_owned(),
            kind: if is_const {
                SymbolKind::Constant
            } else {
                SymbolKind::Variable
            },
            // Destructured names share one declarator, so each is anchored to
            // its own identifier.
            node: if names.len() == 1 { outer } else { *name_node },
            body: value.filter(|_| names.len() == 1),
            parent: cx.owner,
            visibility: Visibility::Internal,
            exported: false,
            doc: doc_comment(b, outer),
            parameters: None,
        });
        b.scopes
            .declare(declare_cx.scope, name, Decl::Symbol(symbol));
        owner.get_or_insert(symbol);
        if let (Some(hint), "identifier") = (&hint, target.kind()) {
            b.add_type(symbol, None, hint.clone(), cx.scope);
        }
    }
    let inner = owner.map_or(cx, |o| cx.owned(o));
    visit_field(b, node, "type", inner);
    match (value, owner) {
        (Some(value), Some(owner)) if value.kind() == "object" => {
            object_members(b, value, owner, inner);
        }
        _ => visit_field(b, node, "value", inner),
    }
}

/// Function-valued properties of a module-level object become its methods, so
/// `api.load()` can be linked.
pub(super) fn object_members<'t>(b: &mut Builder<'t>, object: Node<'t>, owner: u32, cx: Context) {
    let mut cursor = object.walk();
    for child in object.named_children(&mut cursor) {
        let (name, function) = match child.kind() {
            "method_definition" => (child.child_by_field_name("name"), Some(child)),
            "pair" => (
                child.child_by_field_name("key"),
                child
                    .child_by_field_name("value")
                    .map(unwrap_expression)
                    .filter(|v| is_function(*v)),
            ),
            _ => (None, None),
        };
        match (name, function) {
            (Some(name), Some(function)) if name.kind() != "computed_property_name" => {
                let name = property_name(b, name);
                let symbol = add_function(b, name, child, function, SymbolKind::Method, cx);
                let mut inner = cx;
                inner.receiver = Some(owner);
                callable(b, function, Some(symbol), inner);
            }
            _ => visit(b, child, cx),
        }
    }
}

pub(super) fn property_name<'t>(b: &Builder<'t>, node: Node<'t>) -> &'t str {
    b.text(node).trim_matches(['"', '\'', '`'])
}

pub(super) fn is_function(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "generator_function"
    )
}

/// Strips wrappers that do not change which value is denoted.
pub(super) fn unwrap_expression(mut node: Node<'_>) -> Node<'_> {
    while matches!(
        node.kind(),
        "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
    ) {
        match node.named_child(0) {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

fn call<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    if let Some(callee) = node.child_by_field_name("function")
        && !modules::module_call(b, node, callee, cx)
    {
        name_or_visit(b, callee, ReferenceKind::Calls, node, cx);
    }
    visit_field(b, node, "type_arguments", cx);
    visit_field(b, node, "arguments", cx);
}

/// Records a reference when the expression is a dotted name, and visits
/// whatever part of it is not.
pub(super) fn name_or_visit<'t>(
    b: &mut Builder<'t>,
    expression: Node<'t>,
    kind: ReferenceKind,
    site: Node<'t>,
    cx: Context,
) {
    let path = expression_path(b, expression, cx);
    if path.root == RawRoot::Expression {
        let mut inner = unwrap_expression(expression);
        while inner.kind() == "member_expression" {
            match inner.child_by_field_name("object") {
                Some(object) => inner = unwrap_expression(object),
                None => return,
            }
        }
        if !path.members.is_empty() {
            b.reference(kind, path, site, cx);
        }
        visit(b, inner, cx);
    } else {
        b.reference(kind, path, site, cx);
    }
}

pub(super) fn expression_path(b: &Builder<'_>, node: Node<'_>, cx: Context) -> RawPath {
    let mut members = Vec::new();
    let mut node = unwrap_expression(node);
    while node.kind() == "member_expression" {
        let (Some(object), Some(property)) = (
            node.child_by_field_name("object"),
            node.child_by_field_name("property"),
        ) else {
            return RawPath::expression();
        };
        members.push(b.text(property).to_owned());
        node = unwrap_expression(object);
    }
    members.reverse();
    let root = match node.kind() {
        "identifier" => RawRoot::Name(b.text(node).to_owned()),
        "this" => cx.receiver.map_or(RawRoot::Opaque, RawRoot::SelfOf),
        "super" => cx.receiver.map_or(RawRoot::Opaque, RawRoot::SuperOf),
        _ => {
            // Only the last segment is meaningful after a call or index.
            let last = members.pop();
            return RawPath {
                root: RawRoot::Expression,
                members: last.into_iter().collect(),
            };
        }
    };
    RawPath { root, members }
}

/// Path named by a type node, looking through generics and `| null`.
pub(super) fn type_path(b: &Builder<'_>, node: Node<'_>) -> Option<RawPath> {
    match node.kind() {
        "type_identifier" | "identifier" => Some(RawPath::name(b.text(node))),
        "nested_type_identifier" | "nested_identifier" => {
            let parts = b.text(node).split('.').map(|p| p.trim().to_owned());
            RawPath::segments(parts.collect())
        }
        "generic_type" => type_path(b, node.child_by_field_name("name")?),
        "type_annotation" | "parenthesized_type" | "readonly_type" => {
            type_path(b, node.named_child(0)?)
        }
        "union_type" => {
            let mut cursor = node.walk();
            let mut candidates = node
                .named_children(&mut cursor)
                .filter(|t| !matches!(b.text(*t), "null" | "undefined"));
            let only = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            type_path(b, only)
        }
        _ => None,
    }
}

pub(super) fn annotation_hint(b: &Builder<'_>, node: Node<'_>) -> Option<TypeHint> {
    let path = type_path(b, node)?;
    let text = b.text(node).trim_start_matches(':').trim();
    Some(TypeHint {
        path,
        evidence: format!(
            "declared with type `{}`",
            crate::builder::condense(text, 60)
        ),
    })
}

pub(super) fn construction_hint(b: &Builder<'_>, value: Node<'_>, cx: Context) -> Option<TypeHint> {
    if value.kind() != "new_expression" {
        return None;
    }
    let constructor = value.child_by_field_name("constructor")?;
    let path = expression_path(b, constructor, cx);
    matches!(path.root, RawRoot::Name(_)).then(|| TypeHint {
        path,
        evidence: format!("constructed with `new {}(…)`", b.text(constructor)),
    })
}

/// `this.api = api` gives the field whatever type the parameter has.
fn copied_hint(b: &Builder<'_>, value: Node<'_>) -> Option<TypeHint> {
    (value.kind() == "identifier").then(|| TypeHint {
        path: RawPath::name(b.text(value)),
        evidence: format!("assigned from `{}`", b.text(value)),
    })
}

fn jsx_element<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let name = node.child_by_field_name("name");
    if let Some(name) = name {
        let text = b.text(name);
        // Lowercase names are intrinsic elements such as `div`.
        let is_component =
            text.contains('.') || text.starts_with(|c: char| c.is_uppercase() || c == '_');
        if is_component
            && !text.contains(':')
            && let Some(path) =
                RawPath::segments(text.split('.').map(|p| p.trim().to_owned()).collect())
        {
            b.reference(ReferenceKind::Renders, path, name, cx);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if Some(child) != name {
            visit(b, child, cx);
        }
    }
}

fn assignment<'t>(b: &mut Builder<'t>, node: Node<'t>, cx: Context) {
    let (Some(left), Some(right)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    if modules::commonjs_export(b, node, left, right, cx) {
        return;
    }
    let value = unwrap_expression(right);
    if left.kind() == "member_expression" {
        let path = expression_path(b, left, cx);
        if let (RawRoot::SelfOf(class), [field]) = (&path.root, path.members.as_slice())
            && let Some(hint) = construction_hint(b, value, cx).or_else(|| copied_hint(b, value))
        {
            b.add_type(*class, Some(field), hint, cx.scope);
        }
    }
    visit(b, left, cx);
    visit(b, right, cx);
}

/// Finds a `/** … */` block directly above a declaration.
pub(super) fn doc_comment(b: &Builder<'_>, node: Node<'_>) -> Option<String> {
    let anchor = node
        .parent()
        .filter(|p| p.kind() == "export_statement")
        .unwrap_or(node);
    let mut previous = anchor.prev_named_sibling()?;
    while previous.kind() == "decorator" {
        previous = previous.prev_named_sibling()?;
    }
    if previous.kind() != "comment" {
        return None;
    }
    let text = b.text(previous).strip_prefix("/**")?.trim_end_matches("*/");
    summarize_doc(text.lines().map(|l| l.trim().trim_start_matches('*')))
}
