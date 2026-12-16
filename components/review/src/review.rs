use crate::bindings::exports::quack::skill::session::{Action, Effect, Manifest, Remark};
use crate::bindings::quack::batch::findings::Status;
use crate::bindings::quack::feedback::reads::{Author, Observation};
use crate::bindings::quack::walk::walker::{Progress, Stage};
use crate::command::{self, Command};
use crate::inner::Inner;
use crate::kind::{Choice, Kind};
use crate::pick;
use crate::refusal::{Reader, Refusal};
use crate::text::{Asked, Closing, Known, Noted, Ordinal, Text};
use crate::tools::{self, Reply};
use crate::view::{self, Spot};

pub(crate) fn manifest() -> Manifest {
    Manifest {
        name: "review".into(),
        prompt: include_str!("../../../skill/review.md").into(),
        tools: tools::specs(),
        commands: command::specs(),
        builtins: ["Read", "Grep", "Glob"].map(String::from).to_vec(),
    }
}

/// What the owner did that the agent should hear with the owner's next message.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum News {
    Adopted(String),
    Reopened(String),
    Removed(String),
    SetAside {
        name: String,
        reason: Text,
    },
    Answered {
        name: String,
        question: Ordinal,
        answer: Text,
    },
    Finished,
    Dismissed {
        observation: Observation,
        reason: Option<Text>,
    },
    Restored(Observation),
    /// The owner said what kind of review this is.
    Chose(Kind),
}

impl News {
    fn line(&self) -> String {
        match self {
            Self::Adopted(name) => format!("[tool] The owner adopted \"{name}\"."),
            Self::Reopened(name) => format!("[tool] The owner reopened \"{name}\"."),
            Self::Removed(name) => format!(
                "[tool] The owner removed \"{name}\" from the batch. It is no longer a finding; \
                 do not record it again unless the owner asks."
            ),
            Self::SetAside { name, reason } => {
                format!(
                    "[tool] The owner set \"{name}\" aside: {}",
                    Closing(reason.as_str())
                )
            }
            Self::Answered {
                name,
                question,
                answer,
            } => format!(
                "[tool] The owner answered question {question} of \"{name}\": {}",
                Closing(answer.as_str())
            ),
            Self::Finished => {
                "[tool] The walk has finished: every section is walked or delegated.".into()
            }
            Self::Dismissed {
                observation,
                reason,
            } => {
                let reason = match reason {
                    Some(reason) => format!(" Their reason: {}", Closing(reason.as_str())),
                    None => String::new(),
                };
                format!(
                    "[tool] The owner dismissed {}{reason} Take it as guidance \
                     for the rest of the review.",
                    whose(observation)
                )
            }
            Self::Restored(observation) => format!(
                "[tool] The owner restored {} It stands again.",
                whose(observation)
            ),
            Self::Chose(kind) => format!(
                "[tool] The owner chose {}: {}. Propose the plan with that kind.",
                kind.a(),
                kind.batch()
            ),
        }
    }
}

/// An observation as a line of news names it: `your observation 4, a concern: "It ignores
/// errors."`, or `comment 4 by the reviewer ada: "Why a loop?"`.
fn whose(observation: &Observation) -> String {
    match &observation.author {
        Author::Agent => format!(
            "your observation {}, {}: {}",
            observation.number,
            view::a(observation.kind),
            Closing(&format!("\"{}\"", observation.text))
        ),
        Author::Reviewer(name) => format!(
            "comment {} by the reviewer {name}: {}",
            observation.number,
            Closing(&format!("\"{}\"", view::flat(&observation.text)))
        ),
    }
}

/// The review's own state: news the agent has not heard yet and the kind of review. The plan,
/// the walk and the batch live in the inner components.
#[derive(Debug, Default)]
pub(crate) struct Review {
    news: Vec<News>,
    kind: Choice,
}

impl Review {
    /// Takes in a tool's reply and returns the text for the agent, with what became of the kind
    /// it proposed.
    pub(crate) fn hear(&mut self, reply: Reply) -> String {
        self.news.extend(reply.news);
        let Some(proposed) = reply.kind else {
            return reply.text;
        };
        let kind = match self.kind {
            Choice::Owner(chosen) => chosen,
            Choice::Unsaid | Choice::Proposed(_) => {
                self.kind = Choice::Proposed(proposed);
                proposed
            }
        };
        let said = match kind == proposed {
            true => format!("It is {}: {}.", kind.a(), kind.batch()),
            false => format!(
                "The owner chose {}, so it stays one: {}.",
                kind.a(),
                kind.batch()
            ),
        };
        format!("{}\n{said}", reply.text)
    }

    pub(crate) fn kind(&self) -> Choice {
        self.kind
    }

    /// Keeps the batch as a document. A PR review's comments go out without saying where each
    /// stands, so the owner hears which they have not adopted.
    pub(crate) fn keep(&self, inner: &impl Inner) -> Vec<Effect> {
        let mut effects = vec![Effect::Keep(view::document(inner, self.kind))];
        let open: Vec<String> = inner
            .all()
            .into_iter()
            .filter(|finding| finding.status == Status::Open)
            .map(|finding| finding.number.to_string())
            .collect();
        if self.kind.kind() == Kind::Pr && !open.is_empty() {
            effects.push(Effect::Notice(format!(
                "It includes {} you have not adopted: {}. Set aside or remove what the author \
                 should not read.",
                view::count(open.len(), "comment", "comments"),
                open.join(", ")
            )));
        }
        effects
    }

    /// The owner says what kind of review this is, which they may do until the walk starts.
    pub(crate) fn choose(
        &mut self,
        inner: &impl Inner,
        kind: Kind,
    ) -> Result<Vec<Effect>, Refusal> {
        if !matches!(inner.position().stage, Stage::Planning) {
            return Err(Refusal::KindFixed(self.kind.kind()));
        }
        self.kind = Choice::Owner(kind);
        self.news.push(News::Chose(kind));
        Ok(vec![Effect::Notice(format!(
            "This is {}: {}. The agent hears it with your next message.",
            kind.a(),
            kind.batch()
        ))])
    }

    pub(crate) fn act(
        &mut self,
        inner: &impl Inner,
        action: Action,
    ) -> Result<Vec<Effect>, String> {
        let acted = match action {
            Action::Said(remark) => self.said(remark),
            Action::Picked(chosen) => pick::act(self, inner, chosen),
            Action::Command(line) => Command::parse(&line).and_then(|c| c.run(self, inner)),
        };
        acted.map_err(|refusal| refusal.explain(Reader::Owner))
    }

    fn said(&mut self, remark: Remark) -> Result<Vec<Effect>, Refusal> {
        let text = Text::new(&remark.text).ok_or(Refusal::EmptyRemark)?;
        let about = remark.about.map_or(String::new(), |span| {
            format!(" (about {}:{}-{})", span.path, span.first, span.last)
        });
        Ok(vec![self.tell(format!("{text}{about}"))])
    }

    pub(crate) fn begin(&mut self, inner: &impl Inner) -> Result<Vec<Effect>, Refusal> {
        inner.begin()?;
        let now = match Spot::read(inner).current() {
            Some(here) => format!(
                "The walk starts in {} Begin with one or two sentences that place this part, \
                 then show the first piece of {}.",
                here.chapter(),
                here.place()
            ),
            None => "Every section is delegated, so the walk has finished.".into(),
        };
        Ok(vec![self.tell(format!(
            "[tool] The owner accepted the plan. {now}"
        ))])
    }

    pub(crate) fn delegate(
        &mut self,
        inner: &impl Inner,
        target: Target,
    ) -> Result<Vec<Effect>, Refusal> {
        let before = Spot::read(inner);
        let mut text = match target {
            Target::Current => {
                let here = before.current().ok_or(Refusal::NoCurrentSection)?;
                handed(inner, &before, here.section.ordinal)?
            }
            Target::Section(ordinal) => handed(inner, &before, ordinal)?,
            Target::Part(ordinal) => handed_part(inner, &before, ordinal)?,
        };
        if let Some(moved) = moved(&before, &Spot::read(inner)) {
            text.push(' ');
            text.push_str(&moved);
        }
        Ok(vec![self.tell(text)])
    }

    pub(crate) fn adopt(
        &mut self,
        inner: &impl Inner,
        known: Known,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.adopt(known.number())?;
        self.news.push(News::Adopted(known.name().into()));
        Ok(Vec::new())
    }

    pub(crate) fn reopen(
        &mut self,
        inner: &impl Inner,
        known: Known,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.reopen(known.number())?;
        self.news.push(News::Reopened(known.name().into()));
        Ok(Vec::new())
    }

    pub(crate) fn remove(
        &mut self,
        inner: &impl Inner,
        known: Known,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.remove(known.number())?;
        self.news.push(News::Removed(known.name().into()));
        Ok(Vec::new())
    }

    pub(crate) fn set_aside(
        &mut self,
        inner: &impl Inner,
        known: Known,
        reason: Text,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.set_aside(known.number(), reason.as_str())?;
        self.news.push(News::SetAside {
            name: known.name().into(),
            reason,
        });
        Ok(Vec::new())
    }

    pub(crate) fn answer(
        &mut self,
        inner: &impl Inner,
        asked: Asked,
        answer: Text,
    ) -> Result<Vec<Effect>, Refusal> {
        let (known, question) = (asked.known(), asked.ordinal());
        inner.decide(known.number(), question.index(), answer.as_str())?;
        self.news.push(News::Answered {
            name: known.name().into(),
            question,
            answer,
        });
        Ok(Vec::new())
    }

    /// Confirms a recommendation for the batch and sets the agent to record it at once.
    pub(crate) fn confirm(
        &mut self,
        inner: &impl Inner,
        noted: Noted,
    ) -> Result<Vec<Effect>, Refusal> {
        let number = noted.number();
        inner.confirm(number)?;
        let text = &noted.observation().text;
        Ok(vec![self.tell(match noted.reviewer() {
            None => format!(
                "[tool] The owner confirmed your recommendation {number}, \"{text}\", for the \
                 batch. Design it in full and record it with record_finding, naming observation \
                 {number}."
            ),
            Some(name) => format!(
                "[tool] The owner confirmed comment {number} by the reviewer {name}, \"{}\", \
                 for the batch. Check it against the code, design the change in full and record \
                 it with record_finding, naming observation {number}.",
                view::flat(text)
            ),
        })])
    }

    pub(crate) fn dismiss(
        &mut self,
        inner: &impl Inner,
        noted: Noted,
        reason: Option<Text>,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.dismiss(noted.number(), reason.as_ref().map(Text::as_str))?;
        self.news.push(News::Dismissed {
            observation: noted.observation().clone(),
            reason,
        });
        Ok(Vec::new())
    }

    pub(crate) fn restore(
        &mut self,
        inner: &impl Inner,
        noted: Noted,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.restore(noted.number())?;
        self.news.push(News::Restored(noted.observation().clone()));
        Ok(Vec::new())
    }

    /// A message for the agent, after the news it has not heard yet.
    fn tell(&mut self, text: String) -> Effect {
        let mut lines: Vec<String> = self.news.drain(..).map(|news| news.line()).collect();
        lines.push(text);
        Effect::Tell(lines.join("\n"))
    }
}

/// What the owner hands to the agent to review alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The current section.
    Current,
    /// A section, by its place across the plan.
    Section(Ordinal),
    /// Every section of a part still to be walked.
    Part(Ordinal),
}

/// Delegates one section and says so to the agent.
fn handed(inner: &impl Inner, before: &Spot, ordinal: Ordinal) -> Result<String, Refusal> {
    inner.delegate(ordinal.index())?;
    let path = usize::try_from(ordinal.index())
        .ok()
        .and_then(|index| before.parts().iter().flat_map(|p| &p.sections).nth(index))
        .map_or("", |section| section.path.as_str());
    let then = match before.position.stage {
        Stage::Planning => {
            "The plan is not accepted yet, so findings cannot be recorded; review it once the \
             owner begins the walk."
        }
        Stage::Walking | Stage::Finished => {
            "Review it alone against the project's rules, record what you find, and report in a \
             few sentences."
        }
    };
    Ok(format!(
        "[tool] The owner delegated section {ordinal}, {path}, to you. {then}"
    ))
}

/// Delegates what is left of a part and says so to the agent, naming its files.
fn handed_part(inner: &impl Inner, before: &Spot, ordinal: Ordinal) -> Result<String, Refusal> {
    inner.delegate_part(ordinal.index())?;
    let part = usize::try_from(ordinal.index())
        .ok()
        .and_then(|index| before.parts().get(index));
    let (title, files) = part.map_or((String::new(), Vec::new()), |part| {
        let files = part
            .sections
            .iter()
            .filter(|s| matches!(s.progress, Progress::Pending | Progress::Current))
            .map(|s| s.path.as_str())
            .collect();
        (part.title.clone(), files)
    });
    let then = match before.position.stage {
        Stage::Planning => {
            "The plan is not accepted yet, so findings cannot be recorded; review them once the \
             owner begins the walk."
        }
        Stage::Walking | Stage::Finished => {
            "Review them alone against the project's rules, one file per turn: record what you \
             find in each and report on it in a few sentences."
        }
    };
    Ok(format!(
        "[tool] The owner delegated part {ordinal}, \"{title}\", to you: {}. {then}",
        view::listed(&files)
    ))
}

/// What the agent hears when a delegation moved the walk on: where it is now, and the part it
/// entered when it entered one.
fn moved(before: &Spot, after: &Spot) -> Option<String> {
    let then = before.current()?.section.ordinal;
    match after.current() {
        Some(now) if now.section.ordinal == then => None,
        Some(now) => Some(match after.crossing(before) {
            Some(crossing) => format!(
                "{crossing} When the walk goes on, begin with one or two sentences that place \
                 this part, then show the first piece of {}.",
                now.place()
            ),
            None => format!("The walk moves on to {}.", now.place()),
        }),
        None => Some("The walk has finished: every section is walked or delegated.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::quack::batch::findings::Status;
    use crate::bindings::quack::feedback::reads::{Kind, State};
    use crate::fake::{Fake, sketch, span};
    use crate::inner::Walk;

    fn command(review: &mut Review, fake: &Fake, line: &str) -> Result<Vec<Effect>, String> {
        review.act(fake, Action::Command(line.into()))
    }

    #[test]
    fn keeping_a_pr_reviews_batch_names_the_comments_not_adopted() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "b").status(Status::Adopted))
            .with(sketch(3, "c").status(Status::SetAside("no".into())));
        let mut review = Review {
            kind: Choice::Owner(crate::kind::Kind::Pr),
            ..Review::default()
        };
        let kept = command(&mut review, &fake, "batch").unwrap();
        assert_eq!(
            kept[1..],
            [Effect::Notice(
                "It includes 1 comment you have not adopted: 1. Set aside or remove what the \
                 author should not read."
                    .into()
            )]
        );
        review.kind = Choice::Unsaid;
        assert_eq!(command(&mut review, &fake, "batch").unwrap().len(), 1);
    }

    fn say(review: &mut Review, fake: &Fake, text: &str) -> Result<Vec<Effect>, String> {
        review.act(
            fake,
            Action::Said(Remark {
                text: text.into(),
                about: None,
            }),
        )
    }

    fn tell(text: &str) -> Result<Vec<Effect>, String> {
        Ok(vec![Effect::Tell(text.into())])
    }

    #[test]
    fn manifest_names_the_skill_its_prompt_and_its_builtins() {
        let manifest = manifest();
        assert_eq!(manifest.name, "review");
        assert!(manifest.prompt.starts_with("# An interactive review"));
        assert_eq!(manifest.builtins, ["Read", "Grep", "Glob"]);
        assert_eq!(manifest.tools.len(), 12);
        assert_eq!(manifest.commands.len(), 12);
    }

    #[test]
    fn remark_goes_to_the_agent_as_written() {
        assert_eq!(
            say(&mut Review::default(), &Fake::walking(), "  why a trait?  "),
            tell("why a trait?")
        );
    }

    #[test]
    fn remark_about_selected_lines_names_them() {
        let remark = Remark {
            text: "why?".into(),
            about: Some(span("a.rs", 4, 9)),
        };
        assert_eq!(
            Review::default().act(&Fake::walking(), Action::Said(remark)),
            tell("why? (about a.rs:4-9)")
        );
    }

    #[test]
    fn empty_remark_is_refused() {
        assert_eq!(
            say(&mut Review::default(), &Fake::walking(), " \n"),
            Err("There is nothing to send: the remark is empty.".into())
        );
    }

    #[test]
    fn begin_tells_the_agent_the_first_file() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::planned(&["a.rs", "b.rs"]),
                "begin"
            ),
            tell(
                "[tool] The owner accepted the plan. The walk starts in part 1 of 1, \"the \
                  whole\": Everything in scope. Begin with one or two sentences that place this \
                  part, then show the first piece of a.rs, section 1 of 2."
            )
        );
    }

    #[test]
    fn begin_past_a_delegated_part_names_the_part_it_starts_in() {
        let fake = Fake::outlined(crate::fake::two_parts());
        fake.delegate_part(0).unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "begin"),
            tell(
                "[tool] The owner accepted the plan. The walk starts in part 2 of 2, \"the host \
                  side\": How the host runs it. Begin with one or two sentences that place this \
                  part, then show the first piece of c.rs, section 3 of 3."
            )
        );
    }

    #[test]
    fn begin_with_every_section_delegated_says_the_walk_has_finished() {
        let fake = Fake::planned(&["a.rs"]);
        fake.delegate(0).unwrap();
        let effects = command(&mut Review::default(), &fake, "begin").unwrap();
        assert_eq!(
            effects.last(),
            Some(&Effect::Tell(
                "[tool] The owner accepted the plan. Every section is delegated, so the walk \
                 has finished."
                    .into()
            ))
        );
    }

    #[test]
    fn begin_without_a_plan_says_to_wait_for_one() {
        assert_eq!(
            command(&mut Review::default(), &Fake::default(), "begin"),
            Err("There is no plan yet. Wait for the agent to propose one.".into())
        );
    }

    #[test]
    fn begin_while_walking_says_the_walk_is_under_way() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "begin"),
            Err("The plan is already accepted and the walk is under way.".into())
        );
    }

    #[test]
    fn delegate_the_current_section_says_what_is_current_now() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "delegate"),
            tell(
                "[tool] The owner delegated section 1, a.rs, to you. Review it alone against \
                  the project's rules, record what you find, and report in a few sentences. \
                  The walk moves on to b.rs, section 2 of 3."
            )
        );
    }

    #[test]
    fn delegate_a_later_section_names_only_it() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "delegate 3"),
            tell(
                "[tool] The owner delegated section 3, c.rs, to you. Review it alone against \
                  the project's rules, record what you find, and report in a few sentences."
            )
        );
    }

    #[test]
    fn delegate_the_last_current_section_says_the_walk_has_finished() {
        let fake = Fake::walking();
        fake.delegate(1).unwrap();
        fake.delegate(2).unwrap();
        let Ok(effects) = command(&mut Review::default(), &fake, "delegate 1") else {
            panic!("delegate refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(text.ends_with(" The walk has finished: every section is walked or delegated."));
    }

    #[test]
    fn delegate_while_planning_says_findings_wait_for_the_walk() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::planned(&["a.rs", "b.rs"]),
                "delegate 2"
            ),
            tell(
                "[tool] The owner delegated section 2, b.rs, to you. The plan is not accepted \
                  yet, so findings cannot be recorded; review it once the owner begins the walk."
            )
        );
    }

    #[test]
    fn delegate_without_a_number_and_no_current_section_asks_for_one() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::planned(&["a.rs"]),
                "delegate"
            ),
            Err(
                "No section is current, so name what to delegate: a section by its number, as \
                 in delegate 2, or a part, as in delegate part 1."
                    .into()
            )
        );
    }

    #[test]
    fn delegate_the_last_section_of_a_part_says_the_part_the_walk_enters() {
        let fake = Fake::walking().shown(1, 3);
        fake.advance().unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "delegate"),
            tell(
                "[tool] The owner delegated section 2, b.rs, to you. Review it alone against \
                  the project's rules, record what you find, and report in a few sentences. \
                  Part 1, \"the contract\", is finished. Now in part 2 of 2, \"the host side\": \
                  How the host runs it. When the walk goes on, begin with one or two sentences \
                  that place this part, then show the first piece of c.rs, section 3 of 3."
            )
        );
    }

    #[test]
    fn delegate_a_later_part_names_its_files_and_keeps_the_walk_where_it_is() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "delegate part 2"),
            tell(
                "[tool] The owner delegated part 2, \"the host side\", to you: c.rs. Review them \
                  alone against the project's rules, one file per turn: record what you find in \
                  each and report on it in a few sentences."
            )
        );
    }

    #[test]
    fn delegate_the_last_part_says_the_walk_has_finished() {
        let fake = Fake::walking();
        fake.delegate_part(1).unwrap();
        let Ok(effects) = command(&mut Review::default(), &fake, "delegate part 1") else {
            panic!("delegate refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(
            text.ends_with(
                "report on it in a few sentences. The walk has finished: every section is \
                 walked or delegated."
            ),
            "{text}"
        );
    }

    #[test]
    fn delegate_a_part_while_planning_says_findings_wait_for_the_walk() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::outlined(crate::fake::two_parts()),
                "delegate part 1"
            ),
            tell(
                "[tool] The owner delegated part 1, \"the contract\", to you: a.rs and b.rs. The \
                  plan is not accepted yet, so findings cannot be recorded; review them once the \
                  owner begins the walk."
            )
        );
    }

    #[test]
    fn delegate_a_part_with_nothing_left_is_refused_counting_from_one() {
        let fake = Fake::walking();
        fake.delegate_part(1).unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "delegate part 2"),
            Err(
                "Part 2 is not in the plan or has no file left to walk. Pick a part with a file \
                 that is pending or current."
                    .into()
            )
        );
    }

    #[test]
    fn names_are_listed_as_a_sentence_lists_them() {
        assert_eq!(view::listed(&["a.rs"]), "a.rs");
        assert_eq!(view::listed(&["a.rs", "b.rs"]), "a.rs and b.rs");
        assert_eq!(
            view::listed(&["a.rs", "b.rs", "c.rs"]),
            "a.rs, b.rs and c.rs"
        );
    }

    #[test]
    fn delegate_a_walked_section_is_refused_counting_from_one() {
        let fake = Fake::walking().shown(1, 3);
        fake.advance().unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "delegate 1"),
            Err(
                "Section 1 is not in the plan or is already walked or delegated. Pick a section \
                 that is pending or current."
                    .into()
            )
        );
    }

    #[test]
    fn delegate_once_finished_says_the_walk_has_finished() {
        assert_eq!(
            command(&mut Review::default(), &Fake::finished(), "delegate 1"),
            Err("The walk has finished: every section is walked or delegated.".into())
        );
    }

    #[test]
    fn aside_by_quoted_name_sets_the_finding_aside() {
        let fake = Fake::walking().with(sketch(1, "the fold"));
        let effects = command(&mut Review::default(), &fake, "aside \"The Fold\" not now");
        assert_eq!(effects, Ok(Vec::new()));
        assert_eq!(fake.finding(1).status, Status::SetAside("not now".into()));
    }

    #[test]
    fn aside_by_number_sets_the_finding_aside() {
        let fake = Fake::walking().with(sketch(1, "a")).with(sketch(2, "b"));
        command(&mut Review::default(), &fake, "aside 2 later").unwrap();
        assert_eq!(fake.finding(2).status, Status::SetAside("later".into()));
    }

    #[test]
    fn aside_of_an_unknown_finding_says_how_to_name_one() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "aside 4 later"),
            Err(
                "There is no finding 4. Name a finding by its number or by its name in quotes."
                    .into()
            )
        );
    }

    #[test]
    fn aside_without_a_reason_shows_the_usage() {
        let fake = Fake::walking().with(sketch(1, "a"));
        assert_eq!(
            command(&mut Review::default(), &fake, "aside 1"),
            Err(
                "Usage: aside <finding> <reason...>. Sets a finding aside with the reason; a \
                 finding is its number or its name in double quotes."
                    .into()
            )
        );
    }

    #[test]
    fn adopt_by_command_does_what_the_pick_does_and_waits_for_the_next_tell() {
        let fake = Fake::walking().with(sketch(1, "the fold"));
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "adopt \"The Fold\""),
            Ok(Vec::new())
        );
        assert_eq!(fake.finding(1).status, Status::Adopted);
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell("[tool] The owner adopted \"the fold\".\nnext")
        );
    }

    #[test]
    fn adopt_by_command_with_an_unanswered_question_is_refused_as_the_pick_is() {
        let fake = Fake::walking().with(sketch(1, "a").question("a trait?", None));
        assert_eq!(
            command(&mut Review::default(), &fake, "adopt 1"),
            Err(
                "It cannot be adopted while a question is unanswered: \"a trait?\". Select the \
                 question under the finding in the batch box and press RET to answer it, or use \
                 the answer command."
                    .into()
            )
        );
    }

    #[test]
    fn adopt_by_command_of_an_adopted_finding_is_refused_as_the_pick_is() {
        let fake = Fake::walking().with(sketch(1, "a").status(Status::Adopted));
        assert_eq!(
            command(&mut Review::default(), &fake, "adopt 1"),
            Err("That item does not offer \"adopt\" now; it offers reopen, open, remove.".into())
        );
    }

    #[test]
    fn reopen_by_command_returns_the_finding_to_open_and_tells_the_agent() {
        let fake = Fake::walking().with(sketch(1, "a").status(Status::SetAside("no".into())));
        let mut review = Review::default();
        command(&mut review, &fake, "reopen 1").unwrap();
        assert_eq!(fake.finding(1).status, Status::Open);
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell("[tool] The owner reopened \"a\".\nnext")
        );
    }

    #[test]
    fn remove_by_command_takes_the_finding_out_and_tells_the_agent_not_to_record_it_again() {
        let fake = Fake::walking().with(sketch(1, "a")).with(sketch(2, "b"));
        let mut review = Review::default();
        command(&mut review, &fake, "remove 1").unwrap();
        let numbers: Vec<_> = crate::inner::Batch::all(&fake)
            .iter()
            .map(|f| f.number)
            .collect();
        assert_eq!(numbers, [2]);
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell(
                "[tool] The owner removed \"a\" from the batch. It is no longer a finding; do \
                 not record it again unless the owner asks.\nnext"
            )
        );
    }

    #[test]
    fn adopt_by_command_of_an_unknown_finding_says_how_to_name_one() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::walking(),
                "adopt \"nothing\""
            ),
            Err(
                "No finding is named \"nothing\". Name a finding by its number or by its name in \
                 quotes."
                    .into()
            )
        );
    }

    #[test]
    fn answer_records_the_answer_to_the_question_counted_from_one() {
        let fake = Fake::walking().with(sketch(1, "a").question("q1", None).question("q2", None));
        command(&mut Review::default(), &fake, "answer 1 2 use a trait").unwrap();
        assert_eq!(
            fake.finding(1).questions[1].answer.as_deref(),
            Some("use a trait")
        );
    }

    #[test]
    fn answer_past_the_last_question_names_it_from_one() {
        let fake = Fake::walking().with(sketch(1, "a").question("q1", None));
        assert_eq!(
            command(&mut Review::default(), &fake, "answer 1 2 yes"),
            Err(
                "That finding has no question 2. Questions are counted from 1 in the order \
                 they were listed."
                    .into()
            )
        );
    }

    fn answers(fake: &Fake, number: u32) -> Vec<Option<String>> {
        fake.finding(number)
            .questions
            .into_iter()
            .map(|question| question.answer)
            .collect()
    }

    /// Finding 1 with one question answered and one not; finding 2 with two unanswered.
    fn asking() -> Fake {
        Fake::walking()
            .with(
                sketch(1, "the fold")
                    .question("a trait?", Some("yes"))
                    .question("rename it?", None),
            )
            .with(
                sketch(2, "echo")
                    .question("keep the field?", None)
                    .question("check it?", None),
            )
    }

    #[test]
    fn answer_without_the_question_answers_the_finding_s_only_unanswered_one() {
        let fake = asking();
        command(&mut Review::default(), &fake, "answer 1 Yes, keep it").unwrap();
        assert_eq!(
            answers(&fake, 1),
            [Some("yes".into()), Some("Yes, keep it".into())]
        );
    }

    #[test]
    fn answer_alone_answers_the_batch_s_only_unanswered_question() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "the field").question("keep it?", None));
        let mut review = Review::default();
        command(
            &mut review,
            &fake,
            "answer I think the field should remain and checked",
        )
        .unwrap();
        assert_eq!(
            answers(&fake, 2),
            [Some("I think the field should remain and checked".into())]
        );
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner answered question 1 of \"the field\": I think the field \
                 should remain and checked.\ngo on"
            )
        );
    }

    #[test]
    fn a_quoted_answer_is_recorded_without_its_quotes() {
        let fake = Fake::walking().with(sketch(1, "a").question("keep it?", None));
        command(&mut Review::default(), &fake, "answer 1 \"keep it\"").unwrap();
        assert_eq!(answers(&fake, 1), [Some("keep it".into())]);
    }

    #[test]
    fn the_owner_s_first_attempts_now_answer_or_say_the_line() {
        let fake = Fake::walking().with(sketch(1, "the field").question("keep it?", None));
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "answer"),
            Err("Type the answer after the question: answer 1 1 followed by your answer.".into())
        );
        command(
            &mut review,
            &fake,
            "answer 1 \"I think the field should remain\"",
        )
        .unwrap();
        assert_eq!(
            answers(&fake, 1),
            [Some("I think the field should remain".into())]
        );
    }

    #[test]
    fn answer_with_the_question_named_changes_an_answer_given() {
        let fake = asking();
        command(&mut Review::default(), &fake, "answer 1 1 no").unwrap();
        assert_eq!(answers(&fake, 1), [Some("no".into()), None]);
    }

    #[test]
    fn a_bare_answer_lists_every_unanswered_question_with_its_line() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer"),
            Err(
                "Type the answer too. These questions are waiting for one; type the line for one \
                 of them followed by your answer.\n\
                 Finding 1, \"the fold\", asks \"rename it?\": type answer 1 2 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
    }

    #[test]
    fn an_answer_that_fits_several_questions_in_the_batch_lists_them() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer yes"),
            Err(
                "More than one question is waiting for an answer, so say which one this \
                 answers: type the line for it followed by your answer.\n\
                 Finding 1, \"the fold\", asks \"rename it?\": type answer 1 2 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
    }

    #[test]
    fn an_answer_that_fits_several_questions_of_a_finding_lists_them() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer \"echo\" yes"),
            Err(
                "Finding 2, \"echo\", has more than one question waiting for an answer, so say \
                 which one this answers: type the line for it followed by your answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
    }

    #[test]
    fn a_finding_without_an_answer_lists_its_questions_waiting() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer 2"),
            Err(
                "Type the answer too. These questions are waiting for one; type the line for one \
                 of them followed by your answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer 2 1"),
            Err("Type the answer after the question: answer 2 1 followed by your answer.".into())
        );
    }

    #[test]
    fn an_answer_with_no_question_waiting_says_how_to_change_one() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "b").question("keep it?", Some("yes")));
        assert_eq!(
            command(&mut Review::default(), &fake, "answer yes"),
            Err(
                "No question in the batch is waiting for an answer. To change an answer, name \
                 the finding and the question, as in answer 1 2 followed by the new answer."
                    .into()
            )
        );
        assert_eq!(
            command(&mut Review::default(), &fake, "answer 2 no"),
            Err(
                "Finding 2, \"b\", has no question waiting for an answer. To change an answer, \
                 name the question too, as in answer 2 1 followed by the new answer."
                    .into()
            )
        );
        assert_eq!(
            command(&mut Review::default(), &fake, "answer 1 no"),
            Err("Finding 1, \"a\", has no questions.".into())
        );
    }

    #[test]
    fn adopt_with_two_unanswered_questions_points_at_each_row() {
        let fake = Fake::walking().with(sketch(1, "a").question("q1?", None).question("q2?", None));
        assert_eq!(
            command(&mut Review::default(), &fake, "adopt 1"),
            Err(
                "It cannot be adopted while questions are unanswered: \"q1?\", \"q2?\". Select \
                 each question under the finding in the batch box and press RET to answer it, \
                 or use the answer command."
                    .into()
            )
        );
    }

    #[test]
    fn owner_actions_wait_for_the_next_tell_in_order() {
        let fake = Fake::walking()
            .with(sketch(1, "a").question("q", None))
            .with(sketch(2, "b"));
        let mut review = Review::default();
        command(&mut review, &fake, "answer 1 1 yes").unwrap();
        command(&mut review, &fake, "aside \"b\" not now").unwrap();
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner answered question 1 of \"a\": yes.\n\
                  [tool] The owner set \"b\" aside: not now.\n\
                  go on"
            )
        );
        assert_eq!(say(&mut review, &fake, "next"), tell("next"));
    }

    #[test]
    fn news_goes_ahead_of_a_begin() {
        let fake = Fake::planned(&["a.rs"]);
        let mut review = Review::default();
        review.hear(Reply {
            text: String::new(),
            news: Some(News::Reopened("a".into())),
            kind: None,
        });
        let effects = command(&mut review, &fake, "begin").unwrap();
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(text.starts_with("[tool] The owner reopened \"a\".\n[tool] The owner accepted"));
    }

    #[test]
    fn a_finished_walk_is_told_with_the_next_remark() {
        let mut review = Review::default();
        let text = review.hear(Reply {
            text: "a.rs is walked.".into(),
            news: Some(News::Finished),
            kind: None,
        });
        assert_eq!(text, "a.rs is walked.");
        assert_eq!(
            say(&mut review, &Fake::finished(), "and now?"),
            tell("[tool] The walk has finished: every section is walked or delegated.\nand now?")
        );
    }

    use crate::kind::Kind as ReviewKind;

    fn proposed(review: &mut Review, kind: ReviewKind) -> String {
        review.hear(Reply {
            text: "The plan awaits.".into(),
            news: None,
            kind: Some(kind),
        })
    }

    #[test]
    fn a_review_nobody_named_is_a_code_review() {
        assert_eq!(Review::default().kind().kind(), ReviewKind::Code);
    }

    #[test]
    fn the_agent_proposes_the_kind_and_hears_it_back() {
        let mut review = Review::default();
        assert_eq!(
            proposed(&mut review, ReviewKind::Pr),
            "The plan awaits.\nIt is a PR review: the batch is feedback for the change's author."
        );
        assert_eq!(review.kind(), Choice::Proposed(ReviewKind::Pr));
        proposed(&mut review, ReviewKind::Code);
        assert_eq!(review.kind(), Choice::Proposed(ReviewKind::Code));
    }

    #[test]
    fn the_owners_kind_stands_over_the_agents_proposal_and_reaches_the_agent() {
        let fake = Fake::planned(&["a.rs"]);
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "kind pr"),
            Ok(vec![Effect::Notice(
                "This is a PR review: the batch is feedback for the change's author. The agent \
                 hears it with your next message."
                    .into()
            )])
        );
        assert_eq!(
            proposed(&mut review, ReviewKind::Code),
            "The plan awaits.\nThe owner chose a PR review, so it stays one: the batch is \
             feedback for the change's author."
        );
        assert_eq!(review.kind(), Choice::Owner(ReviewKind::Pr));
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner chose a PR review: the batch is feedback for the change's \
                 author. Propose the plan with that kind.\ngo on"
            )
        );
    }

    #[test]
    fn the_kind_is_settled_once_the_walk_starts() {
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &Fake::walking(), "kind pr"),
            Err(
                "This is a code review and stays one: the kind is settled once the walk starts."
                    .into()
            )
        );
        assert_eq!(review.kind(), Choice::Unsaid);
    }

    #[test]
    fn kind_takes_code_or_pr() {
        let fake = Fake::default();
        assert!(command(&mut Review::default(), &fake, "kind code").is_ok());
        assert!(
            command(&mut Review::default(), &fake, "kind mine")
                .is_err_and(|refusal| refusal.starts_with("Usage: kind <code | pr>."))
        );
    }

    #[test]
    fn batch_keeps_the_document() {
        let fake = Fake::walking().with(sketch(1, "a"));
        assert_eq!(
            command(&mut Review::default(), &fake, "batch"),
            Ok(vec![Effect::Keep(crate::view::document(
                &fake,
                Choice::Unsaid
            ))])
        );
    }

    #[test]
    fn unknown_command_lists_the_commands() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "go"),
            Err(
                "There is no command \"go\". The commands are begin, delegate, adopt, reopen, \
                 remove, aside, answer, batch, dismiss, restore, kind, end."
                    .into()
            )
        );
    }

    /// The fold read: 1 a concern, 2 a recommendation.
    fn read() -> Fake {
        Fake::walking().shown(1, 9).read(
            "Sound, with one doubt.",
            &[
                (2, 3, Kind::Concern, "It ignores errors."),
                (5, 5, Kind::Recommendation, "Return a Result."),
            ],
        )
    }

    #[test]
    fn batch_with_a_number_confirms_the_recommendation_as_the_verb_does() {
        let fake = read();
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "batch 2"),
            tell(
                "[tool] The owner confirmed your recommendation 2, \"Return a Result.\", for the \
                 batch. Design it in full and record it with record_finding, naming observation 2."
            )
        );
        assert_eq!(fake.observation(2).state, State::Confirmed);
        assert_eq!(
            command(&mut review, &fake, "batch"),
            Ok(vec![Effect::Keep(crate::view::document(
                &fake,
                Choice::Unsaid
            ))])
        );
    }

    #[test]
    fn batch_with_the_number_of_a_concern_is_refused_as_the_pick_is() {
        assert_eq!(
            command(&mut Review::default(), &read(), "batch 1"),
            Err("That item does not offer \"batch\" now; it offers dismiss, open.".into())
        );
    }

    #[test]
    fn a_command_naming_no_observation_says_how_to_name_one() {
        assert_eq!(
            command(&mut Review::default(), &read(), "dismiss 9"),
            Err(
                "There is no observation 9. Name an observation by the number it has in the \
                 feedback box."
                    .into()
            )
        );
    }

    #[test]
    fn dismiss_with_a_reason_tells_it_with_the_next_remark_as_guidance() {
        let fake = read();
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "dismiss 1 we log them upstream"),
            Ok(Vec::new())
        );
        assert_eq!(
            fake.observation(1).state,
            State::Dismissed(Some("we log them upstream".into()))
        );
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner dismissed your observation 1, a concern: \"It ignores errors.\" \
                 Their reason: we log them upstream. Take it as guidance for the rest of the \
                 review.\ngo on"
            )
        );
    }

    #[test]
    fn restore_by_command_stands_the_observation_again() {
        let fake = read();
        let mut review = Review::default();
        command(&mut review, &fake, "dismiss 2").unwrap();
        command(&mut review, &fake, "restore 2").unwrap();
        assert_eq!(fake.observation(2).state, State::Standing);
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner dismissed your observation 2, a recommendation: \"Return a \
                 Result.\" Take it as guidance for the rest of the review.\n\
                 [tool] The owner restored your observation 2, a recommendation: \"Return a \
                 Result.\" It stands again.\n\
                 go on"
            )
        );
        assert_eq!(
            command(&mut review, &fake, "restore 2"),
            Err("That item does not offer \"restore\" now; it offers batch, dismiss, open.".into())
        );
    }

    #[test]
    fn a_confirmation_goes_after_the_news_the_agent_has_not_heard() {
        let fake = read();
        let mut review = Review::default();
        command(&mut review, &fake, "dismiss 1").unwrap();
        let Ok(effects) = command(&mut review, &fake, "batch 2") else {
            panic!("batch refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(
            text.starts_with("[tool] The owner dismissed your observation 1")
                && text.contains("\n[tool] The owner confirmed your recommendation 2"),
            "{text}"
        );
    }
}
