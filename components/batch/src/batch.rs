use crate::bindings::exports::quack::batch::findings::{
    Check, Draft, Finding, Number, Premise, Question, Refusal, Status,
};
use crate::bindings::quack::skill::score::Score;
use crate::text::{Text, Valid};

#[derive(Debug, Default)]
pub(crate) struct Batch {
    findings: Vec<Finding>,
    /// The last number given, which a removed finding keeps from being given again.
    given: Number,
}

impl Batch {
    pub(crate) fn add(&mut self, draft: Valid) -> Result<Number, Refusal> {
        let draft = draft.into_inner();
        if let Some(holder) = self.holder(&draft.name) {
            return Err(Refusal::NameTaken(holder));
        }
        self.given += 1;
        self.findings.push(Finding::new(self.given, draft));
        Ok(self.given)
    }

    pub(crate) fn amend(&mut self, number: Number, draft: Valid) -> Result<(), Refusal> {
        let draft = draft.into_inner();
        let holder = self.holder(&draft.name);
        let finding = self.find(number)?;
        if let Some(other) = holder.filter(|&holder| holder != number) {
            return Err(Refusal::NameTaken(other));
        }
        finding.revise(draft);
        Ok(())
    }

    pub(crate) fn settle(
        &mut self,
        number: Number,
        premise: u32,
        check: Check,
    ) -> Result<(), Refusal> {
        let finding = self.find(number)?;
        let premise = nth(&mut finding.premises, premise).ok_or(Refusal::NoSuchPremise(premise))?;
        premise.check = check;
        finding.recheck();
        Ok(())
    }

    pub(crate) fn decide(
        &mut self,
        number: Number,
        question: u32,
        answer: Text,
    ) -> Result<(), Refusal> {
        let finding = self.find(number)?;
        let question =
            nth(&mut finding.questions, question).ok_or(Refusal::NoSuchQuestion(question))?;
        question.answer = Some(answer.into());
        Ok(())
    }

    pub(crate) fn rate(&mut self, number: Number, score: Score) -> Result<(), Refusal> {
        self.find(number)?.ruled = Some(score);
        Ok(())
    }

    pub(crate) fn adopt(&mut self, number: Number) -> Result<(), Refusal> {
        let finding = self.find(number)?;
        finding.adoptable()?;
        finding.status = Status::Adopted;
        Ok(())
    }

    pub(crate) fn set_aside(&mut self, number: Number, reason: Text) -> Result<(), Refusal> {
        self.find(number)?.status = Status::SetAside(reason.into());
        Ok(())
    }

    pub(crate) fn reopen(&mut self, number: Number) -> Result<(), Refusal> {
        self.find(number)?.status = Status::Open;
        Ok(())
    }

    pub(crate) fn remove(&mut self, number: Number) -> Result<(), Refusal> {
        self.find(number)?;
        self.findings.retain(|finding| finding.number != number);
        Ok(())
    }

    pub(crate) fn all(&self) -> &[Finding] {
        &self.findings
    }

    /// The finding whose name equals this one, ignoring case.
    fn holder(&self, name: &str) -> Option<Number> {
        let name = name.to_lowercase();
        self.findings
            .iter()
            .find(|finding| finding.name.to_lowercase() == name)
            .map(|finding| finding.number)
    }

    fn find(&mut self, number: Number) -> Result<&mut Finding, Refusal> {
        self.findings
            .iter_mut()
            .find(|finding| finding.number == number)
            .ok_or(Refusal::Unknown(number))
    }
}

impl Finding {
    fn new(number: Number, draft: Draft) -> Self {
        Self {
            number,
            name: draft.name,
            site: draft.site,
            rule: draft.rule,
            design: draft.design,
            comment: draft.comment,
            premises: premises(draft.premises, &[]),
            questions: questions(draft.questions, &[]),
            status: Status::Open,
            judged: draft.judged,
            ruled: None,
        }
    }

    fn revise(&mut self, draft: Draft) {
        self.name = draft.name;
        self.site = draft.site;
        self.rule = draft.rule;
        self.design = draft.design;
        self.comment = draft.comment;
        self.premises = premises(draft.premises, &self.premises);
        self.questions = questions(draft.questions, &self.questions);
        self.judged = draft.judged.or(self.judged.take());
        if self.status == Status::Adopted {
            self.status = Status::Open;
        }
    }

    /// Refuses adoption while a question is unanswered or a premise fails.
    fn adoptable(&self) -> Result<(), Refusal> {
        let unanswered = self.unanswered();
        if !unanswered.is_empty() {
            return Err(Refusal::Undecided(unanswered));
        }
        let failing = self.failing();
        if !failing.is_empty() {
            return Err(Refusal::PremiseFails(failing));
        }
        Ok(())
    }

    /// An adopted finding that may no longer be adopted returns to open.
    fn recheck(&mut self) {
        if self.status == Status::Adopted && self.adoptable().is_err() {
            self.status = Status::Open;
        }
    }

    fn unanswered(&self) -> Vec<String> {
        self.questions
            .iter()
            .filter(|question| question.answer.is_none())
            .map(|question| question.ask.clone())
            .collect()
    }

    fn failing(&self) -> Vec<String> {
        self.premises
            .iter()
            .filter(|premise| matches!(premise.check, Check::Fails(_)))
            .map(|premise| premise.claim.clone())
            .collect()
    }
}

/// Premises for these claims, each keeping the check an earlier premise with the same claim had.
fn premises(claims: Vec<String>, earlier: &[Premise]) -> Vec<Premise> {
    claims
        .into_iter()
        .map(|claim| {
            let check = earlier
                .iter()
                .find(|premise| premise.claim == claim)
                .map_or(Check::Unverified, |premise| premise.check.clone());
            Premise { claim, check }
        })
        .collect()
}

/// Questions for these asks, each keeping the answer an earlier question with the same ask had.
fn questions(asks: Vec<String>, earlier: &[Question]) -> Vec<Question> {
    asks.into_iter()
        .map(|ask| {
            let answer = earlier
                .iter()
                .find(|question| question.ask == ask)
                .and_then(|question| question.answer.clone());
            Question { ask, answer }
        })
        .collect()
}

fn nth<T>(items: &mut [T], index: u32) -> Option<&mut T> {
    items.get_mut(usize::try_from(index).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{draft, judgement};
    use crate::text::Field;

    fn text(raw: &str) -> Text {
        Text::new(raw.into(), Field::Answer).unwrap()
    }

    fn holds() -> Check {
        Check::Holds("seen in a.rs".into())
    }

    fn fails() -> Check {
        Check::Fails("not in a.rs".into())
    }

    fn one(draft: Valid) -> Batch {
        let mut batch = Batch::default();
        batch.add(draft).unwrap();
        batch
    }

    fn first(batch: &Batch) -> &Finding {
        &batch.all()[0]
    }

    #[test]
    fn first_number_is_one() {
        assert_eq!(Batch::default().add(draft("a").valid()), Ok(1));
    }

    #[test]
    fn numbers_follow_in_order() {
        let mut batch = one(draft("a").valid());
        assert_eq!(batch.add(draft("b").valid()), Ok(2));
        assert_eq!(batch.add(draft("c").valid()), Ok(3));
    }

    #[test]
    fn refused_add_takes_no_number() {
        let mut batch = one(draft("a").valid());
        assert_eq!(batch.add(draft("a").valid()), Err(Refusal::NameTaken(1)));
        assert_eq!(batch.add(draft("b").valid()), Ok(2));
    }

    #[test]
    fn added_finding_keeps_the_draft_text() {
        let batch = one(draft("a").rule("r").design("d").valid());
        let finding = first(&batch);
        assert_eq!(
            (
                finding.name.as_str(),
                finding.rule.as_str(),
                finding.design.as_str()
            ),
            ("a", "r", "d")
        );
    }

    #[test]
    fn added_finding_is_open() {
        assert_eq!(first(&one(draft("a").valid())).status, Status::Open);
    }

    #[test]
    fn added_premises_are_unverified() {
        let batch = one(draft("a").premise("p").valid());
        assert_eq!(
            first(&batch).premises,
            [Premise {
                claim: "p".into(),
                check: Check::Unverified
            }]
        );
    }

    #[test]
    fn added_questions_are_unanswered() {
        let batch = one(draft("a").question("q").valid());
        assert_eq!(
            first(&batch).questions,
            [Question {
                ask: "q".into(),
                answer: None
            }]
        );
    }

    #[test]
    fn taken_name_ignores_case_and_spaces() {
        let mut batch = one(draft("Newtype").valid());
        assert_eq!(
            batch.add(draft("  NEWTYPE ").valid()),
            Err(Refusal::NameTaken(1))
        );
    }

    #[test]
    fn amend_replaces_the_draft_fields() {
        let new = || {
            draft("b")
                .at("b.rs")
                .rule("r")
                .design("d")
                .premise("p")
                .question("q")
        };
        let mut batch = one(draft("a").premise("old").question("old").valid());
        batch.amend(1, new().valid()).unwrap();
        assert_eq!(*first(&batch), Finding::new(1, new().raw()));
    }

    #[test]
    fn amend_may_keep_its_own_name() {
        let mut batch = one(draft("newtype").valid());
        assert_eq!(batch.amend(1, draft("Newtype").valid()), Ok(()));
        assert_eq!(first(&batch).name, "Newtype");
    }

    #[test]
    fn amend_refuses_another_findings_name() {
        let mut batch = one(draft("a").valid());
        batch.add(draft("b").valid()).unwrap();
        assert_eq!(
            batch.amend(2, draft("A").valid()),
            Err(Refusal::NameTaken(1))
        );
    }

    #[test]
    fn amend_keeps_the_check_of_an_unchanged_claim() {
        let mut batch = one(draft("a").premise("p").valid());
        batch.settle(1, 0, holds()).unwrap();
        batch
            .amend(1, draft("a").premise("new").premise("p").valid())
            .unwrap();
        let checks: Vec<_> = first(&batch)
            .premises
            .iter()
            .map(|p| p.check.clone())
            .collect();
        assert_eq!(checks, [Check::Unverified, holds()]);
    }

    #[test]
    fn amend_keeps_the_answer_of_an_unchanged_ask() {
        let mut batch = one(draft("a").question("q").valid());
        batch.decide(1, 0, text("yes")).unwrap();
        batch
            .amend(1, draft("a").question("new").question("q").valid())
            .unwrap();
        let answers: Vec<_> = first(&batch)
            .questions
            .iter()
            .map(|q| q.answer.clone())
            .collect();
        assert_eq!(answers, [None, Some("yes".into())]);
    }

    #[test]
    fn amend_takes_a_new_score_and_keeps_the_earlier_one_without_one() {
        let mut batch = one(draft("a").judged(Score::Minor).valid());
        batch.amend(1, draft("a").valid()).unwrap();
        assert_eq!(first(&batch).judged, Some(judgement(Score::Minor)));
        batch
            .amend(1, draft("a").judged(Score::MustFix).valid())
            .unwrap();
        assert_eq!(first(&batch).judged, Some(judgement(Score::MustFix)));
    }

    #[test]
    fn the_owners_score_stays_through_an_amend_and_beside_the_authors() {
        let mut batch = one(draft("a").judged(Score::Minor).valid());
        assert_eq!(first(&batch).ruled, None);
        batch.rate(1, Score::Important).unwrap();
        batch
            .amend(1, draft("a").judged(Score::Optional).valid())
            .unwrap();
        let finding = first(&batch);
        assert_eq!(
            (finding.judged.clone(), finding.ruled),
            (Some(judgement(Score::Optional)), Some(Score::Important))
        );
    }

    #[test]
    fn a_score_leaves_an_adopted_finding_adopted() {
        let mut batch = one(draft("a").valid());
        batch.adopt(1).unwrap();
        batch.rate(1, Score::Minor).unwrap();
        assert_eq!(first(&batch).status, Status::Adopted);
    }

    #[test]
    fn amend_returns_an_adopted_finding_to_open() {
        let mut batch = one(draft("a").valid());
        batch.adopt(1).unwrap();
        batch.amend(1, draft("a").design("other").valid()).unwrap();
        assert_eq!(first(&batch).status, Status::Open);
    }

    #[test]
    fn amend_leaves_a_set_aside_finding_set_aside() {
        let mut batch = one(draft("a").valid());
        batch.set_aside(1, text("later")).unwrap();
        batch.amend(1, draft("a").design("other").valid()).unwrap();
        assert_eq!(first(&batch).status, Status::SetAside("later".into()));
    }

    #[test]
    fn settle_records_the_check() {
        let mut batch = one(draft("a").premise("p").premise("q").valid());
        batch.settle(1, 1, fails()).unwrap();
        assert_eq!(first(&batch).premises[1].check, fails());
    }

    #[test]
    fn failing_settle_reopens_an_adopted_finding() {
        let mut batch = one(draft("a").premise("p").valid());
        batch.adopt(1).unwrap();
        batch.settle(1, 0, fails()).unwrap();
        assert_eq!(first(&batch).status, Status::Open);
    }

    #[test]
    fn holding_settle_leaves_an_adopted_finding_adopted() {
        let mut batch = one(draft("a").premise("p").valid());
        batch.adopt(1).unwrap();
        batch.settle(1, 0, holds()).unwrap();
        assert_eq!(first(&batch).status, Status::Adopted);
    }

    #[test]
    fn failing_settle_leaves_a_set_aside_finding_set_aside() {
        let mut batch = one(draft("a").premise("p").valid());
        batch.set_aside(1, text("later")).unwrap();
        batch.settle(1, 0, fails()).unwrap();
        assert_eq!(first(&batch).status, Status::SetAside("later".into()));
    }

    #[test]
    fn settle_past_the_last_premise_is_refused() {
        let mut batch = one(draft("a").premise("p").valid());
        assert_eq!(batch.settle(1, 1, holds()), Err(Refusal::NoSuchPremise(1)));
    }

    #[test]
    fn decide_records_the_answer() {
        let mut batch = one(draft("a").question("q").valid());
        batch.decide(1, 0, text("yes")).unwrap();
        assert_eq!(first(&batch).questions[0].answer.as_deref(), Some("yes"));
    }

    #[test]
    fn decide_again_replaces_the_answer() {
        let mut batch = one(draft("a").question("q").valid());
        batch.decide(1, 0, text("yes")).unwrap();
        batch.decide(1, 0, text("no")).unwrap();
        assert_eq!(first(&batch).questions[0].answer.as_deref(), Some("no"));
    }

    #[test]
    fn decide_past_the_last_question_is_refused() {
        let mut batch = one(draft("a").question("q").valid());
        assert_eq!(
            batch.decide(1, 3, text("yes")),
            Err(Refusal::NoSuchQuestion(3))
        );
    }

    #[test]
    fn adopt_marks_the_finding_adopted() {
        let mut batch = one(draft("a").valid());
        batch.adopt(1).unwrap();
        assert_eq!(first(&batch).status, Status::Adopted);
    }

    #[test]
    fn adopt_refuses_while_a_question_is_unanswered() {
        let mut batch = one(draft("a").question("q1").question("q2").valid());
        batch.decide(1, 0, text("yes")).unwrap();
        assert_eq!(batch.adopt(1), Err(Refusal::Undecided(vec!["q2".into()])));
    }

    #[test]
    fn adopt_refuses_while_a_premise_fails() {
        let mut batch = one(draft("a").premise("p1").premise("p2").valid());
        batch.settle(1, 1, fails()).unwrap();
        assert_eq!(
            batch.adopt(1),
            Err(Refusal::PremiseFails(vec!["p2".into()]))
        );
    }

    #[test]
    fn unanswered_questions_are_refused_before_failing_premises() {
        let mut batch = one(draft("a").premise("p").question("q").valid());
        batch.settle(1, 0, fails()).unwrap();
        assert_eq!(batch.adopt(1), Err(Refusal::Undecided(vec!["q".into()])));
    }

    #[test]
    fn unverified_premises_do_not_block_adoption() {
        let mut batch = one(draft("a").premise("p").valid());
        assert_eq!(batch.adopt(1), Ok(()));
    }

    #[test]
    fn adopting_twice_is_fine() {
        let mut batch = one(draft("a").valid());
        batch.adopt(1).unwrap();
        assert_eq!(batch.adopt(1), Ok(()));
    }

    #[test]
    fn set_aside_records_the_reason() {
        let mut batch = one(draft("a").valid());
        batch.set_aside(1, text("not now")).unwrap();
        assert_eq!(first(&batch).status, Status::SetAside("not now".into()));
    }

    #[test]
    fn reopen_returns_a_set_aside_finding_to_open() {
        let mut batch = one(draft("a").valid());
        batch.set_aside(1, text("not now")).unwrap();
        batch.reopen(1).unwrap();
        assert_eq!(first(&batch).status, Status::Open);
    }

    #[test]
    fn reopen_returns_an_adopted_finding_to_open() {
        let mut batch = one(draft("a").valid());
        batch.adopt(1).unwrap();
        batch.reopen(1).unwrap();
        assert_eq!(first(&batch).status, Status::Open);
    }

    #[test]
    fn all_lists_every_finding_in_number_order() {
        let mut batch = one(draft("a").valid());
        batch.add(draft("b").valid()).unwrap();
        batch.add(draft("c").valid()).unwrap();
        batch.set_aside(2, text("no")).unwrap();
        let numbers: Vec<_> = batch.all().iter().map(|f| f.number).collect();
        assert_eq!(numbers, [1, 2, 3]);
    }

    #[test]
    fn every_operation_refuses_an_unknown_number() {
        let mut batch = one(draft("a").premise("p").question("q").valid());
        let unknown = Err(Refusal::Unknown(2));
        assert_eq!(batch.amend(2, draft("b").valid()), unknown);
        assert_eq!(batch.rate(2, Score::Minor), unknown);
        assert_eq!(batch.settle(2, 0, holds()), unknown);
        assert_eq!(batch.decide(2, 0, text("yes")), unknown);
        assert_eq!(batch.adopt(2), unknown);
        assert_eq!(batch.set_aside(2, text("no")), unknown);
        assert_eq!(batch.reopen(2), unknown);
        assert_eq!(batch.remove(2), unknown);
    }

    #[test]
    fn a_removed_finding_is_gone_and_frees_its_name_but_not_its_number() {
        let mut batch = one(draft("a").valid());
        batch.add(draft("b").valid()).unwrap();
        batch.remove(2).unwrap();
        let numbers: Vec<_> = batch.all().iter().map(|f| f.number).collect();
        assert_eq!(numbers, [1]);
        assert_eq!(batch.add(draft("b").valid()), Ok(3));
        assert_eq!(batch.remove(2), Err(Refusal::Unknown(2)));
    }
}
