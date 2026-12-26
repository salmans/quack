//! How much a finding or an observation matters: the one table of what each score is called, and
//! the order they are listed in.

use std::cmp::Reverse;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::bindings::quack::batch::findings::Finding;
use crate::bindings::quack::feedback::reads::Kind;
use crate::bindings::quack::skill::score::{Judgement, Score};

/// Every score with what it is called, the least first.
const SCALE: [(Score, &str); 5] = [
    (Score::Optional, "optional"),
    (Score::Minor, "minor"),
    (Score::ShouldFix, "should fix"),
    (Score::Important, "important"),
    (Score::MustFix, "must fix"),
];

/// Where the score is on the scale, counting from 0.
fn place(score: Score) -> usize {
    score as usize
}

/// The score `digit` stands for, from 1 to 5.
pub(crate) fn parse(digit: &str) -> Option<Score> {
    let digit: usize = digit.parse().ok()?;
    at(digit.checked_sub(1)?)
}

fn at(place: usize) -> Option<Score> {
    SCALE.get(place).map(|(score, _)| *score)
}

/// What the score is called, as the middle of a sentence has it: "must fix".
pub(crate) fn word(score: Score) -> &'static str {
    SCALE[place(score)].1
}

/// The score as a number with what it is called: "5, must fix".
pub(crate) fn said(score: Score) -> String {
    format!("{}, {}", place(score) + 1, word(score))
}

/// The words a comment to the change's author opens with: "**Must fix:** ".
pub(crate) fn opening(score: Score) -> String {
    let word = word(score);
    let (first, rest) = word.split_at(1);
    format!("**{}{rest}:** ", first.to_uppercase())
}

/// The next score up; the least one for what has none.
pub(crate) fn louder(score: Option<Score>) -> Option<Score> {
    at(score.map_or(0, |score| place(score) + 1))
}

/// The next score down.
pub(crate) fn softer(score: Option<Score>) -> Option<Score> {
    at(place(score?).checked_sub(1)?)
}

/// The score a finding goes by: the owner's, or else the agent's.
pub(crate) fn standing(finding: &Finding) -> Option<Score> {
    finding
        .ruled
        .or(finding.judged.as_ref().map(|judged| judged.score))
}

/// Where a finding goes in a list: the loudest first, and those without a score last, each in the
/// order they were recorded.
pub(crate) fn order(finding: &Finding) -> impl Ord + use<> {
    (Reverse(standing(finding)), finding.number)
}

/// Who gave a finding its score, and why, as the owner's box and the batch's document say it.
pub(crate) fn told(finding: &Finding, owner: &str) -> Option<String> {
    let agent = finding.judged.as_ref();
    let why = agent.and_then(|judged| judged.why.as_deref());
    Some(match (finding.ruled, agent.map(|judged| judged.score)) {
        (Some(ruled), Some(score)) if ruled != score => {
            let why = why.map_or(String::new(), |why| format!(": {why}"));
            format!(
                "{owner} said {}; the agent said {}{why}",
                said(ruled),
                said(score)
            )
        }
        (Some(ruled), _) => format!("{owner} said {}", said(ruled)),
        (None, Some(score)) => match why {
            Some(why) => format!("{}: {why}", said(score)),
            None => said(score),
        },
        (None, None) => return None,
    })
}

/// How much it matters, against these fixed meanings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Rank {
    /// A matter of taste: the code is as good without it.
    Optional,
    /// Small: nobody is hurt by leaving it, and whoever is there anyway would fix it.
    Minor,
    /// Worth fixing: it costs the next reader or the next change something real.
    ShouldFix,
    /// Will cause trouble: you can name the case in which it goes wrong.
    Important,
    /// The change should not go out without it: wrong results, lost data, a hole in security or a
    /// broken contract, in a case that will happen.
    MustFix,
}

impl From<Rank> for Score {
    fn from(rank: Rank) -> Self {
        match rank {
            Rank::Optional => Self::Optional,
            Rank::Minor => Self::Minor,
            Rank::ShouldFix => Self::ShouldFix,
            Rank::Important => Self::Important,
            Rank::MustFix => Self::MustFix,
        }
    }
}

/// A score as the agent gives it with a finding or an observation.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub(crate) struct Judged {
    /// How much it matters, by the meaning of each word and not by how sure you are. Always give
    /// it with a finding, a concern, a recommendation or a comment to fix. Most are minor or
    /// should-fix; a review where everything is important tells the owner nothing.
    #[serde(default)]
    score: Option<Rank>,
    /// Required when the score is important or must-fix: what goes wrong and when, in one short
    /// sentence. Leave it out otherwise.
    #[serde(default)]
    score_reason: Option<String>,
}

/// A score loud enough to need a reason was given without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unexplained(pub(crate) Score);

impl Judged {
    /// The score with its reason; none when none was given, as before findings were scored.
    pub(crate) fn judgement(self) -> Result<Option<Judgement>, Unexplained> {
        let why = self.score_reason.map(|why| why.trim().to_owned());
        let why = why.filter(|why| !why.is_empty());
        let Some(score) = self.score.map(Score::from) else {
            return Ok(None);
        };
        match (score, &why) {
            (Score::Important | Score::MustFix, None) => Err(Unexplained(score)),
            _ => Ok(Some(Judgement { score, why })),
        }
    }

    /// The score of an observation of this kind. A question and a strength have none, and a nit is
    /// always the least, whatever was given.
    pub(crate) fn observed(self, kind: Kind) -> Result<Option<Judgement>, Unexplained> {
        match kind {
            Kind::Question | Kind::Strength => Ok(None),
            Kind::Nit => Ok(Some(Judgement {
                score: Score::Optional,
                why: None,
            })),
            Kind::Concern | Kind::Recommendation | Kind::CommentFix => self.judgement(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::sketch;

    fn judged(json: &str) -> Judged {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_scale_runs_from_one_to_five_in_the_order_of_the_contract() {
        for (n, (score, word)) in SCALE.into_iter().enumerate() {
            assert_eq!(place(score), n);
            assert_eq!(parse(&(n + 1).to_string()), Some(score));
            assert_eq!(said(score), format!("{}, {word}", n + 1));
        }
        assert!(SCALE.is_sorted_by_key(|(score, _)| *score));
        for no in ["0", "6", "-1", "loud", ""] {
            assert_eq!(parse(no), None);
        }
        assert_eq!(opening(Score::MustFix), "**Must fix:** ");
    }

    #[test]
    fn louder_and_softer_stop_at_the_ends_and_louder_begins_a_score() {
        assert_eq!(louder(None), Some(Score::Optional));
        assert_eq!(softer(None), None);
        assert_eq!(louder(Some(Score::Minor)), Some(Score::ShouldFix));
        assert_eq!(softer(Some(Score::Minor)), Some(Score::Optional));
        assert_eq!(louder(Some(Score::MustFix)), None);
        assert_eq!(softer(Some(Score::Optional)), None);
    }

    #[test]
    fn findings_go_loudest_first_by_the_score_that_stands_and_unscored_ones_last() {
        let mut findings = [
            sketch(1, "none").done(),
            sketch(2, "minor").judged(Score::Minor).done(),
            sketch(3, "raised")
                .judged(Score::Optional)
                .ruled(Score::MustFix)
                .done(),
            sketch(4, "minor too").judged(Score::Minor).done(),
        ];
        findings.sort_by_key(order);
        assert_eq!(findings.map(|f| f.number), [3, 2, 4, 1]);
    }

    #[test]
    fn what_a_score_rests_on_names_whose_it_is() {
        let agents = sketch(1, "a").judged(Score::Minor);
        assert_eq!(
            told(&agents.done(), "you").as_deref(),
            Some("2, minor: a write is lost")
        );
        let raised = sketch(1, "a").judged(Score::Minor).ruled(Score::MustFix);
        assert_eq!(
            told(&raised.done(), "you").as_deref(),
            Some("you said 5, must fix; the agent said 2, minor: a write is lost")
        );
        let agreed = sketch(1, "a").judged(Score::Minor).ruled(Score::Minor);
        assert_eq!(
            told(&agreed.done(), "you").as_deref(),
            Some("you said 2, minor")
        );
        assert_eq!(told(&sketch(1, "a").done(), "you"), None);
    }

    #[test]
    fn a_loud_score_needs_a_reason_and_a_quiet_one_does_not() {
        assert_eq!(judged("{}").judgement(), Ok(None));
        assert_eq!(
            judged(r#"{"score": "must-fix", "score_reason": " "}"#).judgement(),
            Err(Unexplained(Score::MustFix))
        );
        assert_eq!(
            judged(r#"{"score": "should-fix"}"#).judgement(),
            Ok(Some(Judgement {
                score: Score::ShouldFix,
                why: None
            }))
        );
        assert_eq!(
            judged(r#"{"score": "important", "score_reason": "It loops."}"#).judgement(),
            Ok(Some(Judgement {
                score: Score::Important,
                why: Some("It loops.".into())
            }))
        );
    }

    #[test]
    fn a_strength_and_a_question_have_no_score_and_a_nit_is_always_the_least() {
        let loud = || judged(r#"{"score": "must-fix"}"#);
        assert_eq!(loud().observed(Kind::Strength), Ok(None));
        assert_eq!(loud().observed(Kind::Question), Ok(None));
        assert_eq!(
            loud().observed(Kind::Nit).map(|j| j.map(|j| j.score)),
            Ok(Some(Score::Optional))
        );
        assert_eq!(
            loud().observed(Kind::Concern),
            Err(Unexplained(Score::MustFix))
        );
    }
}
