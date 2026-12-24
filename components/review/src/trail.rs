//! The stack of what the owner dug through, as a pane: the walk's piece, then each reference laid
//! over it, the last of which is on screen.

use crate::ahead;
use crate::bindings::exports::quack::skill::session::Effect;
use crate::bindings::quack::skill::view::{Enter, Tone};
use crate::command::Steps;
use crate::inner::Inner;
use crate::pick::{Listing, Verb};
use crate::refusal::Refusal;
use crate::review::Review;
use crate::view::{self, Spot};

/// One thing of the stack: how many references lie over it, its title, and where its lines are
/// when it has any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    over: u32,
    number: usize,
    title: String,
    place: Option<String>,
}

/// The stack pane, which is there while something was dug into.
pub(crate) struct Stack;

/// What the owner may do to a frame under the one on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Return;

impl Verb for Return {
    fn name(&self) -> &'static str {
        "go back"
    }
}

impl Listing for Stack {
    const PANE: &'static str = "trail";
    const TITLE: &'static str = "Stack";
    type Subject = Frame;
    type Verb = Return;

    fn subjects(inner: &impl Inner) -> Vec<Frame> {
        let spot = Spot::read(inner);
        let trail = &spot.position.trail;
        if trail.is_empty() || ahead::shown(inner).is_some() {
            return Vec::new();
        }
        let walk = spot.position.piece.as_ref();
        let walk = match walk {
            Some(piece) => (piece.title.clone(), Some(view::place(&piece.span))),
            None => (view::WALK.to_owned(), None),
        };
        let dug = trail.iter();
        let dug =
            dug.map(|reference| (reference.title.clone(), Some(view::place(&reference.span))));
        let all: Vec<_> = [walk].into_iter().chain(dug).collect();
        let deep = all.len();
        let frames = all
            .into_iter()
            .enumerate()
            .map(|(at, (title, place))| Frame {
                over: u32::try_from(deep - 1 - at).unwrap_or(u32::MAX),
                number: at + 1,
                title,
                place,
            });
        frames.collect()
    }

    /// How deep the stack is over the walk's piece.
    fn tally(frames: &[Frame]) -> String {
        frames.len().saturating_sub(1).to_string()
    }

    fn id(frame: &Frame) -> String {
        frame.number.to_string()
    }

    fn label(frame: &Frame) -> String {
        format!("{}. {}", frame.number, frame.title)
    }

    fn detail(frame: &Frame) -> Vec<String> {
        frame.place.iter().cloned().collect()
    }

    fn tone(frame: &Frame) -> Tone {
        match frame.over {
            0 => Tone::Pending,
            _ => Tone::Settled,
        }
    }

    // Each thing dug into sits under the one it was dug into from.
    fn depth(frame: &Frame) -> u8 {
        u8::try_from(frame.number - 1).unwrap_or(u8::MAX).min(3)
    }

    fn offers(frame: &Frame) -> Vec<Return> {
        match frame.over {
            0 => Vec::new(),
            _ => vec![Return],
        }
    }

    // A frame is gone back to at once: the pane is for moving through the stack.
    fn enter(_: &Frame) -> Enter {
        Enter::First
    }

    fn apply(
        Return: Return,
        frame: Frame,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        review.back(inner, Steps::Some(frame.over))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;
    use crate::inner::Walk;

    #[test]
    fn the_stack_lists_the_piece_and_what_lies_over_it_and_goes_back_to_any_of_them() {
        assert!(Stack::subjects(&Fake::walking().shown(4, 9)).is_empty());
        let fake =
            Fake::walking()
                .shown(4, 9)
                .referred("c.rs", 2, 6)
                .dug("b.rs", 1, 3, "Ledger::apply");
        let frames = Stack::subjects(&fake);
        let labels: Vec<String> = frames.iter().map(Stack::label).collect();
        assert_eq!(labels, ["1. the fold", "2. the caller", "3. Ledger::apply"]);
        assert_eq!(Stack::detail(&frames[1]), ["c.rs:2-6"]);
        assert_eq!(Stack::tally(&frames), "2");
        assert_eq!(Stack::tone(&frames[2]), Tone::Pending);
        assert!(Stack::offers(&frames[2]).is_empty());
        let mut review = Review::default();
        Stack::apply(Return, frames[0].clone(), &mut review, &fake).unwrap();
        assert_eq!(fake.position().trail, []);
    }
}
