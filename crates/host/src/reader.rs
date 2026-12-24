//! Calls of the tools that only read. Each runs in an instance of its own beside the session, so
//! it can wait for the owner while the session goes on, and nothing it does reaches the review.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;

use crate::error::Error;
use crate::files::Workspace;
use crate::permit::{Answer, Asker, Gate, Thing};
use crate::read::Recorder;
use crate::skill::Program;
use crate::web::Finder;

/// The file in the session's directory that says what was read, a line for each call.
const ACCESS: &str = "access.jsonl";

/// Who makes a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Caller {
    Agent,
    Aide,
}

/// Runs the reading tools of a session's skill for one caller.
#[derive(Clone)]
pub struct Reader {
    program: Program,
    workspace: Workspace,
    dir: PathBuf,
    caller: Caller,
    asker: Asker,
}

/// A line of the access file: what was called, what it asked the host for, without the answers,
/// and what the owner was asked.
#[derive(Serialize)]
struct Access<'a> {
    /// Seconds since 1970.
    at: u64,
    caller: Caller,
    tool: &'a str,
    reads: Vec<String>,
    asked: Vec<Asked>,
}

#[derive(Serialize)]
struct Asked {
    #[serde(flatten)]
    thing: Thing,
    allowed: bool,
}

impl Reader {
    pub(crate) fn new(
        program: Program,
        workspace: Workspace,
        dir: PathBuf,
        caller: Caller,
        asker: Asker,
    ) -> Self {
        Self {
            program,
            workspace,
            dir,
            caller,
            asker,
        }
    }

    /// The same, with searches of the web answered by `finder`.
    pub fn finding(mut self, finder: Finder) -> Self {
        self.workspace = self.workspace.finding(finder);
        self
    }

    /// Runs one call. What it read is on disk before its result is handed back.
    pub async fn call(&self, tool: &str, args: &str) -> Result<Result<String, String>, Error> {
        let permit = self.workspace.gate().permit().clone();
        let gate = Gate::new(permit, Some(self.asker.clone()));
        let recorder = Recorder::new(self.workspace.through(gate.clone()));
        let mut skill = self.program.start().await?;
        let (result, reads) = skill.call_reading(tool, args, recorder.into()).await;
        let asked = gate.asked().into_iter().map(|(thing, answer)| Asked {
            thing,
            allowed: answer == Answer::Yes,
        });
        let access = Access {
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs()),
            caller: self.caller,
            tool,
            reads: reads.asked(),
            asked: asked.collect(),
        };
        self.log(&access).await?;
        result
    }

    // One write of a whole line, so that calls made at once do not run into each other.
    async fn log(&self, access: &Access<'_>) -> Result<(), Error> {
        let path = self.dir.join(ACCESS);
        let failed = |error| Error::io(&path, error);
        let mut line = serde_json::to_string(access).map_err(|e| failed(e.into()))?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .await
            .map_err(failed)?;
        file.write_all(line.as_bytes()).await.map_err(failed)?;
        file.flush().await.map_err(failed)
    }
}
