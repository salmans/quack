use host::{Body, Excerpt, Item, Outline, Pane, Span, Tone};

use crate::layout;
use crate::sheet::{Old, Sheet};
use crate::style::{self, Duck};
use crate::wrap::wrap_styled;
use crate::{cue, markup, message};
use ratatui::text::{Line, Span as Run};

/// A pane's id as the skill names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PaneId(pub(crate) String);

/// One pane of the view with the owner's position in it.
pub(crate) struct Shown {
    pub(crate) id: PaneId,
    pub(crate) title: String,
    pub(crate) board: Board,
    /// The pane as it was when it was last drawn, which its news is counted against.
    seen: Body,
}

/// What the skill changed in a pane since it was last drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum News {
    Nothing,
    /// How many items are new or changed.
    Items(usize),
    /// The text or the span changed.
    Changed,
}

#[derive(Clone)]
pub(crate) enum Board {
    Code(Code),
    Items(Items),
    Prose(Prose),
}

/// A file shown whole, with the view's span and what changed in the file marked.
#[derive(Clone)]
pub(crate) struct Code {
    pub(crate) excerpt: Excerpt,
    top: Top,
    pub(crate) left: usize,
    /// The 0-based line the cursor is on.
    pub(crate) cursor: usize,
}

/// Where a code pane is scrolled: to its span, placed for the height it is drawn at, or where the owner left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Top {
    Span,
    /// The row of its sheet that is drawn first.
    Row(usize),
}

#[derive(Clone)]
pub(crate) struct Items {
    /// What the title bar counts, as the skill says it.
    pub(crate) tally: String,
    pub(crate) items: Vec<Item>,
    pub(crate) selected: usize,
    anchor: Anchor,
    /// How many rows into the selected item's block the owner has paged.
    pub(crate) paged: usize,
    /// The duck that says the items' scores.
    pub(crate) duck: Duck,
}

/// The fewest columns of a row that shows its item's score.
const QUACKS: usize = 24;

/// What the selection follows: the first item in the pending tone until the owner moves it,
/// then the item the owner chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Pending,
    Owner,
}

#[derive(Clone)]
pub(crate) struct Prose {
    pub(crate) text: String,
    pub(crate) top: usize,
}

impl Board {
    /// Builds the board for `body`, keeping the owner's place from `before` if it still fits.
    fn carry(body: Body, before: Option<Board>) -> Self {
        match (body, before) {
            (Body::Code(excerpt), Some(Board::Code(code))) if code.excerpt == excerpt => {
                Board::Code(code)
            }
            (Body::Code(excerpt), _) => Board::Code(Code::new(excerpt)),
            (Body::Items(outline), Some(Board::Items(old))) => Board::Items(old.carry(outline)),
            (Body::Items(outline), _) => Board::Items(Items::new(outline)),
            (Body::Prose(text), Some(Board::Prose(old))) => {
                Board::Prose(Prose { text, top: old.top })
            }
            (Body::Prose(text), _) => Board::Prose(Prose { text, top: 0 }),
        }
    }
}

impl Shown {
    pub(crate) fn restore(&mut self, before: Board) {
        self.board = Board::carry(self.body(), Some(before));
    }

    /// Builds the pane from what the skill now sends, keeping the owner's place from `before`.
    pub(crate) fn carry(pane: Pane, before: Option<Shown>) -> Self {
        let (board, seen) = match before {
            Some(before) => (Some(before.board), before.seen),
            None => (None, pane.body.clone()),
        };
        let board = Board::carry(pane.body, board);
        Self {
            id: PaneId(pane.id),
            title: pane.title,
            board,
            seen,
        }
    }

    /// The pane as the skill last sent it.
    pub(crate) fn body(&self) -> Body {
        match &self.board {
            Board::Code(code) => Body::Code(code.excerpt.clone()),
            Board::Items(items) => Body::Items(Outline {
                items: items.items.clone(),
                tally: items.tally.clone(),
            }),
            Board::Prose(prose) => Body::Prose(prose.text.clone()),
        }
    }

    /// The pane is drawn: what it shows now is what the owner has seen.
    pub(crate) fn see(&mut self) {
        self.seen = self.body();
    }

    /// What changed since the pane was last drawn: for items, those new or changed in any part.
    pub(crate) fn news(&self) -> News {
        match (&self.board, &self.seen) {
            (Board::Items(items), Body::Items(seen)) => {
                match items
                    .items
                    .iter()
                    .filter(|i| !seen.items.contains(i))
                    .count()
                {
                    0 => News::Nothing,
                    count => News::Items(count),
                }
            }
            (Board::Code(code), Body::Code(seen)) if code.excerpt == *seen => News::Nothing,
            (Board::Prose(prose), Body::Prose(text)) if prose.text == *text => News::Nothing,
            _ => News::Changed,
        }
    }
}

impl Code {
    fn new(excerpt: Excerpt) -> Self {
        let cursor = row(excerpt.span.first);
        Self {
            excerpt,
            top: Top::Span,
            left: 0,
            cursor,
        }
    }

    /// The rows of the pane over a file of `lines` lines.
    pub(crate) fn sheet(&self, old: Old, lines: usize) -> Sheet {
        Sheet::new(&self.excerpt, old, lines)
    }

    /// Scrolls back to the span and puts the cursor on its first line.
    pub(crate) fn recenter(&mut self) {
        self.top = Top::Span;
        self.cursor = row(self.excerpt.span.first);
    }

    /// The first row shown in a pane `height` rows tall.
    /// A span, with the removed lines before it, sits a third of the way down, or at the top when
    /// it is taller than the pane; removed lines never push it below the middle.
    pub(crate) fn window(&self, sheet: &Sheet, height: usize) -> usize {
        let top = match self.top {
            Top::Span => {
                let first = sheet.at(row(self.excerpt.span.first));
                let lead = sheet.lead(first).max(first.saturating_sub(height / 2));
                let last = sheet.at(row(self.excerpt.span.last));
                let length = last.saturating_sub(lead) + 1;
                lead.saturating_sub(height.saturating_sub(length) / 3)
            }
            Top::Row(top) => top,
        };
        top.min(sheet.len().saturating_sub(height))
    }

    /// Moves the cursor by `delta` lines, scrolling only as far as needed to keep it shown with
    /// the removed lines beside it, as far as they fit.
    pub(crate) fn step(&mut self, delta: isize, lines: usize, sheet: &Sheet, height: usize) {
        let top = self.window(sheet, height);
        self.cursor = self
            .cursor
            .saturating_add_signed(delta)
            .min(lines.saturating_sub(1));
        let at = sheet.at(self.cursor);
        let lead = sheet.lead(at).max((at + 1).saturating_sub(height));
        let tail = sheet.tail(at).min(at + height.saturating_sub(1));
        self.top = Top::Row(if lead < top {
            lead
        } else if tail >= top + height {
            tail + 1 - height
        } else {
            top
        });
    }

    /// Scrolls by `delta` rows and moves the cursor with the text, to a line that is shown.
    pub(crate) fn page(&mut self, delta: isize, sheet: &Sheet, height: usize) {
        let last = sheet.len().saturating_sub(height);
        let top = self.window(sheet, height).saturating_add_signed(delta);
        let top = top.min(last);
        self.top = Top::Row(top);
        let at = sheet.at(self.cursor).saturating_add_signed(delta);
        if let Some(line) = sheet.nearest(at, top, height) {
            self.cursor = line;
        }
    }

    /// Keeps the first line shown where it is while the rows change from `before` to `after`.
    pub(crate) fn refit(&mut self, before: &Sheet, after: &Sheet, height: usize) {
        if let Top::Row(top) = self.top
            && let Some((line, _)) = before.lines(top, before.len())
        {
            let at = after.at(line - 1);
            self.top = Top::Row(after.lead(at));
            if let Some(line) = after.nearest(after.at(self.cursor), after.lead(at), height) {
                self.cursor = line;
            }
        }
    }

    pub(crate) fn shift(&mut self, delta: isize) {
        self.left = self.left.saturating_add_signed(delta);
    }

    /// The lines from `mark` to the cursor, in the span's file.
    pub(crate) fn range(&self, mark: usize) -> Span {
        Span {
            path: self.excerpt.span.path.clone(),
            first: line(self.cursor.min(mark)),
            last: line(self.cursor.max(mark)),
        }
    }
}

impl Items {
    pub(crate) fn new(Outline { items, tally }: Outline) -> Self {
        Self {
            tally,
            selected: pending(&items).unwrap_or(0),
            items,
            anchor: Anchor::Pending,
            paged: 0,
            duck: Duck::default(),
        }
    }

    /// The items as the skill now sends them, the selection kept on what it follows.
    fn carry(self, Outline { items, tally }: Outline) -> Self {
        let kept = self
            .current()
            .and_then(|kept| items.iter().position(|i| i.id == kept.id));
        let followed = match self.anchor {
            Anchor::Pending => pending(&items).or(kept),
            Anchor::Owner => kept,
        };
        let selected = followed
            .unwrap_or(self.selected)
            .min(items.len().saturating_sub(1));
        let paged = match followed == kept {
            true => self.paged,
            false => 0,
        };
        Self {
            tally,
            selected,
            items,
            anchor: self.anchor,
            paged,
            duck: self.duck,
        }
    }

    pub(crate) fn current(&self) -> Option<&Item> {
        self.items.get(self.selected)
    }

    /// Moves the selection; from then on it stays where the owner put it.
    pub(crate) fn step(&mut self, delta: isize) {
        self.anchor = Anchor::Owner;
        self.paged = 0;
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.items.len().saturating_sub(1));
    }

    /// Keeps the selection on its item, wherever the skill moves it.
    pub(crate) fn hold(&mut self) {
        self.anchor = Anchor::Owner;
    }

    /// Selects the item at `n`, which the owner pointed at.
    pub(crate) fn choose(&mut self, n: usize) {
        if n < self.items.len() && n != self.selected {
            self.anchor = Anchor::Owner;
            self.paged = 0;
            self.selected = n;
        }
    }

    /// Selects the item whose id is `number`, when there is one, and says whether there is.
    pub(crate) fn seek(&mut self, number: &str) -> bool {
        let found = self.items.iter().position(|item| item.id == number);
        if let Some(found) = found {
            self.anchor = Anchor::Owner;
            self.paged = 0;
            self.selected = found;
        }
        found.is_some()
    }

    /// The score of the item at `n` as its row shows it at the end, when it has one and the row
    /// has room.
    pub(crate) fn quack(&self, n: usize, width: usize) -> Option<Run<'static>> {
        let score = self.items.get(n)?.score?;
        (width >= QUACKS).then(|| style::quack(self.duck, score))
    }

    /// The columns of a row `width` wide that the score of the item at `n` leaves.
    pub(crate) fn beside(&self, n: usize, width: usize) -> usize {
        let quack = self.quack(n, width).map_or(0, |quack| quack.width() + 1);
        width.saturating_sub(quack)
    }

    /// The rows the label of the item at `n` takes in rows `width` wide: wrapped, each row after
    /// the columns of the item's markers.
    /// The selected item's label is whole; another's is its first row, with a sign of the rest;
    /// an item that is not shown has none.
    pub(crate) fn label(&self, n: usize, width: usize) -> Vec<Line<'static>> {
        let Some(item) = self.items.get(n).filter(|_| self.shown(n)) else {
            return Vec::new();
        };
        let room = self.beside(n, width).saturating_sub(margin(item.depth));
        let label = message::label(&item.label);
        let whole = wrap_styled(&label, room);
        if n == self.selected || whole.len() < 2 {
            return whole;
        }
        let mut first = wrap_styled(&label, room.saturating_sub(1));
        first.truncate(1);
        if let Some(row) = first.first_mut() {
            row.spans.push(Run::raw(MORE));
        }
        first
    }

    /// Whether the item at `n` is drawn, which is when every item that heads it is open.
    pub(crate) fn shown(&self, n: usize) -> bool {
        let Some(item) = self.items.get(n) else {
            return false;
        };
        let mut depth = item.depth;
        for head in (0..n).rev() {
            if self.items[head].depth < depth {
                depth = self.items[head].depth;
                if !self.open(head) {
                    return false;
                }
            }
        }
        true
    }

    /// Whether the items under the one at `head` are drawn: while the selection or the first
    /// pending item is it or is among them.
    fn open(&self, head: usize) -> bool {
        let depth = self.items[head].depth;
        let under = self.items[head + 1..]
            .iter()
            .take_while(|item| item.depth > depth)
            .count();
        let block = head..=head + under;
        block.contains(&self.selected) || pending(&self.items).is_some_and(|n| block.contains(&n))
    }

    /// The tones of the items one level under the one at `n`, in their order.
    pub(crate) fn under(&self, n: usize) -> Vec<Tone> {
        let Some(head) = self.items.get(n) else {
            return Vec::new();
        };
        self.items[n + 1..]
            .iter()
            .take_while(|item| item.depth > head.depth)
            .filter(|item| item.depth == head.depth + 1)
            .map(|item| item.tone)
            .collect()
    }

    /// The labels of the top items that head others and are settled with all they head, and were
    /// not settled in `before`.
    pub(crate) fn finished(&self, before: &Items) -> Vec<String> {
        let was = |id: &str| before.items.iter().find(|item| item.id == id);
        let items = self.items.iter().enumerate();
        let done = items.filter(|(n, item)| {
            let under = self.under(*n);
            item.depth == 0
                && item.tone == Tone::Settled
                && !under.is_empty()
                && under
                    .iter()
                    .all(|tone| matches!(tone, Tone::Settled | Tone::Muted))
                && was(&item.id).is_some_and(|was| was.tone != Tone::Settled)
        });
        done.map(|(_, item)| item.label.clone()).collect()
    }

    /// The ids of the top items of `now` that are not here.
    pub(crate) fn gained(&self, now: &Outline) -> Vec<String> {
        let here = |item: &Item| self.items.iter().any(|old| old.id == item.id);
        let new = now
            .items
            .iter()
            .filter(|item| item.depth == 0 && !here(item));
        new.map(|item| item.id.clone()).collect()
    }

    /// Whether the item at `n` heads the items after it.
    pub(crate) fn heads(&self, n: usize) -> bool {
        match (self.items.get(n), self.items.get(n + 1)) {
            (Some(item), Some(next)) => next.depth > item.depth,
            _ => false,
        }
    }

    /// When the selected item heads others and its detail is longer than [`layout::cap`] lets it
    /// be in a body `width` by `height`: the detail's rows and the rows of it shown, all but the
    /// last of the cap; none when the detail shows whole.
    pub(crate) fn capped(&self, width: usize, height: usize) -> Option<(usize, usize)> {
        let item = self.current()?;
        let rows = detail(item, width).len();
        let heads = self.items[self.selected + 1..]
            .iter()
            .take_while(|under| under.depth > item.depth)
            .count();
        let own = self.label(self.selected, width).len() + usize::from(!item.verbs.is_empty());
        let cap = layout::cap(height, own, heads);
        (heads > 0 && rows > cap).then_some((rows, cap - 1))
    }

    /// Pages through the selected item's block of `block` rows, shown `room` rows at a time.
    pub(crate) fn page(&mut self, delta: isize, block: usize, room: usize) {
        self.paged = self
            .paged
            .saturating_add_signed(delta)
            .min(block.saturating_sub(room));
    }

    /// The rows the selected item takes in a pane `width` columns wide: its label, its detail and
    /// its verbs.
    pub(crate) fn block(&self, width: usize) -> usize {
        self.current().map_or(0, |item| {
            self.label(self.selected, width).len()
                + detail(item, width).len()
                + usize::from(!item.verbs.is_empty())
        })
    }

    /// How many of the items the one at `n` heads are settled, of those that are not muted; none
    /// when it heads no such item.
    pub(crate) fn progress(&self, n: usize) -> Option<(usize, usize)> {
        let depth = self.items.get(n)?.depth;
        let under = self.items[n + 1..]
            .iter()
            .take_while(|item| item.depth > depth)
            .filter(|item| item.tone != Tone::Muted);
        let (settled, all) = under.fold((0, 0), |(settled, all), item| {
            (settled + usize::from(item.tone == Tone::Settled), all + 1)
        });
        (all > 0).then_some((settled, all))
    }

    /// Whether an item above the selected one heads it, and so stays pinned above it.
    pub(crate) fn headed(&self) -> bool {
        self.current().is_some_and(|item| {
            self.items[..self.selected]
                .iter()
                .any(|above| above.depth < item.depth)
        })
    }
}

/// An item's detail in rows `width` wide, indented four columns past its depth's two a level.
pub(crate) fn detail(item: &Item, width: usize) -> Vec<Line<'static>> {
    let indent = 4 + 2 * usize::from(item.depth);
    let room = width.saturating_sub(indent);
    item.detail
        .iter()
        .flat_map(|paragraph| paragraph.split('\n'))
        .flat_map(|text| match cue::lead(text) {
            Some(_) => message::line(text, room),
            None => wrap_styled(&markup::detail(text), room),
        })
        .map(|row| {
            let mut spans = vec![Run::raw(" ".repeat(indent))];
            spans.extend(row.spans);
            Line::from(spans)
        })
        .collect()
}

/// The sign that a label goes on past its one row.
const MORE: &str = "…";

/// The first item in the pending tone.
fn pending(items: &[Item]) -> Option<usize> {
    items.iter().position(|item| item.tone == Tone::Pending)
}

impl Prose {
    pub(crate) fn scroll(&mut self, delta: isize, rows: usize, height: usize) {
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(rows.saturating_sub(height));
    }
}

/// The columns before an item's label: the selection's marker, two for each level of depth, the
/// tone's marker and a space.
pub(crate) fn margin(depth: u8) -> usize {
    3 + 2 * usize::from(depth)
}

/// The 0-based row of a 1-based line number.
pub(crate) fn row(line: u32) -> usize {
    usize::try_from(line).map_or(usize::MAX, |l| l.saturating_sub(1))
}

/// The 1-based line number of a 0-based row.
pub(crate) fn line(row: usize) -> u32 {
    u32::try_from(row + 1).unwrap_or(u32::MAX)
}
