use std::{fmt, io, path::PathBuf};

use tokio::process::Command;

use crate::launch::SessionId;

#[derive(Debug)]
pub enum Error {
    /// A tool name MCP and the model API would not accept.
    ToolName(String),
    /// A tool whose schema is not a JSON object.
    Schema {
        tool: String,
        reason: String,
    },
    /// Two tools with one name.
    DuplicateTool(String),
    /// A built-in tool this crate does not permit.
    Builtin(String),
    /// The tool server could not listen on loopback.
    Listen(io::Error),
    /// The repository to review is not a directory.
    Repo(PathBuf),
    /// The agent program is not on PATH.
    NotFound(String),
    Spawn(io::Error),
    /// The agent process ended; `stderr` is the end of what it wrote there.
    Exited {
        code: Option<i32>,
        stderr: String,
    },
    /// A search of the web ended without an answer.
    Unsearched,
    /// The web was searched for other words than those asked for.
    Reworded,
    /// A resume named a session the agent does not have.
    UnknownSession(SessionId),
}

impl Error {
    pub(crate) fn spawning(command: &Command, error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => {
                Self::NotFound(command.as_std().get_program().to_string_lossy().into())
            }
            _ => Self::Spawn(error),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::ToolName(name) => write!(
                f,
                "tool name {name:?} must be 1 to 64 ASCII letters, digits, '_' or '-'"
            ),
            Error::Schema { tool, reason } => {
                write!(f, "schema of tool {tool:?} is not a JSON object: {reason}")
            }
            Error::DuplicateTool(name) => write!(f, "tool {name:?} is declared twice"),
            Error::Builtin(name) => write!(f, "built-in tool {name:?} is not permitted"),
            Error::Listen(e) => write!(f, "tool server cannot listen on 127.0.0.1: {e}"),
            Error::Repo(path) => write!(f, "{} is not a directory", path.display()),
            Error::NotFound(program) => write!(f, "{program} is not on PATH"),
            Error::Spawn(e) => write!(f, "cannot start the agent: {e}"),
            Error::Exited { code, stderr } => {
                match code {
                    Some(code) => write!(f, "agent exited with status {code}")?,
                    None => write!(f, "agent exited")?,
                }
                if stderr.is_empty() {
                    Ok(())
                } else {
                    write!(f, ": {stderr}")
                }
            }
            Error::Unsearched => write!(f, "the search ended without an answer"),
            Error::Reworded => write!(
                f,
                "the search was made in other words than those agreed to, so its answer was dropped"
            ),
            Error::UnknownSession(id) => write!(f, "no session {id} to resume"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Listen(e) | Error::Spawn(e) => Some(e),
            _ => None,
        }
    }
}
