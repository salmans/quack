//! A second look: what became of each finding of an earlier review's batch, as the agent found
//! the code afterwards.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::bindings::exports::quack::skill::session::Effect;
use crate::bindings::quack::skill::view::Tone;
use crate::inner::Inner;
use crate::pick::{Listing, Verb};
use crate::refusal::Refusal;
use crate::review::Review;
use crate::view;
use kit::types::Span;

/// How far the code now does what a finding asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Done {
    /// Nothing of it is done.
    Untouched,
    /// Some of it is done, or it is done in a way that leaves the problem.
    Partly,
    /// It is done.
    Fixed,
}

impl Done {
    fn word(self) -> &'static str {
        match self {
            Self::Untouched => "untouched",
            Self::Partly => "partly fixed",
            Self::Fixed => "fixed",
        }
    }
}

/// A finding of the earlier batch with what became of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) name: String,
    pub(crate) site: Span,
    pub(crate) done: Done,
    pub(crate) note: String,
}

/// How many findings stand at each verdict, as a sentence lists them.
pub(crate) fn counts(verdicts: &[Verdict]) -> String {
    let count = |done| verdicts.iter().filter(|v| v.done == done).count();
    let all = [Done::Fixed, Done::Partly, Done::Untouched];
    let said: Vec<String> = all
        .into_iter()
        .map(|done| format!("{} {}", count(done), done.word()))
        .collect();
    view::listed(&said.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The second-look pane: the findings not fixed first.
pub(crate) struct Looks;

/// A verdict with its number in the report.
pub(crate) struct Row(usize, Verdict);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Open;

impl Verb for Open {
    fn name(&self) -> &'static str {
        "open"
    }
}

impl Listing for Looks {
    const PANE: &'static str = "look";
    const TITLE: &'static str = "Second look";
    type Subject = Row;
    type Verb = Open;

    fn subjects(inner: &impl Inner) -> Vec<Row> {
        let verdicts = inner.verdicts(|verdicts| verdicts.clone());
        let mut rows: Vec<Row> = (1..).zip(verdicts).map(|(n, v)| Row(n, v)).collect();
        rows.sort_by_key(|Row(number, verdict)| (verdict.done, *number));
        rows
    }

    fn tally(rows: &[Row]) -> String {
        let fixed = rows.iter().filter(|Row(_, v)| v.done == Done::Fixed);
        format!("{}/{}", fixed.count(), rows.len())
    }

    fn id(Row(number, _): &Row) -> String {
        number.to_string()
    }

    fn label(Row(_, verdict): &Row) -> String {
        format!("{} · {}", verdict.name, verdict.done.word())
    }

    fn detail(Row(_, verdict): &Row) -> Vec<String> {
        vec![verdict.note.clone(), view::place(&verdict.site)]
    }

    fn tone(Row(_, verdict): &Row) -> Tone {
        match verdict.done {
            Done::Untouched | Done::Partly => Tone::Pending,
            Done::Fixed => Tone::Settled,
        }
    }

    fn depth(_: &Row) -> u8 {
        0
    }

    fn offers(_: &Row) -> Vec<Open> {
        vec![Open]
    }

    fn apply(
        Open: Open,
        Row(_, verdict): Row,
        _: &mut Review,
        _: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        Ok(vec![Effect::Edit(verdict.site)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::skill::session::{Action, Pick};
    use crate::bindings::quack::skill::view::Body;
    use crate::fake::{Fake, ready, sketch};
    use crate::tools;

    const REPORT: &str = r#"{"findings": [
        {"name": "Name the error", "path": "a.rs", "first": 4, "last": 6, "state": "fixed",
         "note": "The error has a type now."},
        {"name": "Bound the loop", "path": "a.rs", "first": 20, "last": 22, "state": "untouched",
         "note": "The loop still has no bound."},
        {"name": "Split the fold", "path": "b.rs", "first": 1, "last": 9, "state": "partly",
         "note": "The fold is split but both halves still share the flag."}]}"#;

    #[test]
    fn a_second_look_lists_the_findings_not_fixed_first_and_opens_each() {
        let (fake, mut review) = (Fake::walking(), Review::default());
        assert!(
            review
                .view(&fake)
                .panes
                .iter()
                .all(|pane| pane.id != "look")
        );
        let reply = ready(tools::call(&fake, review.terms(), "second_look", REPORT)).unwrap();
        assert_eq!(
            review.hear(&fake, reply),
            "The owner sees your second look in a pane of its own: 1 fixed, 1 partly fixed and \
             1 untouched."
        );
        let view = review.view(&fake);
        let pane = view.panes.iter().find(|pane| pane.id == "look").unwrap();
        let Body::Items(outline) = &pane.body else {
            panic!("items expected");
        };
        let labels: Vec<&str> = outline.items.iter().map(|item| &*item.label).collect();
        assert_eq!(
            labels,
            [
                "Bound the loop · untouched",
                "Split the fold · partly fixed",
                "Name the error · fixed"
            ]
        );
        assert_eq!(outline.tally, "1/3");
        let pick = Pick {
            pane: "look".into(),
            item: "2".into(),
            verb: "open".into(),
        };
        let effects = review.act(&fake, Action::Picked(pick)).unwrap();
        assert!(matches!(&effects[..], [Effect::Edit(span)] if span.first == 20));
    }

    #[test]
    fn asking_for_a_second_look_points_the_agent_at_the_batch_there_is() {
        let ask = |fake: &Fake| {
            let mut review = Review::default();
            let action = Action::Command("second-look".into());
            let effects = review.act(fake, action).unwrap();
            let [Effect::Tell(told)] = &effects[..] else {
                panic!("{effects:?}");
            };
            told.clone()
        };
        let kept = ask(&Fake::default());
        assert!(kept.contains(".quack/batch.md") && kept.contains("propose a plan"));
        let own = ask(&Fake::walking().with(sketch(1, "a")));
        assert!(own.contains("call where_we_are") && own.contains("with refer"));
    }

    #[test]
    fn ending_keeps_a_batch_with_findings_and_the_closing_card_counts_the_second_look() {
        let end = |fake: &Fake| {
            let mut review = Review::default();
            review.act(fake, Action::Command("end".into())).unwrap()
        };
        assert_eq!(end(&Fake::walking()), [Effect::End]);
        let kept = end(&Fake::walking().with(sketch(1, "a")));
        assert!(
            matches!(&kept[..], [Effect::Keep(document), Effect::End] if document.name == "batch.md")
        );
        let (fake, review) = (Fake::finished(), Review::default());
        ready(tools::call(&fake, review.terms(), "second_look", REPORT)).unwrap();
        let view = review.view(&fake);
        let done = view.panes.iter().find(|pane| pane.id == "summary").unwrap();
        let Body::Prose(text) = &done.body else {
            panic!("prose expected");
        };
        assert!(
            text.ends_with("\nThe second look: 1 fixed, 1 partly fixed and 1 untouched."),
            "{text}"
        );
    }

    #[test]
    fn a_challenge_sends_the_aide_to_argue_the_other_side() {
        use crate::bindings::quack::feedback::reads::Kind;
        let point = (4, 4, Kind::Concern, "It ignores errors.");
        let fake = Fake::walking().shown(1, 9).read("A doubt.", &[point]);
        let ask = |line: &str| {
            let mut review = Review::default();
            let effects = review.act(&fake, Action::Command(line.into())).unwrap();
            let [Effect::Ask(asked)] = &effects[..] else {
                panic!("{effects:?}");
            };
            asked.clone()
        };
        let one = ask("challenge 1");
        assert!(
            one.starts_with(
                "The owner asks for a second opinion on a concern of the review agent's, on \
                 a.rs:4: \"It ignores errors.\""
            ),
            "{one}"
        );
        let read = ask("challenge");
        assert!(
            read.contains("read of \"") && read.contains("\"A doubt.\""),
            "{read}"
        );
        assert!(
            read.contains("a concern on a.rs:4: It ignores errors."),
            "{read}"
        );
    }
}
