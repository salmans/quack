use kit::history;
use kit::tools::Tool;
use kit::types::Span;

use crate::bindings::quack::batch::findings::{self, Check, Draft, Finding, Number};
use crate::bindings::quack::change::pulls::{self, Pull};
use crate::bindings::quack::feedback::reads::{self, Account, Observation};
use crate::bindings::quack::skill::score::Score;
use crate::bindings::quack::walk::walker::{self, Outline, Piece, Plan, Position, Whereabouts};
use crate::bookmarks::Bookmarks;
use crate::change::Comparison;
use crate::look::Verdict;
use crate::stops::Stops;

/// The walker as the review reaches it.
pub(crate) trait Walk {
    async fn propose(&self, outline: Outline) -> Result<Plan, walker::Refusal>;
    fn begin(&self) -> Result<(), walker::Refusal>;
    fn show(&self, piece: Piece) -> Result<(), walker::Refusal>;
    fn skip(&self, span: Span, hint: Option<String>) -> Result<(), walker::Refusal>;
    async fn refer(
        &self,
        reference: walker::Reference,
        whereabouts: Whereabouts,
    ) -> Result<(), walker::Refusal>;
    fn back(&self) -> Result<(), walker::Refusal>;
    fn surface(&self) -> Result<(), walker::Refusal>;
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
    fn rate(&self, number: Number, score: Score) -> Result<(), findings::Refusal>;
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

/// The tools plugged into the review, for the agent to use beside its own.
pub(crate) trait Toolbox {
    fn tools(&self) -> Vec<Tool>;
    async fn call(&self, name: &str, args: &str) -> Result<String, String>;
}

/// The structure of the code as the review reaches it.
pub(crate) trait Syntax {
    /// Where these files define the name.
    async fn among(&self, name: &str, paths: Vec<String>) -> Vec<Span>;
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

/// What the code under review is compared with, which the review keeps itself.
pub(crate) trait Compared {
    fn comparison<T>(&self, with: impl FnOnce(&mut Comparison) -> T) -> T;
}

/// The places the plan stops at, which the review keeps itself.
pub(crate) trait Picked {
    fn stops<T>(&self, with: impl FnOnce(&mut Stops) -> T) -> T;
}

/// The owner's bookmarks, which the review keeps itself.
pub(crate) trait Flagged {
    fn bookmarks<T>(&self, with: impl FnOnce(&mut Bookmarks) -> T) -> T;
}

/// The verdicts of a second look, which the review keeps itself.
pub(crate) trait Looked {
    fn verdicts<T>(&self, with: impl FnOnce(&mut Vec<Verdict>) -> T) -> T;
}

/// The inner components, the history, the comparison, the plan's stops, the bookmarks and
/// the second look.
pub(crate) trait Inner:
    Walk + Batch + Reads + Toolbox + Syntax + History + Pulls + Compared + Picked + Flagged + Looked
{
}

impl<
    T: Walk
        + Batch
        + Reads
        + Toolbox
        + Syntax
        + History
        + Pulls
        + Compared
        + Picked
        + Flagged
        + Looked,
> Inner for T
{
}
