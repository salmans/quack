use kit::types::Failure;

use crate::bindings::quack::workspace::search::{Hits, Query, Refusal};

/// The code as the host gives it.
pub(crate) trait Code {
    /// The whole text of a file.
    async fn text(&self, path: &str) -> Result<String, Failure>;
    async fn grep(&self, query: Query) -> Result<Hits, Refusal>;
}
