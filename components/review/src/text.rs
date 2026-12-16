use std::borrow::Cow;
use std::fmt;
use std::num::NonZeroU32;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;

use crate::bindings::quack::batch::findings::{Finding, Number, Question};
use crate::bindings::quack::feedback::reads::{self, Observation};
use crate::inner::{Batch, Reads};
use crate::refusal::Refusal;

/// Trimmed text that is not empty.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct Text(String);

impl JsonSchema for Text {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Text".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "minLength": 1 })
    }
}

impl Text {
    pub(crate) fn new(raw: &str) -> Option<Self> {
        match raw.trim() {
            "" => None,
            trimmed => Some(Self(trimmed.to_owned())),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Text {
    type Error = &'static str;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::new(&raw).ok_or("it is blank, and it needs text")
    }
}

impl From<Text> for String {
    fn from(text: Text) -> Self {
        text.0
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the author of a change reads on one of its lines: text short enough to be read there.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct Comment(Text);

impl Comment {
    /// The most words a comment has, outside its fenced code.
    const MOST: usize = 80;
}

impl JsonSchema for Comment {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Comment".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        Text::json_schema(generator)
    }
}

impl TryFrom<String> for Comment {
    type Error = String;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        let text = Text::try_from(raw)?;
        // Every other stretch between fences is code.
        let words: usize = text
            .as_str()
            .split("```")
            .step_by(2)
            .map(|prose| prose.split_whitespace().count())
            .sum();
        match words <= Self::MOST {
            true => Ok(Self(text)),
            false => Err(format!(
                "it has {words} words, and a comment has at most {}. Keep the problem and the \
                 ask, and leave the rest to rule and design",
                Self::MOST
            )),
        }
    }
}

impl From<Comment> for String {
    fn from(comment: Comment) -> Self {
        comment.0.into()
    }
}

/// Text someone else wrote that ends a sentence of ours: its own closing mark is kept, and a
/// full stop is added only when it has none, so the sentence ends once.
pub(crate) struct Closing<'a>(pub(crate) &'a str);

impl fmt::Display for Closing<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self
            .0
            .trim_end()
            .trim_end_matches([',', ';', ':'])
            .trim_end();
        f.write_str(text)?;
        let inner = text.trim_end_matches(['"', '\'', ')', ']', '`']);
        match inner.ends_with(['.', '!', '?']) {
            true => Ok(()),
            false => f.write_str("."),
        }
    }
}

/// A place in a list as people count it, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(transparent)]
pub(crate) struct Ordinal(NonZeroU32);

impl Ordinal {
    /// The place of the item at this index, counting from 0.
    pub(crate) fn of(index: u32) -> Self {
        Self(NonZeroU32::MIN.saturating_add(index))
    }

    pub(crate) fn parse(word: &str) -> Option<Self> {
        word.parse().ok().map(Self)
    }

    /// The index the inner contracts use, counting from 0.
    pub(crate) fn index(self) -> u32 {
        self.0.get() - 1
    }
}

impl fmt::Display for Ordinal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A finding as the agent or the owner names it, not yet looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reference {
    Number(Number),
    Name(String),
}

impl Reference {
    pub(crate) fn resolve(self, batch: &impl Batch) -> Result<Known, Refusal> {
        let found = batch.all().into_iter().find(|finding| match &self {
            Self::Number(number) => finding.number == *number,
            Self::Name(name) => same_name(&finding.name, name),
        });
        found.map(Known).ok_or(Refusal::NoFinding(self))
    }
}

/// A finding the batch holds, as it was when it was looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Known(Finding);

impl Known {
    /// Every finding in the batch, in number order.
    pub(crate) fn every(batch: &impl Batch) -> Vec<Self> {
        batch.all().into_iter().map(Self).collect()
    }

    pub(crate) fn number(&self) -> Number {
        self.0.number
    }

    pub(crate) fn name(&self) -> &str {
        &self.0.name
    }

    pub(crate) fn finding(&self) -> &Finding {
        &self.0
    }

    /// The finding's questions, in order.
    pub(crate) fn asked(&self) -> Vec<Asked> {
        (0..)
            .zip(&self.0.questions)
            .map(|(index, question)| Asked {
                known: self.clone(),
                ordinal: Ordinal::of(index),
                question: question.clone(),
            })
            .collect()
    }

    /// The question at this place, if the finding has one there.
    pub(crate) fn question(&self, ordinal: Ordinal) -> Option<Asked> {
        self.asked()
            .into_iter()
            .nth(usize::try_from(ordinal.index()).ok()?)
    }

    /// The finding's questions that have no answer yet.
    pub(crate) fn unanswered(&self) -> Vec<Asked> {
        self.asked()
            .into_iter()
            .filter(|asked| asked.answer().is_none())
            .collect()
    }
}

/// One of a finding's questions, with its place among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    known: Known,
    ordinal: Ordinal,
    question: Question,
}

impl Asked {
    pub(crate) fn known(&self) -> &Known {
        &self.known
    }

    pub(crate) fn ordinal(&self) -> Ordinal {
        self.ordinal
    }

    pub(crate) fn ask(&self) -> &str {
        &self.question.ask
    }

    pub(crate) fn answer(&self) -> Option<&str> {
        self.question.answer.as_deref()
    }
}

/// An observation the feedback component holds, with the piece it is about, as it was when it
/// was looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Noted {
    piece: reads::Piece,
    observation: Observation,
}

impl Noted {
    /// Every observation, piece by piece in the order the pieces were shown.
    pub(crate) fn every(reads: &impl Reads) -> Vec<Self> {
        reads
            .accounts()
            .into_iter()
            .filter_map(|account| Some((account.piece, account.read?)))
            .flat_map(|(piece, read)| {
                read.observations.into_iter().map(move |observation| Self {
                    piece: piece.clone(),
                    observation,
                })
            })
            .chain(reads.heard().into_iter().map(Self::heard))
            .collect()
    }

    /// A reviewer's comment, whose piece is its own lines.
    fn heard(observation: Observation) -> Self {
        let title = match &observation.author {
            reads::Author::Reviewer(name) => format!("{name}'s comment"),
            reads::Author::Agent => "the agent's comment".into(),
        };
        Self {
            piece: reads::Piece {
                span: observation.site.clone(),
                title,
            },
            observation,
        }
    }

    /// The reviewer who wrote it, when it is not the agent's.
    pub(crate) fn reviewer(&self) -> Option<&str> {
        match &self.observation.author {
            reads::Author::Reviewer(name) => Some(name),
            reads::Author::Agent => None,
        }
    }

    pub(crate) fn find(reads: &impl Reads, number: reads::Number) -> Result<Self, Refusal> {
        Self::every(reads)
            .into_iter()
            .find(|noted| noted.number() == number)
            .ok_or(Refusal::Feedback(reads::Refusal::Unknown(number)))
    }

    pub(crate) fn number(&self) -> reads::Number {
        self.observation.number
    }

    pub(crate) fn piece(&self) -> &reads::Piece {
        &self.piece
    }

    pub(crate) fn observation(&self) -> &Observation {
        &self.observation
    }
}

// Names compare as the batch compares them: trimmed and without case.
fn same_name(held: &str, given: &str) -> bool {
    held.trim().to_lowercase() == given.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, sketch};

    #[test]
    fn text_is_trimmed() {
        assert_eq!(
            Text::new("  a fold \n").map(String::from),
            Some("a fold".into())
        );
    }

    #[test]
    fn a_comment_is_counted_in_words_outside_its_code() {
        let words = |n: usize| "word ".repeat(n);
        assert!(Comment::try_from(words(80)).is_ok());
        assert!(
            Comment::try_from(words(81))
                .is_err_and(|problem| problem.starts_with("it has 81 words, and a comment has"))
        );
        let fenced = format!("Use this:\n```suggestion\n{}\n```", words(200));
        assert!(Comment::try_from(fenced).is_ok());
        assert!(Comment::try_from("  ".to_owned()).is_err());
    }

    #[test]
    fn blank_text_is_none() {
        assert_eq!(Text::new(" \t\n"), None);
    }

    #[test]
    fn closing_text_ends_its_sentence_once() {
        let closed = |text| Closing(text).to_string();
        assert_eq!(closed("lib.rs:4 panics"), "lib.rs:4 panics.");
        assert_eq!(closed("lib.rs:4 panics."), "lib.rs:4 panics.");
        assert_eq!(closed("does it?  "), "does it?");
        assert_eq!(closed("see b.rs:9;"), "see b.rs:9.");
        assert_eq!(closed("it says \"no.\""), "it says \"no.\"");
        assert_eq!(closed("(lib.rs:4)"), "(lib.rs:4).");
    }

    #[test]
    fn ordinal_counts_from_one() {
        let second = Ordinal::parse("2").unwrap();
        assert_eq!(second.index(), 1);
        assert_eq!(second.to_string(), "2");
        assert_eq!(Ordinal::of(1), second);
    }

    #[test]
    fn zero_is_no_ordinal() {
        assert_eq!(Ordinal::parse("0"), None);
        assert_eq!(Ordinal::parse("-1"), None);
    }

    #[test]
    fn name_resolves_without_case_or_spaces() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "The Fold"));
        let known = Reference::Name("  the fold ".into())
            .resolve(&fake)
            .unwrap();
        assert_eq!((known.number(), known.name()), (2, "The Fold"));
    }

    #[test]
    fn number_resolves_to_its_finding() {
        let fake = Fake::walking().with(sketch(1, "a")).with(sketch(2, "b"));
        assert_eq!(Reference::Number(2).resolve(&fake).unwrap().name(), "b");
    }

    #[test]
    fn unknown_reference_is_no_finding() {
        let fake = Fake::walking().with(sketch(1, "a"));
        assert_eq!(
            Reference::Name("b".into()).resolve(&fake),
            Err(Refusal::NoFinding(Reference::Name("b".into())))
        );
    }
}
