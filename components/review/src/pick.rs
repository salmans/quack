use std::cmp::Reverse;

use crate::ahead;
use crate::bindings::exports::quack::skill::session::{Effect, Pick};
use crate::bindings::quack::batch::findings::Status;
use crate::bindings::quack::feedback::reads::{self, Kind, State};
use crate::bindings::quack::skill::score::Score;
use crate::bindings::quack::skill::view::{Body, Enter, Item, Outline, Pane, Tone};
use crate::bindings::quack::walk::walker::{Omission, Part, Progress, Section, Skim};
use crate::bookmarks::Marks;
use crate::command;
use crate::inner::Inner;
use crate::look::Looks;
use crate::refusal::Refusal;
use crate::review::{Review, Target};
use crate::score;
use crate::stops::Stop;
use crate::text::{Asked, Closing, Known, Noted, Ordinal, Text};
use crate::trail::Stack;
use crate::view::{self, Chapter};
use kit::types::Span;

/// Something the owner may do to an item.
pub(crate) trait Verb {
    fn name(&self) -> &'static str;
}

/// A pane of items the owner may pick from. What an item offers is said once, by `offers`,
/// and both the rendered item and the pick read it.
pub(crate) trait Listing {
    const PANE: &'static str;
    const TITLE: &'static str;
    type Subject;
    type Verb: Verb;

    fn subjects(inner: &impl Inner) -> Vec<Self::Subject>;
    /// Every subject a pick may name: the ones on screen, unless the pane shows fewer than it
    /// once did, when picks recorded against the fuller pane must still replay.
    fn reachable(inner: &impl Inner) -> Vec<Self::Subject> {
        Self::subjects(inner)
    }
    /// What the pane's title bar counts of its subjects.
    fn tally(subjects: &[Self::Subject]) -> String;
    fn id(subject: &Self::Subject) -> String;
    fn label(subject: &Self::Subject) -> String;
    fn detail(subject: &Self::Subject) -> Vec<String>;
    fn tone(subject: &Self::Subject) -> Tone;
    /// How deep the subject sits under the subjects before it.
    fn depth(subject: &Self::Subject) -> u8;
    fn offers(subject: &Self::Subject) -> Vec<Self::Verb>;
    /// What RET or a click on the subject does: lists its verbs, unless the pane says otherwise.
    fn enter(_: &Self::Subject) -> Enter {
        Enter::Choose
    }
    /// How much the subject matters; most panes score nothing.
    fn score(_: &Self::Subject) -> Option<Score> {
        None
    }
    fn apply(
        verb: Self::Verb,
        subject: Self::Subject,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal>;
}

pub(crate) fn pane<L: Listing>(inner: &impl Inner) -> Pane {
    let subjects = L::subjects(inner);
    let items = subjects
        .iter()
        .map(|subject| Item {
            id: L::id(subject),
            label: L::label(subject),
            detail: L::detail(subject),
            tone: L::tone(subject),
            depth: L::depth(subject),
            enter: L::enter(subject),
            score: L::score(subject),
            verbs: L::offers(subject)
                .into_iter()
                .map(|verb| verb.name().to_owned())
                .collect(),
        })
        .collect();
    Pane {
        id: L::PANE.into(),
        title: L::TITLE.into(),
        body: Body::Items(Outline {
            items,
            tally: L::tally(&subjects),
        }),
    }
}

pub(crate) fn act(
    review: &mut Review,
    inner: &impl Inner,
    pick: Pick,
) -> Result<Vec<Effect>, Refusal> {
    match pick.pane.as_str() {
        <Parts as Listing>::PANE => choose::<Parts>(review, inner, pick),
        <Findings as Listing>::PANE => choose::<Findings>(review, inner, pick),
        <Opinions as Listing>::PANE => choose::<Opinions>(review, inner, pick),
        <Marks as Listing>::PANE => choose::<Marks>(review, inner, pick),
        <Stack as Listing>::PANE => choose::<Stack>(review, inner, pick),
        <Looks as Listing>::PANE => choose::<Looks>(review, inner, pick),
        _ => Err(Refusal::NoPane(pick.pane)),
    }
}

fn choose<L: Listing>(
    review: &mut Review,
    inner: &impl Inner,
    pick: Pick,
) -> Result<Vec<Effect>, Refusal> {
    let Some(subject) = L::reachable(inner)
        .into_iter()
        .find(|subject| L::id(subject) == pick.item)
    else {
        return Err(Refusal::NoItem {
            pane: L::PANE,
            item: pick.item,
        });
    };
    perform::<L>(review, inner, subject, &pick.verb)
}

/// Does the verb of this name to the subject, when the subject offers it now: a pick and a
/// command both come here.
pub(crate) fn perform<L: Listing>(
    review: &mut Review,
    inner: &impl Inner,
    subject: L::Subject,
    verb: &str,
) -> Result<Vec<Effect>, Refusal> {
    let verb = offered::<L>(&subject, verb)?;
    L::apply(verb, subject, review, inner)
}

/// Does a verb a command built with arguments of its own, when the subject offers a verb of that
/// name now.
pub(crate) fn exert<L: Listing>(
    review: &mut Review,
    inner: &impl Inner,
    subject: L::Subject,
    verb: L::Verb,
) -> Result<Vec<Effect>, Refusal> {
    offered::<L>(&subject, verb.name())?;
    L::apply(verb, subject, review, inner)
}

/// The verb of this name the subject offers now.
fn offered<L: Listing>(subject: &L::Subject, verb: &str) -> Result<L::Verb, Refusal> {
    let offered = L::offers(subject);
    let names = offered.iter().map(Verb::name).collect();
    offered
        .into_iter()
        .find(|offer| offer.name() == verb)
        .ok_or_else(|| Refusal::NotOffered {
            verb: verb.into(),
            offered: names,
        })
}

/// The plan pane: each part over its sections, then what is left out.
pub(crate) struct Parts;

/// A row of the plan pane.
pub(crate) enum Row {
    /// A part with its place in the plan.
    Part(Ordinal, Part),
    /// A section with its place across the plan and the places picked in it.
    Section(Ordinal, Section, Vec<Stop>),
    /// Lines the agent skipped in a section, with the section's place and path.
    Skimmed(Ordinal, String, Skim),
    /// The heading over what is left out, with how many things are.
    LeftOut(usize),
    /// One thing left out, with its place in the list.
    Omitted(Ordinal, Omission),
}

/// What the owner may do to a row, with the part, section or skipped lines it is done to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlanVerb {
    Delegate(Target),
    /// Opens skipped lines in the owner's editor.
    Open(Span),
    /// Asks the agent to walk the owner through skipped lines, given with the agent's hint.
    Ask(Span, Option<String>),
}

impl Verb for PlanVerb {
    fn name(&self) -> &'static str {
        match self {
            Self::Delegate(_) => "delegate",
            Self::Open(_) => "open",
            Self::Ask(..) => "ask",
        }
    }
}

/// The lines of a skim in its section's file.
fn skimmed(path: &str, skim: &Skim) -> Span {
    Span {
        path: path.to_owned(),
        first: skim.first,
        last: skim.last,
    }
}

impl Listing for Parts {
    const PANE: &'static str = "plan";
    const TITLE: &'static str = "Plan";
    type Subject = Row;
    type Verb = PlanVerb;

    fn subjects(inner: &impl Inner) -> Vec<Row> {
        let Some(plan) = inner.plan() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for Chapter {
            ordinal,
            part,
            sections,
        } in view::numbered(&plan)
        {
            rows.push(Row::Part(ordinal, part.clone()));
            for (ordinal, section) in sections {
                let stops = inner.stops(|stops| stops.of(&section.path).to_vec());
                rows.push(Row::Section(ordinal, section.clone(), stops));
                rows.extend(
                    section
                        .skims
                        .iter()
                        .map(|skim| Row::Skimmed(ordinal, section.path.clone(), skim.clone())),
                );
            }
        }
        if !plan.left_out.is_empty() {
            rows.push(Row::LeftOut(plan.left_out.len()));
        }
        for (index, omission) in (0..).zip(plan.left_out) {
            rows.push(Row::Omitted(Ordinal::of(index), omission));
        }
        rows
    }

    /// The files done, of those planned.
    fn tally(rows: &[Row]) -> String {
        let sections = rows.iter().filter_map(|row| match row {
            Row::Section(_, section, _) => Some(section),
            _ => None,
        });
        let (done, all) = view::finished(sections);
        format!("{done}/{all}")
    }

    // Sections are their number alone, so no other row's id can be taken for one.
    fn id(row: &Row) -> String {
        match row {
            Row::Part(ordinal, _) => format!("part {ordinal}"),
            Row::Section(ordinal, ..) => ordinal.to_string(),
            Row::Skimmed(ordinal, _, skim) => {
                format!("{ordinal} skipped {}-{}", skim.first, skim.last)
            }
            Row::LeftOut(_) => "left out".into(),
            Row::Omitted(ordinal, _) => format!("left out {ordinal}"),
        }
    }

    fn label(row: &Row) -> String {
        match row {
            Row::Part(ordinal, part) => format!("{ordinal}. {}", part.title),
            Row::Section(_, section, _) => section.path.clone(),
            Row::Skimmed(_, _, skim) => match &skim.hint {
                Some(hint) => hint.clone(),
                None => format!("Lines {} to {}, skipped.", skim.first, skim.last),
            },
            Row::LeftOut(_) => "Left out".into(),
            Row::Omitted(_, omission) => omission.what.clone(),
        }
    }

    fn detail(row: &Row) -> Vec<String> {
        match row {
            Row::Part(_, part) => vec![part.about.clone(), view::done(part)],
            Row::Section(_, section, stops) => {
                let picked = stops.iter().map(Stop::line);
                view::section_lines(section)
                    .into_iter()
                    .chain(picked)
                    .collect()
            }
            Row::Skimmed(_, path, skim) => vec![format!(
                "Lines {} to {} of {path}, skipped without a walk-through.",
                skim.first, skim.last
            )],
            Row::LeftOut(things) => vec![format!(
                "{} in scope that the walk will not visit.",
                view::count(*things, "thing", "things")
            )],
            Row::Omitted(_, omission) => vec![omission.why.clone()],
        }
    }

    fn tone(row: &Row) -> Tone {
        match row {
            Row::Part(_, part) => {
                let fates = || part.sections.iter().map(|section| &section.progress);
                if fates().any(|p| matches!(p, Progress::Pending | Progress::Current)) {
                    Tone::Plain
                } else if fates().all(|p| *p == Progress::Delegated) {
                    Tone::Muted
                } else {
                    Tone::Settled
                }
            }
            Row::Section(_, section, _) => match section.progress {
                Progress::Pending => Tone::Plain,
                Progress::Current => Tone::Pending,
                Progress::Walked => Tone::Settled,
                Progress::Delegated => Tone::Muted,
            },
            Row::Skimmed(..) | Row::LeftOut(_) | Row::Omitted(..) => Tone::Muted,
        }
    }

    fn depth(row: &Row) -> u8 {
        match row {
            Row::Part(..) | Row::LeftOut(_) => 0,
            Row::Section(..) | Row::Omitted(..) => 1,
            Row::Skimmed(..) => 2,
        }
    }

    fn offers(row: &Row) -> Vec<PlanVerb> {
        let open =
            |section: &Section| matches!(section.progress, Progress::Pending | Progress::Current);
        match row {
            Row::Part(ordinal, part) if part.sections.iter().any(open) => {
                vec![PlanVerb::Delegate(Target::Part(*ordinal))]
            }
            Row::Section(ordinal, section, _) if open(section) => {
                vec![PlanVerb::Delegate(Target::Section(*ordinal))]
            }
            Row::Skimmed(_, path, skim) => {
                let span = skimmed(path, skim);
                vec![
                    PlanVerb::Open(span.clone()),
                    PlanVerb::Ask(span, skim.hint.clone()),
                ]
            }
            Row::Part(..) | Row::Section(..) | Row::LeftOut(_) | Row::Omitted(..) => Vec::new(),
        }
    }

    fn apply(
        verb: PlanVerb,
        _: Row,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        match verb {
            PlanVerb::Delegate(target) => review.delegate(inner, target),
            PlanVerb::Open(span) => Ok(vec![Effect::Edit(span)]),
            PlanVerb::Ask(span, hint) => {
                let place = format!("lines {} to {} of {}", span.first, span.last, span.path);
                let text = match hint {
                    Some(hint) => format!(
                        "Walk me through {place}. You skipped them with this hint: {}",
                        Closing(&hint)
                    ),
                    None => format!("Walk me through {place}, which you skipped."),
                };
                Ok(vec![Effect::Tell(text)])
            }
        }
    }
}

/// The batch pane: each finding over its questions.
pub(crate) struct Findings;

/// A row of the batch pane.
pub(crate) enum Entry {
    Finding(Known),
    Question(Asked),
}

/// What the owner may do to a finding's own row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FindingVerb {
    Adopt,
    Reopen,
    Open,
    /// Takes the finding out of the batch for good.
    Remove,
    /// Raises the finding's score to this one.
    Louder(Score),
    /// Lowers it to this one.
    Softer(Score),
}

impl FindingVerb {
    /// The verb's name, which the command that does it also bears.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Adopt => "adopt",
            Self::Reopen => "reopen",
            Self::Open => "open",
            Self::Remove => "remove",
            Self::Louder(_) => "louder",
            Self::Softer(_) => "softer",
        }
    }
}

/// What the owner may do to a row of the batch pane, with what it is done to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BatchVerb {
    Finding(FindingVerb, Known),
    /// Puts the answer command for the question in the owner's input line.
    Answer(Asked),
}

impl Verb for BatchVerb {
    fn name(&self) -> &'static str {
        match self {
            Self::Finding(verb, _) => verb.word(),
            Self::Answer(_) => command::ANSWER,
        }
    }
}

impl Listing for Findings {
    const PANE: &'static str = "batch";
    const TITLE: &'static str = "Batch";
    type Subject = Entry;
    type Verb = BatchVerb;

    /// The findings, loudest first, each over its questions.
    fn subjects(inner: &impl Inner) -> Vec<Entry> {
        let mut every = Known::every(inner);
        every.sort_by_key(|known| score::order(known.finding()));
        every
            .into_iter()
            .flat_map(|known| {
                let questions = known.asked().into_iter().map(Entry::Question);
                std::iter::once(Entry::Finding(known)).chain(questions)
            })
            .collect()
    }

    /// The findings.
    fn tally(entries: &[Entry]) -> String {
        let findings = entries.iter().filter(|e| matches!(e, Entry::Finding(_)));
        findings.count().to_string()
    }

    // A finding is its number alone; a question's id has words in it, so the two never meet.
    fn id(entry: &Entry) -> String {
        match entry {
            Entry::Finding(known) => known.number().to_string(),
            Entry::Question(asked) => {
                format!("{} question {}", asked.known().number(), asked.ordinal())
            }
        }
    }

    fn label(entry: &Entry) -> String {
        match entry {
            Entry::Finding(known) => {
                let label = format!("{}. {}", known.number(), known.name());
                match known.unanswered().len() {
                    0 => label,
                    n => format!("{label} · {n}?"),
                }
            }
            Entry::Question(asked) => asked.ask().into(),
        }
    }

    fn detail(entry: &Entry) -> Vec<String> {
        match entry {
            Entry::Finding(known) => view::marked(known.finding()),
            Entry::Question(asked) => match asked.answer() {
                Some(answer) => vec![format!("→ {answer}")],
                None => vec!["Not answered yet.".into()],
            },
        }
    }

    fn tone(entry: &Entry) -> Tone {
        match entry {
            Entry::Finding(known) => match known.finding().status {
                Status::Open => Tone::Pending,
                Status::Adopted => Tone::Settled,
                Status::SetAside(_) => Tone::Muted,
            },
            Entry::Question(asked) => match asked.answer() {
                Some(_) => Tone::Settled,
                None => Tone::Pending,
            },
        }
    }

    fn depth(entry: &Entry) -> u8 {
        match entry {
            Entry::Finding(_) => 0,
            Entry::Question(_) => 1,
        }
    }

    fn score(entry: &Entry) -> Option<Score> {
        match entry {
            Entry::Finding(known) => score::standing(known.finding()),
            Entry::Question(_) => None,
        }
    }

    fn offers(entry: &Entry) -> Vec<BatchVerb> {
        match entry {
            Entry::Finding(known) => {
                let verbs = match known.finding().status {
                    Status::Open => [FindingVerb::Adopt, FindingVerb::Open, FindingVerb::Remove],
                    Status::Adopted | Status::SetAside(_) => {
                        [FindingVerb::Reopen, FindingVerb::Open, FindingVerb::Remove]
                    }
                };
                let score = score::standing(known.finding());
                verbs
                    .into_iter()
                    .chain(score::louder(score).map(FindingVerb::Louder))
                    .chain(score::softer(score).map(FindingVerb::Softer))
                    .map(|verb| BatchVerb::Finding(verb, known.clone()))
                    .collect()
            }
            Entry::Question(asked) => vec![BatchVerb::Answer(asked.clone())],
        }
    }

    fn apply(
        verb: BatchVerb,
        _: Entry,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        match verb {
            BatchVerb::Finding(FindingVerb::Adopt, known) => review.adopt(inner, known),
            BatchVerb::Finding(FindingVerb::Reopen, known) => review.reopen(inner, known),
            BatchVerb::Finding(FindingVerb::Remove, known) => review.remove(inner, known),
            BatchVerb::Finding(FindingVerb::Louder(score) | FindingVerb::Softer(score), known) => {
                review.rate(inner, known, score)
            }
            BatchVerb::Finding(FindingVerb::Open, known) => {
                Ok(vec![Effect::Edit(known.finding().site.clone())])
            }
            BatchVerb::Answer(asked) => Ok(vec![Effect::Draft(command::line(&asked))]),
        }
    }
}

/// The feedback pane: the agent's read of each piece, newest first, each over its observations,
/// the dismissed ones last.
pub(crate) struct Opinions;

/// A row of the feedback pane.
pub(crate) enum Line {
    /// A piece with the agent's read of it.
    Read(reads::Piece, reads::Read),
    /// The heading over what reviewers wrote on the forge, which sets it apart from the read.
    Reviewers,
    Observation(Noted),
}

/// What the owner may do to an observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Treatment {
    /// Confirms a recommendation or a comment fix for the batch.
    Batch,
    /// Dismisses it, with the reason when the command gave one.
    Dismiss(Option<Text>),
    Restore,
    /// Asks for a second opinion, which argues the other side.
    Challenge,
    Open,
}

impl Treatment {
    /// The verb's name, which the command that does it also bears.
    pub(crate) const fn word(&self) -> &'static str {
        match self {
            Self::Batch => "batch",
            Self::Dismiss(_) => "dismiss",
            Self::Restore => "restore",
            Self::Challenge => "challenge",
            Self::Open => "open",
        }
    }
}

/// A treatment with the observation it is done to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Handling(pub(crate) Treatment, pub(crate) Noted);

impl Verb for Handling {
    fn name(&self) -> &'static str {
        self.0.word()
    }
}

impl Listing for Opinions {
    const PANE: &'static str = "feedback";
    const TITLE: &'static str = "Feedback";
    type Subject = Line;
    type Verb = Handling;

    // Every read, newest first, so a pick of an earlier read's observation still applies.
    fn reachable(inner: &impl Inner) -> Vec<Line> {
        let noted = Noted::every(inner);
        let mut rows = Vec::new();
        for account in inner.accounts().into_iter().rev() {
            let Some(read) = account.read else { continue };
            let span = account.piece.span.clone();
            rows.push(Line::Read(account.piece, read));
            rows.extend(
                noted
                    .iter()
                    .filter(|n| n.reviewer().is_none() && n.piece().span == span)
                    .cloned()
                    .map(Line::Observation),
            );
        }
        let heard = noted.into_iter().filter(|n| n.reviewer().is_some());
        rows.extend(headed(heard.collect()));
        rows
    }

    // Only the read of the piece on screen; earlier reads stay reachable by number in a command.
    fn subjects(inner: &impl Inner) -> Vec<Line> {
        // A preview has no read yet, and the last piece's would seem to be about it.
        let here = match ahead::shown(inner) {
            Some(ahead) => ahead.span,
            None => match inner.position().piece {
                Some(piece) => piece.span,
                None => return Vec::new(),
            },
        };
        let every = Noted::every(inner);
        // What reviewers wrote on the lines on screen shows with the piece, read or not.
        let heard = every
            .iter()
            .filter(|n| n.reviewer().is_some() && overlap(&n.observation().site, &here))
            .cloned()
            .collect();
        let read = inner
            .accounts()
            .into_iter()
            .find(|account| account.piece.span == here)
            .and_then(|account| account.read.map(|read| (account.piece, read)));
        let mut rows = Vec::new();
        if let Some((piece, read)) = read {
            let noted = every
                .into_iter()
                .filter(|n| n.reviewer().is_none() && n.piece().span == piece.span)
                .collect();
            rows.push(Line::Read(piece, read));
            rows.extend(settled_last(noted).into_iter().map(Line::Observation));
        }
        rows.extend(headed(heard));
        rows
    }

    /// The observations, the agent's and the reviewers'.
    fn tally(lines: &[Line]) -> String {
        let observations = lines.iter().filter(|l| matches!(l, Line::Observation(_)));
        observations.count().to_string()
    }

    // An observation is its number alone; a read's id has words in it, so the two never meet.
    fn id(line: &Line) -> String {
        match line {
            Line::Read(piece, _) => format!("read {}", view::place(&piece.span)),
            Line::Reviewers => "reviewers".into(),
            Line::Observation(noted) => noted.number().to_string(),
        }
    }

    fn label(line: &Line) -> String {
        match line {
            Line::Read(_, read) => format!("◆ {}", read.overall),
            Line::Reviewers => "Reviewers on the forge".into(),
            Line::Observation(noted) => {
                let observation = noted.observation();
                // The row's own mark says the rest: waiting, settled or dismissed.
                let became = match &observation.state {
                    State::Recorded(finding) => format!(" → finding {finding}"),
                    State::Standing | State::Confirmed | State::Dismissed(_) => String::new(),
                };
                // A reviewer's comment goes by its writer's name, the agent's by its kind's mark.
                let whose = match noted.reviewer() {
                    Some(name) => format!("{name}:"),
                    None => view::cue(observation.kind).into(),
                };
                let headline = observation.text.lines().next().unwrap_or_default();
                format!("{} {whose} {headline}{became}", observation.number)
            }
        }
    }

    fn detail(line: &Line) -> Vec<String> {
        match line {
            Line::Read(piece, _) => vec![format!("{}, {}", piece.title, view::place(&piece.span))],
            Line::Reviewers => vec!["What reviewers wrote on these lines.".into()],
            Line::Observation(noted) => {
                let observation = noted.observation();
                let state = match &observation.state {
                    State::Confirmed => Some("Confirmed; the agent is recording it.".into()),
                    State::Dismissed(Some(reason)) => {
                        Some(format!("Dismissed: {}", Closing(reason)))
                    }
                    State::Standing | State::Recorded(_) | State::Dismissed(None) => None,
                };
                let why = observation.judged.as_ref().and_then(|j| j.why.as_ref());
                let why = why.map(|why| format!("∵ {why}"));
                // The label is the first line; the detail is what lies behind it.
                let behind = observation.text.lines().skip(1);
                behind
                    .filter(|line| !line.trim().is_empty())
                    .map(String::from)
                    .chain(why)
                    .chain([view::place(&observation.site)])
                    .chain(state)
                    .collect()
            }
        }
    }

    // Pending means someone has to act: the owner on a standing proposal, the agent on a confirmed one.
    fn tone(line: &Line) -> Tone {
        let Line::Observation(noted) = line else {
            return Tone::Plain;
        };
        let observation = noted.observation();
        // A reviewer's comment waits for nobody until the owner sends it to the batch.
        if noted.reviewer().is_some() && observation.state == State::Standing {
            return Tone::Plain;
        }
        match (&observation.kind, &observation.state) {
            (Kind::Recommendation | Kind::CommentFix, State::Standing) | (_, State::Confirmed) => {
                Tone::Pending
            }
            (_, State::Standing) => Tone::Plain,
            (_, State::Recorded(_)) => Tone::Settled,
            (_, State::Dismissed(_)) => Tone::Muted,
        }
    }

    fn depth(line: &Line) -> u8 {
        match line {
            Line::Read(..) | Line::Reviewers => 0,
            Line::Observation(_) => 1,
        }
    }

    fn score(line: &Line) -> Option<Score> {
        match line {
            Line::Observation(noted) => noted.observation().judged.as_ref().map(|j| j.score),
            Line::Read(..) | Line::Reviewers => None,
        }
    }

    fn offers(line: &Line) -> Vec<Handling> {
        let Line::Observation(noted) = line else {
            return Vec::new();
        };
        let observation = noted.observation();
        let treatments = match (&observation.kind, &observation.state) {
            (Kind::Recommendation | Kind::CommentFix, State::Standing) => {
                vec![
                    Treatment::Batch,
                    Treatment::Dismiss(None),
                    Treatment::Open,
                    Treatment::Challenge,
                ]
            }
            (_, State::Standing | State::Confirmed) => {
                vec![
                    Treatment::Dismiss(None),
                    Treatment::Open,
                    Treatment::Challenge,
                ]
            }
            (_, State::Recorded(_)) => vec![Treatment::Open],
            (_, State::Dismissed(_)) => vec![Treatment::Restore, Treatment::Open],
        };
        treatments
            .into_iter()
            .map(|treatment| Handling(treatment, noted.clone()))
            .collect()
    }

    fn apply(
        Handling(treatment, noted): Handling,
        _: Line,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        match treatment {
            Treatment::Batch => review.confirm(inner, noted),
            Treatment::Dismiss(reason) => review.dismiss(inner, noted, reason),
            Treatment::Restore => review.restore(inner, noted),
            Treatment::Challenge => Ok(review.challenge(&noted)),
            Treatment::Open => Ok(vec![Effect::Edit(noted.observation().site.clone())]),
        }
    }
}

/// Observations with the dismissed ones after the others, each by kind, the loudest of a kind
/// first.
fn settled_last(mut noted: Vec<Noted>) -> Vec<Noted> {
    noted.sort_by_key(|n| {
        let observation = n.observation();
        let dismissed = matches!(observation.state, State::Dismissed(_));
        let score = observation.judged.as_ref().map(|judged| judged.score);
        let kind = match observation.kind {
            Kind::Concern => 0,
            Kind::Recommendation => 1,
            Kind::CommentFix => 2,
            Kind::Question => 3,
            Kind::Nit => 4,
            Kind::Strength => 5,
        };
        (dismissed, kind, Reverse(score), n.number())
    });
    noted
}

/// Reviewers' comments under their heading, or nothing when there are none.
fn headed(heard: Vec<Noted>) -> Vec<Line> {
    let heading = (!heard.is_empty()).then_some(Line::Reviewers);
    heading
        .into_iter()
        .chain(settled_last(heard).into_iter().map(Line::Observation))
        .collect()
}

/// Whether two spans share a line of the same file.
fn overlap(one: &Span, other: &Span) -> bool {
    one.path == other.path && one.first <= other.last && other.first <= one.last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::skill::session::{Action, Remark};
    use crate::bindings::quack::batch::findings::{self, Check};
    use crate::bindings::quack::skill::score::Judgement;
    use crate::fake::{Fake, sketch, span};
    use crate::inner::{Reads, Walk};

    fn pick(
        review: &mut Review,
        fake: &Fake,
        pane: &str,
        item: &str,
        verb: &str,
    ) -> Result<Vec<Effect>, String> {
        review.act(
            fake,
            Action::Picked(Pick {
                pane: pane.into(),
                item: item.into(),
                verb: verb.into(),
            }),
        )
    }

    fn items(pane: Pane) -> Vec<Item> {
        match pane.body {
            Body::Items(outline) => outline.items,
            other => panic!("items expected, got {other:?}"),
        }
    }

    fn verbs(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// a.rs walked, b.rs delegated, c.rs current in the second part; findings open, adopted
    /// and set aside.
    fn mixed() -> Fake {
        let fake = Fake::walking().shown(1, 3);
        fake.advance().unwrap();
        fake.delegate(1).unwrap();
        fake.with(sketch(1, "open one"))
            .with(sketch(2, "adopted one").status(Status::Adopted))
            .with(sketch(3, "set one").status(Status::SetAside("later".into())))
    }

    fn tally(pane: Pane) -> String {
        match pane.body {
            Body::Items(outline) => outline.tally,
            other => panic!("items expected, got {other:?}"),
        }
    }

    #[test]
    fn the_plan_counts_the_files_done_and_the_batch_its_findings() {
        let fake = mixed();
        assert_eq!(tally(pane::<Parts>(&fake)), "2/3");
        assert_eq!(tally(pane::<Findings>(&fake)), "3");
        let rows = items(pane::<Parts>(&fake)).len();
        fake.skip(span("c.rs", 4, 9), None).unwrap();
        assert_eq!(items(pane::<Parts>(&fake)).len(), rows + 1);
        assert_eq!(tally(pane::<Parts>(&fake)), "2/3");
    }

    /// Each row of the plan pane as its id, label, depth, tone and verbs.
    fn rows(fake: &Fake) -> Vec<(String, String, u8, Tone, Vec<String>)> {
        items(pane::<Parts>(fake))
            .into_iter()
            .map(|item| (item.id, item.label, item.depth, item.tone, item.verbs))
            .collect()
    }

    /// Walking a.rs with lines 40 to 90 skipped with a hint and 91 to 95 without one.
    fn skimmed() -> Fake {
        let fake = Fake::walking();
        fake.skip(span("a.rs", 40, 90), Some("The forwarding impls.".into()))
            .unwrap();
        fake.skip(span("a.rs", 91, 95), None).unwrap();
        fake
    }

    #[test]
    fn skipped_lines_are_rows_under_their_section_offering_open_and_ask() {
        let all = rows(&skimmed());
        let at = all.iter().position(|row| row.0 == "1").unwrap();
        assert_eq!(
            all[at + 1..at + 3],
            [
                row(
                    "1 skipped 40-90",
                    "The forwarding impls.",
                    2,
                    Tone::Muted,
                    &["open", "ask"]
                ),
                row(
                    "1 skipped 91-95",
                    "Lines 91 to 95, skipped.",
                    2,
                    Tone::Muted,
                    &["open", "ask"]
                ),
            ]
        );
    }

    #[test]
    fn open_on_skipped_lines_opens_the_editor_at_them() {
        assert_eq!(
            pick(
                &mut Review::default(),
                &skimmed(),
                "plan",
                "1 skipped 40-90",
                "open"
            ),
            Ok(vec![Effect::Edit(span("a.rs", 40, 90))])
        );
    }

    #[test]
    fn ask_on_skipped_lines_asks_the_agent_for_them_with_its_hint() {
        let fake = skimmed();
        let mut review = Review::default();
        assert_eq!(
            pick(&mut review, &fake, "plan", "1 skipped 40-90", "ask"),
            Ok(vec![Effect::Tell(
                "Walk me through lines 40 to 90 of a.rs. You skipped them with this hint: The \
                 forwarding impls."
                    .into()
            )])
        );
        assert_eq!(
            pick(&mut review, &fake, "plan", "1 skipped 91-95", "ask"),
            Ok(vec![Effect::Tell(
                "Walk me through lines 91 to 95 of a.rs, which you skipped.".into()
            )])
        );
    }

    fn row(
        id: &str,
        label: &str,
        depth: u8,
        tone: Tone,
        offered: &[&str],
    ) -> (String, String, u8, Tone, Vec<String>) {
        (id.into(), label.into(), depth, tone, verbs(offered))
    }

    #[test]
    fn plan_rows_are_each_part_over_its_sections_then_what_is_left_out() {
        assert_eq!(
            rows(&Fake::walking()),
            [
                row("part 1", "1. the contract", 0, Tone::Plain, &["delegate"]),
                row("1", "a.rs", 1, Tone::Pending, &["delegate"]),
                row("2", "b.rs", 1, Tone::Plain, &["delegate"]),
                row("part 2", "2. the host side", 0, Tone::Plain, &["delegate"]),
                row("3", "c.rs", 1, Tone::Plain, &["delegate"]),
                row("left out", "Left out", 0, Tone::Muted, &[]),
                row("left out 1", "Cargo.lock", 1, Tone::Muted, &[]),
            ]
        );
    }

    #[test]
    fn a_part_with_nothing_left_to_walk_offers_nothing_and_settles() {
        assert_eq!(
            rows(&mixed())[..5],
            [
                row("part 1", "1. the contract", 0, Tone::Settled, &[]),
                row("1", "a.rs", 1, Tone::Settled, &[]),
                row("2", "b.rs", 1, Tone::Muted, &[]),
                row("part 2", "2. the host side", 0, Tone::Plain, &["delegate"]),
                row("3", "c.rs", 1, Tone::Pending, &["delegate"]),
            ]
        );
    }

    #[test]
    fn a_part_all_delegated_is_muted() {
        let fake = Fake::walking();
        fake.delegate_part(1).unwrap();
        assert_eq!(rows(&fake)[3].3, Tone::Muted);
    }

    #[test]
    fn a_plan_with_nothing_left_out_has_no_left_out_rows() {
        let ids: Vec<String> = rows(&Fake::planned(&["a.rs"]))
            .into_iter()
            .map(|row| row.0)
            .collect();
        assert_eq!(ids, ["part 1", "1"]);
    }

    #[test]
    fn a_part_row_says_what_it_is_about_and_how_far_it_has_come() {
        let rendered = items(pane::<Parts>(&mixed()));
        assert_eq!(
            rendered[0].detail,
            ["What the walker promises.", "2 of 2 files done"]
        );
        assert_eq!(
            rendered[3].detail,
            ["How the host runs it.", "0 of 1 file done"]
        );
    }

    #[test]
    fn left_out_rows_give_how_many_and_each_reason() {
        let rendered = items(pane::<Parts>(&Fake::walking()));
        assert_eq!(
            rendered[5].detail,
            ["1 thing in scope that the walk will not visit."]
        );
        assert_eq!(rendered[6].detail, ["generated"]);
    }

    #[test]
    fn a_section_row_is_its_path_with_size_and_coverage() {
        let rendered = items(pane::<Parts>(&Fake::walking().shown(1, 3)));
        assert_eq!(
            rendered[1],
            Item {
                id: "1".into(),
                label: "a.rs".into(),
                detail: vec![
                    "100 lines, 2 places planned".into(),
                    "3 lines shown, 0 skipped".into()
                ],
                tone: Tone::Pending,
                depth: 1,
                enter: Enter::Choose,
                verbs: vec!["delegate".into()],
                score: None,
            }
        );
    }

    #[test]
    fn finding_items_offer_by_status() {
        let offered: Vec<(String, Tone, u8, Vec<String>)> = items(pane::<Findings>(&mixed()))
            .into_iter()
            .map(|item| (item.label, item.tone, item.depth, item.verbs))
            .collect();
        assert_eq!(
            offered,
            [
                (
                    "1. open one".into(),
                    Tone::Pending,
                    0,
                    verbs(&["adopt", "open", "remove", "louder"])
                ),
                (
                    "2. adopted one".into(),
                    Tone::Settled,
                    0,
                    verbs(&["reopen", "open", "remove", "louder"])
                ),
                (
                    "3. set one".into(),
                    Tone::Muted,
                    0,
                    verbs(&["reopen", "open", "remove", "louder"])
                ),
            ]
        );
    }

    /// An open finding with two questions, the first answered, after one without questions.
    fn asking() -> Fake {
        Fake::walking().with(sketch(1, "plain")).with(
            sketch(2, "the \"fold\"")
                .question("a trait?", Some("yes"))
                .question("rename it?", None),
        )
    }

    #[test]
    fn a_finding_heads_a_row_for_each_of_its_questions() {
        let rendered = items(pane::<Findings>(&asking()));
        let row = |id: &str, label: &str, depth, tone, detail: &[&str], offered: &[&str]| Item {
            id: id.into(),
            label: label.into(),
            detail: verbs(detail),
            tone,
            depth,
            enter: Enter::Choose,
            verbs: verbs(offered),
            score: None,
        };
        let grounds = ["∵ one authority per rule", "→ a newtype", "a.rs:1-2"];
        assert_eq!(
            rendered,
            [
                row(
                    "1",
                    "1. plain",
                    0,
                    Tone::Pending,
                    &grounds,
                    &["adopt", "open", "remove", "louder"]
                ),
                row(
                    "2",
                    "2. the \"fold\" · 1?",
                    0,
                    Tone::Pending,
                    &grounds,
                    &["adopt", "open", "remove", "louder"]
                ),
                row(
                    "2 question 1",
                    "a trait?",
                    1,
                    Tone::Settled,
                    &["→ yes"],
                    &["answer"]
                ),
                row(
                    "2 question 2",
                    "rename it?",
                    1,
                    Tone::Pending,
                    &["Not answered yet."],
                    &["answer"]
                ),
            ]
        );
    }

    #[test]
    fn a_finding_counts_its_unanswered_questions_in_its_label() {
        let fake =
            Fake::walking().with(sketch(1, "a").question("one?", None).question("two?", None));
        assert_eq!(items(pane::<Findings>(&fake))[0].label, "1. a · 2?");
        let fake = Fake::walking().with(sketch(1, "a").question("one?", Some("yes")));
        assert_eq!(items(pane::<Findings>(&fake))[0].label, "1. a");
    }

    #[test]
    fn the_batch_lists_the_loudest_first_and_a_step_moves_a_finding_with_its_questions() {
        let fake = Fake::walking()
            .with(sketch(1, "old"))
            .with(
                sketch(2, "quiet")
                    .judged(Score::Optional)
                    .question("why?", None),
            )
            .with(sketch(3, "loud").judged(Score::MustFix))
            .with(sketch(4, "small").judged(Score::Minor));
        let mut review = Review::default();
        let listed = || {
            let rows = items(pane::<Findings>(&fake)).into_iter();
            rows.map(|item| (item.id, item.score)).collect::<Vec<_>>()
        };
        let row = |id: &str, score| (id.to_owned(), score);
        assert_eq!(
            listed(),
            [
                row("3", Some(Score::MustFix)),
                row("4", Some(Score::Minor)),
                row("2", Some(Score::Optional)),
                row("2 question 1", None),
                row("1", None),
            ]
        );
        for _ in 0..2 {
            pick(&mut review, &fake, "batch", "2", "louder").unwrap();
        }
        pick(&mut review, &fake, "batch", "1", "louder").unwrap();
        pick(&mut review, &fake, "batch", "4", "softer").unwrap();
        assert_eq!(
            listed(),
            [
                row("3", Some(Score::MustFix)),
                row("2", Some(Score::ShouldFix)),
                row("2 question 1", None),
                row("1", Some(Score::Optional)),
                row("4", Some(Score::Optional)),
            ]
        );
        let rows = items(pane::<Findings>(&fake));
        assert_eq!(rows[0].verbs, ["adopt", "open", "remove", "softer"]);
        assert_eq!(
            rows[1].verbs,
            ["adopt", "open", "remove", "louder", "softer"]
        );
        assert!(
            rows[1].detail.contains(
                &"Score: you said 3, should fix; the agent said 1, optional: a write is lost"
                    .to_owned()
            ),
            "{:?}",
            rows[1].detail
        );
        assert!(pick(&mut review, &fake, "batch", "3", "louder").is_err());
    }

    #[test]
    fn answer_on_a_question_drafts_the_command_for_it_by_number() {
        assert_eq!(
            pick(
                &mut Review::default(),
                &asking(),
                "batch",
                "2 question 2",
                "answer"
            ),
            Ok(vec![Effect::Draft("answer 2 2 ".into())])
        );
        assert_eq!(
            pick(
                &mut Review::default(),
                &asking(),
                "batch",
                "2 question 1",
                "answer"
            ),
            Ok(vec![Effect::Draft("answer 2 1 ".into())])
        );
    }

    #[test]
    fn the_drafted_line_with_the_answer_typed_answers_the_question() {
        let fake = asking();
        let mut review = Review::default();
        let Ok(effects) = pick(&mut review, &fake, "batch", "2 question 2", "answer") else {
            panic!("answer refused")
        };
        let [Effect::Draft(line)] = effects.as_slice() else {
            panic!("one draft expected")
        };
        review
            .act(&fake, Action::Command(format!("{line}keep it")))
            .unwrap();
        assert_eq!(
            fake.finding(2).questions[1].answer.as_deref(),
            Some("keep it")
        );
        let rendered = items(pane::<Findings>(&fake));
        assert_eq!(rendered[1].label, "2. the \"fold\"");
        assert_eq!(rendered[3].tone, Tone::Settled);
        assert_eq!(rendered[3].detail, ["→ keep it"]);
    }

    #[test]
    fn every_offered_verb_is_accepted_and_no_other() {
        let all = [
            "delegate", "adopt", "reopen", "open", "remove", "answer", "batch", "dismiss",
            "restore",
        ];
        for fake in [mixed, Fake::walking, asking, opinions] {
            for (pane, rendered) in [
                (Parts::PANE, items(pane::<Parts>(&fake()))),
                (Findings::PANE, items(pane::<Findings>(&fake()))),
                (Opinions::PANE, items(pane::<Opinions>(&fake()))),
            ] {
                for item in rendered {
                    for verb in all {
                        let outcome = pick(&mut Review::default(), &fake(), pane, &item.id, verb);
                        let offered = item.verbs.iter().any(|v| v == verb);
                        // An offered verb may still be refused by the batch, as adopt is while a
                        // question is unanswered, but never as a verb the item lacks.
                        let unoffered = outcome
                            .as_ref()
                            .is_err_and(|refused| refused.starts_with("That item does not offer"));
                        assert_eq!(
                            !unoffered, offered,
                            "{pane} {} {verb}: {outcome:?}",
                            item.id
                        );
                        let undecided = outcome.as_ref().is_err_and(|refused| {
                            refused.starts_with("It cannot be adopted while a question")
                        });
                        if offered {
                            assert!(
                                outcome.is_ok() || undecided,
                                "{pane} {} {verb}: {outcome:?}",
                                item.id
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn adopt_by_pick_waits_for_the_next_tell() {
        let fake = mixed();
        let mut review = Review::default();
        assert_eq!(
            pick(&mut review, &fake, "batch", "1", "adopt"),
            Ok(Vec::new())
        );
        assert_eq!(fake.finding(1).status, Status::Adopted);
        let said = review.act(
            &fake,
            Action::Said(Remark {
                text: "next".into(),
                about: None,
            }),
        );
        assert_eq!(
            said,
            Ok(vec![Effect::Tell(
                "[tool] The owner adopted \"open one\".\nnext".into()
            )])
        );
    }

    #[test]
    fn reopen_by_pick_returns_the_finding_to_open() {
        let fake = mixed();
        pick(&mut Review::default(), &fake, "batch", "3", "reopen").unwrap();
        assert_eq!(fake.finding(3).status, Status::Open);
    }

    #[test]
    fn remove_by_pick_takes_the_finding_out_of_the_batch() {
        let fake = mixed();
        pick(&mut Review::default(), &fake, "batch", "2", "remove").unwrap();
        let labels: Vec<_> = items(pane::<Findings>(&fake))
            .into_iter()
            .map(|item| item.label)
            .collect();
        assert_eq!(labels, ["1. open one", "3. set one"]);
    }

    #[test]
    fn adopt_with_an_unanswered_question_names_it() {
        let fake = Fake::walking().with(sketch(1, "a").question("a trait?", None));
        assert_eq!(
            pick(&mut Review::default(), &fake, "batch", "1", "adopt"),
            Err(
                "It cannot be adopted while a question is unanswered: \"a trait?\". Select the \
                 question under the finding in the batch box and press RET to answer it, or use \
                 the answer command."
                    .into()
            )
        );
    }

    #[test]
    fn adopt_with_a_failing_premise_names_it() {
        let fake = Fake::walking()
            .with(sketch(1, "a").premise("ten callers", Check::Fails("eight".into())))
            .turning_away(findings::Refusal::PremiseFails(vec!["ten callers".into()]));
        assert_eq!(
            pick(&mut Review::default(), &fake, "batch", "1", "adopt"),
            Err(
                "It cannot be adopted while a premise fails: \"ten callers\". Ask the agent to \
                 amend the finding, or set it aside."
                    .into()
            )
        );
    }

    #[test]
    fn open_opens_the_editor_at_the_finding() {
        assert_eq!(
            pick(&mut Review::default(), &mixed(), "batch", "2", "open"),
            Ok(vec![Effect::Edit(span("a.rs", 1, 2))])
        );
    }

    #[test]
    fn delegate_a_section_by_pick_tells_the_agent() {
        let effects = pick(
            &mut Review::default(),
            &Fake::walking(),
            "plan",
            "2",
            "delegate",
        );
        assert_eq!(
            effects,
            Ok(vec![Effect::Tell(
                "[tool] The owner delegated section 2, b.rs, to you. Review it alone against \
                 the project's rules, record what you find, and report in a few sentences."
                    .into()
            )])
        );
    }

    #[test]
    fn delegate_the_current_part_by_pick_names_its_files_and_the_part_entered() {
        let fake = Fake::walking();
        let effects = pick(&mut Review::default(), &fake, "plan", "part 1", "delegate");
        assert_eq!(
            effects,
            Ok(vec![Effect::Tell(
                "[tool] The owner delegated part 1, \"the contract\", to you: a.rs and b.rs. \
                 Review them alone against the project's rules, one file per turn: record what \
                 you find in each and report on it in a few sentences. Part 1, \"the \
                 contract\", is finished. Now in part 2 of 2, \"the host side\": How the host \
                 runs it. When the walk goes on, begin with one line that places \
                 this part, then show the first piece of c.rs, section 3 of 3."
                    .into()
            )])
        );
        assert_eq!(fake.position().at.map(|at| at.part), Some(1));
    }

    #[test]
    fn delegate_a_part_by_pick_names_only_the_files_left() {
        let fake = Fake::walking().shown(1, 3);
        fake.advance().unwrap();
        let Ok(effects) = pick(&mut Review::default(), &fake, "plan", "part 1", "delegate") else {
            panic!("delegate refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(
            text.starts_with(
                "[tool] The owner delegated part 1, \"the contract\", to you: b.rs. Review them"
            ),
            "{text}"
        );
    }

    #[test]
    fn unknown_pane_is_refused() {
        assert_eq!(
            pick(&mut Review::default(), &mixed(), "code", "1", "open"),
            Err("There is no pane \"code\" with items to pick.".into())
        );
    }

    #[test]
    fn unknown_item_is_refused() {
        assert_eq!(
            pick(&mut Review::default(), &mixed(), "batch", "9", "open"),
            Err("The batch pane has no item \"9\".".into())
        );
    }

    #[test]
    fn verb_the_item_does_not_offer_is_refused_with_what_it_offers() {
        assert_eq!(
            pick(&mut Review::default(), &mixed(), "batch", "2", "adopt"),
            Err(
                "That item does not offer \"adopt\" now; it offers reopen, open, remove, louder."
                    .into()
            )
        );
        assert_eq!(
            pick(&mut Review::default(), &mixed(), "plan", "1", "delegate"),
            Err("That item does not offer \"delegate\"; it offers nothing now.".into())
        );
        assert_eq!(
            pick(
                &mut Review::default(),
                &mixed(),
                "plan",
                "left out 1",
                "delegate"
            ),
            Err("That item does not offer \"delegate\"; it offers nothing now.".into())
        );
    }

    /// Two pieces read: the fold (a.rs:1-9) with a concern, a recommendation and a nit, then the
    /// end (a.rs:10-12) with a strength; the concern dismissed, the nit dismissed with a reason,
    /// and a recommendation of the end recorded.
    fn opinions() -> Fake {
        let fake = Fake::walking()
            .shown(1, 9)
            .read(
                "Sound, with one doubt.",
                &[
                    (2, 3, Kind::Concern, "It ignores errors."),
                    (5, 5, Kind::Recommendation, "Return a Result."),
                    (7, 7, Kind::Nit, "A long line."),
                ],
            )
            .titled(10, 12, "the end")
            .read(
                "Fine.",
                &[
                    (11, 11, Kind::Strength, "Clear names."),
                    (12, 12, Kind::Recommendation, "Name the error."),
                ],
            );
        fake.dismiss(1, None).unwrap();
        fake.dismiss(3, Some("we wrap at 100")).unwrap();
        fake.confirm(5).unwrap();
        fake.fulfil(5, 1).unwrap();
        fake
    }

    /// The opinions with the fold shown again, so its read is the one on screen.
    fn revisited() -> Fake {
        opinions().titled(1, 9, "the fold")
    }

    /// Each row of the feedback pane as its id, label, depth, tone and verbs.
    fn feedback_rows(fake: &Fake) -> Vec<(String, String, u8, Tone, Vec<String>)> {
        items(pane::<Opinions>(fake))
            .into_iter()
            .map(|item| (item.id, item.label, item.depth, item.tone, item.verbs))
            .collect()
    }

    #[test]
    fn feedback_rows_are_the_read_of_the_piece_on_screen_over_its_observations() {
        assert_eq!(
            feedback_rows(&opinions()),
            [
                row("read a.rs:10-12", "◆ Fine.", 0, Tone::Plain, &[]),
                row(
                    "5",
                    "5 → Name the error. → finding 1",
                    1,
                    Tone::Settled,
                    &["open"]
                ),
                row(
                    "4",
                    "4 + Clear names.",
                    1,
                    Tone::Plain,
                    &["dismiss", "open", "challenge"]
                ),
            ]
        );
    }

    #[test]
    fn observations_go_by_kind_and_the_loudest_of_a_kind_first_with_why() {
        let fake = Fake::walking().shown(1, 9);
        let point = |kind, text: &str, score: Option<Score>| reads::Point {
            first: 2,
            last: 3,
            kind,
            text: text.into(),
            judged: score.map(|score| Judgement {
                score,
                why: Some(format!("{text} hurts.")),
            }),
        };
        let draft = reads::Draft {
            overall: "Doubts.".into(),
            points: vec![
                point(Kind::Strength, "Names.", None),
                point(Kind::Recommendation, "Bound it.", Some(Score::MustFix)),
                point(Kind::Concern, "Slow.", Some(Score::Minor)),
                point(Kind::Question, "Who calls it?", None),
                point(Kind::Concern, "Races.", Some(Score::Important)),
                point(Kind::Concern, "Old.", Some(Score::MustFix)),
            ],
        };
        let piece = fake.accounts()[0].piece.clone();
        fake.give(piece, 100, draft).unwrap();
        fake.dismiss(6, None).unwrap();
        let rows = items(pane::<Opinions>(&fake));
        let ids: Vec<_> = rows.iter().skip(1).map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["5", "3", "2", "4", "1", "6"]);
        assert_eq!(rows[1].score, Some(Score::Important));
        assert_eq!(rows[1].detail, ["∵ Races. hurts.", "a.rs:2-3"]);
        assert_eq!((rows[0].score, rows[4].score), (None, None));
    }

    #[test]
    fn showing_an_earlier_piece_again_brings_back_its_read_with_the_dismissed_last() {
        assert_eq!(
            feedback_rows(&revisited()),
            [
                row(
                    "read a.rs:1-9",
                    "◆ Sound, with one doubt.",
                    0,
                    Tone::Plain,
                    &[]
                ),
                row(
                    "2",
                    "2 → Return a Result.",
                    1,
                    Tone::Pending,
                    &["batch", "dismiss", "open", "challenge"]
                ),
                row(
                    "1",
                    "1 ▲ It ignores errors.",
                    1,
                    Tone::Muted,
                    &["restore", "open"]
                ),
                row(
                    "3",
                    "3 ~ A long line.",
                    1,
                    Tone::Muted,
                    &["restore", "open"]
                ),
            ]
        );
    }

    #[test]
    fn a_new_piece_before_its_read_leaves_the_earlier_reads_off_the_pane() {
        let fake = Fake::walking()
            .shown(1, 9)
            .read("Fine.", &[(2, 3, Kind::Concern, "It ignores errors.")])
            .titled(10, 12, "the end");
        assert!(items(pane::<Opinions>(&fake)).is_empty());
    }

    #[test]
    fn a_pick_of_an_earlier_reads_observation_applies_though_the_pane_no_longer_lists_it() {
        let fake = opinions();
        assert!(
            !feedback_rows(&fake).iter().any(|row| row.0 == "2"),
            "the fold's read is off the pane"
        );
        pick(&mut Review::default(), &fake, "feedback", "2", "batch").unwrap();
        assert_eq!(fake.observation(2).state, State::Confirmed);
    }

    #[test]
    fn a_confirmed_recommendation_waits_and_offers_only_dismiss_and_open() {
        let fake = revisited();
        fake.confirm(2).unwrap();
        let rendered = items(pane::<Opinions>(&fake));
        let confirmed = rendered.iter().find(|item| item.id == "2").unwrap();
        assert_eq!(confirmed.label, "2 → Return a Result.");
        assert_eq!(confirmed.tone, Tone::Pending);
        assert_eq!(confirmed.verbs, verbs(&["dismiss", "open", "challenge"]));
    }

    #[test]
    fn a_row_shows_the_headline_and_its_detail_what_lies_behind_it() {
        let fake = Fake::walking().shown(1, 9).read(
            "Fine.",
            &[(
                2,
                3,
                Kind::Concern,
                "It ignores errors.\n\nA full disk passes.",
            )],
        );
        let rendered = items(pane::<Opinions>(&fake));
        assert_eq!(rendered[0].detail, ["the fold, a.rs:1-9"]);
        assert_eq!(rendered[1].label, "1 ▲ It ignores errors.");
        assert_eq!(rendered[1].detail, ["A full disk passes.", "a.rs:2-3"]);
        let dismissed = items(pane::<Opinions>(&revisited()));
        let nit = dismissed.iter().find(|item| item.id == "3").unwrap();
        assert_eq!(nit.detail[1], "Dismissed: we wrap at 100.");
    }

    #[test]
    fn a_piece_without_a_read_has_no_row() {
        let fake = Fake::walking().shown(1, 9);
        assert!(items(pane::<Opinions>(&fake)).is_empty());
    }

    #[test]
    fn batch_on_a_recommendation_confirms_it_and_tells_the_agent_at_once() {
        let fake = revisited();
        let mut review = Review::default();
        review
            .act(
                &fake,
                Action::Said(Remark {
                    text: "hm".into(),
                    about: None,
                }),
            )
            .unwrap();
        assert_eq!(
            pick(&mut review, &fake, "feedback", "2", "batch"),
            Ok(vec![Effect::Tell(
                "[tool] The owner confirmed your recommendation 2, \"Return a Result.\", for the \
                 batch. Design it in full and record it with record_finding, naming observation 2."
                    .into()
            )])
        );
        assert_eq!(fake.observation(2).state, State::Confirmed);
    }

    #[test]
    fn a_comment_fix_has_its_own_mark_and_goes_to_the_batch_whole() {
        let fake = Fake::walking().shown(1, 9).read(
            "Fine.",
            &[(
                2,
                2,
                Kind::CommentFix,
                "`it` has no clear meaning.\nRewrite: Closes the link.",
            )],
        );
        let rendered = items(pane::<Opinions>(&fake));
        assert_eq!(rendered[1].label, "1 ✎ `it` has no clear meaning.");
        assert_eq!(rendered[1].detail, ["Rewrite: Closes the link.", "a.rs:2"]);
        assert_eq!(rendered[1].tone, Tone::Pending);
        assert_eq!(
            rendered[1].verbs,
            verbs(&["batch", "dismiss", "open", "challenge"])
        );
        let told = pick(&mut Review::default(), &fake, "feedback", "1", "batch").unwrap();
        let [Effect::Tell(told)] = told.as_slice() else {
            panic!("{told:?}");
        };
        assert!(told.contains("confirmed your comment fix 1"), "{told}");
        assert!(told.contains("Rewrite: Closes the link."), "{told}");
    }

    #[test]
    fn dismiss_by_pick_has_no_reason_and_waits_for_the_next_tell() {
        let fake = opinions();
        let mut review = Review::default();
        assert_eq!(
            pick(&mut review, &fake, "feedback", "4", "dismiss"),
            Ok(Vec::new())
        );
        assert_eq!(fake.observation(4).state, State::Dismissed(None));
        assert_eq!(
            review.act(
                &fake,
                Action::Said(Remark {
                    text: "next".into(),
                    about: None,
                })
            ),
            Ok(vec![Effect::Tell(
                "[tool] The owner dismissed your observation 4, a strength: \"Clear names.\" Take \
                 it as guidance for the rest of the review.\nnext"
                    .into()
            )])
        );
    }

    fn heard(fake: &Fake) {
        fake.hear(vec![
            reads::Comment {
                reviewer: "bob".into(),
                site: span("a.rs", 4, 6),
                text: "Why a loop?\nada replied: It reads better.".into(),
            },
            reads::Comment {
                reviewer: "cy".into(),
                site: span("a.rs", 30, 30),
                text: "Elsewhere.".into(),
            },
        ]);
    }

    #[test]
    fn a_reviewers_comment_on_the_lines_on_screen_shows_under_its_own_heading_by_name() {
        let fake = revisited();
        heard(&fake);
        let rows = feedback_rows(&fake);
        assert_eq!(
            rows[4..],
            [
                row("reviewers", "Reviewers on the forge", 0, Tone::Plain, &[]),
                row(
                    "6",
                    "6 bob: Why a loop?",
                    1,
                    Tone::Plain,
                    &["batch", "dismiss", "open", "challenge"]
                ),
            ]
        );
        let unread = Fake::walking().shown(1, 9);
        heard(&unread);
        assert_eq!(feedback_rows(&unread).len(), 2);
        assert!(feedback_rows(&unread.titled(10, 12, "the end")).is_empty());
    }

    #[test]
    fn a_reviewers_comment_goes_to_the_batch_and_is_dismissed_like_an_observation() {
        let fake = revisited();
        heard(&fake);
        let mut review = Review::default();
        assert_eq!(
            pick(&mut review, &fake, "feedback", "6", "batch"),
            Ok(vec![Effect::Tell(
                "[tool] The owner confirmed comment 6 by the reviewer bob, \"Why a loop? / ada \
                 replied: It reads better.\", for the batch. Check it against the code, design \
                 the change in full and record it with record_finding, naming observation 6."
                    .into()
            )])
        );
        assert_eq!(fake.observation(6).state, State::Confirmed);
        pick(&mut review, &fake, "feedback", "6", "dismiss").unwrap();
        assert_eq!(
            review.act(
                &fake,
                Action::Said(Remark {
                    text: "next".into(),
                    about: None,
                })
            ),
            Ok(vec![Effect::Tell(
                "[tool] The owner dismissed comment 6 by the reviewer bob: \"Why a loop? / ada \
                 replied: It reads better.\" Take it as guidance for the rest of the review.\nnext"
                    .into()
            )])
        );
    }

    #[test]
    fn restore_by_pick_stands_the_observation_again_and_says_so_with_the_next_tell() {
        let fake = revisited();
        let mut review = Review::default();
        pick(&mut review, &fake, "feedback", "1", "restore").unwrap();
        assert_eq!(fake.observation(1).state, State::Standing);
        assert_eq!(
            review.act(
                &fake,
                Action::Said(Remark {
                    text: "next".into(),
                    about: None,
                })
            ),
            Ok(vec![Effect::Tell(
                "[tool] The owner restored your observation 1, a concern: \"It ignores errors.\" \
                 It stands again.\nnext"
                    .into()
            )])
        );
    }

    #[test]
    fn open_on_an_observation_opens_the_editor_at_its_lines() {
        assert_eq!(
            pick(
                &mut Review::default(),
                &revisited(),
                "feedback",
                "1",
                "open"
            ),
            Ok(vec![Effect::Edit(span("a.rs", 2, 3))])
        );
    }

    #[test]
    fn a_read_row_offers_nothing() {
        assert_eq!(
            pick(
                &mut Review::default(),
                &revisited(),
                "feedback",
                "read a.rs:1-9",
                "open"
            ),
            Err("That item does not offer \"open\"; it offers nothing now.".into())
        );
    }
}
