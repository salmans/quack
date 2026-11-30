use std::num::NonZeroU32;

use crate::bindings::exports::quack::walk::walker::{self as contract, Obstacle, Refusal};
use crate::bindings::quack::workspace::files::Failure;
use crate::lines::Site;
use crate::proposal::Files;
use crate::section;

/// A reference asked for in a stage that allows one, its file not yet measured.
#[derive(Debug)]
pub(crate) struct Request(contract::Reference);

impl Request {
    pub(crate) fn new(reference: contract::Reference) -> Self {
        Self(reference)
    }
}

/// Lines of a file of the workspace, within the file and no longer than a piece, with a title.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reference {
    path: String,
    site: Site,
    title: String,
}

impl Reference {
    pub(crate) fn report(&self) -> contract::Reference {
        contract::Reference {
            span: self.site.span(&self.path),
            title: self.title.clone(),
        }
    }
}

/// Measures the requested file and places the lines in it.
pub(crate) async fn measure(files: &impl Files, request: Request) -> Result<Reference, Refusal> {
    let contract::Reference { span, title } = request.0;
    let path = section::trim(&span.path).to_owned();
    let unreadable = |failure| {
        Refusal::UnreadableReference(Obstacle {
            path: path.clone(),
            failure,
        })
    };
    let lines = files.line_count(path.clone()).await.map_err(unreadable)?;
    let lines = NonZeroU32::new(lines).ok_or_else(|| unreadable(Failure::OutOfRange(0)))?;
    let site = Site::within(span.first, span.last, lines)?.sized()?;
    Ok(Reference { path, site, title })
}
