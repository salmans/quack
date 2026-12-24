//! What moves on the screen for a moment after the view changes: a piece newly shown glows and
//! settles, and the title of a pane whose text changed is lit and fades.

use crate::board::PaneId;
use crate::style::Role;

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

/// What is moving, in the ticks each has left.
#[derive(Debug, Default)]
pub(crate) struct Moving {
    glow: u8,
    lit: Vec<(PaneId, u8)>,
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

    pub(crate) fn step(&mut self) {
        self.glow = self.glow.saturating_sub(1);
        for (_, left) in &mut self.lit {
            *left -= 1;
        }
        self.lit.retain(|(_, left)| *left > 0);
    }

    pub(crate) fn any(&self) -> bool {
        self.glow > 0 || !self.lit.is_empty()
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
