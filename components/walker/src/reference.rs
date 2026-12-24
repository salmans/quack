use std::num::NonZeroU32;

use crate::bindings::exports::quack::walk::walker::{
    self as contract, Obstacle, Refusal, Whereabouts,
};
use crate::bindings::quack::workspace::types::Failure;
use crate::lines::Site;
use crate::proposal::Files;
use crate::section;

/// A reference asked for in a stage that allows one, its file not yet measured.
#[derive(Debug)]
pub(crate) struct Request {
    reference: contract::Reference,
    whereabouts: Whereabouts,
}

impl Request {
    pub(crate) fn new(reference: contract::Reference, whereabouts: Whereabouts) -> Self {
        Self {
            reference,
            whereabouts,
        }
    }
}

/// Lines of a file of the workspace, or of one the change deleted, within the file and no longer than a piece, with a title.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reference {
    path: String,
    site: Site,
    title: String,
}

impl Reference {
    /// Whether both are the same lines of the same file.
    pub(crate) fn same(&self, other: &Self) -> bool {
        (&self.path, &self.site) == (&other.path, &other.site)
    }

    pub(crate) fn report(&self) -> contract::Reference {
        contract::Reference {
            span: self.site.span(&self.path),
            title: self.title.clone(),
        }
    }
}

/// Measures the requested file, unless it is deleted and its length given, and places the lines
/// in it.
pub(crate) async fn measure(files: &impl Files, request: Request) -> Result<Reference, Refusal> {
    let contract::Reference { span, title } = request.reference;
    let path = section::trim(&span.path).to_owned();
    let unreadable = |failure| {
        Refusal::UnreadableReference(Obstacle {
            path: path.clone(),
            failure,
        })
    };
    let lines = match request.whereabouts {
        Whereabouts::Workspace => files.line_count(path.clone()).await.map_err(unreadable)?,
        Whereabouts::Deleted(lines) => lines,
    };
    let lines = NonZeroU32::new(lines).ok_or_else(|| unreadable(Failure::OutOfRange(0)))?;
    let site = Site::within(span.first, span.last, lines)?.sized()?;
    Ok(Reference { path, site, title })
}
