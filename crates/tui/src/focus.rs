use crate::board::{Board, PaneId, Shown};
use crate::layout::Stop;

/// The pane the owner's keys go to, with what is under way there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    Code {
        pane: PaneId,
        mark: Mark,
    },
    Items {
        pane: PaneId,
        verbs: Verbs,
    },
    Prose {
        pane: PaneId,
    },
    Conversation,
    Input,
    /// The pane list, open over the screen on its selected row, with the focus it was opened from.
    List {
        row: usize,
        back: Box<Focus>,
    },
}

/// What is under way in a code pane: a range of lines being marked, from the row where marking
/// began to the cursor, or a name of the cursor's line pointed at, counted among its names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Off,
    From(usize),
    Name(usize),
}

/// Whether the selected item's verbs are open, and which one is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verbs {
    Closed,
    Open(usize),
}

/// What the hint line and the jump keys call the conversation and the input line.
pub(crate) const CONVERSATION: &str = "conversation";
pub(crate) const INPUT: &str = "input";
/// What the hint line and the pane list's box call the list.
pub(crate) const PANES: &str = "panes";

impl Focus {
    pub(crate) fn on(stop: Stop, panes: &[Shown]) -> Self {
        match stop {
            Stop::Pane(n) => {
                let Some(shown) = panes.get(n) else {
                    return Focus::Input;
                };
                let pane = shown.id.clone();
                match shown.board {
                    Board::Code(_) => Focus::Code {
                        pane,
                        mark: Mark::Off,
                    },
                    Board::Items(_) => Focus::Items {
                        pane,
                        verbs: Verbs::Closed,
                    },
                    Board::Prose(_) => Focus::Prose { pane },
                }
            }
            Stop::Conversation => Focus::Conversation,
            Stop::Input => Focus::Input,
        }
    }

    /// Where focus rests; the input line while the pane list is open over the screen.
    pub(crate) fn stop(&self, panes: &[Shown]) -> Stop {
        match self.pane() {
            Some(id) => panes
                .iter()
                .position(|p| p.id == *id)
                .map_or(Stop::Input, Stop::Pane),
            None if *self == Focus::Conversation => Stop::Conversation,
            None => Stop::Input,
        }
    }

    /// What the owner calls where the focus is: a pane's title, the conversation or the input.
    pub(crate) fn name<'a>(&self, panes: &'a [Shown]) -> &'a str {
        if let Focus::List { .. } = self {
            return PANES;
        }
        match self.stop(panes) {
            Stop::Pane(n) => panes.get(n).map_or(INPUT, |p| p.title.as_str()),
            Stop::Conversation => CONVERSATION,
            Stop::Input => INPUT,
        }
    }

    pub(crate) fn pane(&self) -> Option<&PaneId> {
        match self {
            Focus::Code { pane, .. } | Focus::Items { pane, .. } | Focus::Prose { pane } => {
                Some(pane)
            }
            Focus::Conversation | Focus::Input | Focus::List { .. } => None,
        }
    }

    /// The focus the pane list was opened from while it is open, else this one.
    pub(crate) fn resting(&self) -> &Focus {
        match self {
            Focus::List { back, .. } => back,
            focus => focus,
        }
    }

    /// The focus after the view changed: kept when its pane is still there as the same kind, else the input line.
    pub(crate) fn kept(self, panes: &[Shown]) -> Self {
        let board = self
            .pane()
            .and_then(|id| panes.iter().find(|p| p.id == *id))
            .map(|p| &p.board);
        match (self, board) {
            (focus @ (Focus::Conversation | Focus::Input), _) => focus,
            (Focus::List { row, back }, _) => Focus::List {
                row,
                back: Box::new(back.kept(panes)),
            },
            (focus @ Focus::Code { .. }, Some(Board::Code(_)))
            | (focus @ Focus::Prose { .. }, Some(Board::Prose(_))) => focus,
            (Focus::Items { pane, verbs }, Some(Board::Items(items))) => {
                let open = items.current().map_or(0, |i| i.verbs.len());
                let verbs = match verbs {
                    Verbs::Open(n) if n < open => verbs,
                    _ => Verbs::Closed,
                };
                Focus::Items { pane, verbs }
            }
            _ => Focus::Input,
        }
    }
}
