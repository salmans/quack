//! Search in the focused pane, like Emacs's isearch. `C-s` starts it and typing extends the query.
//! `C-s` and `C-r` then go to the next and previous hit. `RET` ends the search at the current hit,
//! and `C-g` returns to where it started. The Vim style has its own keys for the same steps, and
//! `n` and `N`, which seek the last query again from where the cursor is.
//!
//! A match is the text found. A hit is the line, item or row that holds a match. In wrapped text a
//! match can continue on the next row.

use std::collections::BTreeSet;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::arrangement::Zoom;
use crate::board::{Board, row};
use crate::conversation::Fold;
use crate::draw;
use crate::focus::{Focus, Mark};
use crate::input::Intent;
use crate::keymap::Op;
use crate::layout::{self, Stop};
use crate::markup;
use crate::message;
use crate::screen::Screen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toward {
    Next,
    Previous,
}

pub(crate) struct Search {
    pub(crate) query: String,
    toward: Toward,
    /// Where to search from when the query changes: the last hit reached with `C-s` or `C-r`, or
    /// the place where the search started.
    from: usize,
    pub(crate) at: Option<usize>,
    origin: Origin,
}

/// The state of the screen when the search started, which `C-g` restores.
struct Origin {
    focus: Focus,
    zoom: Zoom,
    held: Held,
}

/// The scroll position of the pane being searched, and in the conversation its open folds.
enum Held {
    Board(Board),
    Conversation(crate::conversation::Scroll, BTreeSet<Fold>),
}

/// Bars drawn at the start of a conversation row. They are not part of the text, so a match
/// skips them.
const EDGES: [char; 2] = ['│', '▌'];

/// Joins rows into one list of characters, each with its position. Blanks in a row become one
/// space, and the bars at the start of a row are dropped.
fn stream<P: Copy>(rows: impl IntoIterator<Item = Vec<(char, P)>>) -> Vec<(char, P)> {
    let mut run: Vec<(char, P)> = Vec::new();
    for cells in rows {
        let mut opening = true;
        for (c, place) in cells {
            let blank = c.is_whitespace() || (opening && EDGES.contains(&c));
            opening &= blank;
            match (blank, run.last()) {
                (true, None | Some((' ', _))) => {}
                (true, Some(_)) => run.push((' ', place)),
                (false, _) => run.push((c, place)),
            }
        }
        if let Some((last, place)) = run.last().copied()
            && last != ' '
        {
            run.push((' ', place));
        }
    }
    run
}

/// Returns the positions of each match. Case matters only if the query has a capital letter.
fn matches<P: Copy>(run: &[(char, P)], query: &str) -> Vec<Vec<P>> {
    let exact = query.chars().any(char::is_uppercase);
    let fold = |c: char| match exact {
        true => c,
        false => c.to_lowercase().next().unwrap_or(c),
    };
    let mut sought: Vec<char> = Vec::new();
    for c in query.trim_start().chars() {
        match (c.is_whitespace(), sought.last()) {
            (true, Some(' ')) => {}
            (true, _) => sought.push(' '),
            (false, _) => sought.push(fold(c)),
        }
    }
    let mut found = Vec::new();
    let mut at = 0;
    while !sought.is_empty() && at + sought.len() <= run.len() {
        let window = &run[at..at + sought.len()];
        if window.iter().zip(&sought).all(|((c, _), s)| fold(*c) == *s) {
            found.push(window.iter().map(|(_, place)| *place).collect());
            at += sought.len();
        } else {
            at += 1;
        }
    }
    found
}

fn columns(text: &str, query: &str) -> Vec<Vec<usize>> {
    let cells = text.chars().enumerate().map(|(n, c)| (c, n)).collect();
    matches(&stream([cells]), query)
}

fn starts(rows: impl Iterator<Item = String>, query: &str) -> Vec<usize> {
    let rows = rows.enumerate();
    let cells = rows.map(|(n, text)| text.chars().map(|c| (c, n)).collect::<Vec<_>>());
    let found = matches(&stream(cells), query);
    let mut starts: Vec<usize> = found
        .iter()
        .filter_map(|places| places.first().copied())
        .collect();
    starts.dedup();
    starts
}

/// Returns the screen cells of each match drawn in `area`. With `alone`, a match must fit in one
/// row, as in code; without it, a match can continue on the next row.
pub(crate) fn lit(buf: &Buffer, area: Rect, query: &str, alone: bool) -> Vec<Vec<(u16, u16)>> {
    let row = |y: u16| {
        let mut cells = Vec::new();
        let mut x = area.left();
        while x < area.right() {
            let symbol = buf[(x, y)].symbol();
            cells.extend(symbol.chars().map(|c| (c, (x, y))));
            // A wide character takes two cells, and the second one is not text.
            x += u16::try_from(symbol.width()).unwrap_or(1).max(1);
        }
        cells
    };
    let rows = area.top()..area.bottom();
    match alone {
        true => rows
            .flat_map(|y| matches(&stream([row(y)]), query))
            .collect(),
        false => matches(&stream(rows.map(row)), query),
    }
}

impl Screen {
    /// Starts a search of the focused pane. If the input line has focus, it searches the pane that
    /// had focus before it.
    pub(crate) fn seek(&mut self, toward: Toward) {
        self.close();
        let (focus, zoom) = (self.focus.clone(), self.zoom.clone());
        if self.focus == Focus::Input {
            let Some(place) = self.standing() else {
                return;
            };
            self.focus = place;
            self.settle();
        }
        if let Focus::Code {
            mark: mark @ Mark::Name(_),
            ..
        } = &mut self.focus
        {
            *mark = Mark::Off;
        }
        let held = match self.focus.stop(&self.panes) {
            Stop::Pane(n) => Held::Board(self.panes[n].board.clone()),
            Stop::Conversation => {
                let talk = &self.conversation;
                Held::Conversation(talk.scroll, talk.unfolded())
            }
            Stop::Input => return,
        };
        if let Held::Conversation(..) = held {
            // Open every fold, so that the search covers the text inside.
            let (rows, width, height) = self.talk();
            self.conversation.open_all(&rows, width, height);
        }
        self.search = Some(Search {
            query: String::new(),
            toward,
            from: self.here(toward),
            at: None,
            origin: Origin { focus, zoom, held },
        });
    }

    /// Where a search starts: at the cursor in code and at the selection in a list. In text it is
    /// the first visible row, or the last one when searching backwards.
    fn here(&self, toward: Toward) -> usize {
        let stop = self.focus.stop(&self.panes);
        let height = usize::from(self.body(stop).height);
        let row = |top: usize| match toward {
            Toward::Next => top,
            Toward::Previous => (top + height).saturating_sub(1),
        };
        match stop {
            Stop::Pane(n) => match &self.panes[n].board {
                Board::Code(code) => code.cursor,
                Board::Items(items) => items.selected,
                Board::Prose(prose) => row(prose.top),
            },
            Stop::Conversation => {
                let (rows, width, height) = self.talk();
                row(self.conversation.shown(&rows, width, height).top)
            }
            Stop::Input => 0,
        }
    }

    /// Returns every line, item or row that matches the query, in order.
    pub(crate) fn hits(&self) -> Vec<usize> {
        let Some(query) = self.search.as_ref().map(|search| search.query.as_str()) else {
            return Vec::new();
        };
        let stop = self.focus.stop(&self.panes);
        let holding = |texts: &mut dyn Iterator<Item = String>| -> Vec<usize> {
            let texts = texts.enumerate();
            let holds = texts.filter(|(_, text)| !columns(text, query).is_empty());
            holds.map(|(n, _)| n).collect()
        };
        match stop {
            Stop::Pane(n) => match &self.panes[n].board {
                Board::Code(code) => {
                    let source = self.sources.get(&code.excerpt.span.path);
                    let lines = source.into_iter().flat_map(|source| &source.lines);
                    holding(&mut lines.map(ToString::to_string))
                }
                Board::Items(items) => holding(&mut items.items.iter().map(|item| {
                    let texts = std::iter::once(&item.label).chain(&item.detail);
                    let plain = |text: &String| -> String {
                        markup::cells(text).iter().map(|(c, _)| *c).collect()
                    };
                    texts.map(plain).collect::<Vec<_>>().join(" ")
                })),
                Board::Prose(prose) => {
                    let width = layout::text(self.body(stop).width).saturating_sub(1);
                    let rows = message::whole(&prose.text, width);
                    starts(rows.iter().map(ToString::to_string), query)
                }
            },
            Stop::Conversation => {
                let (rows, _, _) = self.talk();
                starts(rows.lines.iter().map(ToString::to_string), query)
            }
            Stop::Input => Vec::new(),
        }
    }

    pub(crate) fn hunt(&mut self, op: Op) -> Option<Intent> {
        match op {
            Op::Search => self.onward(Toward::Next),
            Op::SearchBack => self.onward(Toward::Previous),
            Op::Erase => {
                if let Some(search) = &mut self.search {
                    search.query.pop();
                }
                self.sought();
            }
            Op::Yank => return Some(Intent::Yank),
            Op::Cancel => self.abandon(),
            _ => self.stay(),
        }
        None
    }

    /// Adds the first line of `text` to the query and goes to the nearest hit.
    pub(crate) fn narrow(&mut self, text: &str) {
        if let Some(search) = &mut self.search {
            search
                .query
                .push_str(text.lines().next().unwrap_or_default());
        }
        self.sought();
    }

    /// Goes to the first hit at or after `from`, or at or before it when searching backwards. If
    /// there is none, it wraps around.
    fn sought(&mut self) {
        let hits = self.hits();
        let Some(search) = &mut self.search else {
            return;
        };
        let from = search.from;
        let hit = match search.toward {
            Toward::Next => hits.iter().find(|hit| **hit >= from).or(hits.first()),
            Toward::Previous => hits.iter().rfind(|hit| **hit <= from).or(hits.last()),
        };
        search.at = hit.copied();
        self.arrive();
    }

    /// Goes to the next or previous hit, and wraps around at the ends. If the query is empty, it
    /// repeats the last search.
    fn onward(&mut self, toward: Toward) {
        let last = self.last_query.clone();
        let Some(search) = &mut self.search else {
            return;
        };
        search.toward = toward;
        if search.query.is_empty() {
            search.query = last;
            self.sought();
            return;
        }
        let Some(at) = search.at else {
            self.sought();
            return;
        };
        let hits = self.hits();
        let hit = match toward {
            Toward::Next => hits.iter().find(|hit| **hit > at).or(hits.first()),
            Toward::Previous => hits.iter().rfind(|hit| **hit < at).or(hits.last()),
        };
        if let (Some(search), Some(hit)) = (&mut self.search, hit) {
            (search.at, search.from) = (Some(*hit), *hit);
        }
        self.arrive();
    }

    /// Moves the cursor or the selection to the current hit, or scrolls its row into view.
    fn arrive(&mut self) {
        let Some((hit, query)) = self
            .search
            .as_ref()
            .and_then(|search| Some((search.at?, search.query.clone())))
        else {
            return;
        };
        let stop = self.focus.stop(&self.panes);
        let area = self.body(stop);
        let height = usize::from(area.height).max(1);
        // If the row is off screen, scroll until it is a third of the way down the pane.
        let shift = |top: usize, room: usize| match (top..top + room).contains(&hit) {
            true => 0,
            false => hit.saturating_sub(height / 3).cast_signed() - top.cast_signed(),
        };
        if stop == Stop::Conversation {
            let (rows, width, height) = self.talk();
            let shown = self.conversation.shown(&rows, width, height);
            let delta = shift(shown.top, height.saturating_sub(shown.pinned.len()));
            if delta != 0 {
                self.conversation.scroll(delta, &rows, width, height);
            }
            return;
        }
        let Stop::Pane(n) = stop else { return };
        match &mut self.panes[n].board {
            Board::Prose(prose) => {
                let width = layout::text(area.width).saturating_sub(1);
                let rows = message::whole(&prose.text, width).len();
                prose.scroll(shift(prose.top, height), rows, height);
            }
            Board::Items(items) => {
                items.choose(hit);
                self.page_to_match(stop, &query);
            }
            Board::Code(code) => {
                let source = self.sources.get(&code.excerpt.span.path);
                let line = source.and_then(|source| source.lines.get(hit));
                let line = line.map(ToString::to_string).unwrap_or_default();
                self.with_code(Some(n), |code, pane| {
                    let delta = hit.cast_signed() - code.cursor.cast_signed();
                    code.step(delta, pane.lines, &pane.sheet, pane.height);
                });
                let found = columns(&line, &query).into_iter().next();
                if let Some((first, last)) = found.and_then(|c| Some((*c.first()?, *c.last()?))) {
                    self.show_columns(first..last + 1);
                }
            }
        }
    }

    /// Pages through the selected item's detail until a match is visible. If no page has one, it
    /// returns to the page it started on.
    fn page_to_match(&mut self, stop: Stop, query: &str) {
        let paged = |screen: &Screen| match stop {
            Stop::Pane(n) => match &screen.panes[n].board {
                Board::Items(items) => items.paged,
                Board::Code(_) | Board::Prose(_) => 0,
            },
            Stop::Conversation | Stop::Input => 0,
        };
        let start = paged(self);
        loop {
            if draw::matched(self, query) {
                return;
            }
            let before = paged(self);
            self.scroll(Op::PageDown);
            if paged(self) == before {
                break;
            }
        }
        if let Stop::Pane(n) = stop
            && let Board::Items(items) = &mut self.panes[n].board
        {
            items.paged = start;
        }
    }

    /// Goes to the next match of the last text sought, or the one before, and ends the search
    /// there.
    pub(crate) fn again(&mut self, toward: Toward) {
        if self.last_query.is_empty() {
            self.notice("Nothing was sought yet.");
            return;
        }
        self.seek(toward);
        // The first step fills in the text and finds the match at the start; where the start is
        // itself a match, the second goes on from it.
        self.onward(toward);
        if self
            .search
            .as_ref()
            .is_some_and(|search| search.at == Some(search.from))
        {
            self.onward(toward);
        }
        self.stay();
    }

    pub(crate) fn stay(&mut self) {
        if let Some(search) = self.search.take()
            && !search.query.is_empty()
        {
            self.last_query = search.query;
        }
    }

    /// Ends the search and restores the screen to its state before the search.
    fn abandon(&mut self) {
        let stop = self.focus.stop(&self.panes);
        let Some(search) = self.search.take() else {
            return;
        };
        if !search.query.is_empty() {
            self.last_query = search.query;
        }
        match (search.origin.held, stop) {
            (Held::Board(board), Stop::Pane(n)) => self.panes[n].restore(board),
            (Held::Conversation(scroll, open), _) => self.conversation.refold(scroll, open),
            (Held::Board(_), Stop::Conversation | Stop::Input) => {}
        }
        self.focus = search.origin.focus.kept(&self.panes);
        self.zoom = search.origin.zoom;
        self.settle();
    }

    /// Whether screen row `y` shows the current hit. In text this is the row where the match starts,
    /// and in a list it is every row of the item.
    pub(crate) fn on_hit(&self, area: Rect, y: u16) -> bool {
        let Some(hit) = self.search.as_ref().and_then(|search| search.at) else {
            return false;
        };
        let drawn = usize::from(y - area.y);
        let stop = self.focus.stop(&self.panes);
        match stop {
            Stop::Pane(n) => match &self.panes[n].board {
                Board::Prose(prose) => prose.top + drawn == hit,
                Board::Items(items) => {
                    draw::item_at(self.body(stop), items, (area.x, y).into()) == Some(hit)
                }
                Board::Code(code) => {
                    let span = &code.excerpt.span;
                    let lines = self.lines(&span.path, row(span.last) + 1);
                    let sheet = code.sheet(self.old, lines);
                    code.window(&sheet, usize::from(area.height)) + drawn == sheet.at(hit)
                }
            },
            Stop::Conversation => {
                let (rows, width, height) = self.talk();
                let shown = self.conversation.shown(&rows, width, height);
                shown.top + drawn == hit + shown.pinned.len()
            }
            Stop::Input => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(rows: &[&str], query: &str) -> Vec<usize> {
        starts(rows.iter().map(ToString::to_string), query)
    }

    #[test]
    fn a_query_without_a_capital_matches_either_case() {
        assert_eq!(columns("let Plan = plan;", "plan").len(), 2);
        assert_eq!(columns("let Plan = plan;", "Plan"), [[4, 5, 6, 7]]);
        assert!(columns("let Plan", "").is_empty());
    }

    #[test]
    fn a_match_runs_on_over_the_end_of_a_row_and_its_marks() {
        let text = ["  the owner goes", "│ back a step", "▌ and stays"];
        assert_eq!(rows(&text, "goes back"), [0]);
        assert_eq!(rows(&text, "step and"), [1]);
        assert_eq!(rows(&text, "back"), [1]);
    }

    #[test]
    fn blanks_count_as_one_and_a_row_is_one_hit() {
        assert_eq!(rows(&["a    b", "a b a b"], "a b"), [0, 1]);
        assert_eq!(columns("    x == y", "x == y")[0].first(), Some(&4));
    }
}
