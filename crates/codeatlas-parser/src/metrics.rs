//! Cyclomatic complexity and nesting depth, driven by per-language tables.

use std::collections::HashSet;
use tree_sitter::Node;

/// Node kinds that contribute to metrics in one language.
pub struct MetricRules {
    /// Each occurrence adds one path.
    pub decisions: &'static [&'static str],
    /// Nodes whose `operator` child is a short-circuit operator add one path.
    pub logical: &'static [&'static str],
    pub logical_operators: &'static [&'static str],
    pub nesting: &'static [&'static str],
    /// `(child, parent)` pairs where the child continues the parent's level,
    /// as in `else if`.
    pub flat: &'static [(&'static str, &'static str)],
}

pub(crate) struct Measured {
    pub cyclomatic: u32,
    pub max_nesting: u32,
}

/// Measures a callable. Subtrees rooted at another symbol are skipped because
/// they are measured on their own; anonymous callbacks count towards the
/// enclosing symbol.
pub(crate) fn measure(
    root: Node<'_>,
    source: &str,
    rules: &MetricRules,
    symbols: &HashSet<usize>,
) -> Measured {
    let mut result = Measured {
        cyclomatic: 1,
        max_nesting: 0,
    };
    let mut stack = vec![(root, 0u32)];
    while let Some((node, depth)) = stack.pop() {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if symbols.contains(&child.id()) {
                continue;
            }
            let kind = child.kind();
            if rules.decisions.contains(&kind) && !is_wildcard_arm(child, source) {
                result.cyclomatic += 1;
            }
            if rules.logical.contains(&kind)
                && child
                    .child_by_field_name("operator")
                    .is_some_and(|op| rules.logical_operators.contains(&op.kind()))
            {
                result.cyclomatic += 1;
            }
            let nests = rules.nesting.contains(&kind) && !rules.flat.contains(&(kind, node.kind()));
            let depth = depth + u32::from(nests);
            result.max_nesting = result.max_nesting.max(depth);
            stack.push((child, depth));
        }
    }
    result
}

/// `_ =>` in Rust and `case _:` in Python are the default branch, which adds
/// no path, matching how `default:` is treated in JavaScript.
fn is_wildcard_arm(node: Node<'_>, source: &str) -> bool {
    let pattern = match node.kind() {
        "match_arm" => node.child_by_field_name("pattern"),
        "case_clause" => node.named_child(0),
        _ => return false,
    };
    pattern.is_some_and(|p| &source[p.byte_range()] == "_")
}
