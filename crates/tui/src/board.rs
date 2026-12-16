use host::{Body, Item, Pane, Span, Tone};

use crate::layout;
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

pub(crate) enum Board {
    Code(Code),
    Items(Items),
    Prose(Prose),
}

/// A file shown whole, with the view's span marked. Rows are 0-based file lines.
pub(crate) struct Code {
    pub(crate) span: Span,
    top: Top,
    pub(crate) left: usize,
    pub(crate) cursor: usize,
}

/// Where a code pane is scrolled: to its span, placed for the height it is drawn at, or where the owner left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Top {
    Span,
    Row(usize),
}

pub(crate) struct Items {
    pub(crate) items: Vec<Item>,
    pub(crate) selected: usize,
    anchor: Anchor,
    /// How many rows into the selected item's block the owner has paged.
    pub(crate) paged: usize,
}

/// What the selection follows: the first item in the pending tone until the owner moves it,
/// then the item the owner chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Pending,
    Owner,
}

pub(crate) struct Prose {
    pub(crate) text: String,
    pub(crate) top: usize,
}

impl Shown {
    /// The pane as the skill now sends it, keeping what the owner did in `before` where it still applies.
    pub(crate) fn carry(pane: Pane, before: Option<Shown>) -> Self {
        let (board, seen) = match before {
            Some(before) => (Some(before.board), before.seen),
            None => (None, pane.body.clone()),
        };
        let board = match (pane.body, board) {
            (Body::Code(span), Some(Board::Code(code))) if code.span == span => Board::Code(code),
            (Body::Code(span), _) => Board::Code(Code::new(span)),
            (Body::Items(items), Some(Board::Items(old))) => Board::Items(old.carry(items)),
            (Body::Items(items), _) => Board::Items(Items::new(items)),
            (Body::Prose(text), Some(Board::Prose(old))) => {
                Board::Prose(Prose { text, top: old.top })
            }
            (Body::Prose(text), _) => Board::Prose(Prose { text, top: 0 }),
        };
        Self {
            id: PaneId(pane.id),
            title: pane.title,
            board,
            seen,
        }
    }

    /// The pane as the skill last sent it.
    fn body(&self) -> Body {
        match &self.board {
            Board::Code(code) => Body::Code(code.span.clone()),
            Board::Items(items) => Body::Items(items.items.clone()),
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
                match items.items.iter().filter(|i| !seen.contains(i)).count() {
                    0 => News::Nothing,
                    count => News::Items(count),
                }
            }
            (Board::Code(code), Body::Code(span)) if code.span == *span => News::Nothing,
            (Board::Prose(prose), Body::Prose(text)) if prose.text == *text => News::Nothing,
            _ => News::Changed,
        }
    }
}

impl Code {
    fn new(span: Span) -> Self {
        let cursor = row(span.first);
        Self {
            span,
            top: Top::Span,
            left: 0,
            cursor,
        }
    }

    /// Scrolls back to the span and puts the cursor on its first line.
    pub(crate) fn recenter(&mut self) {
        self.top = Top::Span;
        self.cursor = row(self.span.first);
    }

    /// The first row shown in a pane `height` rows tall over a file of `lines` lines.
    /// A span sits a third of the way down, or at the top when it is taller than the pane.
    pub(crate) fn window(&self, lines: usize, height: usize) -> usize {
        let top = match self.top {
            Top::Span => {
                let first = row(self.span.first);
                let length = row(self.span.last).saturating_sub(first) + 1;
                first.saturating_sub(height.saturating_sub(length) / 3)
            }
            Top::Row(top) => top,
        };
        top.min(lines.saturating_sub(height))
    }

    /// Moves the cursor, scrolling only as far as needed to keep it shown.
    pub(crate) fn step(&mut self, delta: isize, lines: usize, height: usize) {
        let top = self.window(lines, height);
        self.cursor = self
            .cursor
            .saturating_add_signed(delta)
            .min(lines.saturating_sub(1));
        self.top = Top::Row(if self.cursor < top {
            self.cursor
        } else if self.cursor >= top + height {
            self.cursor + 1 - height
        } else {
            top
        });
    }

    /// Scrolls by `delta` rows and moves the cursor with the text.
    pub(crate) fn page(&mut self, delta: isize, lines: usize, height: usize) {
        let top = self.window(lines, height).saturating_add_signed(delta);
        self.top = Top::Row(top.min(lines.saturating_sub(height)));
        self.step(delta, lines, height);
    }

    pub(crate) fn shift(&mut self, delta: isize) {
        self.left = self.left.saturating_add_signed(delta);
    }

    /// The lines from `mark` to the cursor, in the span's file.
    pub(crate) fn range(&self, mark: usize) -> Span {
        Span {
            path: self.span.path.clone(),
            first: line(self.cursor.min(mark)),
            last: line(self.cursor.max(mark)),
        }
    }
}

impl Items {
    fn new(items: Vec<Item>) -> Self {
        Self {
            selected: pending(&items).unwrap_or(0),
            items,
            anchor: Anchor::Pending,
            paged: 0,
        }
    }

    /// The items as the skill now sends them, the selection kept on what it follows.
    fn carry(self, items: Vec<Item>) -> Self {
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
            selected,
            items,
            anchor: self.anchor,
            paged,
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

    /// The rows the label of the item at `n` takes in rows `width` wide: wrapped, each row after
    /// the columns of the item's markers.
    pub(crate) fn label(&self, n: usize, width: usize) -> Vec<Line<'static>> {
        self.items.get(n).map_or_else(Vec::new, |item| {
            let room = width.saturating_sub(margin(item.depth));
            wrap_styled(&message::label(&item.label), room)
        })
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
