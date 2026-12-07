use std::cell::RefCell;

use crate::bindings::exports::quack::feedback::reads::{
    Account, Comment, Draft, Guest, Number, Observation, Piece, Read, Refusal,
};
use crate::ledger::Ledger;
use crate::valid::{Text, Valid};

thread_local! {
    static STATE: RefCell<Ledger> = RefCell::new(Ledger::default());
}

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

impl Guest for Component {
    fn shown(piece: Piece) {
        STATE.with_borrow_mut(|l| l.shown(piece));
    }

    fn give(piece: Piece, lines: u32, draft: Draft) -> Result<Read, Refusal> {
        let draft = Valid::new(draft, lines)?;
        Ok(STATE.with_borrow_mut(|l| l.give(piece, draft)))
    }

    fn confirm(number: Number) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|l| l.confirm(number))
    }

    fn dismiss(number: Number, reason: Option<String>) -> Result<(), Refusal> {
        let reason = reason.as_deref().and_then(Text::new);
        STATE.with_borrow_mut(|l| l.dismiss(number, reason))
    }

    fn restore(number: Number) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|l| l.restore(number))
    }

    fn awaiting(number: Number) -> Result<Observation, Refusal> {
        STATE.with_borrow_mut(|l| l.awaiting(number))
    }

    fn fulfil(number: Number, finding: u32) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|l| l.fulfil(number, finding))
    }

    fn hear(comments: Vec<Comment>) -> Vec<Observation> {
        STATE.with_borrow_mut(|l| l.hear(comments))
    }

    fn accounts() -> Vec<Account> {
        STATE.with_borrow(|l| l.accounts())
    }

    fn heard() -> Vec<Observation> {
        STATE.with_borrow(Ledger::heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::feedback::reads::{Kind, State};
    use crate::bindings::quack::workspace::files::Span;
    use crate::valid::tests::{draft, point};

    fn piece() -> Piece {
        Piece {
            span: Span {
                path: "a.rs".into(),
                first: 1,
                last: 9,
            },
            title: "the fold".into(),
        }
    }

    #[test]
    fn a_blank_overall_is_refused_before_it_reaches_the_ledger() {
        assert_eq!(
            Component::give(piece(), 10, draft(" ", Vec::new())),
            Err(Refusal::BlankOverall)
        );
        assert_eq!(Component::accounts(), []);
    }

    #[test]
    fn a_blank_reason_counts_as_none() {
        let given = Component::give(
            piece(),
            10,
            draft("Fine.", vec![point(2, 2, Kind::Nit, "a")]),
        )
        .unwrap();
        let number = given.observations[0].number;
        Component::dismiss(number, Some("  ".into())).unwrap();
        let read = Component::accounts().remove(0).read.unwrap();
        assert_eq!(read.observations[0].state, State::Dismissed(None));
    }
}
