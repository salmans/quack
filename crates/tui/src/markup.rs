use ratatui::style::Style;

use crate::style::Role;
use crate::wrap::Cell;

/// The agent's text as styled cells: a span in single backticks is drawn as code, a span in
/// double asterisks as bold and a span in double equals signs as highlighted, without their
/// markers. A marker with no partner before the end of the line stays as written, and so does
/// every other kind of Markdown.
pub(crate) fn cells(text: &str) -> Vec<Cell> {
    let chars: Vec<char> = text.chars().collect();
    let mut cells = Vec::new();
    read(&chars, Style::new(), &mut cells);
    cells
}

fn read(chars: &[char], base: Style, cells: &mut Vec<Cell>) {
    let mut at = 0;
    while at < chars.len() {
        let rest = &chars[at..];
        if let Some(inner) = code(rest) {
            let look = base.patch(Role::Literal.style());
            cells.extend(inner.iter().map(|c| (*c, look)));
            at += inner.len() + 2;
        } else if let Some(inner) = paired(rest, '*') {
            read(inner, base.patch(Role::Strong.style()), cells);
            at += inner.len() + 4;
        } else if let Some(inner) = key(rest) {
            let look = Role::Key.style();
            cells.extend(inner.iter().filter(|c| **c != '`').map(|c| (*c, look)));
            at += inner.len() + 4;
        } else {
            let run = rest.iter().take_while(|c| **c == rest[0]).count();
            let literal = if rest[0] == '`' { run } else { 1 };
            cells.extend(rest[..literal].iter().map(|c| (*c, base)));
            at += literal;
        }
    }
}

/// A paragraph of an item's detail as styled cells: quiet, or, when it opens with a label of one
/// or two short words and a colon, the label quiet and the value plain.
pub(crate) fn detail(text: &str) -> Vec<Cell> {
    let quiet = Role::Quiet.style();
    let chars: Vec<char> = text.chars().collect();
    let split = label(text).unwrap_or(0);
    let mut cells: Vec<Cell> = chars[..split].iter().map(|c| (*c, quiet)).collect();
    let base = match split {
        0 => quiet,
        _ => Role::Text.style(),
    };
    read(&chars[split..], base, &mut cells);
    cells
}

/// The chars a detail's label takes, its colon and space included.
fn label(text: &str) -> Option<usize> {
    let (head, _) = text.split_once(": ")?;
    let words: Vec<&str> = head.split(' ').collect();
    let short = words.len() <= 2
        && head.chars().count() <= 20
        && words.iter().all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        });
    short.then(|| head.chars().count() + 2)
}

/// What lies between a single backtick at the start and the next single one on the line.
fn code(chars: &[char]) -> Option<&[char]> {
    if chars.first() != Some(&'`') || chars.get(1) == Some(&'`') {
        return None;
    }
    let end = partner(&chars[1..], |rest| {
        rest[0] == '`' && rest.get(1) != Some(&'`')
    })?;
    (end > 0).then(|| &chars[1..=end])
}

/// What lies between a doubled marker at the start and the next one on the line.
fn paired(chars: &[char], marker: char) -> Option<&[char]> {
    let marker = [marker, marker];
    if !chars.starts_with(&marker) {
        return None;
    }
    let end = partner(&chars[2..], |rest| rest.starts_with(&marker))?;
    (end > 0).then(|| &chars[2..2 + end])
}

/// What lies between `==` and `==` when both hug it, which the operator in running code does not.
fn key(chars: &[char]) -> Option<&[char]> {
    let inner = paired(chars, '=')?;
    let hugged = |c: Option<&char>| c.is_some_and(|c| !c.is_whitespace() && *c != '=');
    (hugged(inner.first()) && hugged(inner.last())).then_some(inner)
}

/// Where the closing marker starts, if one does before the line ends.
fn partner(chars: &[char], closes: impl Fn(&[char]) -> bool) -> Option<usize> {
    (0..chars.len())
        .take_while(|n| chars[*n] != '\n')
        .find(|n| closes(&chars[*n..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrap::wrap_styled;

    /// The text as the owner reads it, with code in `<>`, bold in `[]` and both in `{}`.
    fn seen(text: &str) -> String {
        let marks = |look: Style| match look {
            _ if look == Role::Literal.style() => ("<", ">"),
            _ if look == Role::Strong.style() => ("[", "]"),
            _ if look == Role::Key.style() => ("!", "!"),
            _ if look == Role::Strong.style().patch(Role::Literal.style()) => ("{", "}"),
            _ => ("", ""),
        };
        let mut out = String::new();
        let mut last = Style::new();
        for (c, look) in cells(text) {
            if look != last {
                out.push_str(marks(last).1);
                out.push_str(marks(look).0);
                last = look;
            }
            out.push(c);
        }
        out.push_str(marks(last).1);
        out
    }

    #[test]
    fn a_detail_label_is_quiet_and_its_value_plain() {
        let cells = detail("Status: adopted");
        assert_eq!(cells[0].1, Role::Quiet.style());
        assert_eq!(cells[7].1, Role::Quiet.style());
        assert_eq!(cells[8].1, Role::Text.style());
        let plain = detail("advance moves on: even when empty.");
        assert!(plain.iter().all(|(_, look)| *look == Role::Quiet.style()));
    }

    #[test]
    fn backticks_become_code_without_them() {
        assert_eq!(seen("Call `show` first."), "Call <show> first.");
    }

    #[test]
    fn double_asterisks_become_bold_without_them() {
        assert_eq!(seen("This **matters** here."), "This [matters] here.");
    }

    #[test]
    fn double_equals_signs_highlight_what_they_hug_and_leave_an_operator_alone() {
        assert_eq!(seen("It ==drops `x`== here."), "It !drops x! here.");
        for plain in ["if a == b and c == d", "a ==b", "====", "a === b === c"] {
            assert_eq!(seen(plain), plain);
        }
    }

    #[test]
    fn code_inside_bold_is_both() {
        assert_eq!(seen("**the `x` fn**"), "[the ]{x}[ fn]");
    }

    #[test]
    fn bold_markers_inside_code_stay() {
        assert_eq!(seen("`a ** b`"), "<a ** b>");
    }

    #[test]
    fn a_lone_marker_stays_literal() {
        assert_eq!(seen("a lone ` stays"), "a lone ` stays");
        assert_eq!(seen("a lone ** stays"), "a lone ** stays");
        assert_eq!(seen("one *star* only"), "one *star* only");
        assert_eq!(seen("empty `` and ****"), "empty `` and ****");
    }

    #[test]
    fn a_marker_does_not_pair_across_a_line() {
        assert_eq!(seen("`open\nclose`"), "`open\nclose`");
    }

    #[test]
    fn fences_headings_lists_and_links_stay_as_written() {
        let text = "```rust\n# Heading\n- item\n[link](url)\n| a | b |\n```";
        assert_eq!(seen(text), text);
    }

    #[test]
    fn styled_spans_wrap_like_plain_text_and_keep_their_style() {
        let lines = wrap_styled(&cells("one `two three` **four five**"), 9);
        let rows: Vec<String> = lines.iter().map(ToString::to_string).collect();
        assert_eq!(rows, ["one two", "three", "four five"]);
        let styles = |n: usize| -> Vec<(String, Style)> {
            lines[n]
                .spans
                .iter()
                .map(|span| (span.content.to_string(), span.style))
                .collect()
        };
        assert_eq!(
            styles(0),
            [
                ("one ".into(), Style::new()),
                ("two".into(), Role::Literal.style())
            ]
        );
        assert_eq!(styles(1), [("three".into(), Role::Literal.style())]);
        assert_eq!(styles(2), [("four five".into(), Role::Strong.style())]);
    }
}
