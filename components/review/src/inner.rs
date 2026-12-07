use crate::bindings::quack::batch::findings::{self, Check, Draft, Finding, Number};
use crate::bindings::quack::change::pulls::{self, Pull};
use crate::bindings::quack::feedback::reads::{self, Account, Observation};
use crate::bindings::quack::walk::walker::{self, Outline, Piece, Plan, Position};
use crate::bindings::quack::workspace::files::Span;
use crate::bindings::quack::workspace::history;

/// The walker as the review reaches it.
pub(crate) trait Walk {
    async fn propose(&self, outline: Outline) -> Result<Plan, walker::Refusal>;
    fn begin(&self) -> Result<(), walker::Refusal>;
    fn show(&self, piece: Piece) -> Result<(), walker::Refusal>;
    fn skip(&self, span: Span, hint: Option<String>) -> Result<(), walker::Refusal>;
    async fn refer(&self, reference: walker::Reference) -> Result<(), walker::Refusal>;
    fn advance(&self) -> Result<(), walker::Refusal>;
    fn delegate(&self, section: u32) -> Result<(), walker::Refusal>;
    fn delegate_part(&self, part: u32) -> Result<(), walker::Refusal>;
    fn plan(&self) -> Option<Plan>;
    fn position(&self) -> Position;
}

/// The batch as the review reaches it.
pub(crate) trait Batch {
    fn add(&self, draft: Draft) -> Result<Number, findings::Refusal>;
    fn amend(&self, number: Number, draft: Draft) -> Result<(), findings::Refusal>;
    fn settle(&self, number: Number, premise: u32, check: Check) -> Result<(), findings::Refusal>;
    fn decide(&self, number: Number, question: u32, answer: &str) -> Result<(), findings::Refusal>;
    fn adopt(&self, number: Number) -> Result<(), findings::Refusal>;
    fn set_aside(&self, number: Number, reason: &str) -> Result<(), findings::Refusal>;
    fn reopen(&self, number: Number) -> Result<(), findings::Refusal>;
    fn remove(&self, number: Number) -> Result<(), findings::Refusal>;
    fn all(&self) -> Vec<Finding>;
}

/// The agent's reads of the pieces as the review reaches them.
pub(crate) trait Reads {
    fn shown(&self, piece: reads::Piece);
    fn give(
        &self,
        piece: reads::Piece,
        lines: u32,
        draft: reads::Draft,
    ) -> Result<reads::Read, reads::Refusal>;
    fn confirm(&self, number: reads::Number) -> Result<(), reads::Refusal>;
    fn dismiss(&self, number: reads::Number, reason: Option<&str>) -> Result<(), reads::Refusal>;
    fn restore(&self, number: reads::Number) -> Result<(), reads::Refusal>;
    fn awaiting(&self, number: reads::Number) -> Result<Observation, reads::Refusal>;
    fn fulfil(&self, number: reads::Number, finding: Number) -> Result<(), reads::Refusal>;
    fn hear(&self, comments: Vec<reads::Comment>) -> Vec<Observation>;
    fn accounts(&self) -> Vec<Account>;
    fn heard(&self) -> Vec<Observation>;
}

/// The repository's history as the review reaches it.
pub(crate) trait History {
    async fn git(&self, args: Vec<String>) -> Result<String, history::Refusal>;
}

/// The pull requests of the forge as the review reaches them.
pub(crate) trait Pulls {
    async fn open(&self, reference: String) -> Result<Pull, pulls::Refusal>;
    fn opened(&self) -> Option<Pull>;
}

/// The four inner components, and the history.
pub(crate) trait Inner: Walk + Batch + Reads + History + Pulls {}

impl<T: Walk + Batch + Reads + History + Pulls> Inner for T {}
