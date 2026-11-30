use std::ops::Range;

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::style::MORE;

/// What is left off the end of text cut short, so no separator dangles before the ellipsis.
const SEPARATORS: [char; 5] = [' ', '·', ',', ';', ':'];

/// A character and the style it is drawn in.
pub(crate) type Cell = (char, Style);

/// Breaks text into rows of at most `width` columns, at spaces where it can; each `\n` starts a row.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let cells: Vec<Cell> = text.chars().map(|c| (c, Style::new())).collect();
    rows(&cells, width)
        .iter()
        .map(|row| row.iter().map(|(c, _)| c).collect())
        .collect()
}

/// Styled text broken into rows as [`wrap`] breaks plain text, each row a line of styled spans.
pub(crate) fn wrap_styled(text: &[Cell], width: usize) -> Vec<Line<'static>> {
    rows(text, width).iter().map(|row| line(row)).collect()
}

fn rows(text: &[Cell], width: usize) -> Vec<Vec<Cell>> {
    let chars: Vec<char> = text.iter().map(|(c, _)| *c).collect();
    breaks(&chars, width, 0)
        .into_iter()
        .map(|row| text[row].to_vec())
        .collect()
}

/// Where text breaks into rows of at most `width` columns, the first row `indent` columns
/// narrower: each row as the range of chars it shows. A row breaks at a space, which no row
/// shows, or inside a word longer than a row; each `\n` ends a row.
pub(crate) fn breaks(text: &[char], width: usize, indent: usize) -> Vec<Range<usize>> {
    let width = width.max(1);
    let room = |rows: &Vec<Range<usize>>| match rows.is_empty() {
        true => width.saturating_sub(indent).max(1),
        false => width,
    };
    let mut rows = Vec::new();
    let mut from = 0;
    for paragraph in text.split(|c| *c == '\n') {
        let mut row: Option<Range<usize>> = None;
        let mut used = 0;
        for word in words(paragraph) {
            let word = word.start + from..word.end + from;
            let wide = columns(&text[word.clone()]);
            if let Some(open) = &mut row {
                if used + 1 + wide <= room(&rows) {
                    open.end = word.end;
                    used += 1 + wide;
                    continue;
                }
                rows.push(open.clone());
            }
            if wide <= room(&rows) {
                (row, used) = (Some(word), wide);
                continue;
            }
            let mut open = word.start..word.start;
            used = 0;
            for at in word {
                let w = text[at].width().unwrap_or(0);
                if used + w > room(&rows) && !open.is_empty() {
                    rows.push(open.clone());
                    (open, used) = (at..at, 0);
                }
                open.end = at + 1;
                used += w;
            }
            row = Some(open);
        }
        rows.push(row.unwrap_or(from..from));
        from += paragraph.len() + 1;
    }
    rows
}

/// The words of a paragraph split at single spaces, as ranges of it.
fn words(paragraph: &[char]) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = 0;
    for (n, c) in paragraph.iter().enumerate() {
        if *c == ' ' {
            words.push(start..n);
            start = n + 1;
        }
    }
    words.push(start..paragraph.len());
    words
}

/// The columns chars take on screen.
pub(crate) fn columns(chars: &[char]) -> usize {
    chars.iter().map(|c| c.width().unwrap_or(0)).sum()
}

/// One row as spans, a span per run of one style.
fn line(row: &[Cell]) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (c, style) in row {
        match spans.last_mut() {
            Some(span) if span.style == *style => span.content.to_mut().push(*c),
            _ => spans.push(Span::styled(c.to_string(), *style)),
        }
    }
    Line::from(spans)
}

/// Paragraphs wrapped to `width` and indented four columns past `depth` levels of two, the way
/// an item's detail is shown.
pub(crate) fn indented(paragraphs: &[String], width: usize, depth: u8) -> Vec<String> {
    let indent = " ".repeat(4 + 2 * usize::from(depth));
    paragraphs
        .iter()
        .flat_map(|p| wrap(p, width.saturating_sub(indent.len())))
        .map(|row| format!("{indent}{row}"))
        .collect()
}

/// The text if it fits in `width` columns, else as many of its words as fit before an ellipsis,
/// with no separator left dangling before it.
pub(crate) fn shorten(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_owned();
    }
    let room = width.saturating_sub(1);
    let first = wrap(text, room).into_iter().next().unwrap_or_default();
    let kept = first.trim_end_matches(SEPARATORS);
    format!("{kept}…")
}

/// The line within `width` columns: whole when it fits, else clipped with an ellipsis, in the style
/// of the text before it, after the last character that is not a separator.
pub(crate) fn ellipsis(line: &Line<'_>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return clip(line, 0, width);
    }
    let mut kept = clip(line, 0, width.saturating_sub(1));
    let style = kept.spans.last().map_or_else(Style::new, |span| span.style);
    if let Some(last) = kept.spans.last_mut() {
        last.content = last.content.trim_end_matches(SEPARATORS).to_string().into();
    }
    kept.spans.push(Span::styled(MORE, style));
    kept
}

/// A label within `width` columns: whole when it fits; else, when its last part follows a ` · `
/// and fits with at least [`HEAD`] columns of what is before it, that part kept whole and what is
/// before it clipped with an ellipsis; else the label clipped with an ellipsis.
pub(crate) fn label(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let cut = |text: &str, width: usize| {
        let kept = clip(&Line::from(text), 0, width.saturating_sub(1)).to_string();
        format!("{}{MORE}", kept.trim_end_matches(SEPARATORS))
    };
    match text.rsplit_once(" · ") {
        Some((head, tail)) if tail.width() + 3 + HEAD < width => {
            format!("{} · {tail}", cut(head, width - tail.width() - 3))
        }
        _ => cut(text, width),
    }
}

/// The fewest columns of a label kept before its last part.
const HEAD: usize = 4;

/// The part of `line` that starts `skip` columns in and fits in `width` columns, styles kept.
pub(crate) fn clip(line: &Line<'_>, skip: usize, width: usize) -> Line<'static> {
    let mut column = 0;
    let mut used = 0;
    let mut spans = Vec::new();
    'spans: for span in &line.spans {
        let mut kept = String::new();
        for c in span.content.chars() {
            let w = c.width().unwrap_or(0);
            if column >= skip {
                if used + w > width {
                    spans.push(Span::styled(kept, span.style));
                    break 'spans;
                }
                kept.push(c);
                used += w;
            }
            column += w;
        }
        if !kept.is_empty() {
            spans.push(Span::styled(kept, span.style));
        }
    }
    Line::from(spans).style(line.style)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_at_spaces() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
    }

    #[test]
    fn splits_words_longer_than_a_row() {
        assert_eq!(wrap("abcdefgh", 3), ["abc", "def", "gh"]);
    }

    #[test]
    fn keeps_newlines_and_empty_paragraphs() {
        assert_eq!(wrap("a\n\nb", 5), ["a", "", "b"]);
    }

    #[test]
    fn shortens_at_a_word_with_an_ellipsis() {
        assert_eq!(shorten("part 1/2 · lib.rs", 20), "part 1/2 · lib.rs");
        assert_eq!(
            shorten("part 1/2 · the newtype · lib.rs", 22),
            "part 1/2 · the…"
        );
        assert_eq!(shorten("part 1/2 · the newtype", 14), "part 1/2…");
        assert_eq!(shorten("abcdefgh", 4), "abc…");
    }

    #[test]
    fn a_label_keeps_its_last_part_and_clips_what_is_before_it() {
        let text = "1. the Celsius newtype · 2 questions";
        assert_eq!(label(text, 40), text);
        assert_eq!(label(text, 26), "1. the Cels… · 2 questions");
        assert_eq!(label(text, 18), "1. the Celsius ne…");
        assert_eq!(label("no parts at all", 8), "no part…");
    }

    #[test]
    fn clips_across_spans_from_a_column() {
        let line = Line::from(vec![Span::raw("abc"), Span::raw("def")]);
        assert_eq!(clip(&line, 2, 3).to_string(), "cde");
    }
}
