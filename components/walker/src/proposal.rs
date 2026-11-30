use std::num::NonZeroU32;

use crate::bindings::exports::quack::walk::walker::{
    self as contract, Obstacle, Omission, Proposal, Refusal,
};
use crate::bindings::quack::workspace::files::Failure;
use crate::part::{Heading, Part};
use crate::section::{self, Section};

pub(crate) trait Files {
    async fn line_count(&self, path: String) -> Result<u32, Failure>;
}

/// The plan's big picture, trimmed and not blank.
#[derive(Debug)]
pub(crate) struct Synopsis(String);

impl Synopsis {
    fn new(text: &str) -> Result<Self, Refusal> {
        match text.trim() {
            "" => Err(Refusal::BlankSynopsis),
            text => Ok(Self(text.into())),
        }
    }

    pub(crate) fn report(&self) -> String {
        self.0.clone()
    }
}

/// An outline validation has passed: a synopsis; at least one part; every part titled,
/// explained and with a section; titles distinct; each path once in the whole plan, without a
/// leading `./`; every left-out entry named and explained.
#[derive(Debug)]
pub(crate) struct Outline {
    synopsis: Synopsis,
    parts: Vec<(Heading, Vec<Proposal>)>,
    left_out: Vec<Omission>,
}

impl Outline {
    pub(crate) fn new(outline: contract::Outline) -> Result<Self, Refusal> {
        let synopsis = Synopsis::new(&outline.synopsis)?;
        if outline.parts.is_empty() {
            return Err(Refusal::EmptyPlan);
        }
        let mut parts: Vec<(Heading, Vec<Proposal>)> = Vec::with_capacity(outline.parts.len());
        let mut paths: Vec<String> = Vec::new();
        for (index, part) in (0..).zip(outline.parts) {
            let heading = Heading::new(index, &part.title, &part.about)?;
            if part.sections.is_empty() {
                return Err(Refusal::EmptyPart(heading.title().into()));
            }
            if parts.iter().any(|(earlier, _)| earlier.same(&heading)) {
                return Err(Refusal::RepeatedTitle(heading.title().into()));
            }
            let mut sections = Vec::with_capacity(part.sections.len());
            for proposal in part.sections {
                let path = section::trim(&proposal.path).to_owned();
                if paths.contains(&path) {
                    return Err(Refusal::Repeated(path));
                }
                paths.push(path.clone());
                sections.push(Proposal { path, ..proposal });
            }
            parts.push((heading, sections));
        }
        let left_out = (0..)
            .zip(outline.left_out)
            .map(|(index, omission)| omitted(index, omission))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            synopsis,
            parts,
            left_out,
        })
    }
}

/// The left-out entry at `index`, trimmed, refused when it names nothing or gives no reason.
fn omitted(index: u32, omission: Omission) -> Result<Omission, Refusal> {
    let what = omission.what.trim();
    if what.is_empty() {
        return Err(Refusal::UnnamedOmission(index));
    }
    let why = omission.why.trim();
    if why.is_empty() {
        return Err(Refusal::UnexplainedOmission(what.into()));
    }
    Ok(Omission {
        what: what.into(),
        why: why.into(),
    })
}

/// A validated outline in which every file has been measured and has a line.
#[derive(Debug)]
pub(crate) struct Measured {
    synopsis: Synopsis,
    parts: Vec<Part>,
    left_out: Vec<Omission>,
}

impl Measured {
    pub(crate) fn into_parts(self) -> (Synopsis, Vec<Part>, Vec<Omission>) {
        (self.synopsis, self.parts, self.left_out)
    }
}

pub(crate) async fn measure(files: &impl Files, outline: Outline) -> Result<Measured, Refusal> {
    let mut parts = Vec::with_capacity(outline.parts.len());
    for (heading, proposals) in outline.parts {
        let mut sections = Vec::with_capacity(proposals.len());
        for proposal in proposals {
            let lines = match files.line_count(proposal.path.clone()).await {
                Ok(lines) => NonZeroU32::new(lines).ok_or(Refusal::OutOfRange(0))?,
                Err(failure) => {
                    return Err(Refusal::Unreadable(Obstacle {
                        path: proposal.path,
                        failure,
                    }));
                }
            };
            sections.push(Section::new(proposal, lines));
        }
        parts.push(Part { heading, sections });
    }
    Ok(Measured {
        synopsis: outline.synopsis,
        parts,
        left_out: outline.left_out,
    })
}
