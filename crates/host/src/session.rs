use std::fmt;
use std::path::{Path, PathBuf};

use crate::bindings::exports::quack::skill::session::{Action, Effect, Manifest};
use crate::bindings::quack::skill::view::View;
use crate::error::Error;
use crate::event::{self, Act, Call, Done, Entry, Event, Outcome};
use crate::files::Workspace;
use crate::forge;
use crate::log::{self, Header, Log, Recorded};
use crate::permit::{Asker, Permit};
use crate::read::{Recorder, Script};
use crate::reader::{Caller, Reader};
use crate::skill::{Program, Runtime, Skill};

/// One review over one skill component and one workspace; its state is the fold of its log.
pub struct Session {
    dir: PathBuf,
    header: Header,
    program: Program,
    workspace: Workspace,
    divergence: Divergence,
    log: Log,
    instance: Instance,
}

/// What replay does when the component no longer does what its log recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divergence {
    /// Stop at the first difference with [`Error::Diverged`].
    Refuse,
    /// Go on: the component was changed on purpose. A read it asks differently is answered from
    /// the workspace; a replayed trap still stops.
    Accept,
}

/// How a replayed event differs from its log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    /// The event returned something other than what was recorded.
    Outcome { recorded: String, replayed: String },
    /// The component's `read`th read, counted from 1, asked for something other than recorded.
    Read {
        read: usize,
        recorded: String,
        asked: String,
    },
    /// The component asked for a `read`th read, and fewer were recorded.
    More { read: usize, asked: String },
    /// The event ended without the `read`th read that was recorded.
    Fewer { read: usize, recorded: String },
}

/// Where an event sits in its log, counted from 1; it is also its line in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position(usize);

/// What the component was doing when it trapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum During {
    Event(Position),
    Render,
    Describe,
}

/// A session replayed from its log into a fresh instance without opening the log for writing, so
/// that checking it changes nothing in its directory.
pub struct Replayed {
    skill: Skill,
}

enum Instance {
    Live(Skill),
    Dead(String),
}

impl Session {
    /// Starts a new session in a directory of its own under `parent`, named by the session's id.
    pub async fn create(
        runtime: &Runtime,
        parent: impl AsRef<Path>,
        component: impl AsRef<Path>,
        workspace: Workspace,
    ) -> Result<Self, Error> {
        let program = runtime.compile(component.as_ref())?;
        let skill = program.start().await?;
        let header = Header::new(workspace.root(), program.path())?;
        let dir = parent.as_ref().join(header.id());
        let log = Log::create(&dir, &header).await?;
        Ok(Self {
            dir,
            header,
            program,
            workspace,
            divergence: Divergence::Refuse,
            log,
            instance: Instance::Live(skill),
        })
    }

    /// Opens the session in `dir` and replays its log into a fresh instance. The replay reads
    /// only the log: the workspace is read again from the first new event on.
    pub async fn open(
        runtime: &Runtime,
        dir: impl AsRef<Path>,
        divergence: Divergence,
    ) -> Result<Self, Error> {
        let recorded = Recorded::read(dir.as_ref()).await?;
        let workspace = Workspace::recorded(recorded.header.workspace());
        let program = runtime.compile(&recorded.header.component)?;
        let skill = replay(&program, &workspace, &recorded.entries, divergence).await?;
        let (header, log) = recorded.resume().await?;
        Ok(Self {
            dir: dir.as_ref().to_owned(),
            header,
            program,
            workspace,
            divergence,
            log,
            instance: Instance::Live(skill),
        })
    }

    /// Replays the session in `dir` as [`Session::open`] does, reading its files and writing none.
    pub async fn check(
        runtime: &Runtime,
        dir: impl AsRef<Path>,
        divergence: Divergence,
    ) -> Result<Replayed, Error> {
        let recorded = Recorded::read(dir.as_ref()).await?;
        let workspace = Workspace::recorded(recorded.header.workspace());
        let program = runtime.compile(&recorded.header.component)?;
        let skill = replay(&program, &workspace, &recorded.entries, divergence).await?;
        Ok(Replayed { skill })
    }

    pub fn id(&self) -> &str {
        self.header.id()
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// The directory holding the session's header and log, where files beside them belong.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Ends the session for good: removes every change checked out in its workspace, then its
    /// own directory with its log and everything kept in it.
    pub async fn erase(self) -> Result<(), Error> {
        let Self {
            dir,
            workspace,
            log,
            ..
        } = self;
        drop(log);
        let changes = workspace.root().join(".quack").join("changes");
        forge::clear(workspace.root())
            .await
            .map_err(|error| Error::io(&changes, error))?;
        tokio::fs::remove_dir_all(&dir)
            .await
            .map_err(|error| Error::io(&dir, error))
    }

    /// What the owner lets the agent reach in this session.
    pub fn permit(&self) -> &Permit {
        self.workspace.gate().permit()
    }

    /// Runs the skill's reading tools for `caller` beside the session; a path that needs the
    /// owner's leave is sent to `asker`.
    pub fn reader(&self, caller: Caller, asker: Asker) -> Reader {
        Reader::new(
            self.program.clone(),
            self.workspace.clone(),
            self.dir.clone(),
            caller,
            asker,
        )
    }

    /// The code under review, for showing it.
    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub async fn call(&mut self, tool: &str, args: &str) -> Result<Result<String, String>, Error> {
        let call = Call {
            tool: tool.to_owned(),
            args: args.to_owned(),
        };
        self.apply(call).await
    }

    pub async fn act(&mut self, action: Action) -> Result<Result<Vec<Effect>, String>, Error> {
        self.apply(Act { action }).await
    }

    pub async fn render(&mut self) -> Result<View, Error> {
        match self.instance.live()?.render().await {
            Err(Error::Trapped(trap)) => Err(self.recover(During::Render, trap).await),
            other => other,
        }
    }

    pub async fn describe(&mut self) -> Result<Manifest, Error> {
        match self.instance.live()?.describe().await {
            Err(Error::Trapped(trap)) => Err(self.recover(During::Describe, trap).await),
            other => other,
        }
    }

    // Runs the event on the workspace, then makes it and its reads durable before its outcome
    // is handed back.
    async fn apply<E: Event>(&mut self, event: E) -> Result<E::Output, Error> {
        let position = Position(self.log.entries().len() + 1);
        let recorder = Recorder::new(self.workspace.clone());
        let (outcome, reads) =
            event::run(self.instance.live()?, &event, position, recorder).await?;
        if let Err(error) = self.log.append(event.done(reads, outcome.clone())).await {
            return Err(self.kill(format!("the log could not be written: {error}")));
        }
        match outcome {
            Outcome::Returned(output) => Ok(output),
            Outcome::Trapped(trap) => Err(self.recover(During::Event(position), trap).await),
        }
    }

    // Replaces the poisoned instance with a fresh one that has replayed the log.
    async fn recover(&mut self, during: During, trap: String) -> Error {
        match replay(
            &self.program,
            &self.workspace,
            self.log.entries(),
            self.divergence,
        )
        .await
        {
            Ok(skill) => {
                self.instance = Instance::Live(skill);
                Error::Recovered { during, trap }
            }
            Err(error) => self.kill(format!(
                "the component trapped during {during} ({trap}) and could not be recovered: {error}"
            )),
        }
    }

    fn kill(&mut self, reason: String) -> Error {
        self.instance = Instance::Dead(reason.clone());
        Error::Dead(reason)
    }
}

impl Replayed {
    pub async fn render(&mut self) -> Result<View, Error> {
        self.skill.render().await
    }
}

impl Instance {
    fn live(&mut self) -> Result<&mut Skill, Error> {
        match self {
            Self::Live(skill) => Ok(skill),
            Self::Dead(reason) => Err(Error::Dead(reason.clone())),
        }
    }
}

// A fresh instance with every logged event run on it in order, its reads served from the log.
async fn replay(
    program: &Program,
    workspace: &Workspace,
    entries: &[Entry],
    divergence: Divergence,
) -> Result<Skill, Error> {
    let mut skill = program.start().await?;
    for (index, entry) in entries.iter().enumerate() {
        let position = Position(index + 1);
        match entry {
            Entry::Call(done) => rerun(&mut skill, done, position, divergence, workspace).await?,
            Entry::Act(done) => rerun(&mut skill, done, position, divergence, workspace).await?,
        }
    }
    Ok(skill)
}

// A trapped event is skipped: its instance was discarded, so it never changed the state.
async fn rerun<E: Event>(
    skill: &mut Skill,
    done: &Done<E>,
    position: Position,
    divergence: Divergence,
    workspace: &Workspace,
) -> Result<(), Error> {
    if let Outcome::Trapped(_) = done.outcome {
        return Ok(());
    }
    let script = Script::new(&done.reads, divergence, workspace);
    let (replayed, _) = event::run(skill, &done.event, position, script).await?;
    match (&replayed, divergence) {
        _ if replayed == done.outcome => Ok(()),
        (Outcome::Returned(_), Divergence::Accept) => Ok(()),
        _ => Err(Error::Diverged {
            position,
            event: log::show(&done.event),
            difference: Difference::Outcome {
                recorded: log::show(&done.outcome),
                replayed: log::show(&replayed),
            },
        }),
    }
}

impl Position {
    pub fn line(self) -> usize {
        self.0
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "event {}", self.0)
    }
}

impl fmt::Display for During {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Event(position) => position.fmt(f),
            Self::Render => f.write_str("render"),
            Self::Describe => f.write_str("describe"),
        }
    }
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outcome { recorded, replayed } => {
                write!(f, "it was recorded as {recorded}, replayed as {replayed}")
            }
            Self::Read {
                read,
                recorded,
                asked,
            } => write!(
                f,
                "read {read} was recorded as {recorded}, but the component asked for {asked}"
            ),
            Self::More { read, asked } => write!(
                f,
                "the component asked for read {read}, {asked}, and only {} were recorded",
                read - 1
            ),
            Self::Fewer { read, recorded } => write!(
                f,
                "the component ended without read {read}, {recorded}, which was recorded"
            ),
        }
    }
}
