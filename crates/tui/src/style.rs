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
//! | `Key`       | black on amber | bold    | the few words of a message the owner must not miss             |
//! | `Good`      | green   | bold           | the settled marker, the marks of what is good or holds         |
//! | `Warning`   | yellow  | bold           | the pending marker, the notice marker, the marks of a concern and a question |
//! | `Bad`       | red     | none           | an error, its marker and its text                              |
//! | `Chip`      | default | reversed       | the selected item of a focused pane, a verb, the attached lines, the pane list's selected row |
//! | `Focus`     | sky     | reversed, bold | the focused pane's title bar, its name on the hint line, the chosen verb |
//!
//! Legibility. Sky, a fixed deep sky blue, reads on dark and on light backgrounds alike, and red
//! does in the common themes, so they alone colour running text. Green and yellow fade on light backgrounds, so they colour only a
//! single marker glyph, which also differs from the others by its shape. Blue (dark on black), cyan
//! (pale on white), black, white and the greys are never used, and no role sets the default
//! colours explicitly, so text is never drawn in the background's colour. Reversed roles swap the
//! terminal's own pair, which always contrast; `Focus` puts the theme's background on sky. `Key`
//! is the one role that sets both colours, as a highlighter's ink does, so it reads on any theme.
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
//! `·` a tool line, `•` a notice, `✗` an error, `▸` the selected item and the code cursor, `•` `?`
//! `✓` `–` the tones plain, pending, settled and muted, `↑` `↓` more above and below, `─` `│` the
//! rules, `╭╮╰╯` box corners, `━` a settled share of a header's meter, `+` and `*` a hidden
//! pane's new items and changed text, the braille spinner, and `▸` `▾` a fold, closed and open. The
//! opening mark is plain ASCII.
//!
//! The code pane. Syntax colours, the span's background and the marked lines' background are the
//! one place that needs 256 colours, so they come in two sets, [`Theme::Dark`] and
//! [`Theme::Light`], chosen by the caller with [`Look`]. The caller may give the span a [`Tint`]
//! of the owner's own in place of the theme's.

use std::env;

use host::Tone;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier, Style};

/// The accent colour: deep sky blue, #00afff, the one fixed colour outside the code pane.
pub(crate) const SKY: Color = Color::Indexed(39);

/// The highlighter's ink, a light amber that black reads on.
const AMBER: Color = Color::Indexed(222);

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
            Role::Key => Style::new()
                .fg(Color::Indexed(16))
                .bg(AMBER)
                .add_modifier(bold),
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
    pub tint: Tint,
}

/// The background of the lines inside the code pane's span: the theme's, or one the owner chose.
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
pub(crate) const NOTICE: &str = "•";
pub(crate) const ERROR: &str = "✗";
pub(crate) const SELECTED: &str = "▸";
pub(crate) const ABOVE: &str = "↑";
pub(crate) const BELOW: &str = "↓";
pub(crate) const RULE: &str = "─";
pub(crate) const DIVIDER: &str = "│";
/// The bar beside the line numbers of the view's span.
pub(crate) const BAR: &str = "▌";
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
/// The opening mark: a small duck, in ASCII so that every font draws it.
pub(crate) const DUCK: [&str; 4] = ["   __", " <(o )___", "  ( ._> /", "   `---'"];

/// The code pane's colours in one theme.
pub(crate) struct Code {
    /// The syntect theme the code is highlighted with.
    pub(crate) syntax: &'static str,
    /// Lines inside the view's span.
    pub(crate) span: Style,
    /// Lines being marked or attached to the next remark.
    pub(crate) marked: Style,
}

/// The code pane's colours in the look's theme, with its span in the look's tint.
pub(crate) fn code(look: Look) -> Code {
    let mut code = scheme(look.theme);
    match look.tint {
        Tint::Theme => {}
        Tint::Rgb(r, g, b) => code.span = Style::new().bg(Color::Rgb(r, g, b)),
        Tint::Indexed(n) => code.span = Style::new().bg(Color::Indexed(n)),
    }
    code
}

/// The code pane's colours in a theme as it gives them.
pub(crate) fn scheme(theme: Theme) -> Code {
    match theme {
        Theme::Dark => Code {
            syntax: "base16-eighties.dark",
            span: Style::new().bg(Color::Indexed(236)),
            marked: Style::new().bg(Color::Indexed(24)),
        },
        Theme::Light => Code {
            syntax: "InspiredGitHub",
            span: Style::new().bg(Color::Indexed(254)),
            marked: Style::new().bg(Color::Indexed(153)),
        },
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
