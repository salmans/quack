//! Opens the next planned stop the moment the owner moves on, while the agent has yet to take its
//! turn. It is a reference laid over the screen, so the walk does not change and the agent stays
//! free to show anything else, which takes its place.

use crate::bindings::exports::quack::skill::session::Action;
use crate::bindings::quack::walk::walker::{self, Progress, Reference, Stage, Whereabouts};
use crate::change;
use crate::command::Command;
use crate::inner::Inner;
use crate::pace;
use crate::stops::Stop;
use crate::view::{self, Spot};
use kit::types::Span;

/// A stop as it was opened: its lines, cut to the longest piece allowed, with what the plan says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ahead {
    pub(crate) span: Span,
    pub(crate) what: String,
    why: String,
}

impl Ahead {
    pub(crate) fn notice(&self) -> String {
        format!(
            "Next is {}, {}: {}",
            self.what,
            view::place(&self.span),
            self.why
        )
    }

    pub(crate) fn news(&self) -> String {
        format!(
            "[tool] While they wait for you, the code pane previews a place from your plan: \
             \"{}\", lines {} to {} of {}. A preview changes nothing: it is not shown or walked, \
             and you choose what comes next as you always do. Call show even for these lines.",
            self.what, self.span.first, self.span.last, self.span.path
        )
    }
}

/// Whether the owner asks for the next piece, by a command or in words.
fn onward(action: &Action) -> bool {
    match action {
        Action::Command(line) => matches!(Command::parse(line), Ok(Command::Next)),
        Action::Said(remark) => remark.about.is_none() && pace::onward(&remark.text),
        _ => false,
    }
}

/// The preview on screen, while nothing is dug into from it.
pub(crate) fn shown(inner: &impl Inner) -> Option<Ahead> {
    let ahead = inner.stops(|stops| stops.ahead.clone())?;
    match inner.position().trail.as_slice() {
        [only] if only.span == ahead.span => Some(ahead),
        _ => None,
    }
}

/// The first stop not yet shown or skipped, in the file the walk is in or in a later one.
fn next(inner: &impl Inner) -> Option<(String, Stop)> {
    let spot = Spot::read(inner);
    let sections = spot.parts().iter().flat_map(|part| &part.sections);
    let left = sections.filter(|s| matches!(s.progress, Progress::Current | Progress::Pending));
    left.into_iter().find_map(|section| {
        let skipped = |stop: &Stop| {
            let mut skims = section.skims.iter();
            skims.any(|skim| skim.first <= stop.first && stop.last <= skim.last)
        };
        let mut waiting = unshown(inner, &section.path).into_iter();
        let stop = waiting
            .find(|stop| !skipped(stop) && inner.stops(|stops| stops.keeps(&section.path, stop)))?;
        Some((section.path.clone(), stop))
    })
}

/// The stops picked in the file at `path` that no piece shown has met.
pub(crate) fn unshown(inner: &impl Inner, path: &str) -> Vec<Stop> {
    let shown: Vec<_> = inner.accounts().into_iter().map(|a| a.piece.span).collect();
    let met = |stop: &Stop| {
        shown
            .iter()
            .any(|span| span.path == path && stop.meets(span))
    };
    let stops = inner.stops(|stops| stops.of(path).to_vec());
    stops.into_iter().filter(|stop| !met(stop)).collect()
}

/// Opens the next stop when the action asks for it. While a preview still waits for the agent, or
/// when the stop cannot be opened, the agent moves the walk on alone.
pub(crate) async fn open(inner: &impl Inner, action: &Action) -> Option<Ahead> {
    if !onward(action) || inner.position().stage != Stage::Walking || shown(inner).is_some() {
        return None;
    }
    let (path, stop) = next(inner)?;
    let mut ahead = Ahead {
        span: Span {
            path,
            first: stop.first,
            last: stop.last,
        },
        what: stop.what,
        why: stop.why,
    };
    if !inner.position().trail.is_empty() {
        inner.surface().ok()?;
    }
    if let Err(refusal) = lay(inner, &ahead).await {
        let walker::Refusal::TooLong(most) = refusal else {
            return None;
        };
        ahead.span.last = ahead.span.first + most.saturating_sub(1);
        lay(inner, &ahead).await.ok()?;
    }
    inner.stops(|stops| stops.ahead = Some(ahead.clone()));
    change::mark(inner).await;
    Some(ahead)
}

async fn lay(inner: &impl Inner, ahead: &Ahead) -> Result<(), walker::Refusal> {
    let reference = Reference {
        span: ahead.span.clone(),
        title: ahead.what.clone(),
    };
    inner.refer(reference, Whereabouts::Workspace).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::skill::session::{Effect, Remark};
    use crate::bindings::quack::skill::view::Body;
    use crate::fake::{Fake, ready, span};
    use crate::inner::{Picked, Walk};
    use crate::review::{Review, go};
    use crate::stops::Weight;
    use crate::tools;

    fn stop(first: u32, last: u32, what: &str) -> Stop {
        Stop {
            first,
            last,
            what: what.into(),
            why: "It decides.".into(),
            weight: Weight::Key,
        }
    }

    /// At a.rs with its first of two stops shown and read, one stop in b.rs and one in c.rs.
    fn walking() -> Fake {
        let fake = Fake::walking();
        fake.stops(|stops| {
            stops.set(vec![
                (
                    "a.rs".into(),
                    vec![stop(1, 9, "the fold"), stop(20, 30, "the end")],
                ),
                ("b.rs".into(), vec![stop(5, 8, "the caller")]),
                ("c.rs".into(), vec![stop(1, 3, "the host")]),
            ]);
        });
        fake.shown(1, 9).read("Fine.", &[])
    }

    fn act(review: &mut Review, fake: &Fake, action: Action) -> Vec<Effect> {
        let found = ready(go(fake, &action)).unwrap();
        review.after(fake, action, found).unwrap()
    }

    fn say(review: &mut Review, fake: &Fake, text: &str) -> Vec<Effect> {
        let remark = Remark {
            text: text.into(),
            about: None,
        };
        act(review, fake, Action::Said(remark))
    }

    fn call(review: &mut Review, fake: &Fake, tool: &str, args: &str) -> String {
        let reply = ready(tools::call(fake, review.terms(), tool, args)).unwrap();
        review.hear(fake, reply)
    }

    #[test]
    fn next_previews_the_next_stop_by_word_and_by_command() {
        for action in [
            Action::Command("next".into()),
            Action::Said(Remark {
                text: "okay, next".into(),
                about: None,
            }),
        ] {
            let (fake, mut review) = (walking(), Review::default());
            let effects = act(&mut review, &fake, action);
            let [Effect::Tell(told), Effect::Notice(said)] = &effects[..] else {
                panic!("{effects:?}");
            };
            assert!(told.starts_with("[tool] While they wait"), "{told}");
            assert!(told.ends_with("next"), "{told}");
            assert!(said.contains("the end, a.rs:20-30: It decides."), "{said}");
            let view = review.view(&fake);
            assert_eq!(view.panes[0].title, "Next: the end");
            let Body::Code(code) = &view.panes[0].body else {
                panic!("the first pane is the code");
            };
            assert_eq!((code.span.first, code.span.last), (20, 30));
            assert!(code.trail.is_empty());
            let feedback = view.panes.iter().find(|pane| pane.id == "feedback");
            assert!(!format!("{feedback:?}").contains("Fine."), "{feedback:?}");
        }
    }

    #[test]
    fn a_preview_changes_neither_the_walk_nor_what_the_agent_may_do() {
        let calls = [
            (
                "show",
                r#"{"path": "a.rs", "first": 20, "last": 30, "title": "the end"}"#,
            ),
            (
                "show",
                r#"{"path": "a.rs", "first": 50, "last": 60, "title": "another"}"#,
            ),
            ("skip", r#"{"path": "a.rs", "first": 10, "last": 100}"#),
            ("next_section", "{}"),
            ("feedback", r#"{"overall": "Sound."}"#),
        ];
        for (tool, args) in calls {
            let (plain, previewed) = (walking(), walking());
            let (mut one, mut other) = (Review::default(), Review::default());
            say(&mut other, &previewed, "next");
            assert_eq!(previewed.plan(), plain.plan());
            assert_eq!(previewed.position().piece, plain.position().piece);
            assert_eq!(
                call(&mut one, &plain, tool, args),
                call(&mut other, &previewed, tool, args)
            );
            assert_eq!(previewed.plan(), plain.plan());
            assert_eq!(previewed.position().piece, plain.position().piece);
        }
    }

    #[test]
    fn what_the_agent_shows_takes_the_previews_place() {
        let (fake, mut review) = (walking(), Review::default());
        say(&mut review, &fake, "next");
        call(
            &mut review,
            &fake,
            "show",
            r#"{"path": "a.rs", "first": 50, "last": 60, "title": "another"}"#,
        );
        assert_eq!(shown(&fake), None);
        assert_eq!(review.view(&fake).panes[0].title, "another");
        say(&mut review, &fake, "next");
        assert_eq!(shown(&fake).unwrap().what, "the end");
    }

    #[test]
    fn a_second_next_before_the_agent_shows_anything_leaves_the_preview() {
        let (fake, mut review) = (walking(), Review::default());
        say(&mut review, &fake, "next");
        assert_eq!(
            say(&mut review, &fake, "next"),
            [Effect::Tell("next".into())]
        );
        assert_eq!(shown(&fake).unwrap().what, "the end");
    }

    #[test]
    fn the_preview_passes_what_was_skipped_and_goes_on_to_the_next_file() {
        let (fake, mut review) = (walking(), Review::default());
        fake.skip(span("a.rs", 10, 100), None).unwrap();
        say(&mut review, &fake, "next");
        assert_eq!(shown(&fake).unwrap().span, span("b.rs", 5, 8));
        assert_eq!(fake.position().at.unwrap().section, 0);
    }

    #[test]
    fn a_lighter_depth_previews_only_the_stops_it_keeps() {
        let (fake, mut review) = (walking(), Review::default());
        let host = vec![("c.rs".to_owned(), vec![stop(1, 3, "the host")])];
        fake.stops(|stops| stops.keep(Some(host)));
        say(&mut review, &fake, "next");
        assert_eq!(shown(&fake).unwrap().what, "the host");
    }

    #[test]
    fn a_stop_longer_than_a_piece_previews_its_start() {
        let fake = Fake::walking();
        let long = vec![("a.rs".to_owned(), vec![stop(1, 100, "the whole")])];
        fake.stops(|stops| stops.set(long));
        say(&mut Review::default(), &fake, "next");
        assert_eq!(shown(&fake).unwrap().span, span("a.rs", 1, 80));
    }

    #[test]
    fn a_nod_or_a_question_or_a_plan_that_names_no_stops_opens_nothing() {
        for text in ["yes", "ok", "hold on", "what is next?", "tell me more"] {
            let fake = walking();
            say(&mut Review::default(), &fake, text);
            assert_eq!(shown(&fake), None, "{text}");
        }
        let fake = Fake::walking().shown(1, 9);
        assert_eq!(
            say(&mut Review::default(), &fake, "next"),
            [Effect::Tell("next".into())]
        );
    }
}
