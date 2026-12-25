use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One-based line and one-based UTF-8 byte column.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
pub struct Position {
    pub line: u32,
    pub column: u32,
}

/// Half-open range: `end` is the position just past the last character.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
pub struct SourceRange {
    pub start: Position,
    pub end: Position,
}

impl SourceRange {
    pub fn line_count(&self) -> u32 {
        self.end.line.saturating_sub(self.start.line) + 1
    }

    pub fn contains_line(&self, line: u32) -> bool {
        (self.start.line..=self.end.line).contains(&line)
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Struct,
    Interface,
    Trait,
    Enum,
    TypeAlias,
    Module,
    Constant,
    Variable,
}

impl SymbolKind {
    pub fn is_callable(self) -> bool {
        matches!(self, SymbolKind::Function | SymbolKind::Method)
    }

    /// Kinds that own members and can be extended or instantiated.
    pub fn is_type_like(self) -> bool {
        matches!(
            self,
            SymbolKind::Class
                | SymbolKind::Struct
                | SymbolKind::Interface
                | SymbolKind::Trait
                | SymbolKind::Enum
                | SymbolKind::TypeAlias
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Class => "class",
            SymbolKind::Struct => "struct",
            SymbolKind::Interface => "interface",
            SymbolKind::Trait => "trait",
            SymbolKind::Enum => "enum",
            SymbolKind::TypeAlias => "type",
            SymbolKind::Module => "module",
            SymbolKind::Constant => "constant",
            SymbolKind::Variable => "variable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    Protected,
    /// Visible inside a crate or package only, such as `pub(crate)`.
    Internal,
    Private,
}

/// How a reference was connected to its target.
///
/// Ordered from strongest to weakest so that the confidence of a path is the
/// maximum over its edges.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// Follows directly from lexical scope or import and export declarations.
    Resolved,
    /// Depends on a documented heuristic, explained on the relationship.
    Inferred,
    /// Several declarations match and none can be preferred.
    Ambiguous,
    /// No declaration was found.
    Unresolved,
}

impl Resolution {
    pub fn label(self) -> &'static str {
        match self {
            Resolution::Resolved => "resolved",
            Resolution::Inferred => "inferred",
            Resolution::Ambiguous => "ambiguous",
            Resolution::Unresolved => "unresolved",
        }
    }
}

/// Size and branching measurements for a callable. Rules are documented in
/// `docs/metrics.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FunctionMetrics {
    pub cyclomatic: u32,
    pub lines: u32,
    pub max_nesting: u32,
    pub parameters: u32,
}
