use std::sync::{Arc, Mutex, PoisonError};

use host::Delta;

use super::{Fault, Kind, Order, Pointed, Report, Selected};

/// A follower for tests: it records each order, as a line, and answers as it is told to.
#[derive(Clone)]
pub(crate) struct Script {
    kind: Kind,
    state: Arc<Mutex<State>>,
}

struct State {
    sent: Vec<String>,
    fault: Option<Fault>,
    selected: Selected,
    pointed: Pointed,
}

impl Script {
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            state: Arc::new(Mutex::new(State {
                sent: Vec::new(),
                fault: None,
                selected: Selected::Nothing,
                pointed: Pointed::Nothing,
            })),
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    pub(crate) fn name(&self) -> String {
        match self.kind {
            Kind::Known(editor) => editor.to_string(),
            Kind::Template => "the scripted editor".into(),
        }
    }

    /// The orders carried out or refused so far, one line each, shared by every clone.
    pub(crate) fn sent(&self) -> Vec<String> {
        self.with(|state| state.sent.clone())
    }

    /// Refuses every order from now on with `fault`, or carries them out again with `None`.
    pub(crate) fn fail(&self, fault: Option<Fault>) {
        self.with(|state| state.fault = fault);
    }

    /// Answers a question for the selection with `selected` from now on.
    pub(crate) fn select(&self, selected: Selected) {
        self.with(|state| state.selected = selected);
    }

    /// Answers a question for the name at point with `pointed` from now on.
    pub(crate) fn point(&self, pointed: Pointed) {
        self.with(|state| state.pointed = pointed);
    }

    pub(super) fn probe(&self) -> Result<(), Fault> {
        self.with(|state| state.fault.clone().map_or(Ok(()), Err))
    }

    pub(super) fn carry(&self, order: &Order) -> Result<Report, Fault> {
        self.with(|state| {
            state.sent.push(line(order));
            if let Some(fault) = &state.fault {
                return Err(fault.clone());
            }
            Ok(match order {
                Order::Select(want) => Report::Selected(*want, state.selected.clone()),
                Order::Point => Report::Pointed(state.pointed.clone()),
                Order::Show(..) | Order::Mark(..) | Order::Clear | Order::Visit(_) => Report::Done,
            })
        })
    }

    fn with<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn line(order: &Order) -> String {
    match order {
        Order::Show(piece, marks) => {
            let changed = match marks.delta {
                Delta::Unchanged => "",
                _ => ", changed",
            };
            format!(
                "show {}:{}-{} {}{changed}",
                piece.span.path, piece.span.first, piece.span.last, piece.title
            )
        }
        Order::Mark(piece, marks) => format!("mark {} {:?}", piece.span.path, marks.old),
        Order::Clear => "clear".into(),
        Order::Visit(piece) => format!("visit {}:{}", piece.span.path, piece.span.first),
        Order::Select(_) => "select".into(),
        Order::Point => "point".into(),
    }
}
