//! Language-neutral output of a language adapter.
//!
//! Facts describe one file in isolation and never mention its path, so a
//! cached entry stays valid when the file is renamed. Lexical scoping is
//! already applied: a [`ReferenceFact`] says whether its first segment is
//! bound to a symbol or import of the same file. Linking across files is the
//! job of the graph crate.

use crate::{FunctionMetrics, SourceRange, SymbolKind, Visibility};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileFacts {
    pub symbols: Vec<SymbolFact>,
    pub imports: Vec<ImportFact>,
    pub exports: Vec<ExportFact>,
    pub references: Vec<ReferenceFact>,
    pub types: Vec<TypeFact>,
    pub lines: u32,
    pub code_lines: u32,
    /// Ranges of syntax errors, capped to keep damaged files cheap.
    pub syntax_errors: Vec<SourceRange>,
    /// Set when nesting exceeded the depth limit and subtrees were skipped.
    pub truncated: bool,
    /// Fingerprint of code that belongs to no symbol.
    pub module_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolFact {
    /// Unique within the file: the qualified name, plus `~n` for the n-th
    /// repeated declaration.
    pub local_id: String,
    pub name: String,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub range: SourceRange,
    pub parent: Option<u32>,
    pub visibility: Visibility,
    pub exported: bool,
    pub signature: String,
    pub doc: Option<String>,
    pub metrics: Option<FunctionMetrics>,
    /// Hash of the symbol's tokens, ignoring whitespace, comments, and nested
    /// symbols.
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ImportKind {
    /// `import { name }`; default imports use the name `default`.
    Named(String),
    /// Binds the module itself.
    Namespace,
    /// Brings every exported name into scope.
    Glob,
    /// Evaluates the module without binding anything.
    SideEffect,
    /// `import("…")`.
    Dynamic,
    /// A Rust `mod name;` declaration.
    ModuleDeclaration,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportFact {
    pub specifier: String,
    pub kind: ImportKind,
    pub local: Option<String>,
    /// Erased at runtime, such as `import type`.
    pub type_only: bool,
    /// Part of an `export … from` or `pub use` declaration.
    pub reexport: bool,
    pub source: Option<u32>,
    pub range: SourceRange,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExportTarget {
    Bound(Vec<Binding>),
    /// Everything exported by the module named by this import.
    AllOf(u32),
    /// An exported expression with no symbol of its own.
    Value,
}

/// Export name that marks `export = value` in TypeScript. Its members become
/// named exports, and not all of them can be listed statically.
pub const EXPORT_ASSIGNMENT: &str = "=";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportFact {
    pub name: String,
    pub target: ExportTarget,
    pub range: SourceRange,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    Calls,
    Instantiates,
    Extends,
    Implements,
    /// A JSX element naming a component.
    Renders,
    UsesType,
    /// Any other mention of a value, such as passing a callback.
    References,
}

/// An index into the owning file's `symbols` or `imports`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Binding {
    Symbol(u32),
    Import(u32),
}

/// What the first segment of a dotted path refers to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Root {
    /// Declarations in lexical scope. More than one means a conflict.
    Bound(Vec<Binding>),
    /// `this`, `self`, or `cls` inside the given type.
    SelfOf(u32),
    /// `super` inside the given type.
    SuperOf(u32),
    /// A local value whose type is known by annotation or construction.
    Typed(Box<TypeRef>),
    /// A name not declared in the file. `globs` lists glob imports that may
    /// provide it.
    Free { name: String, globs: Vec<u32> },
    /// A parameter or local variable of unknown type.
    Opaque,
    /// The receiver is an expression that cannot be named.
    Expression,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeRef {
    pub root: Root,
    pub members: Vec<String>,
    /// How the type is known, phrased for the explanation of an edge.
    pub evidence: String,
}

/// Associates a type with a symbol, or with a field of a symbol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeFact {
    pub symbol: u32,
    pub field: Option<String>,
    pub ty: TypeRef,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceFact {
    pub kind: ReferenceKind,
    pub text: String,
    pub root: Root,
    pub members: Vec<String>,
    /// Innermost enclosing symbol; `None` for module-level code.
    pub source: Option<u32>,
    pub range: SourceRange,
    /// Recovered from unexpanded macro tokens rather than parsed syntax.
    pub in_macro: bool,
}
