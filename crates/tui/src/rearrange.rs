//! The owner's keys that change the arrangement, the zoom and the pane list. Each acts on the
//! pane list's selected row while the list is open, and on the focused place otherwise.

use crate::arrangement::{Arrangement, Change, Column, Said, Share, Visibility, Width, Zoom};
use crate::focus::Focus;
use crate::layout::{self, Columns, Placement, Stop};
use crate::screen::Screen;

/// Which way a pane moves in its column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toward {
    Up,
    Down,
}

impl Screen {
    /// Opens the pane list on the focused place's row.
    pub(crate) fn list(&mut self) {
        if let Focus::List { .. } = self.focus {
            return;
        }
        let here = self.focus.stop(&self.panes);
        let row = layout::rows(self)
            .iter()
            .position(|r| r.stop == here)
            .unwrap_or(0);
        let back = Box::new(std::mem::replace(&mut self.focus, Focus::Input));
        self.focus = Focus::List { row, back };
    }

    /// Closes the pane list, back to the focus it was opened from.
    pub(crate) fn close(&mut self) {
        if let Focus::List { back, .. } = &mut self.focus {
            self.focus = std::mem::replace(back.as_mut(), Focus::Input);
            self.settle();
        }
    }

    /// Moves the pane list's selection by `delta` rows.
    pub(crate) fn select(&mut self, delta: isize) {
        let count = layout::rows(self).len();
        if let Focus::List { row, .. } = &mut self.focus {
            *row = row
                .saturating_add_signed(delta)
                .min(count.saturating_sub(1));
        }
    }

    /// Closes the pane list and goes to its selected row's place.
    pub(crate) fn visit(&mut self) {
        let Some(stop) = self.target() else { return };
        self.close();
        self.reach(stop);
    }

    /// Focuses a place, showing it first when it is hidden or a zoom is elsewhere.
    pub(crate) fn reach(&mut self, stop: Stop) {
        if stop == Stop::Input {
            self.home();
            return;
        }
        if layout::zoomed(self).is_some_and(|zoom| zoom != stop) {
            self.zoom = Zoom::Off;
        }
        if self.hidden(stop) {
            self.flip(stop);
        }
        self.settle();
        if layout::stops(self).contains(&stop) {
            self.focus = Focus::on(stop, &self.panes);
            self.settle();
        }
    }

    /// Hides the target, or ends the zoom while one the owner made is on.
    pub(crate) fn hide(&mut self) {
        if matches!(self.zoom, Zoom::Pane(_) | Zoom::Conversation) {
            self.zoom = self.ended();
            self.settle();
            return;
        }
        if let Some(stop) = self.target().filter(|stop| !self.hidden(*stop)) {
            self.flip(stop);
        }
    }

    /// Shows the target if it is hidden, else hides it.
    pub(crate) fn toggle(&mut self) {
        if let Some(stop) = self.target() {
            self.flip(stop);
        }
    }

    /// Zooms on the target, or ends the zoom while one is on.
    pub(crate) fn zoom(&mut self) {
        self.zoom = match (layout::zoomed(self), self.target()) {
            (Some(_), _) => self.ended(),
            (None, Some(Stop::Pane(n))) => Zoom::Pane(self.panes[n].id.clone()),
            (None, Some(Stop::Conversation)) => Zoom::Conversation,
            (None, Some(Stop::Input) | None) => self.zoom.clone(),
        };
        self.settle();
    }

    /// The zoom once the one in force has ended: off, or declined where the focused pane would
    /// be zoomed on again at once.
    fn ended(&self) -> Zoom {
        match self.focus.resting().pane() {
            Some(id) if self.zooming.contains(id) => Zoom::Declined(id.clone()),
            _ => Zoom::Off,
        }
    }

    /// Moves the target pane past its neighbour in its column: in the list, the next row; outside
    /// it, the next pane drawn, so that the move shows.
    pub(crate) fn slide(&mut self, way: Toward) {
        let Some(Stop::Pane(n)) = self.target() else {
            return;
        };
        let Columns { main, side } = layout::order(self);
        let (column, mut order) = match main.contains(&n) {
            true => (Column::Main, main),
            false => (Column::Side, side),
        };
        let Some(at) = order.iter().position(|p| *p == n) else {
            return;
        };
        let stops = layout::stops(self);
        let listing = matches!(self.focus, Focus::List { .. });
        let passes = |p: &usize| listing || stops.contains(&Stop::Pane(*p));
        let to = match way {
            Toward::Up => order[..at].iter().rposition(passes),
            Toward::Down => order[at + 1..].iter().position(passes).map(|k| at + 1 + k),
        };
        let Some(to) = to else { return };
        order.remove(at);
        order.insert(to, n);
        let ids: Vec<_> = order.iter().map(|p| self.panes[*p].id.clone()).collect();
        self.arranged(|a| a.rank(column, &ids));
        self.follow(n);
    }

    /// Keeps the pane list's selection on pane `n` after it moved.
    fn follow(&mut self, n: usize) {
        let moved = layout::rows(self)
            .iter()
            .position(|r| r.stop == Stop::Pane(n));
        if let (Focus::List { row, .. }, Some(moved)) = (&mut self.focus, moved) {
            *row = moved;
        }
    }

    /// Moves the target pane to the end of `column`.
    pub(crate) fn carry(&mut self, column: Column) {
        let Some(Stop::Pane(n)) = self.target() else {
            return;
        };
        let Columns { main, side } = layout::order(self);
        let (mut from, mut to, source) = match column {
            Column::Main => (side, main, Column::Side),
            Column::Side => (main, side, Column::Main),
        };
        let Some(at) = from.iter().position(|p| *p == n) else {
            return;
        };
        from.remove(at);
        to.push(n);
        let ids = |order: &[usize]| -> Vec<_> {
            order.iter().map(|p| self.panes[*p].id.clone()).collect()
        };
        let (from, to) = (ids(&from), ids(&to));
        self.arranged(|a| {
            a.rank(source, &from);
            a.rank(column, &to);
        });
        self.follow(n);
    }

    /// Gives the target pane one step more or less of its column's height, when it shares the
    /// column with another pane.
    pub(crate) fn grow(&mut self, change: Change) {
        let Some(Stop::Pane(n)) = self.target() else {
            return;
        };
        let Placement::Fits(areas) = layout::place(self.area, self) else {
            return;
        };
        let Some(&(_, area)) = areas.panes.iter().find(|(p, _)| *p == n) else {
            return;
        };
        let room = [areas.main, areas.side]
            .into_iter()
            .find(|column| column.intersects(area))
            .unwrap_or_default();
        let sharing = areas.panes.iter().filter(|(_, a)| room.intersects(*a));
        if sharing.count() < 2 {
            return;
        }
        let id = self.panes[n].id.clone();
        let said = self
            .arrangement
            .pane(&id)
            .map_or(Said::Nothing, |w| w.share);
        let share = said.or(Share::near(area.height, room.height)).step(change);
        if said != Said::Is(share) {
            self.arranged(|a| a.wish(&id, |w| w.share = Said::Is(share)));
        }
    }

    /// Makes the side column one step wider or narrower, while there is one.
    pub(crate) fn widen(&mut self, change: Change) {
        let Placement::Fits(areas) = layout::place(self.area, self) else {
            return;
        };
        if areas.side.is_empty() {
            return;
        }
        let width = self.area.width;
        let said = self.arrangement.side;
        let usual = Width::near(layout::side(width, Said::Nothing), width);
        let next = said.or(usual).step(change);
        if said != Said::Is(next) {
            self.arranged(|a| a.side = Said::Is(next));
        }
    }

    /// Puts the screen back as it is when the owner has said nothing.
    pub(crate) fn reset(&mut self) {
        self.arranged(|a| *a = Arrangement::default());
    }

    /// The place the arranging keys act on.
    fn target(&self) -> Option<Stop> {
        match &self.focus {
            Focus::List { row, .. } => layout::rows(self).get(*row).map(|r| r.stop),
            focus => match focus.stop(&self.panes) {
                Stop::Input => None,
                stop => Some(stop),
            },
        }
    }

    pub(crate) fn hidden(&self, stop: Stop) -> bool {
        let visibility = match stop {
            Stop::Pane(n) => self.arrangement.visibility(&self.panes[n].id),
            Stop::Conversation => self.arrangement.conversation,
            Stop::Input => Visibility::Shown,
        };
        visibility == Visibility::Hidden
    }

    /// Shows a hidden place or hides a shown one.
    fn flip(&mut self, stop: Stop) {
        let flipped = match self.hidden(stop) {
            true => Visibility::Shown,
            false => Visibility::Hidden,
        };
        match stop {
            Stop::Pane(n) => {
                let id = self.panes[n].id.clone();
                self.arranged(|a| a.wish(&id, |w| w.visibility = flipped));
            }
            Stop::Conversation => self.arranged(|a| a.conversation = flipped),
            Stop::Input => {}
        }
    }

    /// Changes the arrangement, which ends a zoom first.
    fn arranged(&mut self, change: impl FnOnce(&mut Arrangement)) {
        self.zoom = self.ended();
        change(&mut self.arrangement);
        self.settle();
    }
}
