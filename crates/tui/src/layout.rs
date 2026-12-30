//! Where everything goes, from the view's panes, the owner's arrangement and the terminal's size.
//! The rules:
//! - Below 60x16 only a "too small" line is drawn.
//! - The status line is the top row: the skill's status on the left, shortened to fit, and the
//!   session's facts on the right in at most a third of the width but never less than 32 columns.
//!   The key hint line is the bottom row. Above the hint line, the
//!   input takes as many rows as its text wraps to inside its border less one column for the
//!   cursor, at most a sixth of the height and never fewer than 3 allowed; longer text scrolls.
//!   These three never give way to anything else, and the owner cannot hide, move or size them.
//! - Panes are set apart by rules below 140 columns or below 40 rows: each pane's first row is its
//!   title bar, and a one-column rule separates side-by-side columns. From 140x40 on, each pane and
//!   the conversation is a box with rounded corners whose top border is its title bar; a box costs
//!   one row and two columns more than a title bar, which at that size is under 3% of either, and
//!   the rule between columns is dropped. So at 80x24 no content row is spent on frames.
//! - The input has a border at every size, in the accent while it has focus: a box where panes are
//!   boxes, and a rule over it elsewhere, which costs the panes one row.
//! - The conversation is a quarter of the height, at least 5 rows and at most 14, frame included;
//!   each input row past the first comes out of it, down to 3 rows, and then out of the panes.
//! - The conversation sets each turn apart from what is above it with a quiet rule. From 8 body
//!   rows on it also leaves a blank row after the rule and one between the owner's remark and what
//!   follows; below that, which is the five rows at 80x24 with the code pane, the blank rows are
//!   dropped, so a turn costs one row of structure and the remark's bar and the rule carry it.
//! - When the remark that opened the turn being read is scrolled above the conversation's first
//!   row, it is pinned as the first rows instead: at most a quarter of the body, between 1 and 3
//!   rows, its last row ending in an ellipsis when the remark is longer. Below 3 body rows nothing
//!   is pinned.
//! - Until the conversation has its first turn, a view with no code or items pane is the opening:
//!   its panes are not drawn, and the opening fills the room above the conversation, centred, with
//!   the mark only where that room has 10 rows or more. The arrangement does not apply to it.
//! - Each pane has a column, which no other pane decides, so a pane stays where it is as the
//!   others come and go: code panes go in the main column and every other pane in the side column.
//!   The owner's arrangement may put a pane in the other column. In a column, the panes the owner
//!   ranked come first in the order of their ranks, and the others follow in the view's order.
//!   Wishes about a pane the view does not have are kept and do nothing.
//! - The side column is 30% of the width, between 28 and 56 columns. When the owner has set its
//!   width, it is that share of the width instead, at least 24 columns and leaving the main column
//!   at least 32.
//! - Below 120 columns the conversation spans the full width under both columns; from 120 on the side
//!   column runs the full height and the conversation sits under the main column only.
//! - A pane is shown unless the owner hid it, a zoom is on another place, or it is a code pane
//!   while the code is read in the owner's editor. When no pane is shown in the main column, the
//!   conversation takes the main column at its full height and the side column runs the full
//!   height at every width; with the conversation hidden too, the side column takes the whole
//!   width. With no side column, the main column takes the whole width.
//! - The owner may hide the conversation, which gives its rows to the panes; it is shown anyway
//!   while no pane is. It is never moved or sized by the owner: it stays under the main column, or
//!   under both columns below 120 columns, at the height above.
//! - In the main column the panes share the height evenly. In the side column an items pane wants
//!   as many rows as its items' wrapped labels plus the longest wrapped detail and a verb row, so
//!   moving the selection never resizes it. A prose pane there wants only its title bar, which is the pane
//!   folded, unless it has focus or the view has no code pane, when it wants its whole wrapped
//!   text; a code pane there wants the whole column. When the panes want more than the column holds, each gets at most an even share
//!   of what the panes wanting less leave, so a long plan scrolls instead of pushing the batch off
//!   screen.
//! - A pane the owner gave a share of its column's height takes that share, in steps of 10% from
//!   10% to 90%, folded or not, as far as the room left after every other pane's frame allows;
//!   shares are given in the column's order. The other panes split what is left by the rule
//!   above; in the main column, when every pane has a share, the last takes what is left.
//! - No pane is drawn in fewer rows than its frame takes, which is the pane folded. When a column
//!   cannot give every shown pane that many, panes give way from the end of the column, but never
//!   the focused pane; a pane that gave way is not drawn and the strip names it.
//! - While a pane is hidden or has given way, a strip of one row above the input line names each
//!   such pane with its jump key, in the screen's order, after the word "hidden"; it takes its row
//!   from the panes. A pane the skill changed while it was not drawn carries a mark there until it
//!   is drawn again: an items pane the number of its items that are new or whose label, detail,
//!   tone, depth or verbs changed, as `+2`, and another pane `*` when its text or span changed.
//!   A code pane not drawn because the code is read in the owner's editor is never named there,
//!   as the status line already shows its place.
//! - A zoom shows one pane alone in the main column, with the conversation under it, or the
//!   conversation alone above the input line. It is a state over the arrangement, not a change to
//!   it: `C-x 1` again or `C-x 0` ends it and the arrangement is as it was; going to another place
//!   by its jump key or from the pane list ends it, and any change to the arrangement ends it
//!   first. While it is on, the strip says "zoomed" and names every pane it hides.
//! - A pane the caller named as zooming is zoomed on for as long as it has focus and the owner
//!   has made no zoom of their own. Such a zoom hides no place from Tab or the jump keys, and it
//!   ends when focus leaves the pane; when the owner ends it with `C-x 1`, it stays off until
//!   focus leaves. `C-x 0` there hides the pane as it does without a zoom.
//! - The pane list is a box over the panes, centred, at most 64 columns wide: a row for every pane
//!   of the view and for the conversation, in the screen's order, then a rule and the list's keys
//!   wrapped to its width. When it is taller than the room above the input line, it takes that
//!   room and its rows scroll to keep the selected one in view.
//! - Focus rests only on what is drawn: hiding the focused pane or zooming away from it sends
//!   focus home to the input line, and a pane that has given way is drawn again when it is
//!   focused, by Tab or by its jump key.
//! - In items and prose panes the last column of the body is kept for the signs that more rows are
//!   above or below. A header's meter is its count, with a bar of four before it where the pane's
//!   text is 36 columns or wider.
//! - A row's label comes before its header's meter: when both do not fit in the row, the meter
//!   drops its bar, then drops altogether. A label too long for its row is never cut: it wraps and
//!   goes on under itself, in as many rows as it needs, and has no meter.
//! - The selected item's detail shows beneath it in full, unless the item heads others: then the
//!   detail takes at most four rows, and fewer in a short pane, so that the item's row, its verb
//!   row and up to two of the rows it heads fit with it, but never fewer than two. A longer detail
//!   shows all but the last of those rows and, as the last, a quiet note of how many rows are above
//!   and below; the paging keys move the shown rows through the detail, a page being one row
//!   fewer than they are, at least one, and the pane keeps the selected item and as many of the
//!   rows it heads as fit in view.

use ratatui::layout::{Constraint, Layout, Position, Rect};
use unicode_width::UnicodeWidthStr;

use crate::arrangement::{Column, Said, Share, Visibility, Width, Zoom};
use crate::board::{self, Board, Code, Items, PaneId};
use crate::cue;
use crate::focus::Focus;
use crate::keymap::{self, Context, Hint, Pending};
use crate::message;
use crate::screen::{Reading, Screen};

pub(crate) const MIN_WIDTH: u16 = 60;
pub(crate) const MIN_HEIGHT: u16 = 16;
const WIDE: u16 = 120;
/// From this size on panes are boxes.
const BOXED_WIDTH: u16 = 140;
const BOXED_HEIGHT: u16 = 40;
/// The widest the pane list is.
const LIST_WIDTH: u16 = 64;

/// How panes are set apart: a title bar over each and a rule between columns, or a box around each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Chrome {
    Rules,
    Boxes,
}

pub(crate) enum Placement {
    TooSmall,
    Fits(Areas),
}

pub(crate) struct Areas {
    pub(crate) chrome: Chrome,
    pub(crate) status: Rect,
    /// The room the opening mark fills, while the screen is at its opening.
    pub(crate) opening: Option<Rect>,
    /// Each pane drawn, by its index in the view, frame included.
    pub(crate) panes: Vec<(usize, Rect)>,
    pub(crate) divider: Option<Rect>,
    pub(crate) conversation: Option<Rect>,
    pub(crate) strip: Option<Strip>,
    /// The pane list, while it is open.
    pub(crate) list: Option<Rect>,
    /// The room of each column, empty when the column has no pane.
    pub(crate) main: Rect,
    pub(crate) side: Rect,
    pub(crate) input: Rect,
    pub(crate) hint: Rect,
}

impl Areas {
    /// The place drawn at a cell, frame included; none under the pane list or where no place is.
    pub(crate) fn stop(&self, at: Position) -> Option<Stop> {
        if self.list.is_some_and(|list| list.contains(at)) {
            return None;
        }
        let pane = self.panes.iter().find(|(_, area)| area.contains(at));
        match pane {
            Some((n, _)) => Some(Stop::Pane(*n)),
            None if self.conversation.is_some_and(|area| area.contains(at)) => {
                Some(Stop::Conversation)
            }
            None if self.input.contains(at) => Some(Stop::Input),
            None => None,
        }
    }
}

/// The row naming the panes that are not drawn, the word it starts with, and those panes.
pub(crate) struct Strip {
    pub(crate) area: Rect,
    pub(crate) lead: Lead,
    pub(crate) panes: Vec<usize>,
}

/// Why the panes the strip names are not drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lead {
    Hidden,
    Zoomed,
}

/// A place focus can rest, in the order Tab visits them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Pane(usize),
    Conversation,
    Input,
}

/// Every pane of the view in its column, in the column's order, drawn or not.
pub(crate) struct Columns {
    pub(crate) main: Vec<usize>,
    pub(crate) side: Vec<usize>,
}

/// A row of the pane list: a place and how it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) stop: Stop,
    pub(crate) state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Shown,
    Folded,
    Hidden,
    Zoomed,
    /// Not drawn because its column has no room for it.
    Crowded,
    /// A code pane not drawn because the code is read in the owner's editor.
    Editor,
}

/// What is drawn, before sizes: the shown panes of each column in order, whether the
/// conversation is, and the panes the strip names.
struct Plan {
    main: Vec<usize>,
    side: Vec<usize>,
    talk: bool,
    unseen: Vec<usize>,
    lead: Lead,
}

/// A pane as its column sizes it.
struct Slot {
    n: usize,
    want: u16,
    share: Said<Share>,
    focused: bool,
}

/// Where everything goes in `area`; a strip row is added when a pane gives way without one.
pub(crate) fn place(area: Rect, screen: &Screen) -> Placement {
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        return Placement::TooSmall;
    }
    let plan = plan(screen);
    let (mut areas, crowded) = fit(area, screen, &plan, !plan.unseen.is_empty());
    if areas.strip.is_none() && !crowded.is_empty() {
        (areas, _) = fit(area, screen, &plan, true);
    }
    Placement::Fits(areas)
}

/// The areas with or without a row for the strip, and the panes that gave way.
fn fit(area: Rect, screen: &Screen, plan: &Plan, strip: bool) -> (Areas, Vec<usize>) {
    let opening = screen.opening();
    let chrome = Chrome::fit(area);
    let gap = Constraint::Length(chrome.gap());
    let typed = screen.draft.field(field(typing(area, chrome))).rows().len();
    let typed = u16::try_from(typed).unwrap_or(u16::MAX);
    let input_rows = typed.clamp(1, (area.height / 6).max(3));
    let [status, body, row, input, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(u16::from(strip)),
        Constraint::Length(input_rows + chrome.border()),
        Constraint::Length(1),
    ])
    .areas(area);
    let talk = (area.height / 4).clamp(5, 14);
    let talk = Constraint::Length(talk.saturating_sub(input_rows - 1).max(3));
    let side_width = Constraint::Length(side(area.width, screen.arrangement.side));
    let main = opening || !plan.main.is_empty();
    let none = Rect::default();

    let (main_area, side_area, divider, conversation) = match (main, !plan.side.is_empty()) {
        (false, false) => (none, none, None, Some(body)),
        (false, true) if plan.talk => {
            let [conversation, divider, side] =
                Layout::horizontal([Constraint::Fill(1), gap, side_width]).areas(body);
            (none, side, chrome.rule(divider), Some(conversation))
        }
        (false, true) => (none, body, None, None),
        (true, false) if plan.talk => {
            let [main, conversation] = Layout::vertical([Constraint::Fill(1), talk]).areas(body);
            (main, none, None, Some(conversation))
        }
        (true, false) => (body, none, None, None),
        (true, true) if !plan.talk => {
            let [main, divider, side] =
                Layout::horizontal([Constraint::Fill(1), gap, side_width]).areas(body);
            (main, side, chrome.rule(divider), None)
        }
        (true, true) if area.width >= WIDE => {
            let [left, divider, side] =
                Layout::horizontal([Constraint::Fill(1), gap, side_width]).areas(body);
            let [main, conversation] = Layout::vertical([Constraint::Fill(1), talk]).areas(left);
            (main, side, chrome.rule(divider), Some(conversation))
        }
        (true, true) => {
            let [top, conversation] = Layout::vertical([Constraint::Fill(1), talk]).areas(body);
            let [main, divider, side] =
                Layout::horizontal([Constraint::Fill(1), gap, side_width]).areas(top);
            (main, side, chrome.rule(divider), Some(conversation))
        }
    };

    let focused = screen.focus.resting().pane();
    let coded = screen
        .panes
        .iter()
        .any(|p| matches!(p.board, Board::Code(_)));
    let slot = |n: usize, area: Rect| {
        let shown = &screen.panes[n];
        let wishes = screen.arrangement.pane(&shown.id);
        let focused = focused == Some(&shown.id);
        Slot {
            n,
            want: want(&shown.board, area.width, focused || !coded, chrome),
            share: wishes.map_or(Said::Nothing, |w| w.share),
            focused,
        }
    };
    let slots = |panes: &[usize], area| panes.iter().map(|&n| slot(n, area)).collect();
    let (mut placed, mut crowded) = pile(
        slots(&plan.main, main_area),
        main_area,
        chrome,
        Column::Main,
    );
    let (beside, aside) = pile(
        slots(&plan.side, side_area),
        side_area,
        chrome,
        Column::Side,
    );
    placed.extend(beside);
    crowded.extend(aside);

    let strip = strip.then(|| Strip {
        area: row,
        lead: plan.lead,
        panes: screen_order(screen, plan.unseen.iter().chain(&crowded).copied()),
    });
    let room = Rect {
        height: body.height + row.height,
        ..body
    };
    let list = matches!(screen.focus, Focus::List { .. }).then(|| {
        let columns = order(screen);
        let rows = columns.main.len() + columns.side.len() + 1;
        let keys = flow(
            &keymap::hints(screen.keys, &[Context::List], Pending::Nothing),
            inside(room),
        )
        .len();
        let legend = cue::legend(inside(room)).len();
        // Where the session is, above the places; the keys of the place it was opened from,
        // under a rule, below the marks.
        let resting = screen.resting();
        let own = match resting.is_empty() {
            true => 0,
            false => flow(&resting, inside(room)).len() + 1,
        };
        list(room, rows + 1, keys + legend + own)
    });
    let areas = Areas {
        chrome,
        status,
        opening: opening.then_some(main_area),
        panes: placed,
        divider,
        conversation,
        strip,
        list,
        main: main_area,
        side: side_area,
        input,
        hint,
    };
    (areas, crowded)
}

/// The panes of a column stacked down its area, and those that gave way for want of room.
fn pile(
    mut slots: Vec<Slot>,
    area: Rect,
    chrome: Chrome,
    column: Column,
) -> (Vec<(usize, Rect)>, Vec<usize>) {
    let least = chrome.rows();
    let fits = usize::from(area.height / least);
    let mut crowded = Vec::new();
    while slots.len() > fits {
        match slots.iter().rposition(|slot| !slot.focused) {
            Some(at) => crowded.insert(0, slots.remove(at).n),
            None => break,
        }
    }
    let constraints = heights(&slots, area.height, least, column);
    let indices: Vec<usize> = slots.iter().map(|slot| slot.n).collect();
    (stack(&indices, area, constraints), crowded)
}

/// Each pane's height out of `room`: its share where the owner gave one, at least `least` rows
/// each; then in the main column an even split of the rest, and in the side column what each
/// wants of it by [`share`].
fn heights(slots: &[Slot], room: u16, least: u16, column: Column) -> Vec<Constraint> {
    let count = u16::try_from(slots.len()).unwrap_or(u16::MAX);
    let mut reserve = least.saturating_mul(count);
    let mut left = room;
    let mut lengths: Vec<Option<u16>> = vec![None; slots.len()];
    for (at, slot) in slots.iter().enumerate() {
        if let Said::Is(share) = slot.share {
            reserve = reserve.saturating_sub(least);
            let rows = share.of(room).max(least).min(left.saturating_sub(reserve));
            lengths[at] = Some(rows);
            left = left.saturating_sub(rows);
        }
    }
    let rest: Vec<usize> = (0..slots.len())
        .filter(|&at| lengths[at].is_none())
        .collect();
    if column == Column::Side {
        let wants: Vec<u16> = rest.iter().map(|&at| slots[at].want).collect();
        for (&at, rows) in rest.iter().zip(share(&wants, left)) {
            lengths[at] = Some(rows);
        }
    }
    let mut constraints: Vec<Constraint> = lengths
        .iter()
        .map(|rows| rows.map_or(Constraint::Fill(1), Constraint::Length))
        .collect();
    if column == Column::Main
        && rest.is_empty()
        && let Some(last) = constraints.last_mut()
    {
        *last = Constraint::Fill(1);
    }
    constraints
}

/// What is drawn before sizes are decided.
fn plan(screen: &Screen) -> Plan {
    sketch(screen, zoomed(screen))
}

/// What is drawn with the screen zoomed on `zoom`, or on nothing.
fn sketch(screen: &Screen, zoom: Option<Stop>) -> Plan {
    let Columns { main, side } = order(screen);
    let drawn = |n: &usize| !follows(screen, *n);
    let every: Vec<usize> = main.iter().chain(&side).copied().filter(drawn).collect();
    match zoom {
        Some(Stop::Pane(zoom)) => Plan {
            main: vec![zoom],
            side: Vec::new(),
            talk: true,
            unseen: every.into_iter().filter(|n| *n != zoom).collect(),
            lead: Lead::Zoomed,
        },
        Some(Stop::Conversation) => Plan {
            main: Vec::new(),
            side: Vec::new(),
            talk: true,
            unseen: every,
            lead: Lead::Zoomed,
        },
        Some(Stop::Input) | None => {
            let hidden = |n: &usize| {
                screen.arrangement.visibility(&screen.panes[*n].id) == Visibility::Hidden
            };
            let shown = |column: Vec<usize>| -> Vec<usize> {
                column
                    .into_iter()
                    .filter(|n| drawn(n) && !hidden(n))
                    .collect()
            };
            let (main, side) = (shown(main), shown(side));
            let talk = screen.arrangement.conversation == Visibility::Shown
                || screen.opening()
                || (main.is_empty() && side.is_empty());
            Plan {
                main,
                side,
                talk,
                unseen: every.into_iter().filter(hidden).collect(),
                lead: Lead::Hidden,
            }
        }
    }
}

/// Every pane of the view in its column and in order; none at the opening.
pub(crate) fn order(screen: &Screen) -> Columns {
    let mut columns = Columns {
        main: Vec::new(),
        side: Vec::new(),
    };
    if screen.opening() {
        return columns;
    }
    let mut ranked = Vec::new();
    for (n, shown) in screen.panes.iter().enumerate() {
        let wishes = screen.arrangement.pane(&shown.id);
        let usual = match shown.board {
            Board::Code(_) => Column::Main,
            Board::Prose(_) | Board::Items(_) => Column::Side,
        };
        let column = wishes.map_or(Said::Nothing, |w| w.column).or(usual);
        let rank = match wishes.map_or(Said::Nothing, |w| w.rank) {
            Said::Is(rank) => (0, rank),
            Said::Nothing => (1, 0),
        };
        ranked.push((column, rank, n));
    }
    ranked.sort_by_key(|&(_, rank, n)| (rank, n));
    for (column, _, n) in ranked {
        match column {
            Column::Main => columns.main.push(n),
            Column::Side => columns.side.push(n),
        }
    }
    columns
}

/// The column a pane of the view is in.
pub(crate) fn column(screen: &Screen, n: usize) -> Column {
    match order(screen).main.contains(&n) {
        true => Column::Main,
        false => Column::Side,
    }
}

/// The place the screen is zoomed on, while it is there to be drawn.
pub(crate) fn zoomed(screen: &Screen) -> Option<Stop> {
    if screen.opening() {
        return None;
    }
    let pane = |id: &PaneId| {
        screen
            .panes
            .iter()
            .position(|p| p.id == *id)
            .filter(|n| !follows(screen, *n))
            .map(Stop::Pane)
    };
    let focused = screen.focus.resting().pane().filter(|id| screen.zooms(id));
    match &screen.zoom {
        Zoom::Off => focused.and_then(pane),
        Zoom::Declined(declined) => focused.filter(|id| *id != declined).and_then(pane),
        Zoom::Conversation => Some(Stop::Conversation),
        Zoom::Pane(id) => pane(id),
    }
}

/// The rows of the pane list: every pane of the view in its column's order, the main column
/// first, then the conversation; at the opening, the conversation alone.
pub(crate) fn rows(screen: &Screen) -> Vec<Row> {
    let Columns { main, side } = order(screen);
    let (placed, chrome) = match place(screen.area, screen) {
        Placement::Fits(areas) => (areas.panes, areas.chrome),
        Placement::TooSmall => (Vec::new(), Chrome::Rules),
    };
    let zoom = zoomed(screen);
    let state = |stop: Stop| match stop {
        _ if zoom == Some(stop) => State::Zoomed,
        Stop::Pane(n) if follows(screen, n) => State::Editor,
        Stop::Pane(n)
            if screen.arrangement.visibility(&screen.panes[n].id) == Visibility::Hidden =>
        {
            State::Hidden
        }
        Stop::Pane(n) => match placed.iter().find(|(p, _)| *p == n) {
            Some((_, area)) if body(*area, chrome).height == 0 => State::Folded,
            Some(_) => State::Shown,
            None if zoom.is_some() => State::Shown,
            None => State::Crowded,
        },
        Stop::Conversation if screen.arrangement.conversation == Visibility::Hidden => {
            State::Hidden
        }
        Stop::Conversation | Stop::Input => State::Shown,
    };
    main.into_iter()
        .chain(side)
        .map(Stop::Pane)
        .chain([Stop::Conversation])
        .map(|stop| Row {
            stop,
            state: state(stop),
        })
        .collect()
}

/// The side column's width on a screen `width` wide: the owner's share of it, or the usual.
pub(crate) fn side(width: u16, wish: Said<Width>) -> u16 {
    match wish {
        Said::Nothing => (width * 3 / 10).clamp(28, 56),
        Said::Is(share) => share.of(width).clamp(24, width.saturating_sub(33).max(24)),
    }
}

/// The list's keys in rows of at most `width` columns, each key beside its word and two columns
/// from the next.
pub(crate) fn flow(hints: &[Hint], width: usize) -> Vec<Vec<&Hint>> {
    let mut rows: Vec<Vec<&Hint>> = Vec::new();
    let mut used = 0;
    for hint in hints {
        let wide = hint.keys.width() + 1 + hint.word.width();
        match rows.last_mut() {
            Some(row) if used + 2 + wide <= width => {
                row.push(hint);
                used += 2 + wide;
            }
            _ => {
                rows.push(vec![hint]);
                used = wide;
            }
        }
    }
    rows
}

/// The columns inside the pane list's box over `room`.
pub(crate) fn inside(room: Rect) -> usize {
    usize::from(room.width.min(LIST_WIDTH)).saturating_sub(4)
}

/// The pane list's box over `room`, with `rows` rows of places and `keys` rows of keys and marks.
fn list(room: Rect, rows: usize, keys: usize) -> Rect {
    let width = room.width.min(LIST_WIDTH);
    let height = u16::try_from(rows + keys + 3)
        .unwrap_or(u16::MAX)
        .min(room.height);
    Rect {
        x: room.x + (room.width - width) / 2,
        y: room.y + (room.height - height) / 2,
        width,
        height,
    }
}

/// The panes in the order the screen shows them: the main column's, then the side column's.
fn screen_order(screen: &Screen, panes: impl Iterator<Item = usize>) -> Vec<usize> {
    let Columns { main, side } = order(screen);
    let named: Vec<usize> = panes.collect();
    main.into_iter()
        .chain(side)
        .filter(|n| named.contains(n))
        .collect()
}

/// Whether pane `n` is a code pane not drawn because the code is read in the owner's editor.
fn follows(screen: &Screen, n: usize) -> bool {
    screen.reading == Reading::Editor
        && matches!(screen.panes.get(n).map(|p| &p.board), Some(Board::Code(_)))
}

/// The columns the session's facts may take on a status line `width` wide.
pub(crate) fn facts(width: u16) -> usize {
    usize::from((width / 3).max(36))
}

/// How much room the conversation spends setting turns apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spacing {
    /// A rule and blank rows.
    Airy,
    /// A rule alone.
    Tight,
}

/// The spacing of a conversation whose body is `height` rows.
pub(crate) fn spacing(height: usize) -> Spacing {
    match height >= 8 {
        true => Spacing::Airy,
        false => Spacing::Tight,
    }
}

/// The most rows a pinned remark takes in a conversation whose body is `height` rows.
pub(crate) fn pinned(height: usize) -> usize {
    match height {
        0..3 => 0,
        _ => (height / 4).clamp(1, 3),
    }
}

/// Whether the opening's mark fits above its words in `room`.
pub(crate) fn mark(room: Rect, words: usize) -> bool {
    usize::from(room.height) >= words + 5
}

/// How much of a header's meter shows in rows `width` wide beside a label `label` columns wide,
/// where the meter with its bar is `bar` columns wide and its count alone `count`.
pub(crate) fn meter(width: usize, label: usize, bar: usize, count: usize) -> Meter {
    if width >= 36 && label + bar <= width {
        Meter::Bar
    } else if label + count <= width {
        Meter::Count
    } else {
        Meter::Off
    }
}

/// How much of a header's meter shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meter {
    Bar,
    Count,
    Off,
}

/// The most rows the detail of a selected item that heads others takes.
const CAP: usize = 4;

/// The most rows the detail of a selected item that heads `heads` rows takes in an items pane
/// whose body is `height` rows: [`CAP`], or fewer so that the item's `own` rows, which are its
/// label's and its verb row, and up to two of the rows it heads fit with it, but never fewer than
/// two.
pub(crate) fn cap(height: usize, own: usize, heads: usize) -> usize {
    let under = own + heads.min(2);
    height.saturating_sub(under).clamp(2, CAP)
}

/// Places in Tab order: the shown panes of the main column, then of the side column, then the
/// conversation while it is drawn and the input line.
/// A zoom the owner made leaves out what it hides; a zoom that follows focus leaves out nothing,
/// as it ends when focus moves.
pub(crate) fn stops(screen: &Screen) -> Vec<Stop> {
    let zoom = match screen.zoom {
        Zoom::Pane(_) | Zoom::Conversation => zoomed(screen),
        Zoom::Off | Zoom::Declined(_) => None,
    };
    let plan = sketch(screen, zoom);
    plan.main
        .into_iter()
        .chain(plan.side)
        .map(Stop::Pane)
        .chain(plan.talk.then_some(Stop::Conversation))
        .chain([Stop::Input])
        .collect()
}

/// The input's area without its border: below the rule, or inside the box with a column to spare
/// on each side.
pub(crate) fn typing(area: Rect, chrome: Chrome) -> Rect {
    let side = match chrome {
        Chrome::Rules => 0,
        Chrome::Boxes => 2,
    };
    Rect {
        x: area.x + side,
        y: area.y + 1,
        width: area.width.saturating_sub(2 * side),
        height: area.height.saturating_sub(chrome.border()),
    }
}

/// The columns the input's text wraps in: the width inside its border less one, where the cursor stands after
/// a row's last character.
pub(crate) fn field(area: Rect) -> usize {
    usize::from(area.width).saturating_sub(1)
}

/// The columns the rows of an items or prose pane `width` wide take: all but the last, which holds
/// the signs that more rows are above or below.
pub(crate) fn text(width: u16) -> usize {
    usize::from(width).saturating_sub(1)
}

/// A pane's area without its frame: below the title bar, or inside the box.
/// The fewest rows of a code pane's body that give one to the trail.
const TRAILED: u16 = 4;

/// A code pane's body split for the trail of what was dug through: its top row, when there is a
/// trail and room under it, and the rows left for the code.
pub(crate) fn dug(body: Rect, code: &Code) -> (Option<Rect>, Rect) {
    if code.excerpt.trail.is_empty() || body.height < TRAILED {
        return (None, body);
    }
    let trail = Rect { height: 1, ..body };
    let rest = Rect {
        y: body.y + 1,
        height: body.height - 1,
        ..body
    };
    (Some(trail), rest)
}

pub(crate) fn body(area: Rect, chrome: Chrome) -> Rect {
    match chrome {
        Chrome::Rules => Rect {
            y: area.y.saturating_add(1),
            height: area.height.saturating_sub(1),
            ..area
        },
        Chrome::Boxes => Rect {
            x: area.x.saturating_add(1),
            y: area.y.saturating_add(1),
            width: area.width.saturating_sub(2),
            height: area.height.saturating_sub(2),
        },
    }
}

impl Chrome {
    /// The rows the input's border takes.
    fn border(self) -> u16 {
        match self {
            Self::Rules => 1,
            Self::Boxes => 2,
        }
    }

    fn fit(area: Rect) -> Self {
        match area.width >= BOXED_WIDTH && area.height >= BOXED_HEIGHT {
            true => Chrome::Boxes,
            false => Chrome::Rules,
        }
    }

    /// The rows a pane's frame takes.
    fn rows(self) -> u16 {
        match self {
            Chrome::Rules => 1,
            Chrome::Boxes => 2,
        }
    }

    /// The columns a pane's frame takes.
    fn sides(self) -> u16 {
        match self {
            Chrome::Rules => 0,
            Chrome::Boxes => 2,
        }
    }

    /// The columns between side-by-side columns.
    fn gap(self) -> u16 {
        match self {
            Chrome::Rules => 1,
            Chrome::Boxes => 0,
        }
    }

    /// The rule drawn in the gap, if there is one.
    fn rule(self, gap: Rect) -> Option<Rect> {
        (self == Chrome::Rules).then_some(gap)
    }
}

/// The panes at `indices` stacked down `area`, one constraint each, in order.
fn stack(indices: &[usize], area: Rect, mut constraints: Vec<Constraint>) -> Vec<(usize, Rect)> {
    if !constraints.iter().any(|c| matches!(c, Constraint::Fill(_))) {
        constraints.push(Constraint::Fill(1));
    }
    let areas = Layout::vertical(constraints).split(area);
    indices.iter().copied().zip(areas.iter().copied()).collect()
}

/// The rows a pane in the side column wants, frame included; a prose pane that is not `open` is
/// folded.
fn want(board: &Board, width: u16, open: bool, chrome: Chrome) -> u16 {
    let width = text(width.saturating_sub(chrome.sides()));
    let rows = match board {
        Board::Items(items) => height(items, width),
        Board::Prose(prose) if open => message::whole(&prose.text, width.saturating_sub(1)).len(),
        Board::Code(_) => usize::MAX,
        Board::Prose(_) => 0,
    };
    u16::try_from(rows)
        .unwrap_or(u16::MAX)
        .saturating_add(chrome.rows())
}

/// The rows an items pane wants inside its frame: its items' wrapped labels, and the longest
/// wrapped detail, as capped, with a verb row.
fn height(items: &Items, width: usize) -> usize {
    let reserve = (0..items.items.len())
        .map(|n| {
            let item = &items.items[n];
            let rows = board::detail(item, width).len();
            match items.heads(n) {
                true => rows.min(CAP) + 1,
                false => rows + 1,
            }
        })
        .max()
        .unwrap_or(0);
    let labels: usize = (0..items.items.len())
        .map(|n| items.label(n, width).len())
        .sum();
    labels.max(1) + reserve
}

/// Heights for panes wanting `wants` rows out of `room`: what each wants when all fit, and
/// otherwise each at most an even share of what the panes wanting less leave.
fn share(wants: &[u16], room: u16) -> Vec<u16> {
    let mut order: Vec<usize> = (0..wants.len()).collect();
    order.sort_by_key(|&n| wants[n]);
    let mut left = room;
    let mut heights = vec![0; wants.len()];
    for (placed, &n) in order.iter().enumerate() {
        let sharing = u16::try_from(wants.len() - placed).unwrap_or(u16::MAX);
        heights[n] = wants[n].min(left / sharing);
        left -= heights[n];
    }
    heights
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn panes_that_fit_get_what_they_want() {
        assert_eq!(share(&[9, 4], 15), [9, 4]);
    }

    #[test]
    fn a_long_pane_gets_what_the_short_ones_leave() {
        assert_eq!(share(&[30, 9], 15), [8, 7]);
        assert_eq!(share(&[30, 4], 15), [11, 4]);
    }

    #[test]
    fn two_long_panes_split_the_room() {
        assert_eq!(share(&[30, 40], 15), [7, 8]);
    }
}
