//! How the owner goes through the pieces: moving straight on, or stopping at each.

/// Where the owner's way through the last pieces leans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leaning {
    /// They moved on from each piece without a word about it.
    Lighter,
    /// They asked about each piece, or acted on it.
    Deeper,
}

/// How many pieces in a row lean one way before the owner is offered another depth.
pub(crate) const RUN: u32 = 4;

/// The pieces the owner left one after another in the same way, and what they were offered.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    /// A piece was shown since the owner last moved on.
    fresh: bool,
    /// The owner asked about the piece on screen, or acted on it.
    stopped: bool,
    run: Option<(Leaning, u32)>,
    /// The leaning last offered for, until the pieces lean the other way.
    offered: Option<Leaning>,
}

impl Pace {
    /// A piece is put in front of the owner.
    pub(crate) fn shown(&mut self) {
        self.fresh = true;
        self.stopped = false;
    }

    /// The owner asked about the piece on screen, or acted on it.
    pub(crate) fn stop(&mut self) {
        self.stopped = true;
    }

    /// The owner moved on from the piece on screen. Gives the leaning to offer another depth
    /// for, once: when the run has just reached its length.
    pub(crate) fn pass(&mut self) -> Option<Leaning> {
        if !std::mem::take(&mut self.fresh) {
            return None;
        }
        let leaning = match self.stopped {
            true => Leaning::Deeper,
            false => Leaning::Lighter,
        };
        let length = match self.run {
            Some((before, length)) if before == leaning => length + 1,
            _ => {
                self.offered = None;
                1
            }
        };
        self.run = Some((leaning, length));
        let due = length >= RUN && self.offered != Some(leaning);
        due.then(|| {
            self.offered = Some(leaning);
            leaning
        })
    }

    /// How the owner left the last pieces and how many in a row, of the [`RUN`] that brings an
    /// offer, while that offer has not been made.
    pub(crate) fn run(&self) -> Option<(Leaning, u32)> {
        self.run
            .filter(|(leaning, _)| self.offered != Some(*leaning))
            .map(|(leaning, length)| (leaning, length.min(RUN)))
    }

    /// The owner changed the depth, so the pieces are counted afresh.
    pub(crate) fn restart(&mut self) {
        *self = Self::default();
    }
}

/// The last word of a remark that only moves the walk on.
const ONWARD: [&str; 8] = [
    "next",
    "on",
    "continue",
    "proceed",
    "onward",
    "siguiente",
    "sigue",
    "adelante",
];

/// A whole remark that only moves the walk on.
const NOD: [&str; 14] = [
    "n",
    "go",
    "ok",
    "okay",
    "k",
    "yes",
    "y",
    "yep",
    "sure",
    "got it",
    "fine",
    "good",
    "lgtm",
    "looks good",
];

/// Whether a remark only moves the walk on: a remark that asks for the next piece, or a nod alone.
pub(crate) fn passing(remark: &str) -> bool {
    onward(remark) || (!remark.contains('?') && NOD.contains(&words(remark).join(" ").as_str()))
}

/// Whether a remark asks for the next piece: at most three words, no question, ending in a word
/// such as "next". A nod such as "yes" does not count, since it may answer the agent.
pub(crate) fn onward(remark: &str) -> bool {
    let words = words(remark);
    let held = |first: &String| ["hold", "not", "wait"].contains(&first.as_str());
    !remark.contains('?')
        && words.len() <= 3
        && !words.first().is_some_and(held)
        && words
            .last()
            .is_some_and(|last| ONWARD.contains(&last.as_str()))
}

fn words(remark: &str) -> Vec<String> {
    let said = remark.trim().trim_end_matches(['.', '!']).to_lowercase();
    said.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner leaves a piece, having stopped at it or not.
    fn leave(pace: &mut Pace, stopped: bool) -> Option<Leaning> {
        pace.shown();
        if stopped {
            pace.stop();
        }
        pace.pass()
    }

    #[test]
    fn four_pieces_passed_in_a_row_are_offered_for_once() {
        let mut pace = Pace::default();
        let offers: Vec<_> = (0..7).map(|_| leave(&mut pace, false)).collect();
        assert_eq!(
            offers,
            [None, None, None, Some(Leaning::Lighter), None, None, None]
        );
    }

    #[test]
    fn the_offer_comes_again_only_after_the_pieces_leaned_the_other_way() {
        let mut pace = Pace::default();
        for _ in 0..5 {
            leave(&mut pace, false);
        }
        assert_eq!(leave(&mut pace, true), None);
        let again: Vec<_> = (0..4).map(|_| leave(&mut pace, false)).collect();
        assert_eq!(again, [None, None, None, Some(Leaning::Lighter)]);
    }

    #[test]
    fn four_pieces_stopped_at_in_a_row_lean_deeper() {
        let mut pace = Pace::default();
        let offers: Vec<_> = (0..4).map(|_| leave(&mut pace, true)).collect();
        assert_eq!(offers.last(), Some(&Some(Leaning::Deeper)));
        assert_eq!(leave(&mut pace, false), None);
    }

    #[test]
    fn moving_on_twice_from_one_piece_counts_it_once() {
        let mut pace = Pace::default();
        for _ in 0..3 {
            leave(&mut pace, false);
        }
        assert_eq!(pace.pass(), None);
        assert_eq!(pace.pass(), None);
        assert_eq!(leave(&mut pace, false), Some(Leaning::Lighter));
    }

    #[test]
    fn a_new_depth_counts_the_pieces_afresh() {
        let mut pace = Pace::default();
        for _ in 0..3 {
            leave(&mut pace, false);
        }
        pace.restart();
        assert_eq!(leave(&mut pace, false), None);
    }

    #[test]
    fn a_remark_that_only_moves_on_is_told_from_one_that_asks() {
        for passes in [
            "next",
            "Next.",
            "okay, next",
            "sounds good, next",
            "esta bien, next",
            "go on",
            "ok",
            "looks good",
            "  y ",
        ] {
            assert!(passing(passes), "{passes}");
        }
        for stops in [
            "next?",
            "why is this next",
            "what does the next one do",
            "explain this",
            "I think the next step is wrong, go on",
            "",
        ] {
            assert!(!passing(stops), "{stops}");
        }
    }
}
