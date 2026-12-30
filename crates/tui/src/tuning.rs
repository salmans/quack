//! The box of the settings, or of the permissions: a row for each of the caller's settings over the screen, with what the
//! selected one does under them, or the palette a colour is picked from. The caller owns the
//! settings; the box says which way the owner turns one, and the caller shows the outcome.

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Widget};

use crate::input::Intent;
use crate::keymap::{self, Context, Op};
use crate::screen::Screen;
use crate::style::{self, Role, Tint};
use crate::wrap::{shorten, wrap};

/// The widest the box is.
const WIDTH: u16 = 78;
/// The rows under the settings: what the selected one does, or the palette, and a last row for
/// what came of the last change.
const FOOT: u16 = 5;
/// How many swatches a row of the palette has, and the columns of each.
const ACROSS: usize = 12;
const SWATCH: u16 = 4;
const NAMES: usize = 9;

/// A setting as the box shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dial {
    pub name: String,
    /// The value as the owner would write it, or none when nothing gives one.
    pub value: Option<String>,
    /// What holds while there is no value.
    pub otherwise: String,
    /// Where the value comes from.
    pub source: String,
    pub about: String,
    pub takes: Takes,
}

/// The values a setting takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Takes {
    /// One of these words.
    Word(Vec<String>),
    /// Any text; these are the values offered.
    Text(Vec<String>),
    /// A colour: the one in force, and those offered.
    Colour { now: Tint, palette: Vec<Swatch> },
}

/// A colour offered, as the owner would write it and as the terminal shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub text: String,
    pub tint: Tint,
}

/// What the owner does to a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Show this value for now, without keeping it.
    Try(String),
    /// Stop showing a value that was only tried.
    Leave,
    Keep(String),
    /// Keep no value, so that the setting's default holds.
    Default,
}

/// The box while it is open.
pub(crate) struct Tuning {
    /// What the hint line and the box call it.
    pub(crate) title: String,
    dials: Vec<Dial>,
    row: usize,
    hand: Hand,
    /// What came of the last change.
    said: Option<String>,
}

/// What the owner is doing to the selected setting.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hand {
    Selecting,
    Typing(String),
    /// Picking the swatch counted here, unless a colour is typed.
    Picking(usize, String),
}

impl Tuning {
    fn dial(&self) -> Option<&Dial> {
        self.dials.get(self.row)
    }

    fn palette(&self) -> &[Swatch] {
        match self.dial().map(|dial| &dial.takes) {
            Some(Takes::Colour { palette, .. }) => palette,
            Some(Takes::Word(_) | Takes::Text(_)) | None => &[],
        }
    }

    /// The text being typed, if the selected setting is taking any.
    fn field(&mut self) -> Option<&mut String> {
        match &mut self.hand {
            Hand::Selecting => None,
            Hand::Typing(text) | Hand::Picking(_, text) => Some(text),
        }
    }

    fn turn(&self, turn: Turn) -> Option<Intent> {
        Some(Intent::Tune(self.dial()?.name.clone(), turn))
    }

    /// The value `step` places from the one in force among those offered, around the ends.
    fn cycle(&self, step: isize) -> Option<Intent> {
        let dial = self.dial()?;
        let (Takes::Word(offered) | Takes::Text(offered)) = &dial.takes else {
            return None;
        };
        let at = offered.iter().position(|o| Some(o) == dial.value.as_ref());
        let next = match (at, step < 0) {
            (Some(at), _) => {
                (at.checked_add_signed(step)).unwrap_or(offered.len().saturating_sub(1))
                    % offered.len().max(1)
            }
            (None, false) => 0,
            (None, true) => offered.len().saturating_sub(1),
        };
        self.turn(Turn::Keep(offered.get(next)?.clone()))
    }

    /// Takes up the selected setting: goes to the next of its words, or opens its text or palette.
    fn open(&mut self) -> Option<Intent> {
        let dial = self.dial()?;
        let value = dial.value.clone().unwrap_or_default();
        match &dial.takes {
            Takes::Word(_) => return self.cycle(1),
            Takes::Text(_) => self.hand = Hand::Typing(value),
            Takes::Colour { palette, .. } => {
                let at = palette.iter().position(|swatch| swatch.text == value);
                self.hand = Hand::Picking(at.unwrap_or(0), String::new());
            }
        }
        self.said = None;
        None
    }

    /// Goes to the swatch at `at`, which is tried at once.
    fn pick(&mut self, at: usize) -> Option<Intent> {
        let text = self.palette().get(at)?.text.clone();
        self.hand = Hand::Picking(at, String::new());
        self.turn(Turn::Try(text))
    }

    fn select(&mut self, row: usize) {
        if row < self.dials.len() {
            self.row = row;
            self.said = None;
        }
    }

    fn apply(&mut self, op: Op) -> Option<Intent> {
        match (self.hand.clone(), op) {
            (Hand::Selecting, Op::Down) => self.select(self.row + 1),
            (Hand::Selecting, Op::Up) => self.select(self.row.saturating_sub(1)),
            (Hand::Selecting, Op::Choose) => return self.open(),
            (Hand::Selecting, Op::Left | Op::Right) => {
                let step = if op == Op::Left { -1 } else { 1 };
                return match self.palette().is_empty() {
                    true => self.cycle(step),
                    false => self.open(),
                };
            }
            (Hand::Selecting, Op::EraseNext) => return self.turn(Turn::Default),
            (Hand::Typing(text), Op::Choose) => return self.turn(Turn::Keep(text)),
            (Hand::Picking(at, text), Op::Choose) => {
                let picked = match text.is_empty() {
                    true => self.palette().get(at)?.text.clone(),
                    false => text,
                };
                return self.turn(Turn::Keep(picked));
            }
            (Hand::Picking(at, _), Op::Left) => return self.pick(at.checked_sub(1)?),
            (Hand::Picking(at, _), Op::Right) => return self.pick(at + 1),
            (Hand::Picking(at, _), Op::Up) => return self.pick(at.checked_sub(ACROSS)?),
            (Hand::Picking(at, _), Op::Down) => return self.pick(at + ACROSS),
            (Hand::Typing(_) | Hand::Picking(..), Op::Erase) => {
                self.field()?.pop();
            }
            (Hand::Typing(_) | Hand::Picking(..), Op::Yank) => return Some(Intent::Yank),
            _ => {}
        }
        None
    }
}

/// Where the parts of the box are on the screen.
struct Frame {
    outer: Rect,
    /// The rows of the settings, and the setting on the first of them.
    rows: Rect,
    top: usize,
    foot: Rect,
}

impl Frame {
    /// The box over the screen, under its top line and above its last two.
    fn of(screen: Rect, tuning: &Tuning) -> Self {
        let room = Rect {
            y: screen.y + 1,
            height: screen.height.saturating_sub(3),
            ..screen
        };
        let settings = u16::try_from(tuning.dials.len()).unwrap_or(u16::MAX);
        let width = room.width.min(WIDTH);
        let height = settings.saturating_add(FOOT + 3).min(room.height);
        let outer = Rect {
            x: room.x + (room.width - width) / 2,
            y: room.y + (room.height - height) / 2,
            width,
            height,
        };
        let inner = Rect {
            x: outer.x + 2,
            y: outer.y + 1,
            width: width.saturating_sub(4),
            height: height.saturating_sub(2),
        };
        let shown = inner.height.saturating_sub(FOOT + 1);
        Self {
            outer,
            rows: Rect {
                height: shown,
                ..inner
            },
            top: (tuning.row + 1).saturating_sub(usize::from(shown)),
            foot: Rect {
                y: inner.y + shown + 1,
                height: FOOT.min(inner.height),
                ..inner
            },
        }
    }

    /// Where a swatch of the palette is drawn.
    fn swatch(&self, at: usize) -> Option<Rect> {
        let x = u16::try_from(at % ACROSS).ok()? * SWATCH;
        let y = u16::try_from(at / ACROSS).ok()?;
        (y + 2 < FOOT).then(|| Rect::new(self.foot.x + x, self.foot.y + y, SWATCH, 1))
    }

    /// Where the colour in force of the setting in this row is drawn.
    fn sample(&self, row: usize) -> Option<Rect> {
        let y = u16::try_from(row.checked_sub(self.top)?).ok()?;
        let x = self.rows.x + u16::try_from(NAMES + 4).ok()?;
        (y < self.rows.height).then(|| Rect::new(x, self.rows.y + y, 2, 1))
    }
}

impl Screen {
    /// Opens the box of this title on these settings, or shows them in it as they are now, with
    /// what came of the last change.
    pub fn tune(&mut self, title: &str, dials: Vec<Dial>, said: Option<String>) {
        self.stay();
        let open = self.tuning.as_ref().filter(|tuning| tuning.title == title);
        let row = open.map_or(0, |tuning| tuning.row);
        self.tuning = Some(Tuning {
            title: title.to_owned(),
            row: row.min(dials.len().saturating_sub(1)),
            dials,
            hand: Hand::Selecting,
            said,
        });
    }

    /// Says in the settings box why a value was not taken; what was typed stays to be mended.
    pub fn untuned(&mut self, why: &str) {
        match &mut self.tuning {
            Some(tuning) => tuning.said = Some(why.to_owned()),
            None => self.error(why),
        }
    }

    /// Applies a key's op to the settings box.
    pub(crate) fn turn(&mut self, op: Op) -> Option<Intent> {
        let tuning = self.tuning.as_mut()?;
        if op != Op::Cancel {
            return tuning.apply(op);
        }
        tuning.said = None;
        match std::mem::replace(&mut tuning.hand, Hand::Selecting) {
            Hand::Selecting => {
                self.tuning = None;
                None
            }
            Hand::Typing(_) => None,
            Hand::Picking(..) => tuning.turn(Turn::Leave),
        }
    }

    /// Adds text to the value being typed in the settings box.
    pub(crate) fn dictate(&mut self, text: &str) {
        if let Some(field) = self.tuning.as_mut().and_then(Tuning::field) {
            field.extend(text.chars().filter(|c| !c.is_control()));
        }
    }

    /// A click in the settings box: on a setting it selects it, or takes up the one selected; on
    /// a swatch it tries it, or keeps the one tried.
    pub(crate) fn tap(&mut self, at: Position) -> Option<Intent> {
        let area = self.area;
        let tuning = self.tuning.as_mut()?;
        let frame = Frame::of(area, tuning);
        if let Hand::Picking(on, _) = tuning.hand {
            let hit = (0..tuning.palette().len())
                .find(|n| frame.swatch(*n).is_some_and(|swatch| swatch.contains(at)))?;
            return match hit == on {
                true => tuning.apply(Op::Choose),
                false => tuning.pick(hit),
            };
        }
        if !frame.rows.contains(at) {
            return None;
        }
        let row = frame.top + usize::from(at.y - frame.rows.y);
        if row == tuning.row {
            return tuning.apply(Op::Choose);
        }
        tuning.hand = Hand::Selecting;
        tuning.select(row);
        None
    }
}

/// Draws the box, but for its colours. Returns where the terminal's cursor goes while a value is
/// typed.
pub(crate) fn draw(buf: &mut Buffer, screen: &Screen) -> Option<Position> {
    let tuning = screen.tuning.as_ref()?;
    let frame = Frame::of(screen.area, tuning);
    let quiet = Role::Quiet.style();
    Clear.render(frame.outer, buf);
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Role::Accent.style())
        .title(Span::styled(
            format!("─ {} ", tuning.title),
            Role::Accent.style(),
        ))
        .render(frame.outer, buf);
    let width = usize::from(frame.rows.width);
    let dials = tuning.dials.iter().enumerate().skip(frame.top);
    for ((n, dial), y) in dials.zip(frame.rows.top()..frame.rows.bottom()) {
        let rect = Rect {
            y,
            height: 1,
            ..frame.rows
        };
        row(dial, n == tuning.row, width).render(rect, buf);
    }
    let rule = Rect {
        y: frame.foot.y - 1,
        height: 1,
        ..frame.foot
    };
    Span::styled(style::RULE.repeat(width), quiet).render(rule, buf);
    let line = |y: u16| Rect {
        y: frame.foot.y + y,
        height: 1,
        ..frame.foot
    };
    if let Some(said) = &tuning.said {
        Span::styled(shorten(said, width), Role::Strong.style()).render(line(FOOT - 1), buf);
    }
    let dial = tuning.dial()?;
    let typed = match &tuning.hand {
        Hand::Selecting => {
            let about = wrap(&dial.about, width);
            for (text, y) in about.iter().zip(0..FOOT - 1) {
                Span::styled(text.as_str(), quiet).render(line(y), buf);
            }
            return None;
        }
        Hand::Typing(text) => {
            let Takes::Text(offered) = &dial.takes else {
                return None;
            };
            let such = format!("Type a value, such as {}.", offered.join("; "));
            for (text, y) in wrap(&such, width).iter().zip(0..FOOT - 2) {
                Span::styled(text.as_str(), quiet).render(line(y), buf);
            }
            text
        }
        Hand::Picking(at, text) => {
            for n in 0..tuning.palette().len() {
                if let (Some(rect), true) = (frame.swatch(n), n == *at) {
                    Span::styled("[  ]", Role::Strong.style()).render(rect, buf);
                }
            }
            if text.is_empty() {
                let picked = tuning.palette().get(*at).map_or("", |s| s.text.as_str());
                let keeps = keymap::bound(screen.keys, Context::Tuning, Op::Choose);
                let told = format!("{picked}   {keeps} keeps it; or type a colour");
                Span::styled(told, quiet).render(line(FOOT - 2), buf);
                return None;
            }
            text
        }
    };
    let field = line(FOOT - 2);
    // The end of a long value is the part being typed.
    let room = width.saturating_sub(3);
    let skip = typed.chars().count().saturating_sub(room);
    let tail: String = typed.chars().skip(skip).collect();
    let written = Line::from(vec![
        Span::styled("› ", Role::Accent.style()),
        Span::styled(tail, Role::Strong.style()),
    ]);
    let x = u16::try_from(written.width()).unwrap_or(field.width);
    written.render(field, buf);
    Some(Position::new(field.x + x.min(field.width), field.y))
}

/// A setting's row: its name, its value between arrows while it is selected, and at the right
/// where the value comes from.
fn row(dial: &Dial, selected: bool, width: usize) -> Line<'static> {
    let value = dial.value.as_ref().unwrap_or(&dial.otherwise);
    let source = dial.source.as_str();
    let (mark, open, close) = match selected {
        true => (style::SELECTED, "‹ ", " ›"),
        false => (" ", "  ", "  "),
    };
    let sample = match dial.takes {
        // A colour of the theme's own has no sample to show.
        Takes::Colour {
            now: Tint::Theme, ..
        }
        | Takes::Word(_)
        | Takes::Text(_) => "",
        Takes::Colour { .. } => "   ",
    };
    let taken = NAMES + 6 + sample.len() + source.chars().count() + 2;
    let value = shorten(value, width.saturating_sub(taken));
    let role = if selected { Role::Strong } else { Role::Text };
    let left = Line::from(vec![
        Span::styled(format!("{mark} "), Role::Accent.style()),
        Span::styled(format!("{:<NAMES$}", dial.name), role.style()),
        Span::styled(open, Role::Accent.style()),
        Span::raw(sample),
        Span::styled(value, role.style()),
        Span::styled(close, Role::Accent.style()),
    ]);
    let gap = width.saturating_sub(left.width() + source.chars().count());
    let mut spans = left.spans;
    spans.push(Span::raw(" ".repeat(gap)));
    spans.push(Span::styled(source.to_owned(), Role::Quiet.style()));
    Line::from(spans)
}

/// Paints the box's colours as they are, after the accent has been changed for the owner's.
pub(crate) fn paint(buf: &mut Buffer, screen: &Screen) {
    let Some(tuning) = &screen.tuning else {
        return;
    };
    let frame = Frame::of(screen.area, tuning);
    let mut fill = |rect: Rect, tint: Tint| {
        let colour = match tint {
            Tint::Theme => return,
            Tint::Rgb(r, g, b) => Color::Rgb(r, g, b),
            Tint::Indexed(n) => Color::Indexed(n),
        };
        buf.set_style(rect, Style::new().bg(colour));
    };
    for (n, dial) in tuning.dials.iter().enumerate() {
        if let (Takes::Colour { now, .. }, Some(rect)) = (&dial.takes, frame.sample(n)) {
            fill(rect, *now);
        }
    }
    if let Hand::Picking(..) = tuning.hand {
        for (n, swatch) in tuning.palette().iter().enumerate() {
            if let Some(rect) = frame.swatch(n) {
                let inside = Rect::new(rect.x + 1, rect.y, SWATCH - 2, 1);
                fill(inside, swatch.tint);
            }
        }
    }
}
