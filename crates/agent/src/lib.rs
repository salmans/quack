//! The review agent: `claude -p` driven over stream-json, with a skill's tools served to it over MCP.

mod agent;
mod error;
mod event;
mod launch;
mod script;
mod search;
mod tools;

pub use agent::{Agent, Turn};
pub use error::Error;
pub use event::{Cost, Event, Outcome, TurnEnd, Usage};
pub use launch::{Builtin, Launch, Model, Session, SessionId};
pub use script::Script;
pub use search::{Found, search};
pub use tools::{Handler, Tool, ToolName, ToolServer};
