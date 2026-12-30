use std::iter;
use std::ops::Range;

use host::{Delta, Gauge, Item, Place, Share, Tone};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Widget};
use unicode_width::UnicodeWidthStr;

use crate::arrangement::Column;
use crate::asking;
use crate::board::{self, Board, Code, Items, News, Prose, Shown, line, row};
use crate::conversation::{Agent, Scroll, place};
use crate::cue;
use crate::draft::PROMPT;
use crate::focus::{CONVERSATION, Focus, Mark, PANES, Verbs};
use crate::keymap::{self, Context, Hint, Keys, Op, Pending};
use crate::layout::{
    self, Areas, Chrome, Lead, MIN_HEIGHT, MIN_WIDTH, Meter, Placement, State, Stop, Strip,
};
use crate::message;
use crate::motion::Landing;
use crate::name::Name;
use crate::screen::{Reading, Screen, TICK};
use crate::search;
use crate::select::Selection;
use crate::sheet::{self, Old, Row, Sheet, Touch};
use crate::source::{self, Source};
use crate::style::{self, Colour, Role};
use crate::tuning;
use crate::wrap::{clip, ellipsis, shorten};

/// What the opening says to do.
const OPENING: &str = "Tell the agent below what to look at; its panes open here.";

/// Draws the whole screen into the frame.
pub fn draw(frame: &mut Frame, screen: &Screen) {
    let area = frame.area();
    let cursor = match layout::place(area, screen) {
        Placement::Fits(areas) => whole(frame.buffer_mut(), &areas, screen),
        Placement::TooSmall => {
            let line = Line::from(Span::styled(
                format!("The terminal must be at least {MIN_WIDTH}x{MIN_HEIGHT} for quack."),
                Role::Quiet.style(),
            ));
            line.centered().render(area, frame.buffer_mut());
            None
        }
    };
    if let Some(selection) = &screen.selection {
        highlight(frame.buffer_mut(), selection);
    }
    style::accent(frame.buffer_mut(), screen.look.accent);
    tuning::paint(frame.buffer_mut(), screen);
    if screen.look.colour == Colour::Off {
        style::strip(frame.buffer_mut());
    }
    if let Some(cursor) = cursor {
        frame.set_cursor_position(cursor);
    }
}

/// The screen as [`draw`] paints it, without the selection, for reading what is drawn.
pub(crate) fn picture(screen: &Screen) -> Buffer {
    let mut buf = Buffer::empty(screen.area);
    if let Placement::Fits(areas) = layout::place(screen.area, screen) {
        whole(&mut buf, &areas, screen);
    }
    buf
}

/// Returns the area of the text being searched. The flag is true for code, where a match cannot
/// continue on the next row.
fn searched(areas: &Areas, screen: &Screen) -> Option<(Rect, bool)> {
    let stop = screen.focus.stop(&screen.panes);
    let area = text_area(areas, stop, screen)?;
    let Stop::Pane(n) = stop else {
        return Some((area, false));
    };
    Some(match screen.panes.get(n)?.board {
        Board::Code(_) => (area, true),
        // Leave out the last column: it shows whether there are more rows to scroll to.
        Board::Items(_) | Board::Prose(_) => {
            let width = area.width.saturating_sub(1);
            (Rect { width, ..area }, false)
        }
    })
}

/// Highlights every match on screen, and uses the focus style for those in the current hit.
fn light(buf: &mut Buffer, areas: &Areas, screen: &Screen) {
    let (Some(search), Some((area, alone))) = (&screen.search, searched(areas, screen)) else {
        return;
    };
    for cells in search::lit(buf, area, &search.query, alone) {
        let hit = cells.first().is_some_and(|(_, y)| screen.on_hit(area, *y));
        let role = if hit { Role::Focus } else { Role::Chip };
        let style = loud(role);
        for at in cells {
            buf[at].set_style(style);
        }
    }
}

pub(crate) fn matched(screen: &Screen, query: &str) -> bool {
    let Placement::Fits(areas) = layout::place(screen.area, screen) else {
        return true;
    };
    let Some((area, alone)) = searched(&areas, screen) else {
        return true;
    };
    search::lit(&picture(screen), area, query, alone)
        .iter()
        .filter_map(|cells| cells.first())
        .any(|(_, y)| screen.on_hit(area, *y))
}

/// Marks the selected cells the way a chosen chip is marked.
fn highlight(buf: &mut Buffer, selection: &Selection) {
    for (y, first, last) in selection.rows() {
        let rect = Rect::new(first, y, last.saturating_sub(first) + 1, 1);
        buf.set_style(rect, Role::Chip.style());
    }
}

/// The text of a place, where a selection may begin: inside its frame, and past a code pane's
/// line numbers. None for the input line, which takes the keys.
pub(crate) fn text_area(areas: &Areas, stop: Stop, screen: &Screen) -> Option<Rect> {
    match stop {
        Stop::Pane(n) => {
            let (_, rect) = areas.panes.iter().find(|(drawn, _)| *drawn == n)?;
            let body = layout::body(*rect, areas.chrome);
            let Board::Code(code) = &screen.panes.get(n)?.board else {
                return Some(body);
            };
            let body = layout::dug(body, code).1;
            let lines = screen
                .sources
                .get(&code.excerpt.span.path)
                .map_or(0, |s| s.lines.len());
            let gutter = u16::try_from(gutter(lines)).unwrap_or(body.width);
            Some(Rect {
                x: body.x.saturating_add(gutter),
                width: body.width.saturating_sub(gutter),
                ..body
            })
        }
        Stop::Conversation => areas
            .conversation
            .map(|area| layout::body(area, areas.chrome)),
        Stop::Input => None,
    }
}

/// The width of a code pane's line numbers and the space around them, for a file of `lines`.
pub(crate) fn gutter(lines: usize) -> usize {
    lines.to_string().len().max(3) + 3
}

/// Draws every part in its area and returns where the terminal cursor goes, if it shows.
fn whole(buf: &mut Buffer, areas: &Areas, screen: &Screen) -> Option<Position> {
    status(buf, areas.status, screen);
    if let Some(room) = areas.opening {
        opening(buf, room, screen.keys);
    }
    for (n, rect) in &areas.panes {
        if let Some(shown) = screen.panes.get(*n) {
            let key = screen.jump_key(Stop::Pane(*n));
            pane(buf, *rect, areas.chrome, shown, key, screen);
        }
    }
    if let Some(divider) = areas.divider {
        for y in divider.top()..divider.bottom() {
            buf[(divider.x, y)]
                .set_symbol(style::DIVIDER)
                .set_style(Role::Quiet.style());
        }
    }
    if let Some(area) = areas.conversation {
        conversation(buf, area, areas.chrome, screen);
    }
    if let Some(row) = &areas.strip {
        strip(buf, row, screen);
    }
    if let (Focus::List { row, .. }, Some(area)) = (&screen.focus, areas.list) {
        list(buf, area, *row, screen);
    }
    light(buf, areas, screen);
    hint(buf, areas.hint, screen);
    let cursor = input(buf, areas.input, areas.chrome, screen);
    asking::draw(buf, screen);
    match screen.tuning {
        Some(_) => tuning::draw(buf, screen),
        None => cursor,
    }
}

/// The strip: its word, then each pane not drawn with its jump key and its name, and the mark of
/// what the skill changed in it.
fn strip(buf: &mut Buffer, strip: &Strip, screen: &Screen) {
    let lead = match strip.lead {
        Lead::Hidden => "hidden",
        Lead::Zoomed => "zoomed",
    };
    let mut spans = vec![Span::styled(format!(" {lead}"), Role::Quiet.style())];
    for n in &strip.panes {
        let Some(shown) = screen.panes.get(*n) else {
            continue;
        };
        spans.push(Span::raw("  "));
        if let Some(key) = screen.jump_key(Stop::Pane(*n)) {
            spans.push(Span::styled(format!("[{key}] "), Role::Quiet.style()));
        }
        spans.push(Span::styled(shown.title.clone(), Role::Text.style()));
        spans.extend(news(shown));
    }
    ellipsis(&Line::from(spans), usize::from(strip.area.width)).render(strip.area, buf);
}

/// The mark of what the skill changed in a pane since it was last drawn, if anything.
fn news(shown: &Shown) -> Option<Span<'static>> {
    let mark = match shown.news() {
        News::Nothing => return None,
        News::Items(count) => format!(" {}{count}", style::NEW),
        News::Changed => format!(" {}", style::CHANGED),
    };
    Some(Span::styled(mark, Role::Accent.style()))
}

/// The pane list over the screen: a box in the accent named on its top border, a row for each
/// place with its jump key, name, column and state, the selected one as a chip, then a quiet rule
/// and the list's keys.
fn list(buf: &mut Buffer, area: Rect, selected: usize, screen: &Screen) {
    Clear.render(area, buf);
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Role::Accent.style())
        .title(Line::from(vec![
            Span::styled("─ ", Role::Accent.style()),
            Span::styled(PANES, Role::Accent.style()),
            Span::raw(" "),
        ]))
        .render(area, buf);
    let inner = Rect {
        x: area.x + 2,
        y: area.y + 1,
        width: area.width.saturating_sub(4),
        height: area.height.saturating_sub(2),
    };
    let hints = keymap::hints(screen.keys, &[Context::List], Pending::Nothing);
    let keys = layout::flow(&hints, usize::from(inner.width));
    let legend = cue::legend(usize::from(inner.width));
    let resting = screen.resting();
    let own = layout::flow(&resting, usize::from(inner.width));
    let under = keys.len() + legend.len() + own.len() + usize::from(!own.is_empty());
    let whereabouts = Line::from(Span::styled(
        shorten(&screen.status, usize::from(inner.width)),
        Role::Strong.style(),
    ));
    whereabouts.render(inner, buf);
    let inner = Rect {
        y: inner.y + 1,
        height: inner.height.saturating_sub(1),
        ..inner
    };
    let room = usize::from(inner.height).saturating_sub(under + 1).max(1);
    let rows = layout::rows(screen);
    let top = selected.saturating_sub(room - 1);
    let names = rows.iter().map(|row| name(screen, row.stop).width());
    let wide = names.max().unwrap_or(0).min(usize::from(inner.width) / 2);
    let lines = rows.iter().enumerate().skip(top).map(|(n, row)| {
        let key = screen
            .jump_key(row.stop)
            .map_or_else(|| "    ".to_string(), |key| format!("[{key}] "));
        let column = match row.stop {
            Stop::Pane(p) => match layout::column(screen, p) {
                Column::Main => "main",
                Column::Side => "side",
            },
            Stop::Conversation | Stop::Input => "",
        };
        let name = shorten(name(screen, row.stop), wide);
        let mut spans = vec![
            Span::styled(key, Role::Quiet.style()),
            Span::styled(format!("{name:<wide$}  "), Role::Text.style()),
            Span::styled(format!("{column:<4}  "), Role::Quiet.style()),
            Span::styled(standing(row.state), Role::Quiet.style()),
        ];
        if let Stop::Pane(p) = row.stop
            && let Some(shown) = screen.panes.get(p)
        {
            spans.extend(news(shown));
        }
        let line = ellipsis(&Line::from(spans), usize::from(inner.width));
        match n == selected {
            true => Line::from(format!("{line:<width$}", width = usize::from(inner.width)))
                .style(Role::Chip.style()),
            false => line,
        }
    });
    let shown = Rect {
        height: u16::try_from(room).unwrap_or(inner.height),
        ..inner
    };
    rows_into(buf, shown, lines);
    let rule = Rect {
        y: shown.bottom(),
        height: 1,
        ..inner
    };
    Line::from(Span::styled(
        style::RULE.repeat(usize::from(inner.width)),
        Role::Quiet.style(),
    ))
    .render(rule, buf);
    let quiet = Line::from(Span::styled(
        style::RULE.repeat(usize::from(inner.width)),
        Role::Quiet.style(),
    ));
    let own = own.into_iter().map(Some);
    let own = iter::once(None)
        .chain(own)
        .skip(usize::from(resting.is_empty()));
    let keyed = |row: Vec<&Hint>| {
        let spans: Vec<Span<'static>> = row
            .iter()
            .enumerate()
            .flat_map(|(n, hint)| {
                let gap = Span::raw(if n == 0 { "" } else { "  " });
                iter::once(gap).chain(pair(hint))
            })
            .collect();
        Line::from(spans)
    };
    let keys = keys.into_iter().map(keyed);
    let own = own.map(|row| row.map_or_else(|| quiet.clone(), keyed));
    let below = Rect {
        y: rule.bottom(),
        height: inner.bottom().saturating_sub(rule.bottom()),
        ..inner
    };
    rows_into(buf, below, keys.chain(legend).chain(own));
}

/// What the pane list and the strip call a place.
fn name(screen: &Screen, stop: Stop) -> &str {
    match stop {
        Stop::Pane(n) => screen.panes.get(n).map_or("", |p| p.title.as_str()),
        Stop::Conversation => CONVERSATION,
        Stop::Input => "",
    }
}

/// A row's state as the pane list says it.
fn standing(state: State) -> &'static str {
    match state {
        State::Shown => "shown",
        State::Folded => "folded",
        State::Hidden => "hidden",
        State::Zoomed => "zoomed",
        State::Crowded => "no room",
        State::Editor => "in the editor",
    }
}

/// The status line: the skill's status on the left, its first part strong and its separators
/// quiet, and the session's own facts on the right.
fn status(buf: &mut Buffer, area: Rect, screen: &Screen) {
    let facts = Line::from(facts(screen, layout::facts(area.width)));
    let right = u16::try_from(facts.width()).unwrap_or(area.width);
    let left = Rect {
        width: area.width.saturating_sub(right + 1),
        ..area
    };
    if !screen.gauges.is_empty() {
        let mut spans = vec![Span::raw(" ")];
        for (n, gauge) in screen.gauges.iter().enumerate() {
            if n > 0 {
                spans.push(Span::raw("   "));
            }
            spans.extend(measure(gauge));
            if let (Gauge::Counts(_), Some(landing)) = (gauge, screen.moving.landing()) {
                let landed = format!(" {} +{} ", style::SPARK, landing.items.len());
                spans.push(Span::raw(" "));
                spans.push(Span::styled(landed, Role::Focus.style()));
            }
        }
        ellipsis(&Line::from(spans), usize::from(left.width)).render(left, buf);
        facts.right_aligned().render(area, buf);
        return;
    }
    let text = shorten(&screen.status, usize::from(left.width).saturating_sub(1));
    let mut spans = vec![Span::raw(" ")];
    for (n, part) in text.split(" · ").enumerate() {
        let role = match n {
            0 => Role::Strong,
            _ => {
                spans.push(Span::styled(" · ", Role::Quiet.style()));
                Role::Text
            }
        };
        spans.push(Span::styled(part.to_string(), role.style()));
    }
    Line::from(spans).render(left, buf);
    facts.right_aligned().render(area, buf);
}

/// The most columns a gauge's bar takes.
const BAR: usize = 12;

/// A gauge as the status line draws it: a bar with its count, a level in pips with its name, or
/// counts under their tones' marks.
fn measure(gauge: &Gauge) -> Vec<Span<'static>> {
    let split = |share: &Share, cells: usize| {
        let all = (share.all as usize).max(1);
        let done = (share.done as usize).min(all);
        // A bar is full only when all is done, and empty only when nothing is.
        let full = match done * cells / all {
            0 if done > 0 => 1,
            full if full == cells && done < all => cells - 1,
            full => full,
        };
        (full, cells - full)
    };
    match gauge {
        Gauge::Bar(share) => {
            let (full, rest) = split(share, (share.all as usize).clamp(1, BAR));
            vec![
                Span::styled(style::FULL.repeat(full), Role::Accent.style()),
                Span::styled(style::EMPTY.repeat(rest), Role::Quiet.style()),
                Span::styled(format!(" {}/{}", share.done, share.all), Role::Text.style()),
            ]
        }
        Gauge::Level(share) => {
            let (full, rest) = split(share, (share.all as usize).max(1));
            vec![
                Span::styled(style::PIP.repeat(full), Role::Accent.style()),
                Span::styled(style::NO_PIP.repeat(rest), Role::Quiet.style()),
                Span::styled(format!(" {}", share.label), Role::Text.style()),
            ]
        }
        Gauge::Counts(census) => {
            let counts = census.counts.iter().enumerate().flat_map(|(n, count)| {
                let (mark, role) = style::tone(count.tone);
                let gap = Span::raw(if n == 0 { "" } else { " " });
                let count = Span::styled(count.count.to_string(), Role::Text.style());
                [gap, Span::styled(mark, role.style()), count]
            });
            counts.collect()
        }
    }
}

/// The session's facts in at most `room` columns: what the agent is doing, always; then, as they
/// fit, the piece's place while the code pane is hidden, whether the editor follows, and the model.
fn facts(screen: &Screen, room: usize) -> Vec<Span<'static>> {
    let piece = screen.panes.iter().find_map(|shown| match &shown.board {
        Board::Code(code) if screen.reading == Reading::Editor => Some(place(&code.excerpt.span)),
        Board::Code(_) | Board::Items(_) | Board::Prose(_) => None,
    });
    let following = match screen.reading {
        Reading::Editor | Reading::Both => Some("following".to_string()),
        Reading::Pane => None,
    };
    let state = state(screen);
    let mut used: usize = state.iter().map(Span::width).sum();
    let mut spans = Vec::new();
    for fact in [piece, following, screen.model.clone()]
        .into_iter()
        .flatten()
    {
        let width = fact.width() + 2;
        if used + width <= room {
            used += width;
            spans.push(Span::styled(fact, Role::Quiet.style()));
            spans.push(Span::raw("  "));
        }
    }
    spans.extend(state);
    spans
}

/// The most columns what the agent is doing takes on the status line.
const DOING: usize = 28;

/// The agent's state: a quiet word while it waits; while it works, the spinner, what it is doing
/// (the last tool it used, until it writes again) and how long the turn has taken.
fn state(screen: &Screen) -> Vec<Span<'static>> {
    let doing = match screen.conversation.agent {
        Agent::Idle => {
            return vec![Span::styled("     ready ", Role::Quiet.style())];
        }
        Agent::Thinking => screen.doing.as_deref().unwrap_or("thinking"),
        Agent::Replying => "replying",
    };
    let ticks = u32::try_from(screen.spin).unwrap_or(u32::MAX);
    let seconds = TICK.saturating_mul(ticks).as_secs();
    let taken = match seconds / 60 {
        0 => format!("{seconds}s"),
        minutes => format!("{minutes}m{:02}s", seconds % 60),
    };
    vec![
        Span::styled(
            style::SPINNER[screen.spin % style::SPINNER.len()],
            Role::Accent.style(),
        ),
        Span::styled(format!(" {}", shorten(doing, DOING)), Role::Text.style()),
        Span::styled(format!(" · {taken} "), Role::Quiet.style()),
    ]
}

/// The opening: the mark, what to do, and the keys that matter, in the middle of `area`.
fn opening(buf: &mut Buffer, area: Rect, style: Keys) {
    let mut keys = Vec::new();
    for (n, hint) in keymap::opening(style).iter().enumerate() {
        if n > 0 {
            keys.push(Span::raw("   "));
        }
        keys.extend(pair(hint));
    }
    let mut words = vec![
        Line::from(Span::styled("quack", Role::Accent.style())),
        Line::default(),
        Line::from(Span::styled(OPENING, Role::Text.style())),
        Line::default(),
        Line::from(keys),
        Line::default(),
    ];
    words.extend(cue::legend(usize::from(area.width)));
    let mut lines = Vec::new();
    if layout::mark(area, words.len()) {
        let wide = style::DUCK.iter().map(|row| row.width()).max().unwrap_or(0);
        lines.extend(
            style::DUCK
                .iter()
                .map(|row| Line::from(Span::styled(format!("{row:<wide$}"), Role::Text.style()))),
        );
    }
    lines.extend(words);
    let count = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let top = area.y + area.height.saturating_sub(count) / 2;
    let room = Rect {
        y: top,
        height: area.bottom().saturating_sub(top),
        ..area
    };
    rows_into(buf, room, lines.into_iter().map(Line::centered));
}

/// What a title bar says: the jump key, the name and the place it shows on the left, a note on
/// the right.
struct Title<'a> {
    key: Option<char>,
    name: &'a str,
    place: Option<String>,
    note: String,
    /// The role the name is drawn in while the pane's text has just changed.
    lit: Option<Role>,
}

/// Draws a pane's frame and its title bar. In rules the bar is the top row, a quiet rule between
/// the title and the note, or, focused, a strip in the focus role across the width. In boxes it is
/// the top border of a rounded box, the title as a chip in the focus role and the border in the
/// accent while focused.
fn frame(buf: &mut Buffer, area: Rect, chrome: Chrome, title: &Title, focused: bool) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let row = Rect { height: 1, ..area };
    let bar = match chrome {
        Chrome::Rules if focused => {
            buf.set_style(row, Role::Focus.style());
            row
        }
        Chrome::Rules => row,
        Chrome::Boxes => {
            let border = if focused { Role::Accent } else { Role::Quiet };
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(border.style())
                .render(area, buf);
            Rect {
                x: row.x + 2,
                width: row.width.saturating_sub(4),
                ..row
            }
        }
    };
    let paint = |role: Role| match (chrome, focused) {
        (Chrome::Rules, true) => Style::new(),
        (Chrome::Boxes, true) => Role::Focus.style(),
        (_, false) => role.style(),
    };
    let mut left = vec![Span::styled(" ", paint(Role::Text))];
    if let Some(key) = title.key {
        left.push(Span::styled(format!("[{key}] "), paint(Role::Quiet)));
    }
    let name = title.lit.unwrap_or(Role::Strong);
    left.push(Span::styled(title.name.to_string(), paint(name)));
    if let Some(place) = &title.place {
        left.push(Span::styled(format!(" · {place}"), paint(Role::Quiet)));
    }
    left.push(Span::styled(" ", paint(Role::Text)));
    let note_look = match (chrome, focused) {
        (Chrome::Rules, true) => Style::new(),
        (Chrome::Boxes, true) => Role::Accent.style(),
        (_, false) => Role::Quiet.style(),
    };
    let right = match title.note.is_empty() {
        true => Line::default(),
        false => Line::from(Span::styled(format!(" {} ", title.note), note_look)),
    };
    let room = usize::from(bar.width).saturating_sub(right.width());
    let left = clip(&Line::from(left), 0, room);
    let gap = u16::try_from(left.width()).unwrap_or(bar.width);
    left.render(bar, buf);
    let end = bar
        .right()
        .saturating_sub(u16::try_from(right.width()).unwrap_or(0));
    right.right_aligned().render(bar, buf);
    if (chrome, focused) == (Chrome::Rules, false) {
        for x in bar.x + gap..end {
            buf[(x, bar.y)]
                .set_symbol(style::RULE)
                .set_style(Role::Quiet.style());
        }
    }
}

fn pane(
    buf: &mut Buffer,
    area: Rect,
    chrome: Chrome,
    shown: &Shown,
    key: Option<char>,
    screen: &Screen,
) {
    let focused = screen.focus.pane() == Some(&shown.id);
    let body = layout::body(area, chrome);
    let mut title = Title {
        key,
        name: &shown.title,
        place: None,
        note: String::new(),
        lit: screen.moving.lit(&shown.id),
    };
    match &shown.board {
        Board::Code(code) => {
            let (crumbs, body) = layout::dug(body, code);
            if let Some(row) = crumbs {
                trail(buf, row, &code.excerpt.trail, screen.keys);
            }
            let source = screen.sources.get(&code.excerpt.span.path);
            let lines = source.map_or(0, |s| s.lines.len());
            let sheet = code.sheet(screen.old, lines);
            let height = usize::from(body.height);
            let (first, last) = sheet
                .lines(code.window(&sheet, height), height)
                .unwrap_or_default();
            title.place = Some(place(&code.excerpt.span));
            title.note = format!("{first}-{last} of {lines}");
            match code.excerpt.delta {
                Delta::Created => title.note.push_str(" · new file"),
                Delta::Deleted(_) => title.note.push_str(" · deleted file"),
                Delta::Unchanged | Delta::Edited(_) => {}
            }
            frame(buf, area, chrome, &title, focused);
            let marked = match (&screen.focus, focused) {
                (
                    Focus::Code {
                        mark: Mark::From(from),
                        ..
                    },
                    true,
                ) => Some(code.range(*from)),
                _ => screen.draft.about.clone(),
            };
            let mut colours = style::code(screen.look);
            if let Some(glow) = style::glow(screen.look, screen.moving.glow()) {
                colours.span = glow;
            }
            let pointed = screen.pointed().filter(|_| focused);
            let owner = (marked.as_ref(), focused, pointed.as_ref());
            code_body(
                buf,
                body,
                code,
                (source, &sheet),
                owner,
                screen.old,
                &colours,
            );
        }
        Board::Items(items) => {
            title.note = items.tally.clone();
            frame(buf, area, chrome, &title, focused);
            let verbs = match &screen.focus {
                Focus::Items { verbs, .. } if focused => *verbs,
                _ => Verbs::Closed,
            };
            items_body(buf, body, items, verbs, focused);
            if let Some(landing) = screen.moving.landing().filter(|l| l.pane == shown.id) {
                sparks(buf, area, chrome, landing);
                let laid = laid(body, items, verbs, focused);
                sweep(buf, body, items, &laid, landing);
                ripple(buf, body, items, &laid, landing);
            }
        }
        Board::Prose(prose) => {
            if body.height == 0 {
                title.note = "folded".to_string();
            }
            frame(buf, area, chrome, &title, focused);
            prose_body(buf, body, prose);
        }
    }
}

/// A map of the file down the last column of its pane, when the file is longer than the pane and
/// the pane wide enough: each row stands for a share of the file's lines and shows a place the
/// review stops at in the look of its tone, else what the change put in, else whether the pane
/// shows those lines. Returns the columns it took.
fn map(buf: &mut Buffer, area: Rect, code: &Code, sheet: &Sheet, lines: usize) -> usize {
    let height = usize::from(area.height);
    if lines <= height || area.width < 40 || height == 0 {
        return 0;
    }
    let (first, last) = sheet
        .lines(code.window(sheet, height), height)
        .unwrap_or_default();
    let hunks = sheet::hunks(&code.excerpt.delta);
    let x = area.right() - 1;
    for (n, y) in (area.top()..area.bottom()).enumerate() {
        // The lines this row stands for, counted from 1, both ends included.
        let from = n * lines / height + 1;
        let to = ((n + 1) * lines / height).max(from);
        let meets = |a: usize, b: usize| a <= to && b >= from;
        let place = |place: &&Place| meets(place.first as usize, place.last as usize);
        // The place in hand shows before one that is settled, and that before one to come.
        let order = |place: &&Place| match place.tone {
            Tone::Pending => 0,
            Tone::Settled => 1,
            Tone::Plain | Tone::Muted => 2,
        };
        let place = code.excerpt.places.iter().filter(place).min_by_key(order);
        let put = hunks.iter().any(|hunk| {
            let first = hunk.first as usize;
            meets(first, first + (hunk.added as usize).saturating_sub(1))
        });
        let flagged = |line: &u32| (from..=to).contains(&(*line as usize));
        if code.excerpt.bookmarks.iter().any(flagged) {
            buf[(x, y)]
                .set_symbol(style::BOOKMARK)
                .set_style(Role::Warning.style());
            continue;
        }
        let (symbol, role) = match (place, put) {
            (Some(place), _) => (style::PLACE, style::tone(place.tone).1),
            (None, true) => (style::ADDED, Role::Good),
            (None, false) if meets(first, last) => (style::WINDOW, Role::Quiet),
            (None, false) => (style::TRACK, Role::Quiet),
        };
        buf[(x, y)].set_symbol(symbol).set_style(role.style());
    }
    2
}

/// The code with a gutter of line numbers: the span's numbers strong beside the accent's bar and
/// on its background, marked lines and the cursor's line on theirs, the cursor's number as a chip, and after the bar the
/// mark of what the change did to the line. A removed line has no number.
fn code_body(
    buf: &mut Buffer,
    area: Rect,
    code: &Code,
    (source, sheet): (Option<&Source>, &Sheet),
    (marked, focused, pointed): (Option<&host::Span>, bool, Option<&Name>),
    old: Old,
    colours: &style::Code,
) {
    let span = &code.excerpt.span;
    let Some(source) = source else {
        let line = Line::from(Span::styled(
            format!(" {} is loading.", span.path),
            Role::Quiet.style(),
        ));
        line.render(area, buf);
        return;
    };
    let lines = source.lines.len();
    let digits = lines.to_string().len().max(3);
    let mapped = map(buf, area, code, sheet, lines);
    let text_width = usize::from(area.width).saturating_sub(gutter(lines) + mapped);
    let top = code.window(sheet, usize::from(area.height));
    let within = |span: &host::Span, r: usize| (row(span.first)..=row(span.last)).contains(&r);
    let hunks = sheet::hunks(&code.excerpt.delta);
    let bar = |shown: bool| {
        let bar = if shown { style::BAR } else { " " };
        Span::styled(bar, Role::Accent.style())
    };
    for (y, &shown) in (area.top()..area.bottom()).zip(sheet.rows().iter().skip(top)) {
        let rect = row_of(area, y);
        let Row::Line(r) = shown else {
            buf.set_style(rect, colours.removed);
            let (hunk, text) = match shown {
                Row::Cut(hunk, rest) => {
                    let noun = if rest == 1 { "line" } else { "lines" };
                    let note = format!("{} {rest} more removed {noun}", style::MORE);
                    (hunk, Line::from(Span::styled(note, Role::Hushed.style())))
                }
                Row::Old(hunk, n) => {
                    let line = hunks.get(hunk).and_then(|hunk| hunk.removed.get(n));
                    let text = line.map_or(String::new(), |line| source::plain(line));
                    (hunk, clip(&Line::from(text), code.left, text_width))
                }
                Row::Line(_) => continue,
            };
            let inside = hunks
                .get(hunk)
                .is_some_and(|hunk| sheet::touches(hunk, span));
            let mut spans = vec![
                Span::raw(" ".repeat(digits + 1)),
                bar(inside),
                Span::styled(style::REMOVED, Role::Bad.style()),
            ];
            spans.extend(text.spans);
            Line::from(spans).render(rect, buf);
            continue;
        };
        let in_span = within(span, r);
        let at_cursor = code.cursor == r;
        let in_mark = marked.is_some_and(|m| m.path == span.path && within(m, r));
        let mark = sheet::mark(&code.excerpt, old, line(r), lines);
        // A file that is new or deleted as a whole has no lines to tell from the others.
        let wash = match (mark, hunks) {
            (_, []) => Style::new(),
            (Some(Touch::Added), _) => colours.added,
            (Some(Touch::Modified), _) => colours.modified,
            _ => Style::new(),
        };
        buf.set_style(
            rect,
            match (in_mark, focused && at_cursor, in_span) {
                (true, _, _) => colours.marked,
                (false, true, _) => colours.cursor,
                (false, false, true) => colours.span,
                (false, false, false) => wash,
            },
        );
        let flagged = u32::try_from(r + 1).is_ok_and(|n| code.excerpt.bookmarks.contains(&n));
        let (lead, number) = match (focused && at_cursor, in_mark, in_span) {
            (true, _, _) => (style::SELECTED, Role::Chip),
            (false, true, _) => (style::MARKING, Role::Strong),
            (false, false, true) => (" ", Role::Strong),
            (false, false, false) => (" ", Role::Quiet),
        };
        // A bookmark shows in the lead unless the cursor or a mark is drawn there.
        let (lead, lead_role) = match (flagged, lead) {
            (true, " ") => (style::BOOKMARK, Role::Warning),
            // Without focus the cursor is faint, to say where the pane is taken up again.
            (false, " ") if at_cursor => (style::SELECTED, Role::Quiet),
            _ => (lead, Role::Accent),
        };
        let (stripe, role) = match mark {
            None => (" ", Role::Text),
            Some(Touch::Added) => (style::ADDED, Role::Good),
            Some(Touch::Modified) => (style::MODIFIED, Role::Warning),
            Some(Touch::Deleted) => (style::REMOVED, Role::Bad),
            Some(Touch::GoneAbove) => (style::GONE_ABOVE, Role::Bad),
            Some(Touch::GoneBelow) => (style::GONE_BELOW, Role::Bad),
        };
        let mut spans = vec![
            Span::styled(lead, lead_role.style()),
            Span::styled(format!("{:>digits$}", r + 1), number.style()),
            bar(in_span),
            Span::styled(stripe, role.style()),
        ];
        if let Some(text) = source.lines.get(r) {
            spans.extend(clip(text, code.left, text_width).spans);
        }
        Line::from(spans).render(rect, buf);
        // The cells of these columns of the line, as far as they are inside the text shown.
        let cells = |columns: Range<usize>| {
            let from = columns.start.max(code.left);
            let to = columns.end.min(code.left + text_width);
            let x = u16::try_from(gutter(lines) + from.checked_sub(code.left)?).ok()?;
            let width = u16::try_from(to.checked_sub(from).filter(|width| *width > 0)?).ok()?;
            Some(Rect::new(rect.x.saturating_add(x), rect.y, width, 1).intersection(rect))
        };
        let reworded = (mark == Some(Touch::Modified) && !in_mark)
            .then(|| sheet::reworded(hunks, line(r), &source.text(r)?))
            .flatten();
        if let Some(cells) = reworded.and_then(cells) {
            buf.set_style(cells, colours.reworded);
        }
        if let (Some(name), true) = (pointed, focused && at_cursor) {
            let columns = name.column..name.column + name.text.chars().count();
            if let Some(chip) = cells(columns) {
                buf.set_style(chip, Role::Chip.style());
            }
        }
    }
    pin(buf, area, code, (source, sheet), (top, mapped), colours);
}

/// Pins the line that opens the block the pane's first row is inside over that row, when that
/// line is scrolled above it. The cursor's row and the piece's first line are never covered.
fn pin(
    buf: &mut Buffer,
    area: Rect,
    code: &Code,
    (source, sheet): (&Source, &Sheet),
    (top, mapped): (usize, usize),
    colours: &style::Code,
) {
    let Some(Row::Line(first)) = sheet.rows().get(top).copied() else {
        return;
    };
    let lines = source.lines.len();
    let Some(head) = source.head(first).filter(|_| area.height > 3) else {
        return;
    };
    if code.cursor == first || row(code.excerpt.span.first) == first {
        return;
    }
    let width = area
        .width
        .saturating_sub(u16::try_from(mapped).unwrap_or(0));
    let rect = Rect {
        width,
        ..row_of(area, area.top())
    };
    let digits = lines.to_string().len().max(3);
    let mut spans = vec![Span::styled(
        format!(" {:>digits$}  ", head + 1),
        Role::Quiet.style(),
    )];
    let room = usize::from(width).saturating_sub(gutter(lines));
    if let Some(text) = source.lines.get(head) {
        spans.extend(clip(text, code.left, room).spans);
    }
    Clear.render(rect, buf);
    buf.set_style(rect, colours.pinned);
    Line::from(spans).render(rect, buf);
}

/// What was dug through to reach the code shown, on one row: each title after the one it was
/// reached from, the one shown strong and marked, the earliest left out when the row is short
/// of room, and at the right the key that goes back.
fn trail(buf: &mut Buffer, area: Rect, trail: &[String], keys: Keys) {
    let back = Line::from(vec![
        Span::styled(
            keymap::bound(keys, Context::Dug, Op::Back),
            Role::Literal.style(),
        ),
        Span::styled(" back ", Role::Quiet.style()),
    ]);
    let room = usize::from(area.width).saturating_sub(back.width() + 2);
    let join = format!(" {} ", style::LEADS);
    let Some((shown, under)) = trail.split_last() else {
        return;
    };
    let mut used = shown.width() + 3;
    // As many of the titles under the one shown as fit, the nearest first.
    let mut kept = 0;
    for title in under.iter().rev() {
        let more = if kept + 1 < under.len() {
            style::MORE.width() + join.width()
        } else {
            0
        };
        if used + title.width() + join.width() + more > room {
            break;
        }
        used += title.width() + join.width();
        kept += 1;
    }
    let mut spans = vec![Span::raw(" ")];
    if kept < under.len() {
        spans.push(Span::styled(
            format!("{}{join}", style::MORE),
            Role::Quiet.style(),
        ));
    }
    for title in &under[under.len() - kept..] {
        spans.push(Span::styled(title.clone(), Role::Quiet.style()));
        spans.push(Span::styled(join.clone(), Role::Quiet.style()));
    }
    spans.push(Span::styled(
        format!("{} ", style::SELECTED),
        Role::Accent.style(),
    ));
    spans.push(Span::styled(shown.clone(), Role::Strong.style()));
    clip(&Line::from(spans), 0, room + 1).render(area, buf);
    back.right_aligned().render(area, buf);
}

fn items_body(buf: &mut Buffer, area: Rect, items: &Items, verbs: Verbs, focused: bool) {
    if items.items.is_empty() {
        Line::from(Span::styled(
            "  There is nothing here yet.",
            Role::Hushed.style(),
        ))
        .render(area, buf);
        return;
    }
    let laid = laid(area, items, verbs, focused);
    rows_into(buf, area, laid.rows.into_iter().map(|(line, _)| line));
    signs(buf, area, laid.above, laid.below);
}

/// Lights the rows of the items that landed as far as the light has come.
fn sweep(buf: &mut Buffer, area: Rect, items: &Items, laid: &Laid, landing: &Landing) {
    let columns = landing.sweep(area.width);
    for (y, (_, n)) in (area.top()..area.bottom()).zip(&laid.rows) {
        let landed = |item: &Item| landing.items.contains(&item.id);
        if items.items.get(*n).is_some_and(landed) {
            let lit = Rect {
                x: area.x + columns.start,
                width: columns.end - columns.start,
                ..row_of(area, y)
            };
            buf.set_style(lit, loud(Role::Focus));
        }
    }
}

/// Has the items that landed quack: the waves leave the beak one by one, over and over.
fn ripple(buf: &mut Buffer, area: Rect, items: &Items, laid: &Laid, landing: &Landing) {
    for (y, (_, n)) in (area.top()..area.bottom()).zip(&laid.rows) {
        let Some(item) = items.items.get(*n) else {
            continue;
        };
        let Some(score) = item.score.filter(|_| landing.items.contains(&item.id)) else {
            continue;
        };
        let wave = items.duck.wave();
        let waves: Vec<u16> = (area.left()..area.right())
            .rev()
            .skip_while(|x| buf[(*x, y)].symbol() != wave)
            .take_while(|x| buf[(*x, y)].symbol() == wave)
            .collect();
        for x in waves.into_iter().skip(landing.waves(score)) {
            buf[(x, y)].set_symbol(" ");
        }
    }
}

/// Draws the sparks on the pane's frame: both ways round a box from its top left corner, or in from
/// both ends of a title bar. They pass behind the title.
fn sparks(buf: &mut Buffer, area: Rect, chrome: Chrome, landing: &Landing) {
    if area.is_empty() {
        return;
    }
    let (right, bottom) = (area.right() - 1, area.bottom() - 1);
    let top = (area.left()..=right).map(|x| (x, area.top()));
    let path: Vec<(u16, u16)> = match chrome {
        Chrome::Rules => top.collect(),
        Chrome::Boxes => top
            .chain((area.top() + 1..bottom).map(|y| (right, y)))
            .chain((area.left()..=right).rev().map(|x| (x, bottom)))
            .chain((area.top() + 1..bottom).rev().map(|y| (area.left(), y)))
            .collect(),
    };
    let places = landing.sparks(path.len());
    for n in places.clone() {
        let symbol = match n + 1 == places.end {
            true => style::SPARK,
            false => style::TRAIL,
        };
        for at in [path[n], path[path.len() - 1 - n]] {
            if style::FRAME.contains(&buf[at].symbol()) {
                buf[at].set_symbol(symbol).set_style(loud(landing.role()));
            }
        }
    }
}

/// A role's style over cells already drawn, which leaves none of them dim or slanted.
fn loud(role: Role) -> Style {
    let soft = Modifier::DIM | Modifier::ITALIC;
    role.style().remove_modifier(soft)
}

/// The item drawn at a place in the body of an items pane.
pub(crate) fn item_at(area: Rect, items: &Items, at: Position) -> Option<usize> {
    if !area.contains(at) {
        return None;
    }
    let laid = laid(area, items, Verbs::Closed, false);
    let row = usize::from(at.y - area.y);
    laid.rows.get(row).map(|(_, item)| *item)
}

/// The rows of an items pane that fit its body, each with the item it belongs to, and whether
/// there are more above and below them.
struct Laid {
    rows: Vec<(Line<'static>, usize)>,
    above: bool,
    below: bool,
}

fn laid(area: Rect, items: &Items, verbs: Verbs, focused: bool) -> Laid {
    let width = layout::text(area.width);
    let capped = items.capped(width, usize::from(area.height));
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut owners: Vec<usize> = Vec::new();
    let mut selected = (0, 0);
    // The rows of the items above, by depth, that head the item being drawn.
    let mut heads: Vec<(u8, usize)> = Vec::new();
    let mut heading = None;
    // The end of the rows the selected item heads.
    let mut reach = 0;
    let chosen_depth = items.current().map_or(0, |item| item.depth);
    for (n, item) in items.items.iter().enumerate() {
        if !items.shown(n) {
            continue;
        }
        let chosen = n == items.selected;
        let leads = items.heads(n);
        let start = rows.len();
        let headed = n > items.selected && reach == start && item.depth > chosen_depth;
        while heads.last().is_some_and(|(depth, _)| *depth >= item.depth) {
            heads.pop();
        }
        if chosen {
            heading = heads.last().map(|(_, row)| *row);
        }
        heads.push((item.depth, start));
        let pick = match (chosen, focused) {
            (true, true) => Pick::Lit,
            (true, false) => Pick::Marked,
            (false, _) => Pick::No,
        };
        let progress = items
            .progress(n)
            .filter(|_| leads)
            .map(|count| (items.under(n), count));
        let label = items.label(n, width);
        let beside = items.beside(n, width);
        let mut own = item_rows(item, label, pick, leads, progress, beside);
        if let (Some(quack), Some(row)) = (items.quack(n, width), own.first_mut()) {
            let quack = match (pick, item.tone) {
                (Pick::Lit, _) => quack.style(Style::new()),
                (_, Tone::Muted) => quack.style(Role::Quiet.style()),
                _ => quack,
            };
            let pad = width.saturating_sub(row.width() + quack.width());
            row.spans.extend([Span::raw(" ".repeat(pad)), quack]);
        }
        rows.extend(own);
        if headed {
            reach = rows.len();
        }
        if chosen {
            let detail = board::detail(item, width);
            match capped {
                Some((_, room)) => rows.extend(cap(detail, item.depth, items.paged, room)),
                None => rows.extend(detail),
            }
            if !item.verbs.is_empty() {
                let indent = "  ".repeat(usize::from(item.depth));
                let verbs = verb_row(&indent, &item.verbs, verbs, focused);
                rows.push(clip(&verbs, 0, width));
            }
            selected = (start, rows.len());
            reach = rows.len();
        }
        owners.resize(rows.len(), n);
    }
    // The selection is kept in view with as many of the rows it heads as fit, paged as far as the
    // owner paged it; when its heading would scroll away, the heading stays as the first row.
    let height = usize::from(area.height);
    let paged = match capped {
        Some(_) => 0,
        None => items.paged,
    };
    let window = |height: usize| {
        let end = selected.1.max(reach.min(selected.0 + height));
        let last = end.saturating_sub(height);
        match last <= selected.0 {
            true => last,
            false => (selected.0 + paged).min(last),
        }
    };
    let top = window(height);
    let count = rows.len();
    let all: Vec<(Line<'static>, usize)> = rows.into_iter().zip(owners).collect();
    let pinned = heading
        .filter(|row| *row < top && height > 1)
        .and_then(|row| all.get(row).cloned());
    let (top, shown, rows) = match pinned {
        Some(head) => {
            let top = window(height - 1);
            let rest = all.into_iter().skip(top).take(height - 1);
            (top, height - 1, iter::once(head).chain(rest).collect())
        }
        None => (
            top,
            height,
            all.into_iter().skip(top).take(height).collect(),
        ),
    };
    Laid {
        rows,
        above: top > usize::from(height > shown),
        below: top + shown < count,
    }
}

/// How an item's row shows the selection: as a chip across the row in a focused pane, by its
/// marker in another, or not at all.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    Lit,
    Marked,
    No,
}

/// An item's rows: the selection's marker, the indent, the tone's marker and the label, which
/// goes on under itself in the rows after the first; a header whose label takes one row also has
/// a meter of what it heads.
fn item_rows(
    item: &Item,
    label: Vec<Line<'static>>,
    pick: Pick,
    leads: bool,
    progress: Option<(Vec<Tone>, (usize, usize))>,
    width: usize,
) -> Vec<Line<'static>> {
    let (marker, tone) = style::tone(item.tone);
    let role = match (item.tone, leads, pick) {
        (Tone::Muted, _, Pick::No | Pick::Marked) => Role::Quiet,
        (_, true, _) | (_, _, Pick::Lit | Pick::Marked) => Role::Strong,
        _ => Role::Text,
    };
    let paint = |role: Role| match pick {
        Pick::Lit => Style::new(),
        Pick::Marked | Pick::No => role.style(),
    };
    let lead = match pick {
        Pick::Lit | Pick::Marked => style::SELECTED,
        Pick::No => " ",
    };
    let before = board::margin(item.depth);
    let meter = progress
        .filter(|_| label.len() == 1)
        .and_then(|(under, (settled, all))| {
            let (bar, count) = (meter(&under, settled, all), meter(&[], settled, all));
            let label = before + label[0].width();
            match layout::meter(width, label, bar.width(), count.width()) {
                Meter::Bar => Some(bar),
                Meter::Count => Some(count),
                Meter::Off => None,
            }
        });
    let mut rows: Vec<Line<'static>> = label
        .into_iter()
        .enumerate()
        .map(|(n, text)| {
            // A lit or a muted label is of one look, so its own marks give way to it.
            let flat = pick == Pick::Lit || item.tone == Tone::Muted;
            let look = |style: Style| {
                if flat {
                    role.style()
                } else {
                    role.style().patch(style)
                }
            };
            let markers = match n {
                0 => vec![
                    Span::styled(lead, paint(Role::Accent)),
                    Span::raw("  ".repeat(usize::from(item.depth))),
                    Span::styled(format!("{marker} "), paint(tone)),
                ],
                _ => vec![Span::raw(" ".repeat(before))],
            };
            let mut row = Line::from(markers);
            let text = text.spans.into_iter();
            row.spans
                .extend(text.map(|span| Span::styled(span.content, look(span.style))));
            clip(&row, 0, width)
        })
        .collect();
    if let (Some(meter), Some(row)) = (meter, rows.first_mut()) {
        let pad = width.saturating_sub(row.width() + meter.width());
        row.spans.push(Span::raw(" ".repeat(pad)));
        let lit = pick == Pick::Lit;
        row.spans.extend(meter.spans.into_iter().map(|mut span| {
            if lit {
                span.style = Style::new();
            }
            span
        }));
    }
    match pick {
        Pick::Lit => rows
            .into_iter()
            .map(|row| row.style(Role::Chip.style()))
            .collect(),
        Pick::Marked | Pick::No => rows,
    }
}

/// The most columns a header's meter takes for the items under it.
const ROUTE: usize = 16;

/// How many of a header's items are settled: the count, after a share for each item `under` it in
/// the look of its tone, when there are any: settled, the one in hand, set aside, or to come.
fn meter(under: &[Tone], settled: usize, all: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    let cells = under.len().min(ROUTE);
    for cell in 0..cells {
        let (share, role) = match under[cell * under.len() / cells] {
            Tone::Settled => (style::SETTLED, Role::Strong),
            Tone::Pending => (style::SETTLED, Role::Accent),
            Tone::Muted => (style::ASIDE, Role::Quiet),
            Tone::Plain => (style::RULE, Role::Quiet),
        };
        spans.push(Span::styled(share, role.style()));
    }
    if cells > 0 {
        spans.push(Span::raw(" "));
    }
    spans.push(Span::styled(
        format!("{settled}/{all}"),
        Role::Quiet.style(),
    ));
    Line::from(spans)
}

/// The rows of a capped detail: `room` rows from `paged` on, and a quiet note of how many rows are
/// above and below them.
fn cap(detail: Vec<Line<'static>>, depth: u8, paged: usize, room: usize) -> Vec<Line<'static>> {
    let count = detail.len();
    let top = paged.min(count.saturating_sub(room));
    let below = count - top - room.min(count);
    let noun = |n: usize| if n == 1 { "row" } else { "rows" };
    let more = style::MORE;
    let note = match (top, below) {
        (0, below) => format!("{more} {below} more {}", noun(below)),
        (above, 0) => format!("{more} {above} {} above", noun(above)),
        (above, below) => format!("{more} {above} {} above, {below} below", noun(above)),
    };
    let indent = " ".repeat(4 + 2 * usize::from(depth));
    detail
        .into_iter()
        .skip(top)
        .take(room)
        .chain([Line::from(vec![
            Span::raw(indent),
            Span::styled(note, Role::Quiet.style()),
        ])])
        .collect()
}

/// Arrows in a pane's last column saying that more rows are above or below.
fn signs(buf: &mut Buffer, area: Rect, above: bool, below: bool) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let x = area.right() - 1;
    if above {
        buf[(x, area.top())]
            .set_symbol(style::ABOVE)
            .set_style(Role::Accent.style());
    }
    if below {
        buf[(x, area.bottom() - 1)]
            .set_symbol(style::BELOW)
            .set_style(Role::Accent.style());
    }
}

/// Renders one line per row of `area`, top down, until either runs out.
fn rows_into<'a>(buf: &mut Buffer, area: Rect, lines: impl Iterator<Item = Line<'a>>) {
    for (y, line) in (area.top()..area.bottom()).zip(lines) {
        line.render(row_of(area, y), buf);
    }
}

fn row_of(area: Rect, y: u16) -> Rect {
    Rect {
        y,
        height: 1,
        ..area
    }
}

/// The selected item's verbs, in the same places whether they are open or not: quiet while closed
/// in a pane without focus, chips while open, the chosen one in the focus role.
fn verb_row(indent: &str, names: &[String], verbs: Verbs, focused: bool) -> Line<'static> {
    let mut spans = vec![Span::raw(format!("    {indent}"))];
    for (n, name) in names.iter().enumerate() {
        let role = match verbs {
            Verbs::Open(chosen) if chosen == n => Role::Focus,
            Verbs::Open(_) => Role::Chip,
            Verbs::Closed if focused => Role::Text,
            Verbs::Closed => Role::Quiet,
        };
        if n > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(format!(" {name} "), role.style()));
    }
    Line::from(spans)
}

fn prose_body(buf: &mut Buffer, area: Rect, prose: &Prose) {
    let rows = message::whole(&prose.text, layout::text(area.width).saturating_sub(1));
    let height = usize::from(area.height);
    let count = rows.len();
    let top = prose.top.min(count.saturating_sub(height));
    let lines = rows.into_iter().skip(top).map(|row| {
        Line::from(
            iter::once(Span::raw(" "))
                .chain(row.spans)
                .collect::<Vec<_>>(),
        )
    });
    rows_into(buf, area, lines);
    signs(buf, area, top > 0, top + height < count);
}

fn conversation(buf: &mut Buffer, area: Rect, chrome: Chrome, screen: &Screen) {
    let talk = &screen.conversation;
    let focused = screen.focus.stop(&screen.panes) == Stop::Conversation;
    let note = match talk.scroll {
        Scroll::Latest => "",
        Scroll::At(_) => "scrolled back",
    };
    let title = Title {
        key: screen.jump_key(Stop::Conversation),
        name: CONVERSATION,
        place: None,
        note: note.to_string(),
        lit: None,
    };
    frame(buf, area, chrome, &title, focused);
    let body = layout::body(area, chrome);
    let (width, height) = (usize::from(body.width), usize::from(body.height));
    let rows = talk.rows(width, layout::spacing(height));
    let shown = talk.shown(&rows, width, height);
    let lines = shown
        .pinned
        .into_iter()
        .chain(rows.lines.into_iter().skip(shown.top));
    rows_into(buf, body, lines);
}

/// Draws the input, wrapped and scrolled to the cursor's row, and returns where the terminal
/// cursor goes when it has focus.
fn input(buf: &mut Buffer, area: Rect, chrome: Chrome, screen: &Screen) -> Option<Position> {
    let focused = screen.focus == Focus::Input;
    let look = if focused { Role::Accent } else { Role::Quiet };
    let borders = match chrome {
        Chrome::Rules => Borders::TOP,
        Chrome::Boxes => Borders::ALL,
    };
    Block::new()
        .borders(borders)
        .border_type(BorderType::Rounded)
        .border_style(look.style())
        .render(area, buf);
    let area = layout::typing(area, chrome);
    let draft = &screen.draft;
    let width = layout::field(area);
    let field = draft.field(width);
    let chars: Vec<char> = draft.text.chars().collect();
    let last = field.rows().len().saturating_sub(1);
    let rows = field.rows().iter().enumerate().map(|(n, range)| {
        let mut spans = Vec::new();
        if n == 0 {
            spans.push(Span::styled(PROMPT, look.style()));
            if let Some(tag) = draft.tag() {
                let chip = tag.trim_end().to_string();
                let gap = tag[chip.len()..].to_string();
                spans.push(Span::styled(chip, Role::Chip.style()));
                spans.push(Span::raw(gap));
            }
        }
        if draft.text.is_empty() {
            spans.push(Span::styled(
                "Ask about the code, or type / for a command.",
                Role::Hushed.style(),
            ));
        } else {
            // The region between the mark and the cursor shows reversed.
            let region = draft.region().unwrap_or(0..0);
            let (from, to) = (
                region.start.clamp(range.start, range.end),
                region.end.clamp(range.start, range.end),
            );
            let text = |range: Range<usize>| chars[range].iter().collect::<String>();
            spans.push(Span::raw(text(range.start..from)));
            spans.push(Span::styled(text(from..to), Role::Chip.style()));
            spans.push(Span::raw(text(to..range.end)));
        }
        if n == last {
            spans.extend(completions(screen));
        }
        clip(&Line::from(spans), 0, usize::from(area.width))
    });
    let top = draft.window(width, usize::from(area.height));
    rows_into(buf, area, rows.skip(top));
    let spot = draft.spot(width);
    let x = u16::try_from(spot.column).unwrap_or(u16::MAX);
    let y = u16::try_from(spot.row - top).unwrap_or(u16::MAX);
    focused.then_some(Position::new(
        area.x + x.min(area.width.saturating_sub(1)),
        area.y + y.min(area.height.saturating_sub(1)),
    ))
}

/// The commands a `/` line could still become, after the text.
fn completions(screen: &Screen) -> Option<Span<'static>> {
    let typed = screen.draft.command()?;
    let lines = screen.completing();
    let matching: Vec<&str> = lines
        .iter()
        .filter(|line| line.starts_with(typed) && *line != typed)
        // Show only the last word of each completion, since the words before it are already typed.
        .map(|line| line.rsplit(' ').next().unwrap_or(line))
        .collect();
    (!matching.is_empty())
        .then(|| Span::styled(format!("   {}", matching.join(" · ")), Role::Quiet.style()))
}

/// A key strong and its word quiet.
fn pair(hint: &Hint) -> [Span<'static>; 2] {
    [
        Span::styled(hint.keys.clone(), Role::Strong.style()),
        Span::styled(format!(" {}", hint.word), Role::Quiet.style()),
    ]
}

/// The keys as pairs, each with what comes before it: a gap, or a quiet dot where a new group of
/// keys starts.
fn pairs(hints: &[&Hint]) -> Vec<Vec<Span<'static>>> {
    hints
        .iter()
        .enumerate()
        .map(|(n, hint)| {
            let lead = match n.checked_sub(1).map(|p| hints[p].context) {
                None => Span::raw(""),
                Some(context) if context == hint.context => Span::raw("  "),
                Some(_) => Span::styled(" · ", Role::Quiet.style()),
            };
            iter::once(lead).chain(pair(hint)).collect()
        })
        .collect()
}

/// The most keys of the focused place the hint line names.
const HINTS: usize = 4;

/// The focused pane's name as a chip and its keys on the left, the keys that work everywhere on
/// the right.
fn hint(buf: &mut Buffer, area: Rect, screen: &Screen) {
    let hints = keymap::hints(screen.keys, &screen.contexts(), screen.pending);
    let (everywhere, here): (Vec<_>, Vec<_>) = hints.iter().partition(|h| h.context.everywhere());
    let mut right: Vec<Span<'static>> = pairs(&everywhere).into_iter().flatten().collect();
    right.push(Span::raw(" "));
    let right = Line::from(right);
    let right_width = u16::try_from(right.width())
        .unwrap_or(area.width)
        .min(area.width);
    let name = match &screen.tuning {
        Some(tuning) => tuning.title.as_str(),
        None => screen.focus.name(&screen.panes),
    };
    let mut left = vec![
        Span::styled(format!(" {name} "), Role::Focus.style()),
        Span::raw(" "),
    ];
    if let Pending::Lead(lead) = screen.pending {
        let pressed = keymap::lead(screen.keys, lead);
        left.push(Span::styled(format!("{pressed}- "), Role::Strong.style()));
    }
    if let Some(search) = &screen.search {
        let hits = screen.hits();
        let at = hits.iter().position(|hit| Some(*hit) == search.at);
        let count = match (search.query.is_empty(), at) {
            (true, _) => String::new(),
            (false, Some(n)) => format!("{} of {}  ", n + 1, hits.len()),
            (false, None) => "no match  ".to_string(),
        };
        left.extend([
            Span::styled("search: ", Role::Quiet.style()),
            Span::styled(search.query.clone(), Role::Strong.style()),
            Span::styled("▏ ", Role::Accent.style()),
            Span::raw(count),
        ]);
    }
    let room = usize::from(area.width.saturating_sub(right_width + 2));
    let mut used = left.iter().map(Span::width).sum::<usize>();
    // Before a lead the line names the first keys of the place; the pane list has them all.
    let most = match screen.pending {
        Pending::Nothing => HINTS,
        Pending::Lead(_) => usize::MAX,
    };
    for pair in pairs(&here).into_iter().take(most) {
        let width: usize = pair.iter().map(Span::width).sum();
        if used + width > room {
            break;
        }
        used += width;
        left.extend(pair);
    }
    Line::from(left).render(area, buf);
    right.right_aligned().render(area, buf);
}
