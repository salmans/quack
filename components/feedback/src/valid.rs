use crate::bindings::exports::quack::feedback::reads::{Draft, Kind, Refusal, Stray};
use crate::bindings::quack::skill::score::Judgement;

/// Trimmed text that is not empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Text(String);

impl Text {
    pub(crate) fn new(raw: &str) -> Option<Self> {
        match raw.trim() {
            "" => None,
            trimmed => Some(Self(trimmed.to_owned())),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Lines `first` through `last` of a file, known to lie within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lines {
    first: u32,
    last: u32,
}

impl Lines {
    /// Lines of a file whose length is not known here, as a reviewer's comment names them.
    pub(crate) fn named(first: u32, last: u32) -> Option<Self> {
        Self::within(first, last, u32::MAX)
    }

    fn within(first: u32, last: u32, lines: u32) -> Option<Self> {
        (1 <= first && first <= last && last <= lines).then_some(Self { first, last })
    }

    pub(crate) fn first(self) -> u32 {
        self.first
    }

    pub(crate) fn last(self) -> u32 {
        self.last
    }
}

/// A point of a valid draft.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Point {
    lines: Lines,
    kind: Kind,
    text: Text,
    judged: Option<Judgement>,
}

impl Point {
    pub(crate) fn lines(&self) -> Lines {
        self.lines
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    pub(crate) fn text(&self) -> &Text {
        &self.text
    }

    pub(crate) fn judged(&self) -> Option<Judgement> {
        self.judged.clone()
    }

    pub(crate) fn into_text(self) -> Text {
        self.text
    }
}

/// A draft whose overall sentence and every point's text are not blank, and whose every point
/// lies within the file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Valid {
    overall: Text,
    points: Vec<Point>,
}

impl Valid {
    /// Checks a draft for a piece of a file that has `lines` lines.
    pub(crate) fn new(draft: Draft, lines: u32) -> Result<Self, Refusal> {
        let overall = Text::new(&draft.overall).ok_or(Refusal::BlankOverall)?;
        let points = (0..)
            .zip(draft.points)
            .map(|(index, point)| {
                let text = Text::new(&point.text).ok_or(Refusal::BlankPoint(index))?;
                let site =
                    Lines::within(point.first, point.last, lines).ok_or(Refusal::Stray(Stray {
                        point: index,
                        lines,
                    }))?;
                Ok(Point {
                    lines: site,
                    kind: point.kind,
                    text,
                    judged: point.judged,
                })
            })
            .collect::<Result<_, Refusal>>()?;
        Ok(Self { overall, points })
    }

    pub(crate) fn into_parts(self) -> (Text, Vec<Point>) {
        (self.overall, self.points)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::bindings::exports::quack::feedback::reads::Point as Raw;

    pub(crate) fn point(first: u32, last: u32, kind: Kind, text: &str) -> Raw {
        Raw {
            first,
            last,
            kind,
            text: text.into(),
            judged: None,
        }
    }

    pub(crate) fn draft(overall: &str, points: Vec<Raw>) -> Draft {
        Draft {
            overall: overall.into(),
            points,
        }
    }

    #[test]
    fn text_is_trimmed_and_blank_is_none() {
        assert_eq!(Text::new("  sound \n").map(|t| t.0), Some("sound".into()));
        assert_eq!(Text::new(" \t"), None);
    }

    #[test]
    fn a_draft_keeps_its_texts_trimmed() {
        let valid = Valid::new(
            draft(" Sound. ", vec![point(2, 3, Kind::Nit, " a nit ")]),
            10,
        )
        .unwrap();
        let (overall, points) = valid.into_parts();
        assert_eq!(overall.as_str(), "Sound.");
        assert_eq!(points[0].text().as_str(), "a nit");
        assert_eq!(
            (points[0].lines().first(), points[0].lines().last()),
            (2, 3)
        );
        assert_eq!(points[0].kind(), Kind::Nit);
    }

    #[test]
    fn a_draft_without_points_is_valid() {
        assert!(Valid::new(draft("Sound; nothing to flag.", Vec::new()), 10).is_ok());
    }

    #[test]
    fn a_blank_overall_is_refused() {
        assert_eq!(
            Valid::new(draft("  ", Vec::new()), 10),
            Err(Refusal::BlankOverall)
        );
    }

    #[test]
    fn a_blank_point_is_refused_by_its_index() {
        let points = vec![
            point(1, 1, Kind::Nit, "a"),
            point(1, 1, Kind::Concern, "\n"),
        ];
        assert_eq!(
            Valid::new(draft("Sound.", points), 10),
            Err(Refusal::BlankPoint(1))
        );
    }

    #[test]
    fn a_point_must_lie_within_the_file() {
        let stray = |first, last| {
            Valid::new(
                draft("Sound.", vec![point(first, last, Kind::Nit, "a")]),
                10,
            )
        };
        assert!(stray(1, 10).is_ok());
        for (first, last) in [(0, 3), (4, 3), (9, 11)] {
            assert_eq!(
                stray(first, last),
                Err(Refusal::Stray(Stray {
                    point: 0,
                    lines: 10
                })),
                "{first}-{last}"
            );
        }
    }
}
