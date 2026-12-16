//! A text of the agent's as rows. A line that opens with a cue hangs its later rows under its
//! text. A line that opens with a fold's mark heads a fold: the lines after it, up to the next
//! such line, show only while the fold is open. A fenced Mermaid block is drawn as a diagram.

use ratatui::text::{Line, Span};

use crate::cue::{self, Cue};
use crate::diagram;
use crate::markup;
use crate::style::{CLOSED, DIVIDER, OPEN, Role};
use crate::wrap::{Cell, hanging, wrap_styled};

/// A row, with the fold it heads, counted from 0 in the text, if it heads one.
pub(crate) struct Row {
    pub(crate) line: Line<'static>,
    pub(crate) fold: Option<usize>,
}

/// The text in rows `width` wide, with the folds `open` says are open.
pub(crate) fn rows(text: &str, width: usize, open: impl Fn(usize) -> bool) -> Vec<Row> {
    let lines: Vec<&str> = text.split('\n').collect();
    let heads: Vec<usize> = (0..lines.len())
        .filter(|n| head(lines[*n]).is_some())
        .collect();
    let until = |n: usize| heads.get(n).copied().unwrap_or(lines.len());
    let before = match heads.is_empty() {
        true => &lines[..],
        false => trimmed(&lines[..until(0)]),
    };
    let mut rows: Vec<Row> = block(before, width)
        .into_iter()
        .map(|line| Row { line, fold: None })
        .collect();
    for (n, at) in heads.iter().enumerate() {
        let title = head(lines[*at]).unwrap_or_default();
        let body = trimmed(&lines[at + 1..until(n + 1)]);
        let open = open(n);
        rows.extend(
            heading(title, body, open, width)
                .into_iter()
                .map(|line| Row {
                    line,
                    fold: Some(n),
                }),
        );
        if !open {
            continue;
        }
        let inside = block(body, width.saturating_sub(2));
        rows.extend(inside.into_iter().map(|row| {
            let mut spans = vec![Span::styled(format!("{DIVIDER} "), Role::Quiet.style())];
            spans.extend(row.spans);
            Row {
                line: Line::from(spans),
                fold: None,
            }
        }));
    }
    rows
}

/// The text in rows `width` wide with every fold open, for a place that keeps the whole of it.
pub(crate) fn whole(text: &str, width: usize) -> Vec<Line<'static>> {
    rows(text, width, |_| true)
        .into_iter()
        .map(|row| row.line)
        .collect()
}

/// Lines of the text in rows, a diagram among them drawn.
fn block(mut lines: &[&str], width: usize) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    while let Some((first, rest)) = lines.split_first() {
        lines = match diagram::fenced(lines) {
            Some((source, taken)) => {
                rows.extend(diagram::rows(source, width));
                &lines[taken..]
            }
            None => {
                rows.extend(line(first, width));
                rest
            }
        };
    }
    rows
}

/// What a closed fold holds: how many words, and whether a diagram.
fn holds(mut body: &[&str]) -> String {
    let (mut words, mut drawn) = (0, false);
    while let Some((first, rest)) = body.split_first() {
        body = match diagram::fenced(body) {
            Some((_, taken)) => {
                drawn = true;
                &body[taken..]
            }
            None => {
                words += first.split_whitespace().count();
                rest
            }
        };
    }
    let words = match words {
        0 => String::new(),
        1 => " · 1 word".into(),
        n => format!(" · {n} words"),
    };
    format!("{words}{}", if drawn { " · diagram" } else { "" })
}

/// One line of the text in rows, its later rows under the text its cue opens.
pub(crate) fn line(text: &str, width: usize) -> Vec<Line<'static>> {
    match cue::lead(text.trim_start()) {
        Some((cue, mark, rest)) => {
            let mark = Span::styled(format!("{mark} "), cue.role().style());
            hanging(mark, &markup::cells(rest), width)
        }
        None => wrap_styled(&markup::cells(text), width),
    }
}

/// An item's label as cells: the cue it opens with, or that follows its number, in the cue's role.
pub(crate) fn label(text: &str) -> Vec<Cell> {
    let mut cells = markup::cells(text);
    let mut from = 0;
    for word in text.split(' ').take(2) {
        // A number that opens a label is the item's own, not a step.
        if let Some(cue) = Cue::find(word).filter(|cue| *cue != Cue::Step) {
            for (_, look) in cells.iter_mut().skip(from).take(word.chars().count()) {
                *look = cue.role().style();
            }
        }
        from += word.chars().count() + 1;
    }
    cells
}

/// The title of the fold a line heads, if it heads one.
fn head(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let title = line
        .strip_prefix(CLOSED)
        .or_else(|| line.strip_prefix(OPEN))?;
    title.strip_prefix(' ').map(str::trim)
}

/// A fold's heading: whether it is open, its title, and while it is closed how much is in it.
fn heading(title: &str, body: &[&str], open: bool, width: usize) -> Vec<Line<'static>> {
    let mark = if open { OPEN } else { CLOSED };
    let mut cells = markup::cells(title);
    if !open {
        cells.extend(holds(body).chars().map(|c| (c, Role::Quiet.style())));
    }
    let mark = Span::styled(format!("{mark} "), Role::Accent.style());
    hanging(mark, &cells, width)
}

/// The lines without the blank ones at either end.
fn trimmed<'a, 'b>(lines: &'a [&'b str]) -> &'a [&'b str] {
    let blank = |line: &&str| line.trim().is_empty();
    let first = lines.iter().position(|line| !blank(line));
    let last = lines.iter().rposition(|line| !blank(line));
    match (first, last) {
        (Some(first), Some(last)) => &lines[first..=last],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "◆ One machine per link, so no two links share state.\n\
                        ∵ one table needed a lock\n\
                        \n\
                        ▸ How it ends\n\
                        The loop stops when both ends closed.\n\
                        \n\
                        ▸ Who calls it";

    fn seen(open: impl Fn(usize) -> bool) -> Vec<String> {
        let rows = rows(TEXT, 30, open);
        rows.iter().map(|row| row.line.to_string()).collect()
    }

    #[test]
    fn closed_folds_show_their_title_and_how_much_is_in_them() {
        assert_eq!(
            seen(|_| false),
            [
                "◆ One machine per link, so no",
                "  two links share state.",
                "∵ one table needed a lock",
                "▸ How it ends · 7 words",
                "▸ Who calls it",
            ]
        );
    }

    #[test]
    fn an_open_fold_shows_its_body_beside_a_bar() {
        assert_eq!(
            seen(|n| n == 0)[3..],
            [
                "▾ How it ends",
                "│ The loop stops when both",
                "│ ends closed.",
                "▸ Who calls it",
            ]
        );
        let folds: Vec<_> = rows(TEXT, 30, |_| true)
            .iter()
            .map(|row| row.fold)
            .collect();
        assert_eq!(folds[3..], [Some(0), None, None, Some(1)]);
    }

    #[test]
    fn a_diagram_is_drawn_in_the_open_and_in_a_fold_that_says_it_has_one() {
        let text = "◆ Two ends.\n```mermaid\ngraph LR\n a --> b\n```\n▸ Shape\nSo:\n\
                    ```mermaid\ngraph LR\n c --> d\n```";
        let seen = |open: bool| -> Vec<String> {
            let rows = rows(text, 30, |_| open);
            rows.iter().map(|row| row.line.to_string()).collect()
        };
        assert!(seen(false)[2].starts_with("│ a │"), "{:#?}", seen(false));
        assert_eq!(seen(false).last().unwrap(), "▸ Shape · 1 word · diagram");
        let opened = seen(true);
        assert!(
            opened.iter().any(|row| row.starts_with("│ │ c │")),
            "{opened:#?}"
        );
    }

    #[test]
    fn text_without_cues_or_folds_is_wrapped_as_written() {
        let rows: Vec<String> = whole("One two.\n\nThree.\n", 20)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(rows, ["One two.", "", "Three.", ""]);
    }

    #[test]
    fn a_labels_cue_has_its_own_look_wherever_its_number_puts_it() {
        let cells = label("4 ▲ It drops");
        assert_eq!(cells[2], ('▲', Role::Warning.style()));
        assert_eq!(cells[0].1, Role::Text.style());
        assert_eq!(label("◆ Sound")[0].1, Role::Accent.style());
        assert_eq!(label("a b ▲ c")[4].1, Role::Text.style());
    }
}
