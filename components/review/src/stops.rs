//! The places a plan stops at, as the agent picked them: where each is, what is there, and why it
//! deserves the owner's attention.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::ahead::Ahead;
use crate::bindings::quack::workspace::files::Span;

/// How much a place matters to the review, the most first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Weight {
    /// The review is not done without it: it decides the rest, or it is where the change can be
    /// wrong.
    Key,
    /// Worth the owner's eyes when there is room.
    Notable,
    /// It follows from the others; the first to go when the review is made lighter.
    Minor,
}

/// A place the walk stops at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stop {
    pub(crate) first: u32,
    pub(crate) last: u32,
    pub(crate) what: String,
    pub(crate) why: String,
    pub(crate) weight: Weight,
}

impl Stop {
    /// The stop as one line: its lines, what is there and why it was picked.
    pub(crate) fn line(&self) -> String {
        let weight = match self.weight {
            Weight::Key => "key",
            Weight::Notable => "notable",
            Weight::Minor => "minor",
        };
        format!(
            "{}-{} {} ({weight}): {}",
            self.first, self.last, self.what, self.why
        )
    }

    /// Whether the lines share a line with the stop.
    pub(crate) fn meets(&self, span: &Span) -> bool {
        self.first <= span.last && span.first <= self.last
    }
}

/// The stops of the plan last proposed, by the path of their file; none for a plan that only
/// counted its places.
#[derive(Debug, Default)]
pub(crate) struct Stops {
    named: Vec<(String, Vec<Stop>)>,
    /// The stops a change of depth during the walk kept; none while the plan's own all stand.
    kept: Option<Vec<(String, Vec<Stop>)>>,
    /// The stop last opened as a preview, until the agent shows a piece.
    pub(crate) ahead: Option<Ahead>,
}

impl Stops {
    pub(crate) fn set(&mut self, stops: Vec<(String, Vec<Stop>)>) {
        *self = Self {
            named: stops,
            ..Self::default()
        };
    }

    pub(crate) fn keep(&mut self, kept: Option<Vec<(String, Vec<Stop>)>>) {
        self.kept = kept;
    }

    /// Whether the depth of the review leaves room for the stop.
    pub(crate) fn keeps(&self, path: &str, stop: &Stop) -> bool {
        self.kept.as_ref().is_none_or(|kept| {
            let mut kept = kept.iter();
            kept.any(|(named, stops)| named == path && stops.contains(stop))
        })
    }

    pub(crate) fn of(&self, path: &str) -> &[Stop] {
        let found = self.named.iter().find(|(named, _)| named == path);
        found.map_or(&[], |(_, stops)| stops)
    }
}

/// The `room` stops to keep of those left, by the index of their section: the weightiest, and of
/// equal ones those met first; how many each section keeps.
pub(crate) fn kept(left: &[(u32, &[Stop])], room: usize) -> Vec<(u32, Vec<Stop>)> {
    let mut ranked: Vec<(Weight, usize, usize)> = Vec::new();
    for (at, (_, stops)) in left.iter().enumerate() {
        ranked.extend((0..stops.len()).map(|n| (stops[n].weight, at, n)));
    }
    ranked.sort();
    ranked.truncate(room);
    let sections = left.iter().enumerate().map(|(at, (section, stops))| {
        let keeps = |n: &usize| ranked.iter().any(|(_, a, b)| (*a, *b) == (at, *n));
        let kept = (0..stops.len()).filter(keeps).map(|n| stops[n].clone());
        (*section, kept.collect())
    });
    sections.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(first: u32, weight: Weight) -> Stop {
        Stop {
            first,
            last: first + 4,
            what: format!("s{first}"),
            why: "It decides.".into(),
            weight,
        }
    }

    #[test]
    fn the_weightiest_stops_are_kept_and_of_equal_ones_the_first() {
        let a = [stop(1, Weight::Minor), stop(10, Weight::Key)];
        let b = [stop(1, Weight::Notable), stop(10, Weight::Notable)];
        let c = [stop(1, Weight::Key)];
        let left = [(4, &a[..]), (5, &b[..]), (7, &c[..])];
        let whats = |room| -> Vec<(u32, Vec<String>)> {
            let kept = kept(&left, room).into_iter();
            kept.map(|(section, stops)| (section, stops.into_iter().map(|s| s.what).collect()))
                .collect()
        };
        assert_eq!(
            whats(3),
            [
                (4, vec!["s10".to_owned()]),
                (5, vec!["s1".to_owned()]),
                (7, vec!["s1".to_owned()])
            ]
        );
        assert_eq!(whats(0), [(4, vec![]), (5, vec![]), (7, vec![])]);
        assert_eq!(whats(9)[0].1, ["s1", "s10"]);
    }

    #[test]
    fn a_stop_meets_lines_that_share_one_with_it_and_says_itself_in_a_line() {
        let stop = stop(10, Weight::Key);
        let span = |first, last| Span {
            path: "a.rs".into(),
            first,
            last,
        };
        assert!(stop.meets(&span(14, 30)));
        assert!(stop.meets(&span(1, 10)));
        assert!(!stop.meets(&span(15, 30)));
        assert_eq!(stop.line(), "10-14 s10 (key): It decides.");
    }
}
