use std::ops::Range;

use host::Span;
use unicode_width::UnicodeWidthStr;

use crate::conversation::place;
use crate::wrap::{breaks, columns};

/// What the owner is typing, the code lines attached to it, and what was sent before.
pub(crate) struct Draft {
    pub(crate) text: String,
    /// The cursor, as a count of chars.
    cursor: usize,
    /// Where the owner set the mark, as a count of chars: the region is from there to the cursor.
    mark: Option<usize>,
    pub(crate) about: Option<Span>,
    /// The first row shown when the text has more rows than the input area.
    top: usize,
    history: Vec<String>,
    recall: Recall,
}

/// Whether the owner is typing fresh or paging through history, with the fresh text kept aside.
enum Recall {
    Fresh,
    Back { index: usize, stash: String },
}

/// Which way a movement or a deletion goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Back,
    Forward,
}

/// The draft laid out in rows of a field some columns wide, the first row after the lead.
pub(crate) struct Field {
    chars: Vec<char>,
    rows: Vec<Range<usize>>,
    lead: usize,
}

/// Where the cursor stands in the field: its row, and its column counted from the field's left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    pub(crate) row: usize,
    pub(crate) column: usize,
}

/// What every input line starts with.
pub(crate) const PROMPT: &str = "› ";

impl Draft {
    pub(crate) fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            mark: None,
            about: None,
            top: 0,
            history: Vec::new(),
            recall: Recall::Fresh,
        }
    }

    /// The command name being typed, when the text starts with `/`.
    pub(crate) fn command(&self) -> Option<&str> {
        self.text.strip_prefix('/')
    }

    /// The attached lines as the first row shows them before the text.
    pub(crate) fn tag(&self) -> Option<String> {
        self.about
            .as_ref()
            .map(|span| format!("[{}] ", place(span)))
    }

    /// The text laid out in a field `width` columns wide.
    pub(crate) fn field(&self, width: usize) -> Field {
        let chars: Vec<char> = self.text.chars().collect();
        let lead = PROMPT.width() + self.tag().map_or(0, |tag| tag.width());
        let rows = breaks(&chars, width, lead);
        Field { chars, rows, lead }
    }

    /// Where the cursor stands in a field `width` columns wide.
    pub(crate) fn spot(&self, width: usize) -> Spot {
        self.field(width).spot(self.cursor)
    }

    /// The first row shown in an area `height` rows tall, keeping the cursor's row in view.
    pub(crate) fn window(&self, width: usize, height: usize) -> usize {
        let row = self.spot(width).row;
        self.top.clamp((row + 1).saturating_sub(height.max(1)), row)
    }

    /// Keeps the cursor's row in view from now on.
    pub(crate) fn reveal(&mut self, width: usize, height: usize) {
        self.top = self.window(width, height);
    }

    /// Empties the draft and remembers its text.
    pub(crate) fn take(&mut self) -> (String, Option<Span>) {
        let text = std::mem::take(&mut self.text);
        self.cursor = 0;
        self.mark = None;
        self.top = 0;
        self.recall = Recall::Fresh;
        if self.history.last() != Some(&text) {
            self.history.push(text.clone());
        }
        (text, self.about.take())
    }

    pub(crate) fn insert(&mut self, c: char) {
        let at = self.byte(self.cursor);
        self.text.insert(at, c);
        self.cursor += 1;
        self.mark = None;
        self.recall = Recall::Fresh;
    }

    /// Inserts pasted text as it is, its line ends made newlines.
    pub(crate) fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let at = self.byte(self.cursor);
        self.text.insert_str(at, &text);
        self.cursor += text.chars().count();
        self.mark = None;
        self.recall = Recall::Fresh;
    }

    pub(crate) fn erase(&mut self) {
        if self.cursor > 0 {
            let _erased = self.cut(self.cursor - 1, self.cursor);
        }
    }

    pub(crate) fn erase_next(&mut self) {
        let _erased = self.cut(self.cursor, self.cursor + 1);
    }

    /// Deletes to the end of the line, or the line's end itself when the cursor is there, and
    /// gives what it deleted.
    pub(crate) fn kill_end(&mut self) -> String {
        let end = self.line_end();
        let end = if end == self.cursor { end + 1 } else { end };
        self.cut(self.cursor, end)
    }

    /// Deletes back to the start of the line and gives what it deleted.
    pub(crate) fn kill_start(&mut self) -> String {
        self.cut(self.line_start(), self.cursor)
    }

    /// Deletes to the start of the previous word or to the end of the next one, and gives what
    /// it deleted.
    pub(crate) fn kill_word(&mut self, direction: Direction) -> String {
        let to = self.word_edge(direction);
        self.cut(self.cursor.min(to), self.cursor.max(to))
    }

    /// Sets the mark where the cursor is.
    pub(crate) fn mark(&mut self) {
        self.mark = Some(self.cursor);
    }

    /// Drops the mark, and says whether there was one.
    pub(crate) fn unmark(&mut self) -> bool {
        self.mark.take().is_some()
    }

    /// The chars between the mark and the cursor, when there is a mark and they are apart.
    pub(crate) fn region(&self) -> Option<Range<usize>> {
        let mark = self.mark?.min(self.len());
        let region = mark.min(self.cursor)..mark.max(self.cursor);
        (!region.is_empty()).then_some(region)
    }

    /// The text of the region, whose mark is dropped.
    pub(crate) fn copy(&mut self) -> Option<String> {
        let region = self.region()?;
        self.mark = None;
        Some(self.chars()[region].iter().collect())
    }

    /// Deletes the region and gives its text.
    pub(crate) fn kill_region(&mut self) -> Option<String> {
        let region = self.region()?;
        Some(self.cut(region.start, region.end))
    }

    pub(crate) fn step(&mut self, direction: Direction) {
        self.cursor = match direction {
            Direction::Back => self.cursor.saturating_sub(1),
            Direction::Forward => (self.cursor + 1).min(self.len()),
        };
    }

    /// Moves to the start of the previous word or the end of the next one.
    pub(crate) fn word(&mut self, direction: Direction) {
        self.cursor = self.word_edge(direction);
    }

    /// Moves to the start of the cursor's row, or of its line when it is already there.
    pub(crate) fn home(&mut self, width: usize) {
        let field = self.field(width);
        let start = field.rows[field.spot(self.cursor).row].start;
        self.cursor = match start == self.cursor {
            true => self.line_start(),
            false => start,
        };
    }

    /// Moves to the end of the cursor's row, or of its line when it is already there.
    pub(crate) fn end(&mut self, width: usize) {
        let field = self.field(width);
        let end = field.end(field.spot(self.cursor).row);
        self.cursor = match end == self.cursor {
            true => self.line_end(),
            false => end,
        };
    }

    /// Moves to the start or the end of the whole text.
    pub(crate) fn edge(&mut self, direction: Direction) {
        self.cursor = match direction {
            Direction::Back => 0,
            Direction::Forward => self.len(),
        };
    }

    /// Moves a row up or down at the same column; past the first or the last row, through history.
    pub(crate) fn row(&mut self, direction: Direction, width: usize) {
        let field = self.field(width);
        let spot = field.spot(self.cursor);
        let row = match direction {
            Direction::Back => spot.row.checked_sub(1),
            Direction::Forward => Some(spot.row + 1).filter(|row| *row < field.rows.len()),
        };
        match row {
            Some(row) => self.cursor = field.at(row, spot.column),
            None => self.recall(direction),
        }
    }

    /// Shows the line sent before the one shown, or after it.
    pub(crate) fn recall(&mut self, direction: Direction) {
        match direction {
            Direction::Back => self.older(),
            Direction::Forward => self.newer(),
        }
    }

    fn older(&mut self) {
        let (index, stash) = match std::mem::replace(&mut self.recall, Recall::Fresh) {
            Recall::Back { index, stash } => (index.saturating_sub(1), stash),
            Recall::Fresh => match self.history.len().checked_sub(1) {
                Some(last) => (last, std::mem::take(&mut self.text)),
                None => return,
            },
        };
        self.show(self.history[index].clone());
        self.recall = Recall::Back { index, stash };
    }

    fn newer(&mut self) {
        match std::mem::replace(&mut self.recall, Recall::Fresh) {
            Recall::Fresh => {}
            Recall::Back { index, stash } if index + 1 >= self.history.len() => self.show(stash),
            Recall::Back { index, stash } => {
                self.recall = Recall::Back {
                    index: index + 1,
                    stash,
                };
                self.show(self.history[index + 1].clone());
            }
        }
    }

    /// Extends a `/` line to the longest name all matching commands share.
    pub(crate) fn complete<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        let Some(typed) = self.command() else { return };
        let mut matching = names.filter(|n| n.starts_with(typed));
        let Some(first) = matching.next() else { return };
        let common = matching.fold(first, |common, name| {
            let shared = common
                .char_indices()
                .zip(name.chars())
                .take_while(|((_, a), b)| a == b)
                .last()
                .map_or(0, |((i, a), _)| i + a.len_utf8());
            &common[..shared]
        });
        let completed = format!("/{common}");
        self.show(completed);
    }

    fn show(&mut self, text: String) {
        self.text = text;
        self.cursor = self.len();
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    fn chars(&self) -> Vec<char> {
        self.text.chars().collect()
    }

    fn byte(&self, char_index: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_index)
            .map_or(self.text.len(), |(i, _)| i)
    }

    /// Deletes the chars from `from` up to `to` and gives them; the mark goes with any deletion.
    fn cut(&mut self, from: usize, to: usize) -> String {
        let (from, to) = (self.byte(from), self.byte(to.min(self.len())));
        let cut: String = self.text.drain(from..to).collect();
        self.cursor = self.text[..from].chars().count();
        self.mark = None;
        self.recall = Recall::Fresh;
        cut
    }

    fn line_start(&self) -> usize {
        let chars = self.chars();
        chars[..self.cursor]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |n| n + 1)
    }

    fn line_end(&self) -> usize {
        let chars = self.chars();
        chars[self.cursor..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(chars.len(), |n| self.cursor + n)
    }

    /// Where the previous word starts or the next one ends; a word is a run of letters, digits
    /// and underscores.
    fn word_edge(&self, direction: Direction) -> usize {
        let chars = self.chars();
        let inside = |at: usize| {
            chars
                .get(at)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_')
        };
        let mut at = self.cursor;
        match direction {
            Direction::Back => {
                while at > 0 && !inside(at - 1) {
                    at -= 1;
                }
                while at > 0 && inside(at - 1) {
                    at -= 1;
                }
            }
            Direction::Forward => {
                while at < chars.len() && !inside(at) {
                    at += 1;
                }
                while at < chars.len() && inside(at) {
                    at += 1;
                }
            }
        }
        at
    }
}

impl Field {
    /// The rows as ranges of the text's chars.
    pub(crate) fn rows(&self) -> &[Range<usize>] {
        &self.rows
    }

    /// The columns before a row's text: the lead on the first row.
    fn indent(&self, row: usize) -> usize {
        if row == 0 { self.lead } else { 0 }
    }

    /// Where the char at `at` stands: on the last row that starts at or before it.
    fn spot(&self, at: usize) -> Spot {
        let row = self
            .rows
            .iter()
            .rposition(|range| range.start <= at)
            .unwrap_or(0);
        let start = self.rows[row].start.min(at);
        Spot {
            row,
            column: self.indent(row) + columns(&self.chars[start..at]),
        }
    }

    /// The last place on a row; before its last char when the row runs on into the next.
    fn end(&self, row: usize) -> usize {
        let end = self.rows[row].end;
        match self.rows.get(row + 1) {
            Some(next) if next.start == end && end > self.rows[row].start => end - 1,
            _ => end,
        }
    }

    /// The place on `row` nearest `column`, not past the row's end.
    fn at(&self, row: usize, column: usize) -> usize {
        let (start, end) = (self.rows[row].start, self.end(row));
        let mut used = self.indent(row);
        let mut at = start;
        while at < end && used + columns(&self.chars[at..=at]) <= column {
            used += columns(&self.chars[at..=at]);
            at += 1;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A draft with `text` typed, the cursor at its end.
    fn typed(text: &str) -> Draft {
        let mut draft = Draft::new();
        text.chars().for_each(|c| draft.insert(c));
        draft
    }

    /// The draft's rows in a field `width` wide, as the text they show.
    fn rows(draft: &Draft, width: usize) -> Vec<String> {
        let field = draft.field(width);
        field
            .rows()
            .iter()
            .map(|range| field.chars[range.clone()].iter().collect())
            .collect()
    }

    fn spot(row: usize, column: usize) -> Spot {
        Spot { row, column }
    }

    #[test]
    fn inserts_at_the_cursor() {
        let mut draft = typed("ac");
        draft.step(Direction::Back);
        draft.insert('b');
        assert_eq!(draft.text, "abc");
    }

    #[test]
    fn wraps_at_spaces_after_the_prompt() {
        let draft = typed("why does advance return None");
        assert_eq!(rows(&draft, 14), ["why does", "advance return", "None"]);
        assert_eq!(draft.spot(14), spot(2, 4));
    }

    #[test]
    fn an_attached_span_narrows_the_first_row() {
        let mut draft = typed("why so");
        draft.about = Some(Span {
            path: "a.rs".into(),
            first: 3,
            last: 4,
        });
        assert_eq!(draft.tag().as_deref(), Some("[a.rs:3-4] "));
        assert_eq!(rows(&draft, 16), ["why", "so"]);
        assert_eq!(rows(&draft, 20), ["why so"]);
        assert_eq!(draft.spot(20), spot(0, 19));
    }

    #[test]
    fn the_cursor_at_a_wrap_point_stays_after_the_word_before_it() {
        let mut draft = typed("one two");
        draft.edge(Direction::Back);
        draft.word(Direction::Forward);
        assert_eq!(rows(&draft, 6), ["one", "two"]);
        assert_eq!(draft.spot(6), spot(0, 5));
        draft.step(Direction::Forward);
        assert_eq!(draft.spot(6), spot(1, 0));
    }

    #[test]
    fn wide_characters_take_two_columns() {
        let mut draft = typed("日本語 text");
        assert_eq!(rows(&draft, 9), ["日本語", "text"]);
        draft.edge(Direction::Back);
        draft.step(Direction::Forward);
        draft.step(Direction::Forward);
        assert_eq!(draft.spot(9), spot(0, 6));
        draft.end(9);
        assert_eq!(draft.spot(9), spot(0, 8));
    }

    #[test]
    fn a_word_longer_than_a_row_breaks_inside_it() {
        let mut draft = typed("abcdefghij");
        assert_eq!(rows(&draft, 6), ["abcd", "efghij"]);
        draft.edge(Direction::Back);
        draft.end(6);
        assert_eq!(draft.spot(6), spot(0, 5));
        draft.row(Direction::Forward, 6);
        assert_eq!(draft.spot(6), spot(1, 5));
    }

    #[test]
    fn newlines_start_rows_and_the_cursor_moves_between_them() {
        let mut draft = typed("first line");
        draft.insert('\n');
        "second".chars().for_each(|c| draft.insert(c));
        assert_eq!(rows(&draft, 40), ["first line", "second"]);
        assert_eq!(draft.spot(40), spot(1, 6));
        draft.row(Direction::Back, 40);
        assert_eq!(draft.spot(40), spot(0, 6));
        assert_eq!(draft.text, "first line\nsecond");
    }

    #[test]
    fn home_goes_to_the_row_then_the_line() {
        let mut draft = typed("one two three");
        assert_eq!(rows(&draft, 12), ["one two", "three"]);
        draft.home(12);
        assert_eq!(draft.spot(12), spot(1, 0));
        draft.home(12);
        assert_eq!(draft.spot(12), spot(0, 2));
        draft.end(12);
        assert_eq!(draft.spot(12), spot(0, 9));
        draft.end(12);
        assert_eq!(draft.spot(12), spot(1, 5));
    }

    #[test]
    fn words_are_runs_of_letters_and_digits() {
        let mut draft = typed("let x = foo_bar(1);");
        draft.word(Direction::Back);
        assert_eq!(draft.cursor, 16);
        draft.word(Direction::Back);
        assert_eq!(draft.cursor, 8);
        draft.word(Direction::Forward);
        assert_eq!(draft.cursor, 15);
    }

    #[test]
    fn kills_the_word_before_the_cursor() {
        let mut draft = typed("why is this ");
        draft.kill_word(Direction::Back);
        assert_eq!(draft.text, "why is ");
    }

    #[test]
    fn kills_the_word_after_the_cursor() {
        let mut draft = typed("keep this word");
        draft.edge(Direction::Back);
        draft.word(Direction::Forward);
        draft.kill_word(Direction::Forward);
        assert_eq!(draft.text, "keep word");
        assert_eq!(draft.cursor, 4);
    }

    #[test]
    fn kills_to_the_end_of_the_line_then_the_newline() {
        let mut draft = typed("keep drop\nnext");
        draft.edge(Direction::Back);
        draft.word(Direction::Forward);
        draft.kill_end();
        assert_eq!(draft.text, "keep\nnext");
        draft.kill_end();
        assert_eq!(draft.text, "keepnext");
    }

    #[test]
    fn kills_back_to_the_start_of_the_line() {
        let mut draft = typed("one\ntwo three");
        draft.kill_start();
        assert_eq!(draft.text, "one\n");
    }

    #[test]
    fn a_paste_keeps_its_newlines() {
        let mut draft = typed("ab");
        draft.step(Direction::Back);
        draft.paste("one\r\ntwo\rthree");
        assert_eq!(draft.text, "aone\ntwo\nthreeb");
        assert_eq!(draft.cursor, 14);
    }

    #[test]
    fn up_and_down_move_between_rows_and_reach_history_only_at_the_edges() {
        let mut draft = typed("sent");
        draft.take();
        "one\ntwo".chars().for_each(|c| draft.insert(c));
        draft.row(Direction::Back, 40);
        assert_eq!(draft.text, "one\ntwo");
        assert_eq!(draft.spot(40), spot(0, 3));
        draft.row(Direction::Back, 40);
        assert_eq!(draft.text, "sent");
        draft.row(Direction::Forward, 40);
        assert_eq!(draft.text, "one\ntwo");
        assert_eq!(draft.spot(40), spot(1, 3));
        draft.row(Direction::Forward, 40);
        assert_eq!(draft.text, "one\ntwo");
    }

    #[test]
    fn history_walks_back_and_restores_the_fresh_line() {
        let mut draft = typed("first");
        draft.take();
        "second".chars().for_each(|c| draft.insert(c));
        draft.take();
        "fresh".chars().for_each(|c| draft.insert(c));
        draft.recall(Direction::Back);
        assert_eq!(draft.text, "second");
        draft.recall(Direction::Back);
        assert_eq!(draft.text, "first");
        draft.recall(Direction::Back);
        assert_eq!(draft.text, "first");
        draft.recall(Direction::Forward);
        assert_eq!(draft.text, "second");
        draft.recall(Direction::Forward);
        assert_eq!(draft.text, "fresh");
    }

    #[test]
    fn the_window_follows_the_cursor_row() {
        let mut draft = typed("a\nb\nc\nd\ne");
        assert_eq!(draft.window(40, 3), 2);
        draft.reveal(40, 3);
        draft.row(Direction::Back, 40);
        draft.row(Direction::Back, 40);
        assert_eq!(draft.window(40, 3), 2);
        draft.row(Direction::Back, 40);
        assert_eq!(draft.window(40, 3), 1);
    }

    #[test]
    fn completes_to_the_shared_prefix() {
        let mut draft = typed("/p");
        draft.complete(["plan", "place", "next"].into_iter());
        assert_eq!(draft.text, "/pla");
    }

    #[test]
    fn completes_a_unique_command_fully() {
        let mut draft = typed("/n");
        draft.complete(["plan", "next"].into_iter());
        assert_eq!(draft.text, "/next");
    }
}
