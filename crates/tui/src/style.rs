//! The look of the screen. Every style the screen draws is a [`Role`] defined here, and every glyph
//! is one of the constants below or a cue's mark in `cue.rs`; nothing else names a colour or an
//! attribute.
//!
//! Colour. Everything but the code pane's syntax and [`SKY`] uses the terminal's own palette, its
//! default foreground and background and the ANSI colours, so it follows the owner's theme. A role
//! is at most one colour, plus attributes that carry its meaning when the colour is not seen:
//!
//! | role        | colour  | attributes     | used for                                                       |
//! |-------------|---------|----------------|----------------------------------------------------------------|
//! | `Text`      | default | none           | the agent's words, item labels, values, prose, names in the strip and the pane list |
//! | `Strong`    | default | bold           | the status's first part, pane titles, keys, headers, the owner's remarks |
//! | `Quiet`     | default | dim            | what is secondary: tool lines, details, labels, rules, hint words, notes, a waiting remark's bar, the strip of hidden panes, a capped detail's note |
//! | `Hushed`    | default | dim, italic    | what is pending or a placeholder: queued remarks, the empty input, folded counts |
//! | `Accent`    | sky     | bold           | the prompt, the bar down the owner's remark, the spinner, the selected item's marker, signs of more, the span's bar, a hidden pane's mark of change, the pane list's box and name |
//! | `Literal`   | sky     | none           | inline code in the agent's text                                |
//! | `Key`       | default | bold, underlined | the few words of a message the owner must not miss            |
//! | `Good`      | green   | bold           | the settled marker, the marks of what is good or holds         |
//! | `Warning`   | yellow  | bold           | the pending marker, the notice marker, the marks of a concern and a question |
//! | `Bad`       | red     | none           | an error, its marker and its text                              |
//! | `Chip`      | default | reversed       | the selected item of a focused pane, a verb, the attached lines, the pane list's selected row, the name pointed at, a match of a search |
//! | `Focus`     | sky     | reversed, bold | the focused pane's title bar, its name on the hint line, the chosen verb, the current match of a search |
//!
//! Legibility. Sky, a fixed deep sky blue, reads on dark and on light backgrounds alike, and red
//! does in the common themes, so they alone colour running text. Green and yellow fade on light backgrounds, so they colour only a
//! single marker glyph, which also differs from the others by its shape. Blue (dark on black), cyan
//! (pale on white), black, white and the greys are never used, and no role sets the default
//! colours explicitly, so text is never drawn in the background's colour. Reversed roles swap the
//! terminal's own pair, which always contrast; `Focus` puts the theme's background on sky. No
//! role sets any other background.
//! With `NO_COLOR` every colour is dropped after drawing and the attributes stay, so focus,
//! selection and chips still read as reversed strips and every marker keeps its shape.
//!
//! Type scale, from loud to soft: reversed (`Focus`, `Chip`), bold (`Strong`, `Accent`), regular
//! (`Text`), dim (`Quiet`), dim italic (`Hushed`).
//!
//! The conversation is a run of turns, each the owner's remark (or command) and everything that
//! followed it until the next. A turn is set apart from what is above it by a rule in `Quiet`
//! across the pane; the remark is a block with a bar in `Accent` down the left edge of every one
//! of its rows, wrapped rows and the attached lines included, and its text in `Strong`, so it
//! reads by its shape and weight without colour. Blank rows after the rule and after the remark
//! are spent where `layout.rs` gives the room. What came before the first remark (the opening
//! notice) sits above the first rule; notices and errors that arrive after a turn's reply belong
//! to that turn and stay above the next rule. A remark waiting for its turn is the same block with
//! its bar in `Quiet` and its text in `Hushed`.
//!
//! Glyphs, each one column wide and in every common terminal font: `›` the prompt, `▌` the bar
//! down the owner's remark and beside the span's line numbers, `…` the end of clipped text,
//! `·` a tool line, `🦆` a notice (`>(')` where the terminal shows no emoji), `✗` an error, `▸` the selected item and the code cursor, `•` `?`
//! `✓` `–` the tones plain, pending, settled and muted, `↑` `↓` more above and below, `─` `│` the
//! rules, `┃` `┇` `-` `▔` `▁` a line the change added, modified or removed, and where it removed
//! lines that are not shown, `╭╮╰╯` box corners, `━` a settled share of a header's meter, `+` and `*` a hidden
//! pane's new items and changed text, the braille spinner, and `▸` `▾` a fold, closed and open. The
//! opening mark is plain ASCII.
//!
//! The code pane. Syntax colours and the backgrounds of the span, the marked lines and the changed
//! lines are the one place that needs 256 colours, so they come in two sets, [`Theme::Dark`] and
//! [`Theme::Light`], chosen by the caller with [`Look`]. The caller may give the span a [`Tint`]
//! of the owner's own in place of the theme's.

use std::env;

use host::{Score, Tone};

use crate::motion::Motion;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;

/// The accent colour: deep sky blue, #00afff, the one fixed colour outside the code pane.
pub(crate) const SKY: Color = Color::Indexed(39);

/// What a piece of the screen is, which decides how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Text,
    Strong,
    Quiet,
    Hushed,
    Accent,
    Literal,
    Key,
    Good,
    Warning,
    Bad,
    Chip,
    Focus,
}

impl Role {
    #[cfg(test)]
    pub(crate) const ALL: [Role; 12] = [
        Role::Text,
        Role::Strong,
        Role::Quiet,
        Role::Hushed,
        Role::Accent,
        Role::Literal,
        Role::Key,
        Role::Good,
        Role::Warning,
        Role::Bad,
        Role::Chip,
        Role::Focus,
    ];

    pub(crate) fn style(self) -> Style {
        let bold = Modifier::BOLD;
        match self {
            Role::Text => Style::new(),
            Role::Strong => Style::new().add_modifier(bold),
            Role::Quiet => Style::new().add_modifier(Modifier::DIM),
            Role::Hushed => Style::new().add_modifier(Modifier::DIM | Modifier::ITALIC),
            Role::Accent => Style::new().fg(SKY).add_modifier(bold),
            Role::Literal => Style::new().fg(SKY),
            Role::Key => Style::new().add_modifier(bold | Modifier::UNDERLINED),
            Role::Good => Style::new().fg(Color::Green).add_modifier(bold),
            Role::Warning => Style::new().fg(Color::Yellow).add_modifier(bold),
            Role::Bad => Style::new().fg(Color::Red),
            Role::Chip => Style::new().add_modifier(Modifier::REVERSED),
            Role::Focus => Style::new().fg(SKY).add_modifier(Modifier::REVERSED | bold),
        }
    }
}

/// How the screen is coloured: the code pane's theme, the shade of the span it shows, and whether
/// colour is used at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub theme: Theme,
    pub colour: Colour,
    pub depth: Depth,
    pub tint: Tint,
    pub duck: Duck,
    /// The colour of the accent, in place of the sky blue.
    pub accent: Tint,
    pub motion: Motion,
}

/// How quack's own lines open: with the duck, or with one drawn in ASCII where the terminal
/// shows no emoji.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Duck {
    #[default]
    Emoji,
    Ascii,
}

impl Duck {
    /// ASCII on the Linux console, on a dumb terminal and where the locale is not UTF-8.
    pub fn detect() -> Self {
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .into_iter()
            .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()));
        let utf8 = locale.is_some_and(|locale| {
            let locale = locale.to_lowercase();
            locale.contains("utf-8") || locale.contains("utf8")
        });
        match env::var("TERM").as_deref() {
            Ok("linux" | "dumb") => Self::Ascii,
            _ if utf8 => Self::Emoji,
            _ => Self::Ascii,
        }
    }

    /// The mark a notice opens with.
    pub(crate) fn mark(self) -> &'static str {
        match self {
            Self::Emoji => "🦆",
            Self::Ascii => ">(')",
        }
    }

    /// One wave of the sound it makes, one column wide.
    pub(crate) fn wave(self) -> &'static str {
        match self {
            Self::Emoji => "⁽",
            Self::Ascii => "(",
        }
    }
}

/// How many waves a quack of this score has, from one to five.
pub(crate) fn waves(score: Score) -> usize {
    score as usize + 1
}

/// The look of a quack of this score, from dim to red.
pub(crate) fn volume(score: Score) -> Role {
    match score {
        Score::Optional => Role::Quiet,
        Score::Minor => Role::Text,
        Score::ShouldFix => Role::Literal,
        Score::Important => Role::Warning,
        Score::MustFix => Role::Bad,
    }
}

/// A score as an item shows it: a quack with a wave for each step of the scale, in front of the
/// duck, which faces left.
pub(crate) fn quack(duck: Duck, score: Score) -> Span<'static> {
    let sound = duck.wave().repeat(waves(score));
    Span::styled(format!("{sound}{}", duck.mark()), volume(score).style())
}

/// How many colours the terminal shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    /// Any colour given as red, green and blue.
    True,
    /// The 256 indexed colours.
    #[default]
    Indexed,
}

/// A colour the owner may choose in place of one of the theme's: the background of the lines
/// inside the code pane's span, and the accent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
    Theme,
    /// A colour given as red, green and blue, for a terminal that shows any.
    Rgb(u8, u8, u8),
    /// One of the 256 indexed colours.
    Indexed(u8),
}

/// The code pane's colours, made for a dark or a light terminal background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// Whether the screen is drawn in colour or, as `NO_COLOR` asks, in attributes only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colour {
    #[default]
    Ansi,
    Off,
}

impl Theme {
    /// The theme spelled `dark` or `light`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        }
    }

    /// The theme of the terminal's background as `COLORFGBG` reports it where the terminal sets
    /// it (rxvt, Konsole, iTerm2), and dark otherwise.
    pub fn guess() -> Self {
        env::var("COLORFGBG").map_or(Theme::Dark, |pair| background(&pair))
    }
}

impl Depth {
    /// Every colour where `COLORTERM` says `truecolor` or `24bit`, else the 256.
    pub fn detect() -> Self {
        match env::var("COLORTERM").as_deref() {
            Ok("truecolor" | "24bit") => Self::True,
            _ => Self::Indexed,
        }
    }
}

impl Colour {
    /// Off when `NO_COLOR` is set and not empty, as <https://no-color.org> asks.
    pub fn detect() -> Self {
        match env::var_os("NO_COLOR") {
            Some(set) if !set.is_empty() => Colour::Off,
            _ => Colour::Ansi,
        }
    }
}

/// The theme for a `COLORFGBG` value, `fg;bg` or `fg;default;bg`: the ANSI backgrounds 7 and 9 to
/// 15 are light.
fn background(pair: &str) -> Theme {
    match pair.rsplit(';').next().and_then(|bg| bg.parse::<u8>().ok()) {
        Some(7 | 9..=15) => Theme::Light,
        _ => Theme::Dark,
    }
}

/// Drops every colour from the drawn screen, keeping the attributes.
pub(crate) fn strip(buf: &mut Buffer) {
    for cell in &mut buf.content {
        cell.set_fg(Color::Reset).set_bg(Color::Reset);
    }
}

/// Draws the accent in the colour the owner chose, wherever the drawn screen has it.
pub(crate) fn accent(buf: &mut Buffer, accent: Tint) {
    let colour = match accent {
        Tint::Theme => return,
        Tint::Rgb(r, g, b) => Color::Rgb(r, g, b),
        Tint::Indexed(n) => Color::Indexed(n),
    };
    for cell in &mut buf.content {
        if cell.fg == SKY {
            cell.set_fg(colour);
        }
        if cell.bg == SKY {
            cell.set_bg(colour);
        }
    }
}

/// A tone's marker, for text outside the screen.
pub fn mark(tone: Tone) -> &'static str {
    self::tone(tone).0
}

/// A tone's marker and its role; the markers differ by shape, so the colour is only a help.
pub(crate) fn tone(tone: Tone) -> (&'static str, Role) {
    match tone {
        Tone::Plain => ("•", Role::Quiet),
        Tone::Pending => ("?", Role::Warning),
        Tone::Settled => ("✓", Role::Good),
        Tone::Muted => ("–", Role::Quiet),
    }
}

/// The bar down the left edge of every row of the owner's remark.
pub(crate) const REMARK: &str = "▌";
/// The end of text clipped short.
pub(crate) const MORE: &str = "…";
pub(crate) const TOOL: &str = "·";
pub(crate) const ERROR: &str = "✗";
pub(crate) const SELECTED: &str = "▸";
/// Between two titles of a trail: the first led to the second.
pub(crate) const LEADS: &str = "›";
pub(crate) const ABOVE: &str = "↑";
pub(crate) const BELOW: &str = "↓";
pub(crate) const RULE: &str = "─";
pub(crate) const DIVIDER: &str = "│";
/// What a pane's frame is drawn with.
pub(crate) const FRAME: [&str; 6] = [RULE, DIVIDER, "╭", "╮", "╰", "╯"];
/// The bar beside the line numbers of the view's span.
pub(crate) const BAR: &str = "▌";
/// Beside the number of a line the change added, and of one it modified.
pub(crate) const ADDED: &str = "┃";
pub(crate) const MODIFIED: &str = "┇";
/// Beside a line the change removed.
pub(crate) const REMOVED: &str = "-";
/// Beside a line that lines not shown were removed before, and after.
pub(crate) const GONE_ABOVE: &str = "▔";
pub(crate) const GONE_BELOW: &str = "▁";
/// Before the line number of a marked line.
pub(crate) const MARKING: &str = "│";
/// Heads a fold that is closed, and one that is open.
pub(crate) const CLOSED: &str = "▸";
pub(crate) const OPEN: &str = "▾";
/// A settled share of a header's meter; the rest is drawn with [`RULE`].
pub(crate) const SETTLED: &str = "━";
/// Before the count of items a hidden pane has new or changed.
pub(crate) const NEW: &str = "+";
/// A hidden pane whose text or span changed.
pub(crate) const CHANGED: &str = "*";
/// The spinner's frames, one per tick while the agent works.
pub(crate) const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// A share of a meter for an item set aside.
pub(crate) const ASIDE: &str = "╌";
/// A full and an empty share of a gauge's bar.
pub(crate) const FULL: &str = "▰";
pub(crate) const EMPTY: &str = "▱";
/// A level reached and one not, of a gauge's levels.
pub(crate) const PIP: &str = "◆";
pub(crate) const NO_PIP: &str = "◇";
/// Beside the code: a place the review stops at, the part of the file in the pane, and the rest.
pub(crate) const PLACE: &str = "◆";
/// What a line of the aide's opens with.
pub(crate) const AIDE: &str = "✧ ";
/// Beside a line the owner bookmarked, and at its place on the file's map.
pub(crate) const BOOKMARK: &str = "⚑";
/// The head of the sparks that run round a pane an item landed in, and what trails it; the head
/// also goes before the count of what landed.
pub(crate) const SPARK: &str = "✦";
pub(crate) const TRAIL: &str = "•";
pub(crate) const WINDOW: &str = "▐";
pub(crate) const TRACK: &str = " ";
/// The opening mark: a small duck, in ASCII so that every font draws it.
pub(crate) const DUCK: [&str; 4] = ["   __", " <(o )___", "  ( ._> /", "   `---'"];

/// The syntect theme the code is highlighted with.
pub(crate) fn syntax(theme: Theme) -> &'static str {
    match theme {
        Theme::Dark => "base16-eighties.dark",
        Theme::Light => "InspiredGitHub",
    }
}

/// The code pane's backgrounds in one theme.
pub(crate) struct Code {
    /// Lines inside the view's span.
    pub(crate) span: Style,
    /// Lines being marked or attached to the next remark.
    pub(crate) marked: Style,
    /// The line the cursor is on, while its pane has focus.
    pub(crate) cursor: Style,
    /// Lines outside the span that the change added, and that it modified.
    pub(crate) added: Style,
    pub(crate) modified: Style,
    /// Lines the change removed.
    pub(crate) removed: Style,
    /// The part of a modified line that differs from the line it replaced.
    pub(crate) reworded: Style,
    /// The line pinned over the code that opens the block the first row is inside.
    pub(crate) pinned: Style,
}

/// The code pane's colours in the look's theme, with its span in the look's tint.
pub(crate) fn code(look: Look) -> Code {
    let mut code = scheme(look.theme, look.depth);
    match look.tint {
        Tint::Theme => {}
        Tint::Rgb(r, g, b) => code.span = Style::new().bg(Color::Rgb(r, g, b)),
        Tint::Indexed(n) => code.span = Style::new().bg(Color::Indexed(n)),
    }
    code
}

/// The span's background while the piece glows with `steps` steps left: further from the
/// terminal's background than the settled shade, and nearer to it with each step.
pub(crate) fn glow(look: Look, steps: u8) -> Option<Style> {
    let steps = steps.min(4);
    let toward = |from: u8, to: u8| {
        let (near, far, share) = (i32::from(from), i32::from(to), i32::from(steps));
        u8::try_from(near + (far - near) * share * 6 / 100).unwrap_or(from)
    };
    let end = match look.theme {
        Theme::Dark => 255,
        Theme::Light => 0,
    };
    let colour = match (steps, look.tint, look.theme) {
        (0, _, _) | (_, Tint::Indexed(_), _) => return None,
        (_, Tint::Theme, Theme::Dark) => Color::Indexed(236 + steps),
        (_, Tint::Theme, Theme::Light) => Color::Indexed(254 - steps),
        (_, Tint::Rgb(r, g, b), _) => Color::Rgb(toward(r, end), toward(g, end), toward(b, end)),
    };
    Some(Style::new().bg(colour))
}

/// The code pane's colours in a theme as it gives them. The changed lines' backgrounds are faint,
/// which the 256 colours have no dark ones for, so there only the removed lines have one.
pub(crate) fn scheme(theme: Theme, depth: Depth) -> Code {
    let on = |colour| Style::new().bg(colour);
    match theme {
        Theme::Dark => {
            let (added, modified, removed) = match depth {
                Depth::True => (
                    on(Color::Rgb(0x14, 0x2b, 0x1c)),
                    on(Color::Rgb(0x2e, 0x28, 0x14)),
                    on(Color::Rgb(0x3a, 0x1d, 0x20)),
                ),
                Depth::Indexed => (Style::new(), Style::new(), on(Color::Indexed(52))),
            };
            let reworded = match depth {
                Depth::True => on(Color::Rgb(0x5c, 0x4a, 0x12)),
                Depth::Indexed => on(Color::Indexed(58)),
            };
            Code {
                reworded,
                pinned: on(Color::Indexed(237)),
                span: on(Color::Indexed(236)),
                marked: on(Color::Indexed(24)),
                cursor: on(Color::Indexed(238)),
                added,
                modified,
                removed,
            }
        }
        Theme::Light => {
            let (added, modified, removed) = match depth {
                Depth::True => (
                    on(Color::Rgb(0xe6, 0xff, 0xec)),
                    on(Color::Rgb(0xff, 0xf8, 0xdc)),
                    on(Color::Rgb(0xff, 0xe4, 0xe1)),
                ),
                Depth::Indexed => (
                    on(Color::Indexed(194)),
                    on(Color::Indexed(230)),
                    on(Color::Indexed(224)),
                ),
            };
            let reworded = match depth {
                Depth::True => on(Color::Rgb(0xff, 0xdf, 0x80)),
                Depth::Indexed => on(Color::Indexed(222)),
            };
            Code {
                reworded,
                pinned: on(Color::Indexed(253)),
                span: on(Color::Indexed(254)),
                marked: on(Color::Indexed(153)),
                cursor: on(Color::Indexed(252)),
                added,
                modified,
                removed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorfgbg_names_the_background_last() {
        assert_eq!(background("15;0"), Theme::Dark);
        assert_eq!(background("0;15"), Theme::Light);
        assert_eq!(background("0;default;7"), Theme::Light);
        assert_eq!(background("nonsense"), Theme::Dark);
    }

    #[test]
    fn every_role_has_a_style_of_its_own() {
        for role in Role::ALL {
            let same = Role::ALL.iter().filter(|r| r.style() == role.style());
            assert_eq!(same.count(), 1, "{role:?}");
        }
    }
}
