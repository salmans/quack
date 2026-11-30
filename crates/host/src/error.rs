use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::log::FORMAT;
use crate::session::{Difference, During, Position};

/// What failed in the host while running a skill or its session.
#[derive(Debug)]
pub enum Error {
    /// The engine or the linker could not be set up.
    Setup(String),
    /// The component could not be read, compiled or instantiated.
    Load { component: PathBuf, reason: String },
    /// The component trapped; its instance takes no further calls.
    Trapped(String),
    /// A session file could not be read or written.
    Io { path: PathBuf, reason: String },
    /// The directory already holds a session.
    Exists(PathBuf),
    /// A session file holds something that is not part of a session.
    Corrupt {
        path: PathBuf,
        line: usize,
        reason: String,
    },
    /// The session was written in a format this host does not read.
    Format { path: PathBuf, found: u64 },
    /// Replaying an event read or returned something other than its log recorded: the
    /// component is not the one that wrote the log.
    Diverged {
        position: Position,
        event: String,
        difference: Difference,
    },
    /// The component trapped; a fresh instance replayed the log and the session goes on.
    Recovered { during: During, trap: String },
    /// The session's instance no longer matches its log, and it takes no further calls.
    Dead(String),
}

impl Error {
    pub(crate) fn setup(error: wasmtime::Error) -> Self {
        Self::Setup(format!("{error:#}"))
    }

    pub(crate) fn load(component: &Path, error: wasmtime::Error) -> Self {
        Self::Load {
            component: component.to_owned(),
            reason: format!("{error:#}"),
        }
    }

    // The root cause only: the wasm backtrace above it would fill a log line.
    pub(crate) fn trapped(error: wasmtime::Error) -> Self {
        Self::Trapped(error.root_cause().to_string())
    }

    pub(crate) fn io(path: &Path, error: io::Error) -> Self {
        Self::Io {
            path: path.to_owned(),
            reason: error.to_string(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setup(reason) => write!(f, "could not set up the engine: {reason}"),
            Self::Load { component, reason } => {
                write!(f, "could not load {}: {reason}", component.display())
            }
            Self::Trapped(reason) => write!(f, "the component trapped: {reason}"),
            Self::Io { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::Exists(dir) => write!(f, "{} already holds a session", dir.display()),
            Self::Corrupt { path, line, reason } => {
                write!(f, "{} line {line}: {reason}", path.display())
            }
            Self::Format { path, found } => write!(
                f,
                "{}: the session is in format {found}, and this host reads only format {FORMAT}, \
                 whose log records what the skill read; start a new session",
                path.display()
            ),
            Self::Diverged {
                position,
                event,
                difference,
            } => write!(f, "{position} diverged on replay: in {event}, {difference}"),
            Self::Recovered { during, trap } => {
                write!(
                    f,
                    "the component trapped during {during} and the session was recovered: {trap}"
                )
            }
            Self::Dead(reason) => write!(f, "the session is dead: {reason}"),
        }
    }
}

impl std::error::Error for Error {}
