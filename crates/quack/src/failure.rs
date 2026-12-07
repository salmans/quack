use std::fmt;
use std::io;
use std::path::PathBuf;

use agent::SessionId;

use crate::closing::Closing;
use crate::component::Missing;
use crate::config::Unread as Unconfigured;
use crate::invocation::Usage;
use crate::notes::{Unmade, Unread};

/// Why quack could not start or go on, said to the owner on stderr.
#[derive(Debug)]
pub(crate) enum Failure {
    Usage(Usage),
    Component(Missing),
    Homeless,
    State(PathBuf, io::Error),
    Directory(PathBuf, io::Error),
    Inside {
        root: PathBuf,
        reviewed: PathBuf,
    },
    Unknown(SessionId),
    None(PathBuf),
    Id(String),
    Diverged(SessionId, host::Error),
    Host(host::Error),
    /// The skill's manifest asks for something the agent cannot be given.
    Manifest(agent::Error),
    /// The agent could not start for the session with this id.
    Agent(SessionId, agent::Error),
    /// The session was erased but for the agent's transcript of it.
    Forget(SessionId, io::Error),
    Terminal(io::Error),
    /// Neither the configuration directory nor the home directory is known.
    Configless,
    /// The skill's name cannot name its notes file.
    Skill(String),
    /// A notes file of the session with this id could not be read.
    Notes(SessionId, Unread),
    Unmade(Unmade),
    /// An environment variable holds a setting quack cannot use; the sentence says why.
    Setting(String),
    /// The config file cannot be read or has a mistake.
    Config(Unconfigured),
}

impl Failure {
    /// The agent's form of a host session id; the two are one id.
    pub(crate) fn id(id: &str) -> Result<SessionId, Self> {
        id.parse().map_err(|_| Self::Id(id.to_owned()))
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(usage) => usage.fmt(f),
            Self::Setting(why) => f.write_str(why),
            Self::Config(unread) => unread.fmt(f),
            Self::Component(missing) => missing.fmt(f),
            Self::Homeless => f.write_str(
                "Neither XDG_STATE_HOME nor HOME is set, so quack has nowhere to keep sessions.",
            ),
            Self::State(path, error) => write!(
                f,
                "The sessions directory {} cannot be used: {}",
                path.display(),
                Closing(error)
            ),
            Self::Directory(path, error) => {
                write!(
                    f,
                    "{} cannot be reviewed: {}",
                    path.display(),
                    Closing(error)
                )
            }
            Self::Inside { root, reviewed } => write!(
                f,
                "The sessions directory {} lies inside {}, the directory to review. Set \
                 XDG_STATE_HOME to a directory outside it.",
                root.display(),
                reviewed.display()
            ),
            Self::Unknown(id) => write!(f, "There is no session {id}. `quack list` shows them."),
            Self::None(dir) => write!(
                f,
                "There is no session over {}. Start one with `quack`.",
                dir.display()
            ),
            Self::Id(id) => write!(f, "The session id {id} is not a UUID."),
            Self::Diverged(id, error) => write!(
                f,
                "Session {id} no longer replays as it was recorded: {} The skill component \
                 changed since; changes to the reviewed files never cause this. To open it with \
                 the changed component anyway, run: quack resume {id} --accept-divergence",
                Closing(error)
            ),
            Self::Host(error) => write!(f, "The session could not go on: {}", Closing(error)),
            Self::Manifest(error) => {
                write!(
                    f,
                    "The skill cannot be served to the agent: {}",
                    Closing(error)
                )
            }
            Self::Agent(id, agent::Error::NotFound(program)) => write!(
                f,
                "The agent cannot start because {program} is not on PATH. Install Claude Code, \
                 then resume with: quack resume {id}"
            ),
            Self::Agent(id, error) => write!(
                f,
                "The agent could not start: {} Resume with: quack resume {id}",
                Closing(error)
            ),
            Self::Forget(id, error) => write!(
                f,
                "Session {id} is erased, but the agent's transcript of it could not be \
                 deleted: {}",
                Closing(error)
            ),
            Self::Terminal(error) => write!(f, "The terminal failed: {}", Closing(error)),
            Self::Configless => f.write_str(
                "Neither XDG_CONFIG_HOME nor HOME is set, so quack has no place for your notes.",
            ),
            Self::Skill(name) => write!(
                f,
                "The skill is named \"{name}\", which is not a plain file name, so it can have \
                 no notes file."
            ),
            // A notes file is read after the session is made, so the session can be resumed.
            Self::Notes(id, unread) => write!(
                f,
                "{unread} Fix or remove it, then resume with: quack resume {id}"
            ),
            Self::Unmade(unmade) => unmade.fmt(f),
        }
    }
}
