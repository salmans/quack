//! A diagram the agent wrote as Mermaid source, drawn in box characters. A file that keeps the
//! source, as the batch's does, shows as a picture where Mermaid is rendered.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use ratatui::text::Line;
use unicode_width::UnicodeWidthStr;

use crate::style::Role;
use crate::wrap::{Cell, line, wrap_styled};

const FENCE: &str = "```";
/// How many drawings are kept, so that a frame does not lay out again what the last one did.
const KEPT: usize = 64;

thread_local! {
    static DRAWN: RefCell<HashMap<(String, usize), Drawing>> = RefCell::new(HashMap::new());
}

/// What came of drawing a source at a width.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Drawing {
    Fits(Vec<String>),
    /// It can be drawn, but not in this width without cutting its labels.
    Wide,
    Unreadable,
}

/// The lines a diagram's fences enclose and how many lines it takes with them, when the first
/// line opens one that a later line closes.
pub(crate) fn fenced<'a, 'b>(lines: &'a [&'b str]) -> Option<(&'a [&'b str], usize)> {
    let kind = lines.first()?.trim().strip_prefix(FENCE)?;
    if kind.trim() != "mermaid" {
        return None;
    }
    let end = lines.iter().skip(1).position(|line| line.trim() == FENCE)?;
    Some((&lines[1..=end], end + 2))
}

/// The diagram in rows at most `width` wide, or its source where it cannot be drawn.
pub(crate) fn rows(source: &[&str], width: usize) -> Vec<Line<'static>> {
    match drawn(&source.join("\n"), width) {
        Drawing::Fits(rows) => rows.iter().map(|row| inked(row)).collect(),
        Drawing::Wide => {
            let note = ["The diagram is wider than this pane, so this is its source."];
            written(&note, width)
                .chain(written(source, width))
                .collect()
        }
        Drawing::Unreadable => written(source, width).collect(),
    }
}

/// The source as the agent wrote it, quiet.
fn written(source: &[&str], width: usize) -> impl Iterator<Item = Line<'static>> {
    source.iter().flat_map(move |text| {
        let cells: Vec<Cell> = text.chars().map(|c| (c, Role::Quiet.style())).collect();
        wrap_styled(&cells, width)
    })
}

/// A drawn row with its lines quiet, its arrowheads in the accent and its words plain.
fn inked(row: &str) -> Line<'static> {
    let cells: Vec<Cell> = row
        .chars()
        .map(|c| {
            let role = match c {
                '▸' | '◂' | '▴' | '▾' => Role::Accent,
                '\u{2500}'..='\u{257f}' => Role::Quiet,
                _ => Role::Text,
            };
            (c, role.style())
        })
        .collect();
    line(&cells)
}

fn drawn(source: &str, width: usize) -> Drawing {
    let key = (source.to_owned(), width);
    if let Some(known) = DRAWN.with_borrow(|kept| kept.get(&key).cloned()) {
        return known;
    }
    let drawing = draw(source, width);
    DRAWN.with_borrow_mut(|kept| {
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(key, drawing.clone());
    });
    drawing
}

/// Draws the source as written, or turned on its side where only that fits.
fn draw(source: &str, width: usize) -> Drawing {
    let Ok(free) = mermaid_text::render(source) else {
        return Drawing::Unreadable;
    };
    let words: HashSet<&str> = words(&free).collect();
    [Some(source.to_owned()), turned(source)]
        .into_iter()
        .flatten()
        .filter_map(|source| mermaid_text::render_with_width(&source, Some(width)).ok())
        .find(|drawing| fits(drawing, &words, width))
        .map_or(Drawing::Wide, |drawing| Drawing::Fits(trimmed(&drawing)))
}

/// Whether the drawing is within `width` with each of its words whole: squeezed, a label breaks.
fn fits(drawing: &str, all: &HashSet<&str>, width: usize) -> bool {
    let seen: HashSet<&str> = words(drawing).collect();
    drawing.lines().all(|line| line.trim_end().width() <= width)
        && all.iter().all(|word| seen.contains(word))
}

fn words(drawing: &str) -> impl Iterator<Item = &str> {
    drawing
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
}

/// The flowchart running the other way, if the source is one.
fn turned(source: &str) -> Option<String> {
    let (first, rest) = source.split_once('\n')?;
    let mut opening = first.split_whitespace();
    let kind = opening
        .next()
        .filter(|kind| matches!(*kind, "graph" | "flowchart"))?;
    let way = match opening.next()? {
        "LR" | "RL" => "TD",
        "TD" | "TB" | "BT" => "LR",
        _ => return None,
    };
    Some(format!("{kind} {way}\n{rest}"))
}

/// The drawing's rows without blank ones at either end or spaces at a row's end.
fn trimmed(drawing: &str) -> Vec<String> {
    let rows = drawing.trim_matches('\n').lines();
    let mut rows: Vec<String> = rows.map(|row| row.trim_end().to_owned()).collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAIN: &str = "graph LR\n  member -->|open| embedding\n  embedding -->|link| below";

    fn shown(source: &str, width: usize) -> Vec<String> {
        let lines: Vec<&str> = source.lines().collect();
        let rows = rows(&lines, width);
        rows.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_diagram_is_drawn_within_the_width() {
        assert_eq!(
            shown(CHAIN, 60),
            [
                "┌────────┐  open ┌───────────┐  link ┌───────┐",
                "│ member │──────▸│ embedding │──────▸│ below │",
                "└────────┘       └───────────┘       └───────┘",
            ]
        );
    }

    #[test]
    fn one_too_wide_runs_the_other_way() {
        let rows = shown(CHAIN, 24);
        assert!(rows.iter().all(|row| row.width() <= 24), "{rows:#?}");
        assert!(rows.len() > 8 && rows[1].contains("member"), "{rows:#?}");
    }

    #[test]
    fn one_that_would_break_its_labels_shows_its_source() {
        let state = "stateDiagram-v2\n  Open --> Adopted: adopt\n  Open --> Aside: reject";
        let rows = shown(state, 18);
        assert!(rows[0].starts_with("The diagram is"), "{rows:#?}");
        assert!(rows.concat().contains("Adopted: adopt"), "{rows:#?}");
    }

    #[test]
    fn one_that_cannot_be_read_shows_its_source() {
        assert_eq!(shown("pictures\n  a to b", 40), ["pictures", "  a to b"]);
    }

    #[test]
    fn only_a_closed_mermaid_block_is_a_diagram() {
        let block = ["```mermaid", "graph LR", "```", "after"];
        assert_eq!(fenced(&block), Some((&block[1..2], 3)));
        assert_eq!(fenced(&block[..2]), None);
        assert_eq!(fenced(&["```rust", "x", "```"]), None);
    }
}
