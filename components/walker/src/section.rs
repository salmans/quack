use std::num::NonZeroU32;

use crate::bindings::exports::quack::walk::walker::{
    self as contract, Progress, Proposal, Refusal,
};
use crate::bindings::quack::workspace::files::Span;
use crate::lines::{Lines, Site};

/// What became of a section; which one is current is the walk's to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Pending,
    Walked,
    Delegated,
}

#[derive(Debug)]
pub(crate) struct Section {
    path: String,
    lines: NonZeroU32,
    decisions: u32,
    fate: Fate,
    shown: Lines,
    skipped: Lines,
    /// Each skip with its hint, in the order it was made.
    skims: Vec<(Site, Option<String>)>,
}

impl Section {
    pub(crate) fn new(proposal: Proposal, lines: NonZeroU32) -> Self {
        Self {
            path: proposal.path,
            lines,
            decisions: proposal.decisions,
            fate: Fate::Pending,
            shown: Lines::default(),
            skipped: Lines::default(),
            skims: Vec::new(),
        }
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.fate == Fate::Pending
    }

    pub(crate) fn site(&self, span: &Span) -> Result<Site, Refusal> {
        if trim(&span.path) != self.path {
            return Err(Refusal::OffSection(self.path.clone()));
        }
        Site::within(span.first, span.last, self.lines)
    }

    pub(crate) fn show(&mut self, site: Site) {
        self.shown.add(site);
    }

    pub(crate) fn skip(&mut self, site: Site, hint: Option<String>) {
        self.skipped.add(site);
        let hint = hint.filter(|hint| !hint.trim().is_empty());
        self.skims.push((site, hint));
    }

    /// Marks the section walked, once something in it has been shown or skipped.
    pub(crate) fn close(&mut self) -> Result<(), Refusal> {
        if self.shown.is_empty() && self.skipped.is_empty() {
            return Err(Refusal::NothingShown);
        }
        self.fate = Fate::Walked;
        Ok(())
    }

    pub(crate) fn report(&self) -> contract::Section {
        contract::Section {
            path: self.path.clone(),
            lines: self.lines.get(),
            decisions: self.decisions,
            progress: match self.fate {
                Fate::Pending => Progress::Pending,
                Fate::Walked => Progress::Walked,
                Fate::Delegated => Progress::Delegated,
            },
            shown: self.shown.count(),
            skipped: self.skipped.count() - self.skipped.overlap(&self.shown),
            skims: self
                .skims
                .iter()
                .map(|(site, hint)| {
                    let span = site.span(&self.path);
                    contract::Skim {
                        first: span.first,
                        last: span.last,
                        hint: hint.clone(),
                    }
                })
                .collect(),
        }
    }
}

/// Hands the section at `index` to the agent, if it is still to be walked.
pub(crate) fn delegate<'a>(
    mut sections: impl Iterator<Item = &'a mut Section>,
    index: u32,
) -> Result<(), Refusal> {
    match sections.nth(index as usize) {
        Some(section) if section.is_pending() => {
            section.fate = Fate::Delegated;
            Ok(())
        }
        _ => Err(Refusal::NoSuchSection(index)),
    }
}

/// Hands every section of the part at `index` still to be walked to the agent; refused when
/// none is.
pub(crate) fn delegate_part<'a>(
    sections: impl IntoIterator<Item = &'a mut Section>,
    index: u32,
) -> Result<(), Refusal> {
    let mut handed = 0;
    for section in sections.into_iter().filter(|s| s.is_pending()) {
        section.fate = Fate::Delegated;
        handed += 1;
    }
    match handed {
        0 => Err(Refusal::NoSuchPart(index)),
        _ => Ok(()),
    }
}

/// A path as the plan compares it: without a leading `./`.
pub(crate) fn trim(path: &str) -> &str {
    path.strip_prefix("./").unwrap_or(path)
}
