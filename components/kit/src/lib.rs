//! What a component with tools for an agent is written with: a tool as a type, and the contract's
//! types that such components share. A component takes the types with `with` in its own bindings.

mod bindings;
mod closing;
pub mod explain;
pub mod tool;

pub use bindings::quack::skill::tools;
pub use bindings::quack::workspace::{history, types};
pub use closing::Closing;
