//! The names on a line of code, which the owner points at to dig into one.

/// Words that name nothing of the code in the languages most reviewed, so pointing passes them.
const KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "case",
    "class",
    "const",
    "continue",
    "def",
    "do",
    "dyn",
    "elif",
    "else",
    "enum",
    "export",
    "extern",
    "false",
    "fn",
    "for",
    "from",
    "func",
    "function",
    "if",
    "impl",
    "import",
    "in",
    "interface",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "new",
    "nil",
    "null",
    "pub",
    "ref",
    "return",
    "self",
    "static",
    "struct",
    "super",
    "switch",
    "then",
    "this",
    "trait",
    "true",
    "try",
    "type",
    "use",
    "var",
    "void",
    "where",
    "while",
    "yield",
];

/// A name on a line: the column of its first character, counted in characters from 0, and its
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) column: usize,
    pub(crate) text: String,
}

/// The names of a line in its order: each run of letters, digits and underscores that does not
/// begin with a digit and is no keyword, outside a comment that runs to the line's end.
pub(crate) fn names(line: &str) -> Vec<Name> {
    let marks = ["//", "#", "--"].iter();
    let code = marks
        .filter_map(|mark| line.find(mark))
        .min()
        .map_or(line, |at| &line[..at]);
    // A line that is all comment still has names worth pointing at.
    let code = if code.trim().is_empty() { line } else { code };
    let mut names = Vec::new();
    let mut run: Option<Name> = None;
    for (column, c) in code.chars().enumerate() {
        match (&mut run, c.is_alphanumeric() || c == '_') {
            (Some(name), true) => name.text.push(c),
            (None, true) => {
                run = Some(Name {
                    column,
                    text: c.to_string(),
                });
            }
            (_, false) => names.extend(run.take()),
        }
    }
    names.extend(run);
    let named = |name: &Name| {
        let digit = name.text.starts_with(|c: char| c.is_ascii_digit());
        !digit && name.text != "_" && !KEYWORDS.contains(&name.text.as_str())
    };
    names.into_iter().filter(named).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(line: &str) -> Vec<String> {
        names(line).into_iter().map(|name| name.text).collect()
    }

    #[test]
    fn a_lines_names_leave_out_keywords_numbers_and_a_trailing_comment() {
        assert_eq!(
            texts("    pub fn apply(&mut self, entry: Entry) -> Result<u32> { // the fold"),
            ["apply", "entry", "Entry", "Result", "u32"]
        );
        assert_eq!(texts("let _ = total_2 + 42;"), ["total_2"]);
        assert_eq!(texts("    }"), [""; 0]);
    }

    #[test]
    fn a_name_knows_its_column_in_characters() {
        let found = names("é = naïve(x)");
        let columns: Vec<_> = found
            .iter()
            .map(|name| (name.column, name.text.as_str()))
            .collect();
        assert_eq!(columns, [(0, "é"), (4, "naïve"), (10, "x")]);
    }

    #[test]
    fn a_line_that_is_all_comment_keeps_its_names() {
        assert_eq!(
            texts("// see Ledger for the rule"),
            ["see", "Ledger", "the", "rule"]
        );
    }
}
