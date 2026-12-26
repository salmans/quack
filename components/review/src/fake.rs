use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use kit::tools::{Manner, Tool};

use crate::bindings::quack::batch::findings::{
    self, Check, Draft, Finding, Number, Premise, Question, Status,
};
use crate::bindings::quack::change::pulls::{self, Note, Pull, Touched};
use crate::bindings::quack::feedback::reads::{self, Account, Author, Kind, Observation, State};
use crate::bindings::quack::skill::score::{Judgement, Score};
use crate::bindings::quack::walk::walker::{
    self, Obstacle, Omission, Outline, Part, Piece, Place, Plan, Position, Progress, Proposal,
    ProposedPart, Reference, Section, Stage, Whereabouts,
};
use crate::bookmarks::Bookmarks;
use crate::change::Comparison;
use crate::inner::{
    Batch, Compared, Flagged, History, Looked, Picked, Pulls, Reads, Syntax, Toolbox, Walk,
};
use crate::look::Verdict;
use crate::stops::Stops;
use kit::history;
use kit::types::{Failure, Span};

/// The longest piece the fake walker accepts.
const LONGEST: u32 = 80;

// Fakes answer at once, so one poll completes the future.
pub(crate) fn ready<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a fake suspended"),
    }
}

/// A walker, a batch, the reads and a history in memory, close enough to the real ones for the
/// review to be tested. Files are a.rs (100 lines), b.rs (50) and c.rs (10); anything else is
/// missing. git prints its arguments back unless told to answer otherwise.
#[derive(Default)]
pub(crate) struct Fake {
    walk: RefCell<Walking>,
    batch: RefCell<Vec<Finding>>,
    accounts: RefCell<Vec<Account>>,
    heard: RefCell<Vec<Observation>>,
    issued: Cell<reads::Number>,
    refusal: RefCell<Option<findings::Refusal>>,
    git: RefCell<VecDeque<Result<String, history::Refusal>>>,
    /// Where any name is defined.
    defined: Vec<Span>,
    /// The arguments of the last git command.
    asked: RefCell<Vec<String>>,
    comparison: RefCell<Comparison>,
    stops: RefCell<Stops>,
    bookmarks: RefCell<Bookmarks>,
    verdicts: RefCell<Vec<Verdict>>,
    forge: RefCell<Option<Result<Pull, pulls::Refusal>>>,
    opened: RefCell<Option<Pull>>,
}

struct Walking {
    stage: Stage,
    plan: Option<Plan>,
    /// The current section, by its index across the plan.
    current: Option<usize>,
    piece: Option<Piece>,
    pieces: u32,
    trail: Vec<Reference>,
}

impl Default for Walking {
    fn default() -> Self {
        Self {
            stage: Stage::Planning,
            plan: None,
            current: None,
            piece: None,
            pieces: 0,
            trail: Vec::new(),
        }
    }
}

/// The synopsis of every plan the fakes propose.
pub(crate) const SYNOPSIS: &str = "The walker promises a walk through the plan; the host runs it.";

/// A part as proposed, two places in each file.
pub(crate) fn part(title: &str, about: &str, paths: &[&str]) -> ProposedPart {
    ProposedPart {
        title: title.into(),
        about: about.into(),
        sections: paths
            .iter()
            .map(|path| Proposal {
                path: (*path).into(),
                decisions: 2,
            })
            .collect(),
    }
}

/// The contract (a.rs, b.rs), then the host side (c.rs), with Cargo.lock left out.
pub(crate) fn two_parts() -> Outline {
    Outline {
        synopsis: SYNOPSIS.into(),
        parts: vec![
            part(
                "the contract",
                "What the walker promises.",
                &["a.rs", "b.rs"],
            ),
            part("the host side", "How the host runs it.", &["c.rs"]),
        ],
        left_out: vec![Omission {
            what: "Cargo.lock".into(),
            why: "generated".into(),
        }],
    }
}

impl Fake {
    /// Planning, with this outline proposed.
    pub(crate) fn outlined(outline: Outline) -> Self {
        let fake = Self::default();
        ready(fake.propose(outline)).unwrap();
        fake
    }

    /// Planning, with these files proposed in one part and nothing left out.
    pub(crate) fn planned(paths: &[&str]) -> Self {
        Self::outlined(Outline {
            synopsis: SYNOPSIS.into(),
            parts: vec![part("the whole", "Everything in scope.", paths)],
            left_out: Vec::new(),
        })
    }

    /// Walking the two parts, at a.rs.
    pub(crate) fn walking() -> Self {
        let fake = Self::outlined(two_parts());
        fake.begin().unwrap();
        fake
    }

    /// Every section of the two parts delegated.
    pub(crate) fn finished() -> Self {
        let fake = Self::walking();
        for index in 0..3 {
            fake.delegate(index).unwrap();
        }
        fake
    }

    /// With these lines of the current file shown as a piece titled "the fold", as show does.
    pub(crate) fn shown(self, first: u32, last: u32) -> Self {
        self.titled(first, last, "the fold")
    }

    pub(crate) fn titled(self, first: u32, last: u32, title: &str) -> Self {
        let path = self.current_path();
        let piece = Piece {
            span: span(&path, first, last),
            title: title.into(),
        };
        self.show(piece.clone()).unwrap();
        Reads::shown(
            &self,
            reads::Piece {
                span: piece.span,
                title: piece.title,
            },
        );
        self
    }

    /// With this read given of the piece on screen, its points as (first, last, kind, text).
    pub(crate) fn read(self, overall: &str, points: &[(u32, u32, Kind, &str)]) -> Self {
        let piece = self.position().piece.unwrap();
        let draft = reads::Draft {
            overall: overall.into(),
            points: points
                .iter()
                .map(|&(first, last, kind, text)| reads::Point {
                    first,
                    last,
                    kind,
                    text: text.into(),
                    judged: None,
                })
                .collect(),
        };
        let piece = reads::Piece {
            span: piece.span,
            title: piece.title,
        };
        let length = lines(&piece.span.path).unwrap();
        self.give(piece, length, draft).unwrap();
        self
    }

    pub(crate) fn observation(&self, number: reads::Number) -> Observation {
        self.accounts()
            .into_iter()
            .filter_map(|account| account.read)
            .flat_map(|read| read.observations)
            .chain(self.heard())
            .find(|observation| observation.number == number)
            .unwrap()
    }

    /// With these lines on screen for reference, titled "the caller".
    pub(crate) fn referred(self, path: &str, first: u32, last: u32) -> Self {
        self.dug(path, first, last, "the caller")
    }

    /// With these lines dug into over what is on screen, under this title.
    pub(crate) fn dug(self, path: &str, first: u32, last: u32, title: &str) -> Self {
        let reference = Reference {
            span: span(path, first, last),
            title: title.into(),
        };
        ready(self.refer(reference, Whereabouts::Workspace)).unwrap();
        self
    }

    pub(crate) fn with(self, sketch: Sketch) -> Self {
        self.batch.borrow_mut().push(sketch.0);
        self
    }

    /// The next batch operation is refused so.
    pub(crate) fn turning_away(self, refusal: findings::Refusal) -> Self {
        self.refusal.replace(Some(refusal));
        self
    }

    /// Has every name defined at these lines.
    pub(crate) fn defining(mut self, defined: Vec<Span>) -> Self {
        self.defined = defined;
        self
    }

    /// The next git command not yet given an answer answers so.
    pub(crate) fn answering(self, answer: Result<String, history::Refusal>) -> Self {
        self.git.borrow_mut().push_back(answer);
        self
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }

    /// The next pull request opened answers so.
    pub(crate) fn hosting(self, answer: Result<Pull, pulls::Refusal>) -> Self {
        self.forge.replace(Some(answer));
        self
    }

    pub(crate) fn finding(&self, number: Number) -> Finding {
        self.all()
            .into_iter()
            .find(|finding| finding.number == number)
            .unwrap()
    }

    fn current_path(&self) -> String {
        let mut walk = self.walk.borrow_mut();
        let index = walk.current.unwrap();
        walk.section(index).unwrap().path.clone()
    }

    fn batch_refused(&self) -> Result<(), findings::Refusal> {
        self.refusal.take().map_or(Ok(()), Err)
    }

    /// The span's lines, once it is known to lie in the current section's file.
    fn site(&self, span: &Span) -> Result<u32, walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        if walk.stage != Stage::Walking {
            return Err(walker::Refusal::WrongStage(walk.stage));
        }
        let index = walk.current.unwrap();
        let section = walk.section(index).unwrap();
        if span.path != section.path {
            return Err(walker::Refusal::OffSection(section.path.clone()));
        }
        if span.first == 0 || span.first > span.last || span.last > section.lines {
            return Err(walker::Refusal::OutOfRange(section.lines));
        }
        Ok(span.last - span.first + 1)
    }

    /// Changes the observation's state when `open` allows it, or refuses with it as it stands.
    fn turn(
        &self,
        number: reads::Number,
        open: impl FnOnce(&Kind, &State) -> Option<State>,
        refuse: fn(Observation) -> reads::Refusal,
    ) -> Result<(), reads::Refusal> {
        let mut accounts = self.accounts.borrow_mut();
        let mut heard = self.heard.borrow_mut();
        let observation = accounts
            .iter_mut()
            .filter_map(|account| account.read.as_mut())
            .flat_map(|read| read.observations.iter_mut())
            .chain(heard.iter_mut())
            .find(|observation| observation.number == number)
            .ok_or(reads::Refusal::Unknown(number))?;
        match open(&observation.kind, &observation.state) {
            Some(state) => {
                observation.state = state;
                Ok(())
            }
            None => Err(refuse(observation.clone())),
        }
    }

    fn change(
        &self,
        number: Number,
        change: impl FnOnce(&mut Finding) -> Result<(), findings::Refusal>,
    ) -> Result<(), findings::Refusal> {
        self.batch_refused()?;
        let mut batch = self.batch.borrow_mut();
        let finding = batch
            .iter_mut()
            .find(|finding| finding.number == number)
            .ok_or(findings::Refusal::Unknown(number))?;
        change(finding)
    }
}

impl Walking {
    fn sections(&mut self) -> impl Iterator<Item = &mut Section> {
        self.plan
            .iter_mut()
            .flat_map(|plan| plan.parts.iter_mut())
            .flat_map(|part| part.sections.iter_mut())
    }

    fn section(&mut self, index: usize) -> Option<&mut Section> {
        self.sections().nth(index)
    }

    /// The indices across the plan of the sections of the part at `index`.
    fn span(&self, index: usize) -> Option<std::ops::Range<usize>> {
        let parts = &self.plan.as_ref()?.parts;
        let start: usize = parts.iter().take(index).map(|p| p.sections.len()).sum();
        Some(start..start + parts.get(index)?.sections.len())
    }

    /// The index of the part that holds the section at `index`.
    fn part(&self, index: usize) -> u32 {
        (0..)
            .find(|&part| self.span(part).is_none_or(|range| range.contains(&index)))
            .unwrap_or(0) as u32
    }

    fn refuse_after_planning(&self) -> Result<(), walker::Refusal> {
        match (self.stage, &self.plan) {
            (Stage::Planning, None) => Err(walker::Refusal::EmptyPlan),
            (Stage::Finished, _) => Err(walker::Refusal::WrongStage(Stage::Finished)),
            _ => Ok(()),
        }
    }

    fn settle(&mut self) {
        self.piece = None;
        self.pieces = 0;
        self.trail.clear();
        let pending = self
            .sections()
            .position(|section| section.progress == Progress::Pending);
        self.current = pending;
        match self.current {
            Some(index) => {
                if let Some(section) = self.section(index) {
                    section.progress = Progress::Current;
                }
            }
            None => self.stage = Stage::Finished,
        }
    }
}

fn lines(path: &str) -> Option<u32> {
    match path {
        "a.rs" => Some(100),
        "b.rs" => Some(50),
        "c.rs" => Some(10),
        _ => None,
    }
}

impl Walk for Fake {
    async fn propose(&self, outline: Outline) -> Result<Plan, walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        if walk.stage != Stage::Planning {
            return Err(walker::Refusal::WrongStage(walk.stage));
        }
        if outline.synopsis.trim().is_empty() {
            return Err(walker::Refusal::BlankSynopsis);
        }
        if outline.parts.is_empty() {
            return Err(walker::Refusal::EmptyPlan);
        }
        let mut parts = Vec::new();
        for (index, part) in (0..).zip(outline.parts) {
            if part.title.trim().is_empty() {
                return Err(walker::Refusal::Untitled(index));
            }
            if part.about.trim().is_empty() {
                return Err(walker::Refusal::Unexplained(part.title));
            }
            if part.sections.is_empty() {
                return Err(walker::Refusal::EmptyPart(part.title));
            }
            let mut sections = Vec::new();
            for proposal in part.sections {
                let Some(lines) = lines(&proposal.path) else {
                    return Err(walker::Refusal::Unreadable(Obstacle {
                        path: proposal.path,
                        failure: Failure::Missing,
                    }));
                };
                sections.push(Section {
                    path: proposal.path,
                    lines,
                    decisions: proposal.decisions,
                    progress: Progress::Pending,
                    shown: 0,
                    skipped: 0,
                    skims: Vec::new(),
                });
            }
            parts.push(Part {
                title: part.title,
                about: part.about,
                sections,
            });
        }
        for (index, omission) in (0..).zip(&outline.left_out) {
            if omission.what.trim().is_empty() {
                return Err(walker::Refusal::UnnamedOmission(index));
            }
            if omission.why.trim().is_empty() {
                return Err(walker::Refusal::UnexplainedOmission(omission.what.clone()));
            }
        }
        let plan = Plan {
            synopsis: outline.synopsis.trim().into(),
            parts,
            left_out: outline.left_out,
        };
        walk.plan = Some(plan.clone());
        Ok(plan)
    }

    fn begin(&self) -> Result<(), walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        if walk.stage != Stage::Planning {
            return Err(walker::Refusal::WrongStage(walk.stage));
        }
        if walk.plan.is_none() {
            return Err(walker::Refusal::EmptyPlan);
        }
        walk.stage = Stage::Walking;
        walk.settle();
        Ok(())
    }

    fn show(&self, piece: Piece) -> Result<(), walker::Refusal> {
        let length = self.site(&piece.span)?;
        if length > LONGEST {
            return Err(walker::Refusal::TooLong(LONGEST));
        }
        let mut walk = self.walk.borrow_mut();
        let index = walk.current.unwrap();
        walk.section(index).unwrap().shown += length;
        walk.piece = Some(piece);
        walk.pieces += 1;
        walk.trail.clear();
        Ok(())
    }

    async fn refer(
        &self,
        reference: Reference,
        whereabouts: Whereabouts,
    ) -> Result<(), walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        if walk.stage == Stage::Planning {
            return Err(walker::Refusal::WrongStage(Stage::Planning));
        }
        let span = &reference.span;
        let lines = match whereabouts {
            Whereabouts::Workspace => lines(&span.path),
            Whereabouts::Deleted(lines) => Some(lines),
        };
        let Some(lines) = lines else {
            return Err(walker::Refusal::UnreadableReference(Obstacle {
                path: span.path.clone(),
                failure: Failure::Missing,
            }));
        };
        if span.first == 0 || span.first > span.last || span.last > lines {
            return Err(walker::Refusal::OutOfRange(lines));
        }
        if span.last - span.first + 1 > LONGEST {
            return Err(walker::Refusal::TooLong(LONGEST));
        }
        walk.trail.push(reference);
        Ok(())
    }

    fn back(&self) -> Result<(), walker::Refusal> {
        let gone = self.walk.borrow_mut().trail.pop();
        gone.map(drop).ok_or(walker::Refusal::NothingDug)
    }

    fn surface(&self) -> Result<(), walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        if walk.trail.is_empty() {
            return Err(walker::Refusal::NothingDug);
        }
        walk.trail.clear();
        Ok(())
    }

    fn skip(&self, span: Span, hint: Option<String>) -> Result<(), walker::Refusal> {
        let length = self.site(&span)?;
        let mut walk = self.walk.borrow_mut();
        let index = walk.current.unwrap();
        let section = walk.section(index).unwrap();
        section.skipped += length;
        section.skims.push(walker::Skim {
            first: span.first,
            last: span.last,
            hint,
        });
        Ok(())
    }

    fn advance(&self) -> Result<(), walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        if walk.stage != Stage::Walking {
            return Err(walker::Refusal::WrongStage(walk.stage));
        }
        let index = walk.current.unwrap();
        let section = walk.section(index).unwrap();
        if section.shown == 0 && section.skipped == 0 {
            return Err(walker::Refusal::NothingShown);
        }
        section.progress = Progress::Walked;
        walk.settle();
        Ok(())
    }

    fn delegate(&self, index: u32) -> Result<(), walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        walk.refuse_after_planning()?;
        let at = index as usize;
        match walk.section(at) {
            Some(section) if matches!(section.progress, Progress::Pending | Progress::Current) => {
                section.progress = Progress::Delegated;
            }
            _ => return Err(walker::Refusal::NoSuchSection(index)),
        }
        if walk.current == Some(at) {
            walk.settle();
        }
        Ok(())
    }

    fn delegate_part(&self, index: u32) -> Result<(), walker::Refusal> {
        let mut walk = self.walk.borrow_mut();
        walk.refuse_after_planning()?;
        let range = walk
            .span(index as usize)
            .ok_or(walker::Refusal::NoSuchPart(index))?;
        let mut handed = 0;
        for section in walk.sections().take(range.end).skip(range.start) {
            if matches!(section.progress, Progress::Pending | Progress::Current) {
                section.progress = Progress::Delegated;
                handed += 1;
            }
        }
        if handed == 0 {
            return Err(walker::Refusal::NoSuchPart(index));
        }
        if walk.current.is_some_and(|current| range.contains(&current)) {
            walk.settle();
        }
        Ok(())
    }

    fn plan(&self) -> Option<Plan> {
        self.walk.borrow().plan.clone()
    }

    fn position(&self) -> Position {
        let walk = self.walk.borrow();
        Position {
            stage: walk.stage,
            at: walk.current.map(|index| Place {
                part: walk.part(index),
                section: index as u32,
            }),
            piece: walk.piece.clone(),
            pieces: walk.pieces,
            trail: walk.trail.clone(),
        }
    }
}

impl Reads for Fake {
    fn shown(&self, piece: reads::Piece) {
        let mut accounts = self.accounts.borrow_mut();
        match accounts.iter_mut().find(|a| a.piece.span == piece.span) {
            Some(account) => account.piece.title = piece.title,
            None => accounts.push(Account { piece, read: None }),
        }
    }

    fn give(
        &self,
        piece: reads::Piece,
        lines: u32,
        draft: reads::Draft,
    ) -> Result<reads::Read, reads::Refusal> {
        if draft.overall.trim().is_empty() {
            return Err(reads::Refusal::BlankOverall);
        }
        for (index, point) in (0..).zip(&draft.points) {
            if point.text.trim().is_empty() {
                return Err(reads::Refusal::BlankPoint(index));
            }
            if point.first == 0 || point.first > point.last || point.last > lines {
                return Err(reads::Refusal::Stray(reads::Stray {
                    point: index,
                    lines,
                }));
            }
        }
        Reads::shown(self, piece.clone());
        let mut accounts = self.accounts.borrow_mut();
        let account = accounts
            .iter_mut()
            .find(|a| a.piece.span == piece.span)
            .unwrap();
        let mut earlier = account
            .read
            .take()
            .map_or(Vec::new(), |read| read.observations);
        let mut observations = Vec::new();
        for point in draft.points {
            let site = span(&piece.span.path, point.first, point.last);
            let text = point.text.trim().to_owned();
            match earlier
                .iter()
                .position(|o| o.kind == point.kind && o.site == site && o.text == text)
            {
                Some(at) => {
                    let mut seen = earlier.remove(at);
                    seen.judged = point.judged.or(seen.judged);
                    observations.push(seen);
                }
                None => {
                    self.issued.set(self.issued.get() + 1);
                    observations.push(Observation {
                        number: self.issued.get(),
                        site,
                        kind: point.kind,
                        text,
                        state: State::Standing,
                        author: Author::Agent,
                        judged: point.judged,
                    });
                }
            }
        }
        observations.extend(earlier.into_iter().filter(|o| o.state != State::Standing));
        observations.sort_by_key(|o| o.number);
        let read = reads::Read {
            overall: draft.overall.trim().into(),
            observations,
        };
        account.read = Some(read.clone());
        Ok(read)
    }

    fn confirm(&self, number: reads::Number) -> Result<(), reads::Refusal> {
        self.turn(
            number,
            |kind, state| {
                (matches!(kind, Kind::Recommendation | Kind::CommentFix)
                    && *state == State::Standing)
                    .then_some(State::Confirmed)
            },
            reads::Refusal::Unconfirmable,
        )
    }

    fn dismiss(&self, number: reads::Number, reason: Option<&str>) -> Result<(), reads::Refusal> {
        let reason = reason
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(String::from);
        self.turn(
            number,
            |_, state| {
                matches!(state, State::Standing | State::Confirmed)
                    .then_some(State::Dismissed(reason))
            },
            reads::Refusal::Undismissable,
        )
    }

    fn restore(&self, number: reads::Number) -> Result<(), reads::Refusal> {
        self.turn(
            number,
            |_, state| matches!(state, State::Dismissed(_)).then_some(State::Standing),
            reads::Refusal::Unrestorable,
        )
    }

    fn awaiting(&self, number: reads::Number) -> Result<Observation, reads::Refusal> {
        let observation = self
            .accounts()
            .into_iter()
            .filter_map(|account| account.read)
            .flat_map(|read| read.observations)
            .chain(self.heard())
            .find(|observation| observation.number == number)
            .ok_or(reads::Refusal::Unknown(number))?;
        match observation.state {
            State::Confirmed => Ok(observation),
            _ => Err(reads::Refusal::Unconfirmed(observation)),
        }
    }

    fn fulfil(&self, number: reads::Number, finding: Number) -> Result<(), reads::Refusal> {
        self.turn(
            number,
            |_, state| (*state == State::Confirmed).then_some(State::Recorded(finding)),
            reads::Refusal::Unconfirmed,
        )
    }

    fn hear(&self, comments: Vec<reads::Comment>) -> Vec<Observation> {
        for comment in comments {
            let held = self.heard.borrow().iter().any(|held| {
                held.site == comment.site
                    && held.text == comment.text
                    && held.author == Author::Reviewer(comment.reviewer.clone())
            });
            if !held {
                self.issued.set(self.issued.get() + 1);
                self.heard.borrow_mut().push(Observation {
                    number: self.issued.get(),
                    site: comment.site,
                    kind: Kind::Recommendation,
                    text: comment.text,
                    state: State::Standing,
                    author: Author::Reviewer(comment.reviewer),
                    judged: None,
                });
            }
        }
        self.heard()
    }

    fn accounts(&self) -> Vec<Account> {
        self.accounts.borrow().clone()
    }

    fn heard(&self) -> Vec<Observation> {
        self.heard.borrow().clone()
    }
}

impl Pulls for Fake {
    async fn open(&self, reference: String) -> Result<Pull, pulls::Refusal> {
        let pull = self
            .forge
            .take()
            .unwrap_or(Err(pulls::Refusal::Unreadable(reference)))?;
        self.opened.replace(Some(pull.clone()));
        Ok(pull)
    }

    fn opened(&self) -> Option<Pull> {
        self.opened.borrow().clone()
    }
}

/// Pull request 7, a draft that touches two files, checked out under the workspace.
pub(crate) fn pull() -> Pull {
    Pull {
        number: 7,
        title: "Wrap long labels".into(),
        description: "Labels were cut.\nNow they wrap.".into(),
        author: "ada".into(),
        url: "https://github.com/salmans/quack/pull/7".into(),
        state: "open, a draft".into(),
        base: "main".into(),
        base_commit: "b000000000000000000000000000000000000000".into(),
        head_commit: "a000000000000000000000000000000000000000".into(),
        directory: ".quack/changes/pull-7".into(),
        files: vec![
            Touched {
                path: "crates/tui/src/wrap.rs".into(),
                status: "modified".into(),
                additions: 12,
                deletions: 3,
            },
            Touched {
                path: "README.md".into(),
                status: "added".into(),
                additions: 4,
                deletions: 0,
            },
        ],
        touches: 2,
        comments: vec![pulls::Comment {
            reviewer: "bob".into(),
            path: "a.rs".into(),
            first: 4,
            last: 6,
            text: "Why a loop?\nada replied: It reads better.".into(),
        }],
        notes: vec![Note {
            writer: "cy".into(),
            place: "in the conversation".into(),
            text: "Ship it?".into(),
        }],
        more: false,
    }
}

impl Looked for Fake {
    fn verdicts<T>(&self, with: impl FnOnce(&mut Vec<Verdict>) -> T) -> T {
        with(&mut self.verdicts.borrow_mut())
    }
}

impl Flagged for Fake {
    fn bookmarks<T>(&self, with: impl FnOnce(&mut Bookmarks) -> T) -> T {
        with(&mut self.bookmarks.borrow_mut())
    }
}

impl Picked for Fake {
    fn stops<T>(&self, with: impl FnOnce(&mut Stops) -> T) -> T {
        with(&mut self.stops.borrow_mut())
    }
}

impl Compared for Fake {
    fn comparison<T>(&self, with: impl FnOnce(&mut Comparison) -> T) -> T {
        with(&mut self.comparison.borrow_mut())
    }
}

impl Toolbox for Fake {
    fn tools(&self) -> Vec<Tool> {
        vec![Tool {
            name: "peek".into(),
            description: String::new(),
            schema: "{}".into(),
            manner: Manner::Reads,
        }]
    }

    /// Says what it was called with, and turns away a call with no arguments.
    async fn call(&self, name: &str, args: &str) -> Result<String, String> {
        match args {
            "{}" => Err("Nothing to peek at.".into()),
            _ => Ok(format!("{name} {args}")),
        }
    }
}

impl Syntax for Fake {
    async fn among(&self, _name: &str, _paths: Vec<String>) -> Vec<Span> {
        self.defined.clone()
    }
}

impl History for Fake {
    async fn git(&self, args: Vec<String>) -> Result<String, history::Refusal> {
        self.asked.replace(args.clone());
        self.git
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Ok(format!("git {}\n", args.join(" "))))
    }
}

impl Batch for Fake {
    fn add(&self, draft: Draft) -> Result<Number, findings::Refusal> {
        self.batch_refused()?;
        let mut batch = self.batch.borrow_mut();
        if let Some(holder) = batch
            .iter()
            .find(|finding| finding.name.to_lowercase() == draft.name.trim().to_lowercase())
        {
            return Err(findings::Refusal::NameTaken(holder.number));
        }
        let number = batch.len() as Number + 1;
        batch.push(sketch(number, &draft.name).draft(draft).0);
        Ok(number)
    }

    fn amend(&self, number: Number, draft: Draft) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            let before = std::mem::replace(finding, sketch(number, &draft.name).draft(draft).0);
            finding.ruled = before.ruled;
            finding.judged = finding.judged.take().or(before.judged);
            for question in &mut finding.questions {
                question.answer = before
                    .questions
                    .iter()
                    .find(|old| old.ask == question.ask)
                    .and_then(|old| old.answer.clone());
            }
            Ok(())
        })
    }

    fn settle(&self, number: Number, premise: u32, check: Check) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            let fails = matches!(check, Check::Fails(_));
            finding
                .premises
                .get_mut(premise as usize)
                .ok_or(findings::Refusal::NoSuchPremise(premise))?
                .check = check;
            if fails && finding.status == Status::Adopted {
                finding.status = Status::Open;
            }
            Ok(())
        })
    }

    fn decide(&self, number: Number, question: u32, answer: &str) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            finding
                .questions
                .get_mut(question as usize)
                .ok_or(findings::Refusal::NoSuchQuestion(question))?
                .answer = Some(answer.into());
            Ok(())
        })
    }

    fn rate(&self, number: Number, score: Score) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            finding.ruled = Some(score);
            Ok(())
        })
    }

    fn adopt(&self, number: Number) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            let unanswered: Vec<String> = finding
                .questions
                .iter()
                .filter(|question| question.answer.is_none())
                .map(|question| question.ask.clone())
                .collect();
            if !unanswered.is_empty() {
                return Err(findings::Refusal::Undecided(unanswered));
            }
            finding.status = Status::Adopted;
            Ok(())
        })
    }

    fn set_aside(&self, number: Number, reason: &str) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            finding.status = Status::SetAside(reason.into());
            Ok(())
        })
    }

    fn reopen(&self, number: Number) -> Result<(), findings::Refusal> {
        self.change(number, |finding| {
            finding.status = Status::Open;
            Ok(())
        })
    }

    fn remove(&self, number: Number) -> Result<(), findings::Refusal> {
        self.change(number, |_| Ok(()))?;
        self.batch
            .borrow_mut()
            .retain(|finding| finding.number != number);
        Ok(())
    }

    fn all(&self) -> Vec<Finding> {
        self.batch.borrow().clone()
    }
}

pub(crate) fn span(path: &str, first: u32, last: u32) -> Span {
    Span {
        path: path.into(),
        first,
        last,
    }
}

/// A finding with every text filled, to be changed one field at a time.
pub(crate) struct Sketch(Finding);

pub(crate) fn sketch(number: Number, name: &str) -> Sketch {
    Sketch(Finding {
        number,
        name: name.into(),
        site: span("a.rs", 1, 2),
        rule: "one authority per rule".into(),
        design: "a newtype".into(),
        comment: None,
        premises: Vec::new(),
        questions: Vec::new(),
        status: Status::Open,
        judged: None,
        ruled: None,
    })
}

impl Sketch {
    pub(crate) fn premise(mut self, claim: &str, check: Check) -> Self {
        self.0.premises.push(Premise {
            claim: claim.into(),
            check,
        });
        self
    }

    pub(crate) fn question(mut self, ask: &str, answer: Option<&str>) -> Self {
        self.0.questions.push(Question {
            ask: ask.into(),
            answer: answer.map(String::from),
        });
        self
    }

    pub(crate) fn comment(mut self, comment: &str) -> Self {
        self.0.comment = Some(comment.into());
        self
    }

    /// With this score of the agent's, for the reason that "a write is lost".
    pub(crate) fn judged(mut self, score: Score) -> Self {
        self.0.judged = Some(Judgement {
            score,
            why: Some("a write is lost".into()),
        });
        self
    }

    /// With this score of the owner's.
    pub(crate) fn ruled(mut self, score: Score) -> Self {
        self.0.ruled = Some(score);
        self
    }

    pub(crate) fn done(self) -> Finding {
        self.0
    }

    pub(crate) fn status(mut self, status: Status) -> Self {
        self.0.status = status;
        self
    }

    pub(crate) fn site(mut self, path: &str, first: u32, last: u32) -> Self {
        self.0.site = span(path, first, last);
        self
    }

    fn draft(mut self, draft: Draft) -> Self {
        self.0.name = draft.name.trim().into();
        self.0.site = draft.site;
        self.0.rule = draft.rule;
        self.0.design = draft.design;
        self.0.comment = draft.comment;
        self.0.judged = draft.judged;
        self.0.premises = draft
            .premises
            .into_iter()
            .map(|claim| Premise {
                claim,
                check: Check::Unverified,
            })
            .collect();
        self.0.questions = draft
            .questions
            .into_iter()
            .map(|ask| Question { ask, answer: None })
            .collect();
        self
    }
}
