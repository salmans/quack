//! The cues: the marks a line of the agent's, or an item's label, opens with, each of which says
//! what kind of thing the line tells before a word of it is read.

use ratatui::text::{Line, Span};

use crate::style::{CLOSED, Role};

/// What a line says, as the mark it opens with shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cue {
    /// The one thing to take from the message.
    Point,
    /// The reason behind it.
    Why,
    /// Something to watch out for, or a concern.
    Watch,
    Question,
    /// A change to make.
    Do,
    Good,
    Nit,
    /// A comment in the code to delete or to rewrite.
    Comment,
    /// A premise the code bears out.
    Holds,
    /// A premise the code contradicts.
    Fails,
    /// A step of several, under its number.
    Step,
}

/// The cues the owner is told of, in the order the legend gives them.
const LEGEND: [Cue; 8] = [
    Cue::Point,
    Cue::Why,
    Cue::Watch,
    Cue::Question,
    Cue::Do,
    Cue::Good,
    Cue::Nit,
    Cue::Comment,
];

impl Cue {
    const MARKED: [Cue; 10] = [
        Cue::Point,
        Cue::Why,
        Cue::Watch,
        Cue::Question,
        Cue::Do,
        Cue::Good,
        Cue::Nit,
        Cue::Comment,
        Cue::Holds,
        Cue::Fails,
    ];

    fn glyph(self) -> &'static str {
        match self {
            Cue::Point => "◆",
            Cue::Why => "∵",
            Cue::Watch => "▲",
            Cue::Question => "?",
            Cue::Do => "→",
            Cue::Good => "+",
            Cue::Nit => "~",
            Cue::Comment => "✎",
            Cue::Holds => "✓",
            Cue::Fails => "✗",
            Cue::Step => "",
        }
    }

    pub(crate) fn role(self) -> Role {
        match self {
            Cue::Point | Cue::Do => Role::Accent,
            Cue::Why => Role::Literal,
            Cue::Watch | Cue::Question | Cue::Comment => Role::Warning,
            Cue::Good | Cue::Holds => Role::Good,
            Cue::Nit | Cue::Step => Role::Quiet,
            Cue::Fails => Role::Bad,
        }
    }

    fn meaning(self) -> &'static str {
        match self {
            Cue::Point => "point",
            Cue::Why => "why",
            Cue::Watch => "watch",
            Cue::Question => "question",
            Cue::Do => "do",
            Cue::Good => "good",
            Cue::Nit => "nit",
            Cue::Comment => "comment",
            Cue::Holds => "holds",
            Cue::Fails => "fails",
            Cue::Step => "step",
        }
    }

    /// The cue whose mark this word is.
    pub(crate) fn find(word: &str) -> Option<Self> {
        let marked = Self::MARKED.into_iter().find(|cue| cue.glyph() == word);
        marked.or_else(|| step(word).then_some(Cue::Step))
    }
}

/// Whether the word numbers a step: one or two digits and a full stop.
fn step(word: &str) -> bool {
    word.strip_suffix('.').is_some_and(|digits| {
        (1..=2).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit())
    })
}

/// A line that opens with a cue: the cue, its mark, and the text after it.
pub(crate) fn lead(line: &str) -> Option<(Cue, &str, &str)> {
    let (mark, rest) = line.split_once(' ')?;
    Some((Cue::find(mark)?, mark, rest))
}

/// The marks with what each says, the fold's last, in rows of at most `width` columns.
pub(crate) fn legend(width: usize) -> Vec<Line<'static>> {
    let cues = LEGEND.map(|cue| (cue.glyph(), cue.role(), cue.meaning()));
    let mut rows: Vec<Line<'static>> = Vec::new();
    for (mark, role, meaning) in cues.into_iter().chain([(CLOSED, Role::Accent, "more")]) {
        let pair = [
            Span::styled(mark, role.style()),
            Span::styled(format!(" {meaning}"), Role::Quiet.style()),
        ];
        let wide: usize = pair.iter().map(Span::width).sum();
        match rows.last_mut() {
            Some(row) if row.width() + 2 + wide <= width => {
                row.spans.push(Span::raw("  "));
                row.spans.extend(pair);
            }
            _ => rows.push(Line::from(pair.to_vec())),
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cue_is_a_mark_and_a_space_at_the_start() {
        assert_eq!(lead("▲ it drops"), Some((Cue::Watch, "▲", "it drops")));
        assert_eq!(lead("12. it drops"), Some((Cue::Step, "12.", "it drops")));
        for plain in ["▲it", "▲", "it ▲ drops", "2024. A year", ". x", "3 of them"] {
            assert_eq!(lead(plain), None, "{plain}");
        }
    }

    #[test]
    fn the_legend_breaks_between_marks() {
        let rows =
            |width| -> Vec<String> { legend(width).iter().map(ToString::to_string).collect() };
        assert_eq!(
            rows(80),
            ["◆ point  ∵ why  ▲ watch  ? question  → do  + good  ~ nit  ✎ comment  ▸ more"]
        );
        assert_eq!(rows(24)[0], "◆ point  ∵ why  ▲ watch");
    }

    #[test]
    fn no_two_cues_share_a_mark() {
        for cue in Cue::MARKED {
            assert_eq!(Cue::find(cue.glyph()), Some(cue));
        }
    }
}
