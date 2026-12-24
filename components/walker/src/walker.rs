use std::{iter, mem};

use crate::bindings::exports::quack::walk::walker::{
    self as contract, Omission, Piece, Place, Position, Progress, Refusal, Stage, Whereabouts,
};
use crate::bindings::quack::workspace::types::Span;
use crate::lines::Site;
use crate::part::{Heading, Part};
use crate::proposal::{Measured, Outline, Synopsis};
use crate::reference::{Reference, Request};
use crate::section::{self, Section};

/// The walk; each stage holds exactly what it has.
#[derive(Debug)]
pub(crate) enum Walker {
    /// No plan yet, or a plan the owner has not accepted.
    Planning(Option<Plan>),
    Walking(Box<Walking>),
    Finished {
        plan: Plan,
        screen: Screen<()>,
    },
}

/// The big picture, the parts of a plan in order, and what the walk leaves out.
#[derive(Debug)]
pub(crate) struct Plan {
    synopsis: Synopsis,
    parts: Vec<Part>,
    left_out: Vec<Omission>,
}

/// What the code pane shows: the walk's own `T`, and the references dug into over it, the last
/// of which is on screen, until the next show or move of the walk.
#[derive(Debug, Default)]
pub(crate) struct Screen<T> {
    own: T,
    trail: Vec<Reference>,
}

/// The most references kept over the walk's own.
const DEEPEST: usize = 9;

/// A plan split at its current section.
#[derive(Debug)]
pub(crate) struct Walking {
    /// Parts before the current one; none of their sections is pending.
    behind: Vec<Part>,
    part: Within,
    ahead: Vec<Part>,
    synopsis: Synopsis,
    left_out: Vec<Omission>,
    /// The last piece shown in the current section, under any reference.
    screen: Screen<Option<Shown>>,
    /// Pieces shown in the current section.
    pieces: u32,
}

/// The current part split at its current section.
#[derive(Debug)]
struct Within {
    heading: Heading,
    /// Walked or delegated.
    behind: Vec<Section>,
    current: Section,
    ahead: Vec<Section>,
}

#[derive(Debug)]
struct Shown {
    site: Site,
    title: String,
}

impl Default for Walker {
    fn default() -> Self {
        Self::Planning(None)
    }
}

impl Walker {
    /// Checks an outline's shape before its files are measured.
    pub(crate) fn check(&self, outline: contract::Outline) -> Result<Outline, Refusal> {
        match self {
            Self::Planning(_) => Outline::new(outline),
            _ => Err(self.refuse()),
        }
    }

    pub(crate) fn propose(&mut self, plan: Measured) -> Result<contract::Plan, Refusal> {
        let (synopsis, parts, left_out) = plan.into_parts();
        let plan = self.planning()?.insert(Plan {
            synopsis,
            parts,
            left_out,
        });
        Ok(plan.report())
    }

    pub(crate) fn begin(&mut self) -> Result<(), Refusal> {
        let plan = self.planning()?.take().ok_or(Refusal::EmptyPlan)?;
        *self = Self::start(plan);
        Ok(())
    }

    pub(crate) fn show(&mut self, piece: Piece) -> Result<(), Refusal> {
        self.walking()?.show(piece)
    }

    pub(crate) fn skip(&mut self, span: Span, hint: Option<String>) -> Result<(), Refusal> {
        self.walking()?.skip(&span, hint)
    }

    /// Takes a reference before its file is measured, in a stage that allows one.
    pub(crate) fn request(
        &self,
        reference: contract::Reference,
        whereabouts: Whereabouts,
    ) -> Result<Request, Refusal> {
        match self {
            Self::Planning(_) => Err(self.refuse()),
            Self::Walking(_) | Self::Finished { .. } => Ok(Request::new(reference, whereabouts)),
        }
    }

    pub(crate) fn refer(&mut self, reference: Reference) -> Result<(), Refusal> {
        match self {
            Self::Planning(_) => Err(self.refuse()),
            Self::Walking(walking) => {
                walking.screen.cover(reference);
                Ok(())
            }
            Self::Finished { screen, .. } => {
                screen.cover(reference);
                Ok(())
            }
        }
    }

    /// Takes the reference on screen away.
    pub(crate) fn back(&mut self) -> Result<(), Refusal> {
        let gone = self.trail()?.pop();
        gone.map(drop).ok_or(Refusal::NothingDug)
    }

    /// Takes every reference away.
    pub(crate) fn surface(&mut self) -> Result<(), Refusal> {
        let trail = self.trail()?;
        if trail.is_empty() {
            return Err(Refusal::NothingDug);
        }
        trail.clear();
        Ok(())
    }

    fn trail(&mut self) -> Result<&mut Vec<Reference>, Refusal> {
        match self {
            Self::Planning(_) => Err(self.refuse()),
            Self::Walking(walking) => Ok(&mut walking.screen.trail),
            Self::Finished { screen, .. } => Ok(&mut screen.trail),
        }
    }

    pub(crate) fn advance(&mut self) -> Result<(), Refusal> {
        self.walking()?.part.current.close()?;
        self.settle();
        Ok(())
    }

    pub(crate) fn delegate(&mut self, index: u32) -> Result<(), Refusal> {
        match self {
            Self::Planning(None) => Err(Refusal::EmptyPlan),
            Self::Planning(Some(plan)) => section::delegate(plan.sections(), index),
            Self::Walking(walking) => {
                section::delegate(walking.sections(), index)?;
                self.settle();
                Ok(())
            }
            Self::Finished { .. } => Err(self.refuse()),
        }
    }

    pub(crate) fn delegate_part(&mut self, index: u32) -> Result<(), Refusal> {
        match self {
            Self::Planning(None) => Err(Refusal::EmptyPlan),
            Self::Planning(Some(plan)) => section::delegate_part(plan.part(index), index),
            Self::Walking(walking) => {
                section::delegate_part(walking.part(index), index)?;
                self.settle();
                Ok(())
            }
            Self::Finished { .. } => Err(self.refuse()),
        }
    }

    pub(crate) fn plan(&self) -> Option<contract::Plan> {
        match self {
            Self::Planning(None) => None,
            Self::Planning(Some(plan)) | Self::Finished { plan, .. } => Some(plan.report()),
            Self::Walking(walking) => Some(walking.report()),
        }
    }

    pub(crate) fn position(&self) -> Position {
        let trail = match self {
            Self::Walking(walking) => return walking.position(),
            Self::Planning(_) => Vec::new(),
            Self::Finished { screen, .. } => screen.report(),
        };
        Position {
            stage: self.stage(),
            at: None,
            piece: None,
            pieces: 0,
            trail,
        }
    }

    fn stage(&self) -> Stage {
        match self {
            Self::Planning(_) => Stage::Planning,
            Self::Walking(_) => Stage::Walking,
            Self::Finished { .. } => Stage::Finished,
        }
    }

    // The one place an operation is turned away for the stage it came in.
    fn refuse(&self) -> Refusal {
        Refusal::WrongStage(self.stage())
    }

    fn planning(&mut self) -> Result<&mut Option<Plan>, Refusal> {
        match self {
            Self::Planning(plan) => Ok(plan),
            _ => Err(self.refuse()),
        }
    }

    fn walking(&mut self) -> Result<&mut Walking, Refusal> {
        match self {
            Self::Walking(walking) => Ok(walking),
            _ => Err(self.refuse()),
        }
    }

    /// Walks the first pending section, or finishes when none is left.
    fn start(plan: Plan) -> Self {
        let Plan {
            synopsis,
            parts,
            left_out,
        } = plan;
        let mut behind = Vec::with_capacity(parts.len());
        let mut rest = parts.into_iter();
        while let Some(part) = rest.next() {
            match Within::split(part) {
                Ok(within) => {
                    return Self::Walking(Box::new(Walking {
                        behind,
                        part: within,
                        ahead: rest.collect(),
                        synopsis,
                        left_out,
                        screen: Screen::default(),
                        pieces: 0,
                    }));
                }
                Err(part) => behind.push(part),
            }
        }
        Self::Finished {
            plan: Plan {
                synopsis,
                parts: behind,
                left_out,
            },
            screen: Screen::default(),
        }
    }

    /// Moves on once the current section is no longer pending.
    fn settle(&mut self) {
        *self = match mem::take(self) {
            Self::Walking(walking) if !walking.part.current.is_pending() => {
                Self::start(walking.into_plan())
            }
            other => other,
        };
    }
}

impl Plan {
    fn sections(&mut self) -> impl Iterator<Item = &mut Section> {
        self.parts
            .iter_mut()
            .flat_map(|part| part.sections.iter_mut())
    }

    /// The sections of the part at `index`, none when there is no such part.
    fn part(&mut self, index: u32) -> Vec<&mut Section> {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.parts.get_mut(index))
            .map_or_else(Vec::new, |part| part.sections.iter_mut().collect())
    }

    fn report(&self) -> contract::Plan {
        contract::Plan {
            synopsis: self.synopsis.report(),
            parts: self.parts.iter().map(Part::report).collect(),
            left_out: self.left_out.clone(),
        }
    }
}

impl<T> Screen<T> {
    /// The walk's own alone on screen.
    fn of(own: T) -> Self {
        Self {
            own,
            trail: Vec::new(),
        }
    }

    /// Lays a reference over what is on screen: in place of the one there when it is the same
    /// lines, and at the cost of the oldest when there are as many as are kept.
    fn cover(&mut self, reference: Reference) {
        if self.trail.last().is_some_and(|top| top.same(&reference)) {
            self.trail.pop();
        }
        if self.trail.len() == DEEPEST {
            self.trail.remove(0);
        }
        self.trail.push(reference);
    }

    /// The walk's own, under any reference.
    fn walk(&self) -> &T {
        &self.own
    }

    fn report(&self) -> Vec<contract::Reference> {
        self.trail.iter().map(Reference::report).collect()
    }
}

impl Within {
    /// The part split at its first pending section, or given back when none is pending.
    fn split(part: Part) -> Result<Self, Part> {
        let Part { heading, sections } = part;
        let mut behind = Vec::with_capacity(sections.len());
        let mut rest = sections.into_iter();
        while let Some(section) = rest.next() {
            if section.is_pending() {
                return Ok(Self {
                    heading,
                    behind,
                    current: section,
                    ahead: rest.collect(),
                });
            }
            behind.push(section);
        }
        Err(Part {
            heading,
            sections: behind,
        })
    }

    fn join(self) -> Part {
        let mut sections = self.behind;
        sections.push(self.current);
        sections.extend(self.ahead);
        Part {
            heading: self.heading,
            sections,
        }
    }

    fn sections(&mut self) -> impl Iterator<Item = &mut Section> {
        self.behind
            .iter_mut()
            .chain(iter::once(&mut self.current))
            .chain(self.ahead.iter_mut())
    }

    fn report(&self) -> contract::Part {
        let current = contract::Section {
            progress: Progress::Current,
            ..self.current.report()
        };
        let behind = self.behind.iter().map(Section::report);
        let ahead = self.ahead.iter().map(Section::report);
        self.heading
            .report(behind.chain(iter::once(current)).chain(ahead).collect())
    }
}

impl Walking {
    fn show(&mut self, piece: Piece) -> Result<(), Refusal> {
        let site = self.part.current.site(&piece.span)?.sized()?;
        self.part.current.show(site);
        self.screen = Screen::of(Some(Shown {
            site,
            title: piece.title,
        }));
        self.pieces = self.pieces.saturating_add(1);
        Ok(())
    }

    fn skip(&mut self, span: &Span, hint: Option<String>) -> Result<(), Refusal> {
        let site = self.part.current.site(span)?;
        self.part.current.skip(site, hint);
        Ok(())
    }

    fn sections(&mut self) -> impl Iterator<Item = &mut Section> {
        let behind = self.behind.iter_mut().flat_map(|p| p.sections.iter_mut());
        let ahead = self.ahead.iter_mut().flat_map(|p| p.sections.iter_mut());
        behind.chain(self.part.sections()).chain(ahead)
    }

    /// The sections of the part at `index`, none when there is no such part.
    fn part(&mut self, index: u32) -> Vec<&mut Section> {
        let index = usize::try_from(index).unwrap_or(usize::MAX);
        let here = self.behind.len();
        if index == here {
            return self.part.sections().collect();
        }
        let part = match index.checked_sub(here + 1) {
            Some(later) => self.ahead.get_mut(later),
            None => self.behind.get_mut(index),
        };
        part.map_or_else(Vec::new, |part| part.sections.iter_mut().collect())
    }

    fn into_plan(self) -> Plan {
        let mut parts = self.behind;
        parts.push(self.part.join());
        parts.extend(self.ahead);
        Plan {
            synopsis: self.synopsis,
            parts,
            left_out: self.left_out,
        }
    }

    fn report(&self) -> contract::Plan {
        let behind = self.behind.iter().map(Part::report);
        let ahead = self.ahead.iter().map(Part::report);
        contract::Plan {
            synopsis: self.synopsis.report(),
            parts: behind
                .chain(iter::once(self.part.report()))
                .chain(ahead)
                .collect(),
            left_out: self.left_out.clone(),
        }
    }

    fn position(&self) -> Position {
        let before: usize = self.behind.iter().map(|p| p.sections.len()).sum();
        Position {
            stage: Stage::Walking,
            at: Some(Place {
                part: self.behind.len() as u32,
                section: (before + self.part.behind.len()) as u32,
            }),
            piece: self.screen.walk().as_ref().map(|shown| Piece {
                span: shown.site.span(self.part.current.path()),
                title: shown.title.clone(),
            }),
            pieces: self.pieces,
            trail: self.screen.report(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;
    use crate::bindings::exports::quack::walk::walker::{Obstacle, Proposal, ProposedPart};
    use crate::bindings::quack::workspace::types::Failure;
    use crate::proposal::{Files, measure};

    // Fakes answer at once, so one poll completes the future.
    fn ready<T>(future: impl Future<Output = T>) -> T {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("a fake suspended"),
        }
    }

    /// A fake workspace: files it does not hold are missing.
    #[derive(Default)]
    struct Tree(Vec<(&'static str, Result<u32, Failure>)>);

    impl Tree {
        fn file(mut self, path: &'static str, lines: u32) -> Self {
            self.0.push((path, Ok(lines)));
            self
        }

        fn broken(mut self, path: &'static str, failure: Failure) -> Self {
            self.0.push((path, Err(failure)));
            self
        }
    }

    impl Files for Tree {
        async fn line_count(&self, path: String) -> Result<u32, Failure> {
            self.0
                .iter()
                .find(|(p, _)| *p == path)
                .map_or(Err(Failure::Missing), |(_, lines)| *lines)
        }
    }

    fn tree() -> Tree {
        Tree::default()
            .file("a.rs", 100)
            .file("b.rs", 50)
            .file("c.rs", 10)
    }

    fn part(title: &str, about: &str, paths: &[&str]) -> ProposedPart {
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

    fn omission(what: &str, why: &str) -> Omission {
        Omission {
            what: what.into(),
            why: why.into(),
        }
    }

    const SYNOPSIS: &str = "The walker holds the plan; the host runs it.";

    fn outline(parts: Vec<ProposedPart>, left_out: Vec<Omission>) -> contract::Outline {
        contract::Outline {
            synopsis: SYNOPSIS.into(),
            parts,
            left_out,
        }
    }

    /// The contract with a.rs and b.rs, then the host side with c.rs; Cargo.lock left out.
    fn two_parts() -> contract::Outline {
        outline(
            vec![
                part(
                    "the contract",
                    "What the walker promises.",
                    &["a.rs", "b.rs"],
                ),
                part("the host side", "How the host runs it.", &["c.rs"]),
            ],
            vec![omission("Cargo.lock", "generated")],
        )
    }

    /// One part with these paths, nothing left out.
    fn one_part(paths: &[&str]) -> contract::Outline {
        outline(vec![part("the whole", "Everything.", paths)], Vec::new())
    }

    fn propose(
        walker: &mut Walker,
        files: &Tree,
        outline: contract::Outline,
    ) -> Result<contract::Plan, Refusal> {
        let plan = walker.check(outline)?;
        let plan = ready(measure(files, plan))?;
        walker.propose(plan)
    }

    /// Planning, with the two parts proposed.
    fn planned() -> Walker {
        let mut walker = Walker::default();
        propose(&mut walker, &tree(), two_parts()).unwrap();
        walker
    }

    /// Walking the two parts, at a.rs.
    fn walking() -> Walker {
        let mut walker = planned();
        walker.begin().unwrap();
        walker
    }

    fn finished() -> Walker {
        let mut walker = walking();
        for index in 0..3 {
            walker.delegate(index).unwrap();
        }
        walker
    }

    fn span(path: &str, first: u32, last: u32) -> Span {
        Span {
            path: path.into(),
            first,
            last,
        }
    }

    fn piece(path: &str, first: u32, last: u32) -> Piece {
        Piece {
            span: span(path, first, last),
            title: "fold".into(),
        }
    }

    fn sections(walker: &Walker) -> Vec<contract::Section> {
        walker
            .plan()
            .map(|plan| plan.parts.into_iter().flat_map(|p| p.sections).collect())
            .unwrap_or_default()
    }

    fn progress(walker: &Walker) -> Vec<Progress> {
        sections(walker).into_iter().map(|s| s.progress).collect()
    }

    fn coverage(walker: &Walker, index: usize) -> (u32, u32) {
        let section = &sections(walker)[index];
        (section.shown, section.skipped)
    }

    /// The current part and section, as indices.
    fn at(walker: &Walker) -> Option<(u32, u32)> {
        walker
            .position()
            .at
            .map(|place| (place.part, place.section))
    }

    fn section(path: &str, lines: u32) -> contract::Section {
        contract::Section {
            path: path.into(),
            lines,
            decisions: 2,
            progress: Progress::Pending,
            shown: 0,
            skipped: 0,
            skims: Vec::new(),
        }
    }

    #[test]
    fn fresh_walker_is_planning_without_a_plan() {
        let walker = Walker::default();
        assert_eq!(walker.position().stage, Stage::Planning);
        assert_eq!(walker.plan(), None);
    }

    #[test]
    fn propose_returns_the_parts_with_measured_sections_and_what_is_left_out() {
        assert_eq!(
            propose(&mut Walker::default(), &tree(), two_parts()),
            Ok(contract::Plan {
                synopsis: SYNOPSIS.into(),
                parts: vec![
                    contract::Part {
                        title: "the contract".into(),
                        about: "What the walker promises.".into(),
                        sections: vec![section("a.rs", 100), section("b.rs", 50)],
                    },
                    contract::Part {
                        title: "the host side".into(),
                        about: "How the host runs it.".into(),
                        sections: vec![section("c.rs", 10)],
                    },
                ],
                left_out: vec![omission("Cargo.lock", "generated")],
            })
        );
    }

    #[test]
    fn propose_trims_titles_abouts_and_what_is_left_out() {
        let plan = propose(
            &mut Walker::default(),
            &tree(),
            outline(
                vec![part("  the fold ", " What it is. ", &["a.rs"])],
                vec![omission(" Cargo.lock ", " generated ")],
            ),
        )
        .unwrap();
        assert_eq!(
            (plan.parts[0].title.as_str(), plan.parts[0].about.as_str()),
            ("the fold", "What it is.")
        );
        assert_eq!(plan.left_out, [omission("Cargo.lock", "generated")]);
    }

    #[test]
    fn propose_trims_a_leading_dot_slash() {
        let plan = propose(&mut Walker::default(), &tree(), one_part(&["./a.rs"])).unwrap();
        assert_eq!(plan.parts[0].sections[0].path, "a.rs");
    }

    #[test]
    fn nothing_left_out_is_allowed() {
        let plan = propose(&mut Walker::default(), &tree(), one_part(&["a.rs"])).unwrap();
        assert!(plan.left_out.is_empty());
    }

    #[test]
    fn an_outline_without_parts_is_an_empty_plan() {
        assert_eq!(
            propose(
                &mut Walker::default(),
                &tree(),
                outline(Vec::new(), Vec::new())
            ),
            Err(Refusal::EmptyPlan)
        );
    }

    #[test]
    fn propose_trims_the_synopsis_and_keeps_it_through_the_walk() {
        let mut proposed = two_parts();
        proposed.synopsis = format!("\n  {SYNOPSIS} ");
        let plan = propose(&mut Walker::default(), &tree(), proposed).unwrap();
        assert_eq!(plan.synopsis, SYNOPSIS);
        assert_eq!(walking().plan().unwrap().synopsis, SYNOPSIS);
        assert_eq!(finished().plan().unwrap().synopsis, SYNOPSIS);
    }

    #[test]
    fn a_blank_synopsis_is_refused() {
        let mut proposed = two_parts();
        proposed.synopsis = " \n\t".into();
        assert_eq!(
            propose(&mut Walker::default(), &tree(), proposed),
            Err(Refusal::BlankSynopsis)
        );
    }

    #[test]
    fn a_blank_title_is_untitled_with_the_parts_index() {
        let parts = vec![part("one", "a", &["a.rs"]), part(" ", "b", &["b.rs"])];
        assert_eq!(
            propose(&mut Walker::default(), &tree(), outline(parts, Vec::new())),
            Err(Refusal::Untitled(1))
        );
    }

    #[test]
    fn a_blank_about_is_unexplained_with_the_title() {
        let parts = vec![part("one", "\n", &["a.rs"])];
        assert_eq!(
            propose(&mut Walker::default(), &tree(), outline(parts, Vec::new())),
            Err(Refusal::Unexplained("one".into()))
        );
    }

    #[test]
    fn a_part_without_sections_is_an_empty_part() {
        let parts = vec![part("one", "a", &["a.rs"]), part("two", "b", &[])];
        assert_eq!(
            propose(&mut Walker::default(), &tree(), outline(parts, Vec::new())),
            Err(Refusal::EmptyPart("two".into()))
        );
    }

    #[test]
    fn a_title_given_twice_is_a_repeated_title_whatever_its_case() {
        let parts = vec![
            part("The Fold", "a", &["a.rs"]),
            part("the fold", "b", &["b.rs"]),
        ];
        assert_eq!(
            propose(&mut Walker::default(), &tree(), outline(parts, Vec::new())),
            Err(Refusal::RepeatedTitle("the fold".into()))
        );
    }

    #[test]
    fn path_given_twice_in_one_part_is_repeated() {
        assert_eq!(
            propose(
                &mut Walker::default(),
                &tree(),
                one_part(&["a.rs", "b.rs", "./a.rs"])
            ),
            Err(Refusal::Repeated("a.rs".into()))
        );
    }

    #[test]
    fn path_given_in_two_parts_is_repeated() {
        let parts = vec![
            part("one", "a", &["a.rs"]),
            part("two", "b", &["b.rs", "a.rs"]),
        ];
        assert_eq!(
            propose(&mut Walker::default(), &tree(), outline(parts, Vec::new())),
            Err(Refusal::Repeated("a.rs".into()))
        );
    }

    #[test]
    fn a_left_out_entry_naming_nothing_is_unnamed_with_its_index() {
        let left_out = vec![omission("Cargo.lock", "generated"), omission(" ", "why")];
        assert_eq!(
            propose(
                &mut Walker::default(),
                &tree(),
                outline(vec![part("one", "a", &["a.rs"])], left_out)
            ),
            Err(Refusal::UnnamedOmission(1))
        );
    }

    #[test]
    fn a_left_out_entry_without_a_reason_is_unexplained_with_what_it_names() {
        let left_out = vec![omission(" Cargo.lock ", "")];
        assert_eq!(
            propose(
                &mut Walker::default(),
                &tree(),
                outline(vec![part("one", "a", &["a.rs"])], left_out)
            ),
            Err(Refusal::UnexplainedOmission("Cargo.lock".into()))
        );
    }

    #[test]
    fn first_unmeasurable_path_is_unreadable_with_its_failure() {
        let files = tree()
            .broken("d.rs", Failure::NotText)
            .broken("e.rs", Failure::OutsideWorkspace);
        let parts = vec![
            part("one", "a", &["a.rs", "d.rs"]),
            part("two", "b", &["e.rs"]),
        ];
        assert_eq!(
            propose(&mut Walker::default(), &files, outline(parts, Vec::new())),
            Err(Refusal::Unreadable(Obstacle {
                path: "d.rs".into(),
                failure: Failure::NotText,
            }))
        );
    }

    #[test]
    fn empty_file_is_out_of_range() {
        let files = tree().file("empty.rs", 0);
        assert_eq!(
            propose(
                &mut Walker::default(),
                &files,
                one_part(&["a.rs", "empty.rs"])
            ),
            Err(Refusal::OutOfRange(0))
        );
    }

    #[test]
    fn a_new_proposal_replaces_the_plan() {
        let mut walker = planned();
        propose(&mut walker, &tree(), one_part(&["c.rs"])).unwrap();
        let paths: Vec<String> = sections(&walker).into_iter().map(|s| s.path).collect();
        assert_eq!(paths, vec!["c.rs".to_owned()]);
        assert!(walker.plan().unwrap().left_out.is_empty());
    }

    #[test]
    fn a_refused_proposal_keeps_the_plan() {
        let mut walker = planned();
        propose(&mut walker, &tree(), one_part(&["z.rs"])).unwrap_err();
        assert_eq!(walker.plan().unwrap().parts.len(), 2);
    }

    #[test]
    fn propose_is_refused_while_walking() {
        assert_eq!(
            propose(&mut walking(), &tree(), one_part(&["a.rs"])),
            Err(Refusal::WrongStage(Stage::Walking))
        );
    }

    #[test]
    fn a_plan_measured_while_the_walk_began_is_refused() {
        let mut walker = planned();
        let plan = walker.check(one_part(&["a.rs"])).unwrap();
        let plan = ready(measure(&tree(), plan)).unwrap();
        walker.begin().unwrap();
        assert_eq!(
            walker.propose(plan),
            Err(Refusal::WrongStage(Stage::Walking))
        );
    }

    #[test]
    fn begin_without_a_plan_is_refused() {
        assert_eq!(Walker::default().begin(), Err(Refusal::EmptyPlan));
    }

    #[test]
    fn begin_makes_the_first_section_of_the_first_part_current() {
        let walker = walking();
        assert_eq!(
            walker.position(),
            Position {
                stage: Stage::Walking,
                at: Some(Place {
                    part: 0,
                    section: 0
                }),
                piece: None,
                pieces: 0,
                trail: Vec::new(),
            }
        );
        assert_eq!(
            progress(&walker),
            vec![Progress::Current, Progress::Pending, Progress::Pending]
        );
    }

    #[test]
    fn walking_keeps_the_parts_and_what_is_left_out() {
        let plan = walking().plan().unwrap();
        let titles: Vec<&str> = plan.parts.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, ["the contract", "the host side"]);
        assert_eq!(plan.left_out, [omission("Cargo.lock", "generated")]);
    }

    #[test]
    fn begin_is_refused_while_walking() {
        assert_eq!(walking().begin(), Err(Refusal::WrongStage(Stage::Walking)));
    }

    #[test]
    fn begin_starts_at_the_first_section_still_pending() {
        let mut walker = planned();
        walker.delegate(0).unwrap();
        walker.begin().unwrap();
        assert_eq!(at(&walker), Some((0, 1)));
    }

    #[test]
    fn begin_with_every_section_delegated_finishes() {
        let mut walker = planned();
        for index in 0..3 {
            walker.delegate(index).unwrap();
        }
        walker.begin().unwrap();
        assert_eq!(walker.position().stage, Stage::Finished);
        assert_eq!(walker.plan().unwrap().parts.len(), 2);
    }

    #[test]
    fn show_is_refused_while_planning() {
        assert_eq!(
            planned().show(piece("a.rs", 1, 3)),
            Err(Refusal::WrongStage(Stage::Planning))
        );
    }

    #[test]
    fn show_makes_the_piece_current_and_counts_it() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.show(piece("a.rs", 10, 12)).unwrap();
        let position = walker.position();
        assert_eq!(position.piece, Some(piece("a.rs", 10, 12)));
        assert_eq!(position.pieces, 2);
    }

    #[test]
    fn show_counts_its_lines_as_shown() {
        let mut walker = walking();
        walker.show(piece("a.rs", 11, 20)).unwrap();
        assert_eq!(coverage(&walker, 0), (10, 0));
    }

    #[test]
    fn show_accepts_a_leading_dot_slash() {
        let mut walker = walking();
        walker.show(piece("./a.rs", 1, 3)).unwrap();
        assert_eq!(walker.position().piece, Some(piece("a.rs", 1, 3)));
    }

    #[test]
    fn show_outside_the_current_section_is_off_section() {
        assert_eq!(
            walking().show(piece("b.rs", 1, 3)),
            Err(Refusal::OffSection("a.rs".into()))
        );
    }

    #[test]
    fn show_from_line_zero_is_out_of_range() {
        assert_eq!(
            walking().show(piece("a.rs", 0, 3)),
            Err(Refusal::OutOfRange(100))
        );
    }

    #[test]
    fn show_ending_before_it_starts_is_out_of_range() {
        assert_eq!(
            walking().show(piece("a.rs", 5, 4)),
            Err(Refusal::OutOfRange(100))
        );
    }

    #[test]
    fn show_past_the_end_is_out_of_range() {
        assert_eq!(
            walking().show(piece("a.rs", 95, 101)),
            Err(Refusal::OutOfRange(100))
        );
    }

    #[test]
    fn show_of_eighty_lines_is_accepted() {
        assert_eq!(walking().show(piece("a.rs", 1, 80)), Ok(()));
    }

    #[test]
    fn show_of_eighty_one_lines_is_too_long() {
        assert_eq!(
            walking().show(piece("a.rs", 1, 81)),
            Err(Refusal::TooLong(80))
        );
    }

    #[test]
    fn a_refused_show_changes_nothing() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 81)).unwrap_err();
        assert_eq!(walker.position().pieces, 0);
        assert_eq!(coverage(&walker, 0), (0, 0));
    }

    #[test]
    fn skip_is_refused_while_planning() {
        assert_eq!(
            planned().skip(span("a.rs", 1, 3), None),
            Err(Refusal::WrongStage(Stage::Planning))
        );
    }

    #[test]
    fn skip_counts_its_lines_as_skipped() {
        let mut walker = walking();
        walker.skip(span("a.rs", 1, 5), None).unwrap();
        assert_eq!(coverage(&walker, 0), (0, 5));
    }

    #[test]
    fn skip_keeps_each_skim_with_its_hint_in_order_and_a_blank_hint_as_none() {
        let mut walker = walking();
        walker
            .skip(span("a.rs", 1, 5), Some("The imports.".into()))
            .unwrap();
        walker.skip(span("a.rs", 6, 9), Some("  ".into())).unwrap();
        walker.skip(span("a.rs", 10, 12), None).unwrap();
        let skim = |first, last, hint: Option<&str>| contract::Skim {
            first,
            last,
            hint: hint.map(Into::into),
        };
        assert_eq!(
            sections(&walker)[0].skims,
            [
                skim(1, 5, Some("The imports.")),
                skim(6, 9, None),
                skim(10, 12, None)
            ]
        );
    }

    #[test]
    fn skip_keeps_the_current_piece() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.skip(span("a.rs", 4, 9), None).unwrap();
        let position = walker.position();
        assert_eq!(position.piece, Some(piece("a.rs", 1, 3)));
        assert_eq!(position.pieces, 1);
    }

    #[test]
    fn skip_has_no_length_limit() {
        let mut walker = walking();
        walker.skip(span("a.rs", 1, 100), None).unwrap();
        assert_eq!(coverage(&walker, 0), (0, 100));
    }

    #[test]
    fn skip_outside_the_current_section_is_off_section() {
        assert_eq!(
            walking().skip(span("c.rs", 1, 3), None),
            Err(Refusal::OffSection("a.rs".into()))
        );
    }

    #[test]
    fn skip_outside_the_file_is_out_of_range() {
        assert_eq!(
            walking().skip(span("a.rs", 0, 3), None),
            Err(Refusal::OutOfRange(100))
        );
    }

    #[test]
    fn lines_shown_twice_count_once() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 10)).unwrap();
        walker.show(piece("a.rs", 5, 14)).unwrap();
        assert_eq!(coverage(&walker, 0), (14, 0));
    }

    #[test]
    fn lines_skipped_twice_count_once() {
        let mut walker = walking();
        walker.skip(span("a.rs", 1, 10), None).unwrap();
        walker.skip(span("a.rs", 1, 10), None).unwrap();
        assert_eq!(coverage(&walker, 0), (0, 10));
    }

    #[test]
    fn a_line_shown_after_a_skip_counts_as_shown() {
        let mut walker = walking();
        walker.skip(span("a.rs", 1, 10), None).unwrap();
        walker.show(piece("a.rs", 8, 12)).unwrap();
        assert_eq!(coverage(&walker, 0), (5, 7));
    }

    #[test]
    fn a_line_skipped_after_a_show_counts_as_shown() {
        let mut walker = walking();
        walker.show(piece("a.rs", 8, 12)).unwrap();
        walker.skip(span("a.rs", 1, 100), None).unwrap();
        assert_eq!(coverage(&walker, 0), (5, 95));
    }

    #[test]
    fn advance_is_refused_while_planning() {
        assert_eq!(
            planned().advance(),
            Err(Refusal::WrongStage(Stage::Planning))
        );
    }

    #[test]
    fn advance_with_nothing_shown_is_refused() {
        let mut walker = walking();
        assert_eq!(walker.advance(), Err(Refusal::NothingShown));
        assert_eq!(at(&walker), Some((0, 0)));
    }

    #[test]
    fn advance_after_only_a_skip_is_allowed() {
        let mut walker = walking();
        walker.skip(span("a.rs", 1, 3), None).unwrap();
        assert_eq!(walker.advance(), Ok(()));
    }

    #[test]
    fn advance_walks_the_section_and_makes_the_next_current() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.advance().unwrap();
        assert_eq!(
            progress(&walker),
            vec![Progress::Walked, Progress::Current, Progress::Pending]
        );
        assert_eq!(at(&walker), Some((0, 1)));
    }

    #[test]
    fn advance_clears_the_piece_and_the_count() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.advance().unwrap();
        assert_eq!(walker.position().piece, None);
        assert_eq!(walker.position().pieces, 0);
    }

    #[test]
    fn advance_from_the_last_section_of_a_part_enters_the_next_part() {
        let mut walker = walking();
        for path in ["a.rs", "b.rs"] {
            walker.show(piece(path, 1, 3)).unwrap();
            walker.advance().unwrap();
        }
        assert_eq!(at(&walker), Some((1, 2)));
        assert_eq!(
            progress(&walker),
            vec![Progress::Walked, Progress::Walked, Progress::Current]
        );
    }

    #[test]
    fn advance_passes_over_delegated_sections() {
        let mut walker = walking();
        walker.delegate(1).unwrap();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.advance().unwrap();
        assert_eq!(at(&walker), Some((1, 2)));
    }

    #[test]
    fn advance_from_the_last_section_finishes() {
        let mut walker = walking();
        for path in ["a.rs", "b.rs", "c.rs"] {
            walker.show(piece(path, 1, 3)).unwrap();
            walker.advance().unwrap();
        }
        assert_eq!(walker.position().stage, Stage::Finished);
        assert_eq!(walker.position().at, None);
        assert_eq!(progress(&walker), vec![Progress::Walked; 3]);
        assert_eq!(walker.plan().unwrap().left_out.len(), 1);
    }

    #[test]
    fn advance_is_refused_once_finished() {
        assert_eq!(
            finished().advance(),
            Err(Refusal::WrongStage(Stage::Finished))
        );
    }

    #[test]
    fn coverage_survives_moving_on() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.skip(span("a.rs", 4, 10), None).unwrap();
        walker.advance().unwrap();
        assert_eq!(coverage(&walker, 0), (3, 7));
    }

    fn reference(path: &str, first: u32, last: u32) -> contract::Reference {
        contract::Reference {
            span: span(path, first, last),
            title: "the caller".into(),
        }
    }

    fn refer(walker: &mut Walker, files: &Tree, asked: contract::Reference) -> Result<(), Refusal> {
        let request = walker.request(asked, Whereabouts::Workspace)?;
        let reference = ready(crate::reference::measure(files, request))?;
        walker.refer(reference)
    }

    /// The reference on screen, if one is.
    fn screen(walker: &Walker) -> Option<contract::Reference> {
        walker.position().trail.pop()
    }

    fn on_screen(path: &str, first: u32, last: u32) -> Option<contract::Reference> {
        Some(reference(path, first, last))
    }

    const WALK: Option<contract::Reference> = None;

    #[test]
    fn refer_while_planning_is_refused_before_the_file_is_measured() {
        assert_eq!(
            refer(&mut planned(), &Tree::default(), reference("z.rs", 1, 3)),
            Err(Refusal::WrongStage(Stage::Planning))
        );
        assert_eq!(
            Walker::default()
                .request(reference("a.rs", 1, 3), Whereabouts::Workspace)
                .unwrap_err(),
            Refusal::WrongStage(Stage::Planning)
        );
    }

    #[test]
    fn refer_lays_lines_of_another_file_over_the_piece_and_changes_nothing_in_the_walk() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        let before = walker.plan();
        refer(&mut walker, &tree(), reference("c.rs", 2, 6)).unwrap();
        let position = walker.position();
        assert_eq!(position.trail.last().cloned(), on_screen("c.rs", 2, 6));
        assert_eq!(position.piece, Some(piece("a.rs", 1, 3)));
        assert_eq!(position.pieces, 1);
        assert_eq!(at(&walker), Some((0, 0)));
        assert_eq!(walker.plan(), before);
    }

    #[test]
    fn refer_reaches_a_file_outside_the_plan_and_trims_a_leading_dot_slash() {
        let mut walker = walking();
        let files = tree().file("z.rs", 30);
        refer(&mut walker, &files, reference("./z.rs", 1, 30)).unwrap();
        assert_eq!(screen(&walker), on_screen("z.rs", 1, 30));
    }

    #[test]
    fn refer_before_any_piece_lays_the_reference_over_nothing() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        assert_eq!(walker.position().piece, None);
        assert_eq!(screen(&walker), on_screen("b.rs", 1, 3));
    }

    #[test]
    fn a_second_reference_lies_over_the_first_and_back_shows_each_again() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        refer(&mut walker, &tree(), reference("c.rs", 4, 5)).unwrap();
        assert_eq!(
            walker.position().trail,
            [reference("b.rs", 1, 3), reference("c.rs", 4, 5)]
        );
        assert_eq!(walker.position().piece, Some(piece("a.rs", 1, 3)));
        walker.back().unwrap();
        assert_eq!(screen(&walker), on_screen("b.rs", 1, 3));
        walker.back().unwrap();
        assert_eq!(screen(&walker), WALK);
        assert_eq!(walker.back(), Err(Refusal::NothingDug));
        assert_eq!(walker.position().piece, Some(piece("a.rs", 1, 3)));
    }

    #[test]
    fn surfacing_takes_every_reference_away_and_is_refused_with_none() {
        let mut walker = finished();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        refer(&mut walker, &tree(), reference("c.rs", 4, 5)).unwrap();
        walker.surface().unwrap();
        assert_eq!(screen(&walker), WALK);
        assert_eq!(walker.surface(), Err(Refusal::NothingDug));
        assert_eq!(planned().back(), Err(Refusal::WrongStage(Stage::Planning)));
    }

    #[test]
    fn the_same_lines_again_take_the_place_of_the_reference_on_screen() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        let retitled = contract::Reference {
            title: "the callee".into(),
            ..reference("b.rs", 1, 3)
        };
        refer(&mut walker, &tree(), retitled.clone()).unwrap();
        assert_eq!(walker.position().trail, [retitled]);
    }

    #[test]
    fn past_the_most_references_kept_the_oldest_is_dropped() {
        let mut walker = walking();
        for first in 1..=DEEPEST as u32 + 1 {
            refer(&mut walker, &tree(), reference("b.rs", first, first)).unwrap();
        }
        let trail = walker.position().trail;
        assert_eq!(trail.len(), DEEPEST);
        assert_eq!(trail[0], reference("b.rs", 2, 2));
    }

    #[test]
    fn show_clears_the_reference() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        walker.show(piece("a.rs", 4, 9)).unwrap();
        assert_eq!(screen(&walker), WALK);
        assert_eq!(walker.position().piece, Some(piece("a.rs", 4, 9)));
    }

    #[test]
    fn a_refused_show_keeps_the_reference() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        walker.show(piece("b.rs", 1, 3)).unwrap_err();
        assert_eq!(screen(&walker), on_screen("b.rs", 1, 3));
    }

    #[test]
    fn skip_keeps_the_reference() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        walker.skip(span("a.rs", 1, 10), None).unwrap();
        assert_eq!(screen(&walker), on_screen("b.rs", 1, 3));
    }

    #[test]
    fn advance_clears_the_reference() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        refer(&mut walker, &tree(), reference("c.rs", 1, 3)).unwrap();
        walker.advance().unwrap();
        assert_eq!(screen(&walker), WALK);
    }

    #[test]
    fn delegating_the_current_section_clears_the_reference_and_a_later_one_keeps_it() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("c.rs", 1, 3)).unwrap();
        walker.delegate(2).unwrap();
        assert_eq!(screen(&walker), on_screen("c.rs", 1, 3));
        walker.delegate(0).unwrap();
        assert_eq!(screen(&walker), WALK);
    }

    #[test]
    fn finishing_clears_the_reference() {
        let mut walker = walking();
        walker.delegate(1).unwrap();
        walker.delegate(2).unwrap();
        refer(&mut walker, &tree(), reference("c.rs", 1, 3)).unwrap();
        walker.delegate(0).unwrap();
        assert_eq!(walker.position().stage, Stage::Finished);
        assert_eq!(screen(&walker), WALK);
    }

    #[test]
    fn a_finished_walk_holds_references_with_no_piece_under_them() {
        let mut walker = finished();
        refer(&mut walker, &tree(), reference("a.rs", 1, 3)).unwrap();
        refer(&mut walker, &tree(), reference("b.rs", 7, 9)).unwrap();
        let position = walker.position();
        assert_eq!(position.stage, Stage::Finished);
        assert_eq!(position.trail.last().cloned(), on_screen("b.rs", 7, 9));
        assert_eq!(position.piece, None);
    }

    #[test]
    fn a_reference_outside_its_file_is_out_of_range() {
        assert_eq!(
            refer(&mut walking(), &tree(), reference("c.rs", 5, 11)),
            Err(Refusal::OutOfRange(10))
        );
    }

    #[test]
    fn a_reference_to_a_deleted_file_is_held_to_the_lines_it_had() {
        let mut walker = walking();
        let gone = reference("./old.rs", 2, 3);
        let request = walker
            .request(gone.clone(), Whereabouts::Deleted(3))
            .unwrap();
        walker
            .refer(ready(crate::reference::measure(&tree(), request)).unwrap())
            .unwrap();
        assert_eq!(screen(&walker), on_screen("old.rs", 2, 3));
        let request = walker.request(gone, Whereabouts::Deleted(2)).unwrap();
        assert_eq!(
            ready(crate::reference::measure(&tree(), request)),
            Err(Refusal::OutOfRange(2))
        );
    }

    #[test]
    fn a_reference_has_the_length_limit_of_a_piece() {
        assert_eq!(
            refer(&mut walking(), &tree(), reference("b.rs", 1, 80)),
            Err(Refusal::OutOfRange(50))
        );
        assert_eq!(
            refer(&mut walking(), &tree(), reference("a.rs", 1, 81)),
            Err(Refusal::TooLong(80))
        );
        assert_eq!(
            refer(&mut walking(), &tree(), reference("a.rs", 21, 100)),
            Ok(())
        );
    }

    #[test]
    fn a_reference_to_a_file_that_cannot_be_measured_names_it() {
        let files = tree().broken("bin.dat", Failure::NotText);
        assert_eq!(
            refer(&mut walking(), &files, reference("bin.dat", 1, 3)),
            Err(Refusal::UnreadableReference(Obstacle {
                path: "bin.dat".into(),
                failure: Failure::NotText,
            }))
        );
        assert_eq!(
            refer(&mut walking(), &tree(), reference("z.rs", 1, 3)),
            Err(Refusal::UnreadableReference(Obstacle {
                path: "z.rs".into(),
                failure: Failure::Missing,
            }))
        );
    }

    #[test]
    fn a_reference_to_an_empty_file_is_unreadable_with_no_lines() {
        let files = tree().file("empty.rs", 0);
        assert_eq!(
            refer(&mut walking(), &files, reference("empty.rs", 1, 1)),
            Err(Refusal::UnreadableReference(Obstacle {
                path: "empty.rs".into(),
                failure: Failure::OutOfRange(0),
            }))
        );
    }

    #[test]
    fn a_refused_reference_keeps_the_earlier_one() {
        let mut walker = walking();
        refer(&mut walker, &tree(), reference("b.rs", 1, 3)).unwrap();
        refer(&mut walker, &tree(), reference("c.rs", 1, 30)).unwrap_err();
        assert_eq!(screen(&walker), on_screen("b.rs", 1, 3));
    }

    #[test]
    fn a_reference_measured_while_the_walk_finished_is_held_by_the_finished_walk() {
        let mut walker = walking();
        let request = walker
            .request(reference("c.rs", 1, 3), Whereabouts::Workspace)
            .unwrap();
        let measured = ready(crate::reference::measure(&tree(), request)).unwrap();
        for index in 0..3 {
            walker.delegate(index).unwrap();
        }
        walker.refer(measured).unwrap();
        assert_eq!(screen(&walker), on_screen("c.rs", 1, 3));
    }

    #[test]
    fn delegate_without_a_plan_is_refused() {
        assert_eq!(Walker::default().delegate(0), Err(Refusal::EmptyPlan));
    }

    #[test]
    fn delegate_while_planning_marks_the_section() {
        let mut walker = planned();
        walker.delegate(1).unwrap();
        assert_eq!(
            progress(&walker),
            vec![Progress::Pending, Progress::Delegated, Progress::Pending]
        );
        assert_eq!(walker.position().stage, Stage::Planning);
    }

    #[test]
    fn delegate_counts_sections_across_parts() {
        let mut walker = walking();
        walker.delegate(2).unwrap();
        assert_eq!(
            progress(&walker),
            vec![Progress::Current, Progress::Pending, Progress::Delegated]
        );
    }

    #[test]
    fn delegate_past_the_plan_is_no_such_section() {
        assert_eq!(walking().delegate(3), Err(Refusal::NoSuchSection(3)));
    }

    #[test]
    fn delegate_a_walked_section_is_no_such_section() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.advance().unwrap();
        assert_eq!(walker.delegate(0), Err(Refusal::NoSuchSection(0)));
    }

    #[test]
    fn delegate_a_delegated_section_is_no_such_section() {
        let mut walker = planned();
        walker.delegate(2).unwrap();
        assert_eq!(walker.delegate(2), Err(Refusal::NoSuchSection(2)));
    }

    #[test]
    fn delegate_the_current_section_moves_on_unseen() {
        let mut walker = walking();
        walker.delegate(0).unwrap();
        assert_eq!(
            progress(&walker),
            vec![Progress::Delegated, Progress::Current, Progress::Pending]
        );
        assert_eq!(at(&walker), Some((0, 1)));
    }

    #[test]
    fn delegate_the_current_section_clears_the_piece() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.delegate(0).unwrap();
        assert_eq!(walker.position().piece, None);
        assert_eq!(walker.position().pieces, 0);
    }

    #[test]
    fn delegate_a_later_section_keeps_the_current_one() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.delegate(1).unwrap();
        assert_eq!(at(&walker), Some((0, 0)));
        assert_eq!(walker.position().pieces, 1);
    }

    #[test]
    fn delegate_the_last_current_section_finishes() {
        let walker = finished();
        assert_eq!(walker.position().stage, Stage::Finished);
        assert_eq!(progress(&walker), vec![Progress::Delegated; 3]);
    }

    #[test]
    fn delegate_is_refused_once_finished() {
        assert_eq!(
            finished().delegate(0),
            Err(Refusal::WrongStage(Stage::Finished))
        );
    }

    #[test]
    fn delegate_part_without_a_plan_is_refused() {
        assert_eq!(Walker::default().delegate_part(0), Err(Refusal::EmptyPlan));
    }

    #[test]
    fn delegate_part_while_planning_marks_its_sections_and_begin_passes_it() {
        let mut walker = planned();
        walker.delegate_part(0).unwrap();
        assert_eq!(
            progress(&walker),
            vec![Progress::Delegated, Progress::Delegated, Progress::Pending]
        );
        walker.begin().unwrap();
        assert_eq!(at(&walker), Some((1, 2)));
    }

    #[test]
    fn delegate_the_current_part_moves_on_to_the_next_part() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.delegate_part(0).unwrap();
        assert_eq!(at(&walker), Some((1, 2)));
        assert_eq!(walker.position().piece, None);
        assert_eq!(walker.position().pieces, 0);
        assert_eq!(
            progress(&walker),
            vec![Progress::Delegated, Progress::Delegated, Progress::Current]
        );
    }

    #[test]
    fn delegate_the_current_part_leaves_its_walked_sections_walked() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.advance().unwrap();
        walker.delegate_part(0).unwrap();
        assert_eq!(
            progress(&walker),
            vec![Progress::Walked, Progress::Delegated, Progress::Current]
        );
    }

    #[test]
    fn delegate_a_later_part_keeps_the_current_section_and_piece() {
        let mut walker = walking();
        walker.show(piece("a.rs", 1, 3)).unwrap();
        walker.delegate_part(1).unwrap();
        assert_eq!(at(&walker), Some((0, 0)));
        assert_eq!(walker.position().pieces, 1);
        assert_eq!(
            progress(&walker),
            vec![Progress::Current, Progress::Pending, Progress::Delegated]
        );
    }

    #[test]
    fn delegate_a_part_with_nothing_left_is_no_such_part() {
        let mut walker = walking();
        walker.delegate_part(0).unwrap();
        assert_eq!(walker.delegate_part(0), Err(Refusal::NoSuchPart(0)));
    }

    #[test]
    fn delegate_a_part_past_the_plan_is_no_such_part() {
        assert_eq!(walking().delegate_part(2), Err(Refusal::NoSuchPart(2)));
        assert_eq!(planned().delegate_part(2), Err(Refusal::NoSuchPart(2)));
    }

    #[test]
    fn delegate_the_last_part_finishes() {
        let mut walker = walking();
        walker.delegate_part(1).unwrap();
        walker.delegate_part(0).unwrap();
        assert_eq!(walker.position().stage, Stage::Finished);
        assert_eq!(progress(&walker), vec![Progress::Delegated; 3]);
    }

    #[test]
    fn delegate_part_is_refused_once_finished() {
        assert_eq!(
            finished().delegate_part(0),
            Err(Refusal::WrongStage(Stage::Finished))
        );
    }
}
