//! Language adapters that turn source text into [`FileFacts`].
//!
//! Tree-sitter supplies syntax only. Each adapter layers lexical scoping on
//! top so that shadowed and unrelated names are never confused; anything that
//! needs another file is left to the linker.

mod builder;
mod ecmascript;
mod metrics;
mod python;
mod rust;
mod scope;

use codeatlas_core::{FileFacts, Language};
use tree_sitter::Node;

pub use builder::Builder;
pub use metrics::MetricRules;

#[derive(Debug)]
pub enum ParseError {
    /// The bundled grammar was rejected by the parser runtime.
    Grammar(String),
    /// The parser produced no tree.
    NoTree,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Grammar(message) => write!(f, "incompatible grammar: {message}"),
            ParseError::NoTree => f.write_str("the parser produced no syntax tree"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Extension point for supporting a language.
///
/// Implementations walk the tree once, declaring names and recording
/// references on the [`Builder`]. Lookups are deferred until the walk is
/// complete, so declaration order does not matter.
pub trait LanguageAdapter: Sync {
    fn grammar(&self, language: Language) -> tree_sitter::Language;
    fn metric_rules(&self) -> &'static MetricRules;
    fn extract<'t>(&self, root: Node<'t>, builder: &mut Builder<'t>);

    /// Replaces valid code that the grammar does not know by code of the same
    /// length and meaning. Consulted only for files with syntax errors.
    fn rewrite(&self, _language: Language, _source: &str) -> Option<String> {
        None
    }
}

fn adapter(language: Language) -> &'static dyn LanguageAdapter {
    match language {
        Language::TypeScript | Language::Tsx | Language::JavaScript | Language::Jsx => {
            &ecmascript::EcmaScript
        }
        Language::Python => &python::Python,
        Language::Rust => &rust::Rust,
    }
}

/// Parses one file. Syntax errors do not fail the call; they are listed in
/// [`FileFacts::syntax_errors`] and extraction continues around them.
pub fn parse(language: Language, source: &str) -> Result<FileFacts, ParseError> {
    let adapter = adapter(language);
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&adapter.grammar(language))
        .map_err(|e| ParseError::Grammar(e.to_string()))?;
    let mut tree = parser.parse(source, None).ok_or(ParseError::NoTree)?;
    if tree.root_node().has_error()
        && let Some(rewritten) = adapter.rewrite(language, source)
        && let Some(other) = parser.parse(&rewritten, None)
        && damage(other.root_node()) < damage(tree.root_node())
    {
        tree = other;
    }
    let mut builder = Builder::new(source, language);
    adapter.extract(tree.root_node(), &mut builder);
    Ok(builder.finish(tree.root_node(), adapter.metric_rules()))
}

/// How much of a file the grammar could not make sense of.
fn damage(root: Node<'_>) -> usize {
    let mut total = 0;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            total += 1 + node.byte_range().len();
        } else if node.has_error() {
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
    }
    total
}

/// Parses without extracting. Exposed so benchmarks can separate the cost of
/// the two stages.
pub fn syntax_tree(language: Language, source: &str) -> Result<tree_sitter::Tree, ParseError> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&adapter(language).grammar(language))
        .map_err(|e| ParseError::Grammar(e.to_string()))?;
    parser.parse(source, None).ok_or(ParseError::NoTree)
}
