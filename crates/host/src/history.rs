mod rule;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::{Instant, timeout_at};

use crate::bindings::quack::workspace::history::Refusal;
use crate::files::Workspace;
use crate::permit::{Secrets, Switch};
use crate::read::{Answered, Import, Read};
use rule::Allowed;

/// The most output one command returns: 64 KiB, about 16,000 tokens, some 1,500 lines of diff.
const LIMIT: usize = 64 * 1024;
/// How long one command may take, its host-side checks included.
const PATIENCE: Duration = Duration::from_secs(30);
/// The most of git's error message kept.
const MESSAGE: usize = 4 * 1024;

/// The environment every git process gets, after the inherited one is cleared.
const ENVIRONMENT: &[(&str, &str)] = &[
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_ATTR_NOSYSTEM", "1"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_PAGER", "cat"),
    ("PAGER", "cat"),
    ("GIT_TRACE2", "0"),
    ("GIT_TRACE2_EVENT", "0"),
    ("GIT_TRACE2_PERF", "0"),
    ("GIT_ADVICE", "0"),
];

/// The inherited variables git still needs: where programs and the owner's config are.
const INHERITED: &[&str] = &["PATH", "HOME", "XDG_CONFIG_HOME"];

/// Configuration over any the repository or the owner has: nothing writes the index, runs
/// another program, or reaches a remote.
const SETTINGS: &[(&str, &str)] = &[
    ("core.fsmonitor", "false"),
    ("core.hooksPath", "/dev/null"),
    ("core.pager", "cat"),
    ("diff.autoRefreshIndex", "false"),
    ("diff.external", ""),
    ("diff.submodule", "short"),
    ("stash.showPatch", "false"),
    ("log.showSignature", "false"),
    ("protocol.allow", "never"),
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("color.ui", "never"),
    ("color.diff", "never"),
    ("color.status", "never"),
    ("color.branch", "never"),
    ("color.grep", "never"),
    ("color.showBranch", "never"),
];

/// The keys of a configured filter or diff driver that name a program; each is set empty.
const PROGRAMS: &[&str] = &["clean", "smudge", "process", "textconv", "command"];

/// `history.git`: one git command that only reads, by its arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Git {
    pub(crate) args: Vec<String>,
}

impl Import for Git {
    const NAME: &'static str = "git";

    type Answer = Result<String, Refusal>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        let standing = workspace.gate().permit().standing();
        if standing.git == Switch::Off {
            return Err(Refusal::NotAllowed(
                "The owner has turned git off in /permissions.".into(),
            ));
        }
        Runner::new(workspace.root().to_owned(), standing.secrets)
            .answer(self.args.clone())
            .await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Git(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Git(answered) => Some(answered),
            _ => None,
        }
    }
}

/// How git runs for one workspace.
struct Runner {
    root: PathBuf,
    /// The inherited variables, by name.
    inherited: Vec<(&'static str, OsString)>,
    patience: Duration,
    /// What git shows the agent nothing of.
    secrets: Secrets,
}

/// What one git process runs: the host's own questions, or the agent's checked command.
enum Invocation<'a> {
    Repository,
    Drivers,
    /// What kind of object a name stands for.
    Kind(&'a str),
    Agent(&'a Allowed),
}

impl Invocation<'_> {
    fn argv(&self) -> Vec<&str> {
        match self {
            Self::Repository => vec!["rev-parse", "--git-dir"],
            Self::Drivers => vec![
                "config",
                "--name-only",
                "-z",
                "--get-regexp",
                r"^(filter|diff)\.",
            ],
            Self::Kind(name) => vec!["cat-file", "-t", name],
            Self::Agent(allowed) => allowed.argv().collect(),
        }
    }
}

/// A finished git process.
struct Exit {
    ending: Ending,
    output: Capture,
    message: String,
}

/// How a git process ended.
enum Ending {
    Exited(ExitStatus),
    /// Stopped at the deadline, its output already past the limit.
    Stopped,
}

impl Exit {
    fn succeeded(&self) -> bool {
        matches!(self.ending, Ending::Exited(status) if status.success())
    }
}

impl Runner {
    fn new(root: PathBuf, secrets: Secrets) -> Self {
        let inherited = INHERITED
            .iter()
            .filter_map(|name| std::env::var_os(name).map(|value| (*name, value)))
            .collect();
        Self {
            root,
            inherited,
            patience: PATIENCE,
            secrets,
        }
    }

    async fn answer(&self, args: Vec<String>) -> Result<String, Refusal> {
        let allowed = Allowed::check(args, &self.secrets)?;
        let deadline = Instant::now() + self.patience;
        let settings = self.settings(deadline).await?;
        for name in allowed.objects() {
            let kind = self
                .run(Invocation::Kind(name), &settings, deadline)
                .await?;
            if kind.output.text().trim() == "blob" {
                return Err(Refusal::NotAllowed(format!(
                    "{name} is a file's contents by its hash, which does not say what file it \
                     is; name it as <commit>:<path>."
                )));
            }
        }
        let exit = self
            .run(Invocation::Agent(&allowed), &settings, deadline)
            .await?;
        let status = match exit.ending {
            Ending::Stopped => return Ok(exit.output.text()),
            Ending::Exited(status) => status,
        };
        match status.code() {
            Some(0) => Ok(exit.output.text()),
            // grep's "no match" is a status, not an error.
            Some(1) if exit.message.is_empty() => Ok(exit.output.text()),
            _ if exit.message.is_empty() => {
                Err(Refusal::Failed(format!("git stopped with {status}")))
            }
            _ => Err(Refusal::Failed(exit.message)),
        }
    }

    /// The fixed settings, and every configured driver's program emptied, once the root is
    /// known to be in a repository.
    async fn settings(&self, deadline: Instant) -> Result<Vec<(String, String)>, Refusal> {
        let mut settings: Vec<(String, String)> = SETTINGS
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        let repository = self
            .run(Invocation::Repository, &settings, deadline)
            .await?;
        if !repository.succeeded() {
            if repository.message.contains("not a git repository") {
                return Err(Refusal::NotARepository);
            }
            return Err(Refusal::Failed(repository.message));
        }
        let drivers = self.run(Invocation::Drivers, &settings, deadline).await?;
        let keys = drivers.output.text();
        let programs = keys
            .split('\0')
            .filter(|key| {
                key.rsplit_once('.')
                    .is_some_and(|(_, last)| PROGRAMS.contains(&last))
            })
            .map(|key| (key.to_owned(), String::new()));
        settings.extend(programs);
        Ok(settings)
    }

    async fn run(
        &self,
        invocation: Invocation<'_>,
        settings: &[(String, String)],
        deadline: Instant,
    ) -> Result<Exit, Refusal> {
        let mut command = Command::new("git");
        command
            .current_dir(&self.root)
            .env_clear()
            .envs(self.inherited.iter().map(|(name, value)| (*name, value)))
            .envs(ENVIRONMENT.iter().copied())
            .env("GIT_CONFIG_COUNT", settings.len().to_string());
        for (index, (key, value)) in settings.iter().enumerate() {
            command
                .env(format!("GIT_CONFIG_KEY_{index}"), key)
                .env(format!("GIT_CONFIG_VALUE_{index}"), value);
        }
        command
            .arg("--no-pager")
            .args(invocation.argv())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Refusal::NoGit,
            _ => Refusal::Failed(error.to_string()),
        })?;
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(Refusal::Failed("git's output could not be read".into()));
        };
        let (output, message) = tokio::join!(
            Capture::read(stdout, LIMIT, deadline),
            Capture::read(stderr, MESSAGE, deadline)
        );
        let too_slow = Refusal::TooSlow(u32::try_from(self.patience.as_secs()).unwrap_or(u32::MAX));
        if !output.whole {
            // Past the limit, what was read is the answer; under it, the command was too slow.
            if !output.cut() {
                return Err(too_slow);
            }
            return Ok(Exit {
                ending: Ending::Stopped,
                output,
                message: String::new(),
            });
        }
        let status = timeout_at(deadline, child.wait())
            .await
            .map_err(|_| too_slow)?
            .map_err(|error| Refusal::Failed(error.to_string()))?;
        Ok(Exit {
            ending: Ending::Exited(status),
            output,
            message: String::from_utf8_lossy(&message.kept).trim().to_owned(),
        })
    }
}

/// A stream kept up to a limit; past it, only counted.
#[derive(Debug, Default)]
struct Capture {
    limit: usize,
    kept: Vec<u8>,
    /// Bytes and line ends past the limit.
    cut_bytes: u64,
    cut_lines: u64,
    last: Option<u8>,
    /// Whether the stream was read to its end before the deadline.
    whole: bool,
}

impl Capture {
    async fn read(mut stream: impl AsyncRead + Unpin, limit: usize, deadline: Instant) -> Self {
        let mut capture = Self {
            limit,
            ..Self::default()
        };
        let mut chunk = vec![0; 16 * 1024];
        loop {
            match timeout_at(deadline, stream.read(&mut chunk)).await {
                Ok(Ok(0)) | Ok(Err(_)) => {
                    capture.whole = true;
                    return capture;
                }
                Ok(Ok(read)) => capture.take(&chunk[..read]),
                Err(_) => return capture,
            }
        }
    }

    fn take(&mut self, bytes: &[u8]) {
        let room = self.limit.saturating_sub(self.kept.len()).min(bytes.len());
        let (kept, cut) = bytes.split_at(room);
        self.kept.extend_from_slice(kept);
        self.count(cut);
        self.last = bytes.last().copied().or(self.last);
    }

    fn count(&mut self, cut: &[u8]) {
        self.cut_bytes += cut.len() as u64;
        self.cut_lines += cut.iter().filter(|byte| **byte == b'\n').count() as u64;
    }

    fn cut(&self) -> bool {
        self.cut_bytes > 0
    }

    /// The kept text; when some was cut, up to the last whole line, and a line saying how much
    /// was left out and how to ask for less.
    fn text(mut self) -> String {
        if !self.cut() {
            return String::from_utf8_lossy(&self.kept).into_owned();
        }
        let whole = self
            .kept
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |at| at + 1);
        let partial = self.kept.split_off(whole);
        self.count(&partial);
        let lines = self.cut_lines + u64::from(self.last != Some(b'\n'));
        let at_least = if self.whole { "" } else { "at least " };
        let (noun, verb) = if lines == 1 {
            ("line", "was")
        } else {
            ("lines", "were")
        };
        let mut text = String::from_utf8_lossy(&self.kept).into_owned();
        text.push_str(&format!(
            "[cut] {at_least}{lines} more {noun} ({at_least}{} bytes) past the {} KiB limit \
             {verb} left out. Narrow the command: name a path, use --stat or --name-only, or \
             give a smaller range or -n.",
            self.cut_bytes,
            self.limit / 1024,
        ));
        text
    }
}
