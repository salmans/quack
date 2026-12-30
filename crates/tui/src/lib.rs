//! The terminal interface: a screen model the caller updates, a pure drawing of it, and key handling
//! that turns the owner's keys into intents for the caller.

mod arrangement;
mod asking;
mod board;
mod call;
mod conversation;
mod cue;
mod diagram;
mod draft;
mod draw;
mod focus;
mod help;
mod input;
mod keymap;
mod layout;
mod markup;
mod message;
mod motion;
mod name;
mod rearrange;
mod screen;
mod search;
mod select;
mod sheet;
mod source;
mod style;
mod tuning;
mod wrap;

#[cfg(test)]
mod tests;

pub use arrangement::{Arrangement, Damage};
pub use asking::{Answer, Question, Subject};
pub use conversation::Transcript;
pub use draw::draw;
pub use help::help;
pub use input::Intent;
pub use keymap::Keys;
pub use motion::Motion;
pub use screen::{Reading, Screen, TICK};
pub use sheet::{Held, Old};
pub use style::{Colour, Depth, Duck, Look, Theme, Tint, mark};
pub use tuning::{Dial, Swatch, Takes, Turn};
