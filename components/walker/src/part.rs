use crate::bindings::exports::quack::walk::walker::{self as contract, Refusal};
use crate::section::Section;

/// A part's title and what it is about, both trimmed and neither blank.
#[derive(Debug)]
pub(crate) struct Heading {
    title: String,
    about: String,
}

impl Heading {
    /// The heading of the part at `index` in the outline, refused when either text is blank.
    pub(crate) fn new(index: u32, title: &str, about: &str) -> Result<Self, Refusal> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Refusal::Untitled(index));
        }
        let about = about.trim();
        if about.is_empty() {
            return Err(Refusal::Unexplained(title.into()));
        }
        Ok(Self {
            title: title.into(),
            about: about.into(),
        })
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    /// Whether the two titles are the same, compared without case.
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.title.to_lowercase() == other.title.to_lowercase()
    }

    pub(crate) fn report(&self, sections: Vec<contract::Section>) -> contract::Part {
        contract::Part {
            title: self.title.clone(),
            about: self.about.clone(),
            sections,
        }
    }
}

/// A part of the plan: its heading and its sections in walking order, at least one.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) heading: Heading,
    pub(crate) sections: Vec<Section>,
}

impl Part {
    pub(crate) fn report(&self) -> contract::Part {
        self.heading
            .report(self.sections.iter().map(Section::report).collect())
    }
}
