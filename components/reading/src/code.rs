use kit::history;
use kit::types::{Failure, Span};

use crate::bindings::quack::workspace::search::{self, Hits, Listing, Query};

/// The code and its history as the host gives them.
pub(crate) trait Code {
    /// How many lines the file has.
    async fn lines(&self, path: &str) -> Result<u32, Failure>;
    async fn text(&self, span: Span) -> Result<Vec<String>, Failure>;
    async fn grep(&self, query: Query) -> Result<Hits, search::Refusal>;
    async fn glob(
        &self,
        pattern: String,
        within: Option<String>,
    ) -> Result<Listing, search::Refusal>;
    async fn git(&self, args: Vec<String>) -> Result<String, history::Refusal>;
}
