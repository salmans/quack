//! The owner's arrangement of the screen and its text form, which the caller keeps in a file.
//!
//! The text is one wish per line, `#` starting a comment:
//!
//! ```text
//! side 40%
//! conversation hidden
//! pane "batch" hidden
//! pane "plan" column main rank 0 share 30%
//! ```
//!
//! `side` is the side column's width as a share of the screen's; `pane` names a pane by its id in
//! double quotes, with `\"` and `\\` inside, then any of `hidden`, `column main` or `column side`,
//! `rank` and the pane's place counted from 0 among the ranked panes of its column, and `share`
//! and its share of its column's height. Panes keep the order of their lines.

use std::fmt;
use std::str::FromStr;

use crate::board::PaneId;

/// The owner's wishes about the screen, apart from the panes the view has and the terminal's
/// size: for each pane, by its id, whether it is hidden, its column, its place in the column and
/// its share of the column's height; whether the conversation is hidden; and the side column's
/// width. Whatever the owner has not said is placed by the rules of `layout.rs`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    pub(crate) panes: Vec<Wishes>,
    pub(crate) conversation: Visibility,
    pub(crate) side: Said<Width>,
}

/// What the owner has said about one pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wishes {
    pub(crate) id: PaneId,
    pub(crate) visibility: Visibility,
    pub(crate) column: Said<Column>,
    /// The pane's place among the ranked panes of its column, which come before the others.
    pub(crate) rank: Said<u16>,
    pub(crate) share: Said<Share>,
}

/// A wish the owner may not have made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Said<T> {
    #[default]
    Nothing,
    Is(T),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Visibility {
    #[default]
    Shown,
    Hidden,
}

/// The two columns panes stack in: the main one on the left, the side one on the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Column {
    Main,
    Side,
}

/// A whole percentage from `LEAST` to `MOST`, which the owner changes `STEP` at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Percent<const LEAST: u8, const MOST: u8, const STEP: u8>(u8);

/// A pane's share of its column's height.
pub(crate) type Share = Percent<10, 90, 10>;

/// The side column's share of the screen's width.
pub(crate) type Width = Percent<20, 70, 5>;

/// Which way the owner changes a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    More,
    Less,
}

/// The place the screen is zoomed on: one pane, or the conversation, shown alone above the input
/// line until the zoom ends. A zoom is not part of the arrangement and is never saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Zoom {
    /// No zoom of the owner's: a zooming pane is zoomed on while it has focus.
    Off,
    /// The owner ended the zoom on this zooming pane, which lasts until focus leaves it.
    Declined(PaneId),
    Pane(PaneId),
    Conversation,
}

/// Why an arrangement's text could not be read: the line, counted from 1, and what is wrong there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damage {
    line: usize,
    what: String,
}

impl<const LEAST: u8, const MOST: u8, const STEP: u8> Percent<LEAST, MOST, STEP> {
    pub(crate) fn new(percent: u8) -> Option<Self> {
        (LEAST..=MOST).contains(&percent).then_some(Self(percent))
    }

    /// The step nearest to `part` of `whole`.
    pub(crate) fn near(part: u16, whole: u16) -> Self {
        let percent = u32::from(part) * 100 / u32::from(whole.max(1));
        let step = u32::from(STEP);
        let rounded = (percent + step / 2) / step * step;
        let clamped = rounded.clamp(u32::from(LEAST), u32::from(MOST));
        Self(u8::try_from(clamped).unwrap_or(MOST))
    }

    /// One step more or less, within bounds.
    pub(crate) fn step(self, change: Change) -> Self {
        let next = match change {
            Change::More => self.0.saturating_add(STEP),
            Change::Less => self.0.saturating_sub(STEP),
        };
        Self(next.clamp(LEAST, MOST))
    }

    /// This share of `whole`.
    pub(crate) fn of(self, whole: u16) -> u16 {
        let part = u32::from(whole) * u32::from(self.0) / 100;
        u16::try_from(part).unwrap_or(whole)
    }
}

impl<T> Said<T> {
    pub(crate) fn or(self, default: T) -> T {
        match self {
            Said::Nothing => default,
            Said::Is(value) => value,
        }
    }
}

impl Wishes {
    fn new(id: PaneId) -> Self {
        Self {
            id,
            visibility: Visibility::Shown,
            column: Said::Nothing,
            rank: Said::Nothing,
            share: Said::Nothing,
        }
    }

    /// Whether the owner has said nothing about the pane.
    fn empty(&self) -> bool {
        *self == Self::new(self.id.clone())
    }
}

impl Arrangement {
    /// What the owner has said about the pane, if anything.
    pub(crate) fn pane(&self, id: &PaneId) -> Option<&Wishes> {
        self.panes.iter().find(|w| w.id == *id)
    }

    pub(crate) fn visibility(&self, id: &PaneId) -> Visibility {
        self.pane(id).map_or(Visibility::Shown, |w| w.visibility)
    }

    /// Changes what is said about a pane, keeping no line for a pane about which nothing is said.
    pub(crate) fn wish(&mut self, id: &PaneId, change: impl FnOnce(&mut Wishes)) {
        let at = match self.panes.iter().position(|w| w.id == *id) {
            Some(at) => at,
            None => {
                self.panes.push(Wishes::new(id.clone()));
                self.panes.len() - 1
            }
        };
        change(&mut self.panes[at]);
        if self.panes[at].empty() {
            self.panes.remove(at);
        }
    }

    /// Gives each pane of `order` its column and its rank there, in that order.
    pub(crate) fn rank(&mut self, column: Column, order: &[PaneId]) {
        for (rank, id) in order.iter().enumerate() {
            let rank = u16::try_from(rank).unwrap_or(u16::MAX);
            self.wish(id, |w| {
                w.column = Said::Is(column);
                w.rank = Said::Is(rank);
            });
        }
    }
}

impl fmt::Display for Arrangement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "# How quack arranges its screen, by pane id. quack rewrites this file whenever you \
             rearrange the screen."
        )?;
        if let Said::Is(width) = self.side {
            writeln!(f, "side {}%", width.0)?;
        }
        if self.conversation == Visibility::Hidden {
            writeln!(f, "conversation hidden")?;
        }
        for wishes in &self.panes {
            let id = wishes.id.0.replace('\\', "\\\\").replace('"', "\\\"");
            write!(f, "pane \"{id}\"")?;
            if wishes.visibility == Visibility::Hidden {
                write!(f, " hidden")?;
            }
            match wishes.column {
                Said::Is(Column::Main) => write!(f, " column main")?,
                Said::Is(Column::Side) => write!(f, " column side")?,
                Said::Nothing => {}
            }
            if let Said::Is(rank) = wishes.rank {
                write!(f, " rank {rank}")?;
            }
            if let Said::Is(share) = wishes.share {
                write!(f, " share {}%", share.0)?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

impl FromStr for Arrangement {
    type Err = Damage;

    fn from_str(text: &str) -> Result<Self, Damage> {
        let mut arrangement = Arrangement::default();
        for (index, line) in text.lines().enumerate() {
            let damage = |what: String| Damage {
                line: index + 1,
                what,
            };
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            match word {
                "side" => {
                    arrangement.side = Said::Is(percent(rest.trim()).map_err(damage)?);
                }
                "conversation" if rest.trim() == "hidden" => {
                    arrangement.conversation = Visibility::Hidden;
                }
                "pane" => {
                    let wishes = pane(rest.trim()).map_err(damage)?;
                    if arrangement.pane(&wishes.id).is_some() {
                        return Err(damage(format!(
                            "The pane \"{}\" is named a second time.",
                            wishes.id.0
                        )));
                    }
                    arrangement.panes.push(wishes);
                }
                _ => {
                    return Err(damage(format!(
                        "\"{line}\" is not a wish; a line starts with side, conversation or pane."
                    )));
                }
            }
        }
        Ok(arrangement)
    }
}

/// A pane's line after `pane`: its quoted id, then its wishes.
fn pane(text: &str) -> Result<Wishes, String> {
    let Some(quoted) = text.strip_prefix('"') else {
        return Err("A pane's id must be in double quotes.".into());
    };
    let mut id = String::new();
    let mut chars = quoted.chars();
    loop {
        match chars.next() {
            None => return Err("The pane's id has no closing quote.".into()),
            Some('"') => break,
            Some('\\') => match chars.next() {
                Some(c @ ('"' | '\\')) => id.push(c),
                _ => return Err("Only \\\" and \\\\ may follow a backslash in an id.".into()),
            },
            Some(c) => id.push(c),
        }
    }
    let mut wishes = Wishes::new(PaneId(id));
    let mut words = chars.as_str().split_whitespace();
    while let Some(word) = words.next() {
        let mut value = || words.next().unwrap_or_default();
        match word {
            "hidden" => wishes.visibility = Visibility::Hidden,
            "column" => match value() {
                "main" => wishes.column = Said::Is(Column::Main),
                "side" => wishes.column = Said::Is(Column::Side),
                other => return Err(format!("\"{other}\" is not a column; it is main or side.")),
            },
            "rank" => {
                let rank = value();
                let rank = rank
                    .parse()
                    .map_err(|_| format!("\"{rank}\" is not a rank; a rank is a whole number."))?;
                wishes.rank = Said::Is(rank);
            }
            "share" => wishes.share = Said::Is(percent(value())?),
            word => {
                return Err(format!(
                    "\"{word}\" is not a wish for a pane; they are hidden, column, rank and share."
                ));
            }
        }
    }
    Ok(wishes)
}

/// A percentage written as a whole number and `%`, within the bounds of its kind.
fn percent<const LEAST: u8, const MOST: u8, const STEP: u8>(
    text: &str,
) -> Result<Percent<LEAST, MOST, STEP>, String> {
    text.strip_suffix('%')
        .and_then(|digits| digits.parse().ok())
        .and_then(Percent::new)
        .ok_or_else(|| format!("\"{text}\" is not a percentage from {LEAST}% to {MOST}%."))
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.what)
    }
}
