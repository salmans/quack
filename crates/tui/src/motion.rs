//! What moves on the screen for a moment after the view changes: a piece newly shown glows and
//! settles, the title of a pane whose text changed is lit and fades, and an item that lands in the pane
//! the status counts is celebrated: light sweeps over its rows, sparks run round the pane, and the
//! status says how many landed.

use std::ops::Range;

use crate::board::PaneId;
use crate::style::{self, Role};
use host::Score;

/// Whether the screen moves when the view changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Off,
    On,
}

/// How many ticks a piece glows after it is shown.
const GLOW: u8 = 5;
/// How many ticks a pane's title is lit after its text changed.
const LIT: u8 = 6;
/// How many ticks an item that landed is celebrated: the louder its score, the longer.
fn celebration(score: Option<Score>) -> u8 {
    match score {
        Some(Score::Optional) => 8,
        Some(Score::Minor) => 11,
        None | Some(Score::ShouldFix) => 14,
        Some(Score::Important) => 18,
        Some(Score::MustFix) => 24,
    }
}

/// How many ticks a quack takes to grow by a wave.
const WAVE: u8 = 2;
/// How many of them the light takes to cover the item's rows, and then to leave them.
const SWEEP: u8 = 4;
/// The fewest cells the sparks and their trail take, once they have run that far.
const TAIL: usize = 5;

/// What is moving, in the ticks each has left.
#[derive(Debug, Default)]
pub(crate) struct Moving {
    glow: u8,
    lit: Vec<(PaneId, u8)>,
    landing: Option<Landing>,
}

/// Items that landed in the pane the status counts, until they were celebrated.
#[derive(Debug)]
pub(crate) struct Landing {
    pub(crate) pane: PaneId,
    /// The ids of the items.
    pub(crate) items: Vec<String>,
    /// The loudest score among them.
    score: Option<Score>,
    left: u8,
}

impl Landing {
    /// The columns of a row `width` wide that are lit: the light comes in from the left until it
    /// covers the row, stays, and leaves to the right.
    pub(crate) fn sweep(&self, width: u16) -> Range<u16> {
        let share = |ticks: u8| {
            let cells = u32::from(width) * u32::from(ticks.min(SWEEP)) / u32::from(SWEEP);
            u16::try_from(cells).unwrap_or(width)
        };
        let gone = SWEEP.saturating_sub(self.left - 1);
        share(gone)..share(self.past() + 1)
    }

    /// The ticks since it began.
    fn past(&self) -> u8 {
        celebration(self.score) - self.left
    }

    /// How many waves of a quack of this score are out: one more at a time, and then again.
    pub(crate) fn waves(&self, score: Score) -> usize {
        1 + usize::from(self.past() / WAVE) % style::waves(score)
    }

    /// The role the sparks are drawn in: the score's own when it is loud.
    pub(crate) fn role(&self) -> Role {
        match self.score {
            Some(score @ (Score::Important | Score::MustFix)) => style::volume(score),
            _ => Role::Accent,
        }
    }

    /// The places the sparks are at on a path of `length` cells, counted from its start: they run
    /// as far as its middle, and the same way in from its end.
    pub(crate) fn sparks(&self, length: usize) -> Range<usize> {
        let half = length.div_ceil(2);
        let whole = usize::from(celebration(self.score));
        let at = |ticks: u8| half * usize::from(ticks) / whole;
        let past = self.past();
        let head = at(past + 1);
        at(past).min(head.saturating_sub(TAIL))..head
    }
}

impl Moving {
    /// The code pane shows another piece.
    pub(crate) fn arrived(&mut self) {
        self.glow = GLOW;
    }

    /// The skill changed what the pane says.
    pub(crate) fn changed(&mut self, pane: PaneId) {
        self.lit.retain(|(lit, _)| *lit != pane);
        self.lit.push((pane, LIT));
    }

    /// Items landed in the pane, the loudest with this score; those still being celebrated there
    /// are celebrated again with them.
    pub(crate) fn landed(&mut self, pane: PaneId, items: Vec<String>, score: Option<Score>) {
        let before = self.landing.take().filter(|landing| landing.pane == pane);
        let (mut all, was) = before.map_or((Vec::new(), None), |b| (b.items, b.score));
        all.extend(items);
        let scores = score.into_iter().chain(was);
        let score = scores.max_by_key(|score| style::waves(*score));
        self.landing = Some(Landing {
            pane,
            items: all,
            score,
            left: celebration(score),
        });
    }

    pub(crate) fn landing(&self) -> Option<&Landing> {
        self.landing.as_ref()
    }

    pub(crate) fn step(&mut self) {
        if let Some(landing) = &mut self.landing {
            landing.left -= 1;
        }
        self.landing.take_if(|landing| landing.left == 0);
        self.glow = self.glow.saturating_sub(1);
        for (_, left) in &mut self.lit {
            *left -= 1;
        }
        self.lit.retain(|(_, left)| *left > 0);
    }

    pub(crate) fn any(&self) -> bool {
        self.glow > 0 || !self.lit.is_empty() || self.landing.is_some()
    }

    /// How far the piece's glow is from settled, in steps.
    pub(crate) fn glow(&self) -> u8 {
        self.glow
    }

    /// The role a pane's title is drawn in while it is lit: first the focus role, then the accent.
    pub(crate) fn lit(&self, pane: &PaneId) -> Option<Role> {
        let (_, left) = self.lit.iter().find(|(lit, _)| lit == pane)?;
        Some(match *left > LIT / 2 {
            true => Role::Focus,
            false => Role::Accent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_covers_the_row_of_an_item_that_landed_and_leaves_it_as_the_sparks_meet() {
        let mut moving = Moving::default();
        moving.landed(PaneId("batch".into()), vec!["1".into()], None);
        let mut sweeps = Vec::new();
        let mut sparks = Vec::new();
        while let Some(landing) = moving.landing() {
            sweeps.push(landing.sweep(40));
            sparks.push(landing.sparks(100));
            moving.step();
        }
        assert_eq!(sweeps.len(), 14);
        assert_eq!(
            (&sweeps[0], &sweeps[3], &sweeps[9]),
            (&(0..10), &(0..40), &(0..40))
        );
        assert_eq!((&sweeps[10], &sweeps[13]), (&(10..40), &(40..40)));
        assert_eq!(
            (&sparks[0], &sparks[1], &sparks[13]),
            (&(0..3), &(2..7), &(45..50))
        );
        moving.landed(PaneId("batch".into()), vec!["2".into()], None);
        moving.landed(PaneId("batch".into()), vec!["3".into()], None);
        assert_eq!(moving.landing().unwrap().items, ["2", "3"]);
    }

    #[test]
    fn a_louder_item_is_celebrated_longer_and_its_quack_grows_wave_by_wave() {
        let quacks = |score| {
            let mut moving = Moving::default();
            moving.landed(PaneId("batch".into()), vec!["1".into()], Some(score));
            let mut waves = Vec::new();
            while let Some(landing) = moving.landing() {
                waves.push(landing.waves(score));
                assert!(landing.sweep(40).end <= 40 && landing.sparks(100).end <= 50);
                moving.step();
            }
            waves
        };
        let loud = quacks(Score::MustFix);
        assert_eq!(loud[..12], [1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 1, 1]);
        assert_eq!(quacks(Score::Optional), [1; 8]);
        let lengths = [
            Score::Optional,
            Score::Minor,
            Score::ShouldFix,
            Score::Important,
            Score::MustFix,
        ]
        .map(|score| quacks(score).len());
        assert!(lengths.is_sorted_by(|a, b| a < b), "{lengths:?}");
    }

    #[test]
    fn a_quiet_item_that_lands_during_a_loud_ones_celebration_does_not_cut_it() {
        let mut moving = Moving::default();
        let batch = || PaneId("batch".into());
        moving.landed(batch(), vec!["1".into()], Some(Score::MustFix));
        moving.landed(batch(), vec!["2".into()], Some(Score::Optional));
        let landing = moving.landing().unwrap();
        assert_eq!((landing.left, landing.role()), (24, Role::Bad));
    }

    #[test]
    fn a_glow_and_a_lit_title_fade_out_tick_by_tick() {
        let mut moving = Moving::default();
        assert!(!moving.any());
        let batch = PaneId("batch".into());
        moving.arrived();
        moving.changed(batch.clone());
        assert_eq!(moving.lit(&batch), Some(Role::Focus));
        for _ in 0..3 {
            moving.step();
        }
        assert_eq!((moving.glow(), moving.lit(&batch)), (2, Some(Role::Accent)));
        for _ in 0..3 {
            moving.step();
        }
        assert!(!moving.any());
        assert_eq!(moving.lit(&batch), None);
    }
}
