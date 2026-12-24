use std::cell::RefCell;

use crate::bindings::exports::quack::walk::walker::{
    Guest, Outline, Piece, Plan, Position, Reference, Refusal, Whereabouts,
};
use crate::bindings::quack::workspace::files;
use crate::bindings::quack::workspace::types::{Failure, Span};
use crate::proposal::{self, Files};
use crate::reference;
use crate::walker::Walker;

// Reached only through `with_borrow*`, whose closures are sync, so no borrow outlives an await.
thread_local! {
    static STATE: RefCell<Walker> = RefCell::new(Walker::default());
}

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

struct Workspace;

impl Files for Workspace {
    async fn line_count(&self, path: String) -> Result<u32, Failure> {
        files::line_count(path).await
    }
}

impl Guest for Component {
    async fn propose(outline: Outline) -> Result<Plan, Refusal> {
        let outline = STATE.with_borrow(|w| w.check(outline))?;
        let plan = proposal::measure(&Workspace, outline).await?;
        STATE.with_borrow_mut(|w| w.propose(plan))
    }

    fn begin() -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.begin())
    }

    fn show(piece: Piece) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.show(piece))
    }

    fn skip(span: Span, hint: Option<String>) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.skip(span, hint))
    }

    async fn refer(reference: Reference, whereabouts: Whereabouts) -> Result<(), Refusal> {
        let request = STATE.with_borrow(|w| w.request(reference, whereabouts))?;
        let reference = reference::measure(&Workspace, request).await?;
        STATE.with_borrow_mut(|w| w.refer(reference))
    }

    fn back() -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.back())
    }

    fn surface() -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.surface())
    }

    fn advance() -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.advance())
    }

    fn delegate(section: u32) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.delegate(section))
    }

    fn delegate_part(part: u32) -> Result<(), Refusal> {
        STATE.with_borrow_mut(|w| w.delegate_part(part))
    }

    fn planned() -> Option<Plan> {
        STATE.with_borrow(|w| w.plan())
    }

    fn where_we_are() -> Position {
        STATE.with_borrow(|w| w.position())
    }
}
