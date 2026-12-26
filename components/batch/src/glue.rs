use std::cell::RefCell;

use crate::batch::Batch;
use crate::bindings::exports::quack::batch::findings::{
    Check, Draft, Finding, Guest, Number, Refusal,
};
use crate::bindings::quack::skill::score::Score;
use crate::text::{Field, Text, Valid};

thread_local! {
    static STATE: RefCell<Batch> = RefCell::new(Batch::default());
}

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

impl Guest for Component {
    fn add(draft: Draft) -> Result<Number, Refusal> {
        let draft = Valid::new(draft)?;
        STATE.with_borrow_mut(|b| b.add(draft))
    }

    fn amend(number: Number, draft: Draft) -> Result<(), Refusal> {
        let draft = Valid::new(draft)?;
        STATE.with_borrow_mut(|b| b.amend(number, draft))
    }

    fn settle(number: Number, premise: u32, check: Check) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|b| b.settle(number, premise, check))
    }

    fn decide(number: Number, question: u32, answer: String) -> Result<(), Refusal> {
        let answer = Text::new(answer, Field::Answer)?;
        STATE.with_borrow_mut(|b| b.decide(number, question, answer))
    }

    fn rate(number: Number, score: Score) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|b| b.rate(number, score))
    }

    fn adopt(number: Number) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|b| b.adopt(number))
    }

    fn set_aside(number: Number, reason: String) -> Result<(), Refusal> {
        let reason = Text::new(reason, Field::Reason)?;
        STATE.with_borrow_mut(|b| b.set_aside(number, reason))
    }

    fn reopen(number: Number) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|b| b.reopen(number))
    }

    fn remove(number: Number) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|b| b.remove(number))
    }

    fn all() -> Vec<Finding> {
        STATE.with_borrow(|b| b.all().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::draft;

    #[test]
    fn blank_draft_is_refused_before_it_reaches_the_batch() {
        assert_eq!(
            Component::add(draft(" ").raw()),
            Err(Refusal::Blank("name".into()))
        );
    }

    #[test]
    fn blank_answer_is_refused() {
        assert_eq!(
            Component::decide(1, 0, " ".into()),
            Err(Refusal::Blank("answer".into()))
        );
    }

    #[test]
    fn blank_reason_is_refused() {
        assert_eq!(
            Component::set_aside(1, String::new()),
            Err(Refusal::Blank("reason".into()))
        );
    }
}
