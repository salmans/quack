//! Your call first: while it is on, the agent's read of a piece stays hidden until the owner has
//! said what they make of the piece, or asks to see it.

use crate::bindings::exports::quack::skill::session::{Enter, Item, Outline, Tone};
use crate::bindings::quack::workspace::files::Span;
use crate::pace;

/// Whether the owner reads each piece before the agent's read of it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Blind {
    #[default]
    Off,
    /// On, with the piece whose read the owner has seen, if they have seen one.
    On(Option<Span>),
}

/// What the owner asks of the setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    On,
    Off,
}

/// What a remark is to a piece whose read is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Remarked {
    /// Nothing is hidden, or the remark only moves the walk on.
    Usual,
    /// A question, which the agent answers without giving its read away.
    Asking,
    /// The owner's own read of the piece, which shows the agent's.
    Called,
}

/// What the feedback box lists in place of a read that is hidden.
pub(crate) fn waiting() -> Outline {
    Outline {
        items: vec![Item {
            id: "call".into(),
            label: "Your call first.".into(),
            detail: vec![
                "Say what you make of this piece, and the agent's read shows beside yours.".into(),
                "/reveal shows it without that.".into(),
            ],
            tone: Tone::Pending,
            depth: 0,
            verbs: Vec::new(),
            enter: Enter::Choose,
        }],
        tally: "hidden".into(),
    }
}

impl Blind {
    /// Whether the read of `piece` is hidden from the owner.
    pub(crate) fn hides(&self, piece: Option<&Span>) -> bool {
        match (self, piece) {
            (Self::On(seen), Some(piece)) => seen.as_ref() != Some(piece),
            (Self::On(_), None) | (Self::Off, _) => false,
        }
    }

    /// Shows the read of `piece`, when it is hidden; says whether it was.
    pub(crate) fn reveal(&mut self, piece: Option<&Span>) -> bool {
        let hidden = self.hides(piece);
        if hidden {
            *self = Self::On(piece.cloned());
        }
        hidden
    }

    /// Takes a remark made while `piece` is on screen, and shows its read if the remark is the
    /// owner's own.
    pub(crate) fn remarked(&mut self, piece: Option<&Span>, text: &str) -> Remarked {
        if !self.hides(piece) || pace::passing(text) {
            return Remarked::Usual;
        }
        if text.contains('?') {
            return Remarked::Asking;
        }
        self.reveal(piece);
        Remarked::Called
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::skill::session::{Action, Effect, Remark};
    use crate::bindings::quack::feedback::reads::Kind;
    use crate::fake::{Fake, span};
    use crate::review::Review;

    #[test]
    fn a_read_is_hidden_until_the_owner_says_theirs_and_a_question_keeps_it_hidden() {
        let (fold, end) = (span("a.rs", 1, 9), span("a.rs", 10, 12));
        let mut blind = Blind::On(None);
        assert!(blind.hides(Some(&fold)));
        assert!(!blind.hides(None));
        assert_eq!(blind.remarked(Some(&fold), "next"), Remarked::Usual);
        assert_eq!(
            blind.remarked(Some(&fold), "What calls this?"),
            Remarked::Asking
        );
        assert!(blind.hides(Some(&fold)));
        assert_eq!(
            blind.remarked(Some(&fold), "It drops the error."),
            Remarked::Called
        );
        assert!(!blind.hides(Some(&fold)));
        assert_eq!(
            blind.remarked(Some(&fold), "And it leaks."),
            Remarked::Usual
        );
        assert!(blind.hides(Some(&end)));
        assert!(blind.reveal(Some(&end)));
        assert!(!blind.reveal(Some(&end)));
        assert!(!Blind::Off.hides(Some(&fold)));
    }

    fn command(review: &mut Review, fake: &Fake, line: &str) -> Vec<Effect> {
        review.act(fake, Action::Command(line.into())).unwrap()
    }

    fn say(review: &mut Review, fake: &Fake, text: &str) -> String {
        let remark = Remark {
            text: text.into(),
            about: None,
        };
        let effects = review.act(fake, Action::Said(remark)).unwrap();
        let [Effect::Tell(told)] = &effects[..] else {
            panic!("{effects:?}");
        };
        told.clone()
    }

    fn feedback(review: &Review, fake: &Fake) -> String {
        let view = review.view(fake);
        let pane = view.panes.iter().find(|pane| pane.id == "feedback");
        format!("{pane:?}")
    }

    fn read(fake: Fake, first: u32, last: u32) -> Fake {
        let point = (first, first, Kind::Concern, "It ignores errors.");
        fake.shown(first, last).read("A doubt.", &[point])
    }

    #[test]
    fn the_owners_call_shows_the_agents_read_and_asks_the_agent_to_compare() {
        let (fake, mut review) = (read(Fake::walking(), 1, 9), Review::default());
        assert!(feedback(&review, &fake).contains("A doubt."));
        command(&mut review, &fake, "blind on");
        assert!(feedback(&review, &fake).contains("A doubt."));
        let fake = read(fake, 10, 12);
        let hidden = feedback(&review, &fake);
        assert!(hidden.contains("Your call first.") && !hidden.contains("A doubt."));
        let told = say(&mut review, &fake, "Who calls this?");
        assert!(told.starts_with("[tool] From here on the owner reads each piece"));
        assert!(told.contains("\n[tool] The owner has not seen your read of this piece yet"));
        assert!(feedback(&review, &fake).contains("Your call first."));
        let told = say(&mut review, &fake, "It swallows the error.");
        assert!(told.starts_with("[tool] The owner said what follows before seeing your read"));
        assert!(told.ends_with("It swallows the error."), "{told}");
        assert!(feedback(&review, &fake).contains("A doubt."));
        assert_eq!(say(&mut review, &fake, "Also slow."), "Also slow.");
    }

    #[test]
    fn reveal_shows_a_hidden_read_and_blind_off_shows_every_read() {
        let (fake, mut review) = (Fake::walking(), Review::default());
        command(&mut review, &fake, "blind on");
        let fake = read(fake, 1, 9);
        assert!(feedback(&review, &fake).contains("Your call first."));
        assert_eq!(command(&mut review, &fake, "reveal"), []);
        assert!(feedback(&review, &fake).contains("A doubt."));
        let [Effect::Notice(said)] = &command(&mut review, &fake, "reveal")[..] else {
            panic!("a notice expected");
        };
        assert!(said.starts_with("No read is hidden"));
        let fake = read(fake, 10, 12);
        assert!(feedback(&review, &fake).contains("Your call first."));
        command(&mut review, &fake, "blind off");
        assert!(feedback(&review, &fake).contains("A doubt."));
    }

    #[test]
    fn a_word_that_moves_on_leaves_the_read_hidden_and_is_no_call() {
        let (fake, mut review) = (Fake::walking(), Review::default());
        command(&mut review, &fake, "blind on");
        let fake = read(fake, 1, 9);
        let told = say(&mut review, &fake, "go on");
        assert!(!told.contains("before seeing your read"), "{told}");
        assert!(feedback(&review, &fake).contains("Your call first."));
    }
}
