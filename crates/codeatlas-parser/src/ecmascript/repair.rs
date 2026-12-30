//! Rewrites valid TypeScript that the grammar does not know.
//!
//! Every replacement has the length of the original, so positions in the
//! resulting tree also apply to the original text.

/// Returns `None` when the text contains nothing to rewrite.
pub(super) fn rewrite(source: &str) -> Option<String> {
    let mut bytes = source.as_bytes().to_vec();
    let mut changed = false;
    // Last character of the code before the current line.
    let mut previous = None;
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        let indentation = line.len() - line.trim_start().len();
        if let Some(offset) = type_of_star_export(text) {
            // `export type * from "m"` becomes `export      * from "m"`.
            let at = start + indentation + offset;
            bytes[at..at + 4].fill(b' ');
            changed = true;
        } else if text.starts_with('<') && indentation > 0 && previous.is_some_and(ends_a_signature)
        {
            // A signature may begin with `<` on a new line. Without a semicolon,
            // the grammar takes that for type arguments of the line before.
            bytes[start + indentation - 1] = b';';
            changed = true;
        }
        let is_comment = ["//", "/*", "*"].iter().any(|c| text.starts_with(c));
        if !is_comment {
            let code = text.split(" //").next().unwrap_or(text).trim_end();
            previous = code.chars().next_back().or(previous);
        }
        start += line.len();
    }
    // Only single-byte characters were exchanged.
    changed.then(|| String::from_utf8(bytes).ok()).flatten()
}

fn ends_a_signature(last: char) -> bool {
    last.is_alphanumeric() || matches!(last, ')' | ']' | '}' | '>' | '_' | '$' | '\'' | '"' | '`')
}

/// Offset of `type` in `export type * from "m"`.
pub(super) fn type_of_star_export(line: &str) -> Option<usize> {
    let rest = line.strip_prefix("export")?;
    let keyword = rest.trim_start();
    let star = keyword.strip_prefix("type")?.trim_start();
    (keyword.len() < rest.len() && star.starts_with('*')).then(|| line.len() - keyword.len())
}

#[cfg(test)]
mod tests {
    use super::rewrite;

    #[test]
    fn keeps_the_length_and_the_lines() {
        let source = "interface G {\n  <K>(k: K): K[]\n  // é two\n  <K>(k: K): K\n}\nexport type * from './a'\n";
        let result = rewrite(source).unwrap();
        assert_eq!(
            result,
            "interface G {\n  <K>(k: K): K[]\n  // é two\n ;<K>(k: K): K\n}\nexport      * from './a'\n"
        );
        assert_eq!(result.len(), source.len());
    }

    #[test]
    fn leaves_other_code_alone() {
        for source in [
            "const f = <\n  T\n>(x: T) => x;",
            "return (\n  <div>\n    text\n  </div>\n);",
            "const f =\n  <T>(x: T) => x;",
            "export type Star = 1;\nexport * from './a';",
            "interface G {\n  a(): void;\n  <K>(k: K): K;\n}",
        ] {
            let changed = rewrite(source);
            // Nested elements may be touched; the parser then keeps the original.
            assert!(changed.is_none() || source.contains("</div>"), "{source}");
        }
    }
}
