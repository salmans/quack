use std::{collections::VecDeque, io, process::Stdio, time::Duration};

use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;

use crate::{
    Error, Event, Launch, Outcome, Script, Session, ToolServer, TurnEnd, event::Parser,
    script::Scripted,
};

pub(crate) const PROGRAM: &str = "claude";
const GRACE: Duration = Duration::from_secs(5);
const STDERR_LINES: usize = 20;

/// A running agent: the `claude` process, or a script standing in for it.
pub struct Agent {
    link: Link,
    phase: Phase,
}

/// Whether the last turn sent has reached its end on the event stream.
enum Phase {
    Idle,
    Turn,
}

/// The two transports. A closed enum keeps one concrete `Agent` type for callers.
enum Link {
    Process(Box<Process>),
    Script(Scripted),
}

/// One owner turn in flight. While it lives, the agent takes no other turn.
pub struct Turn<'a> {
    agent: &'a mut Agent,
}

impl Agent {
    /// Starts `claude` in the repository with the tool server attached.
    pub fn start(launch: &Launch, tools: &ToolServer) -> Result<Agent, Error> {
        if !launch.repo.is_dir() {
            return Err(Error::Repo(launch.repo.clone()));
        }
        let mut command = Command::new(PROGRAM);
        command.args(launch.args(tools)).current_dir(&launch.repo);
        Process::spawn(command, launch.session, tools.clone()).map(Agent::over)
    }

    pub fn scripted(script: Script) -> Agent {
        Agent::over(Link::Script(script.play()))
    }

    fn over(link: Link) -> Agent {
        Agent {
            link,
            phase: Phase::Idle,
        }
    }

    /// Sends the owner's text. A turn left unfinished is interrupted and drained first.
    pub async fn turn(&mut self, text: &str) -> Result<Turn<'_>, Error> {
        if let Phase::Turn = self.phase {
            self.settle().await?;
        }
        self.link.send(text).await?;
        self.phase = Phase::Turn;
        Ok(Turn { agent: self })
    }

    /// Closes stdin and waits for the process to exit, killing it if it does not.
    pub async fn close(self) {
        if let Link::Process(process) = self.link {
            process.close(GRACE).await;
        }
    }

    async fn settle(&mut self) -> Result<(), Error> {
        self.link.interrupt().await?;
        while !matches!(self.link.next().await?, Event::TurnEnded(_)) {}
        self.phase = Phase::Idle;
        Ok(())
    }
}

impl Turn<'_> {
    /// The turn's next event; `None` after its `TurnEnded`. Cancel-safe.
    pub async fn next(&mut self) -> Result<Option<Event>, Error> {
        if let Phase::Idle = self.agent.phase {
            return Ok(None);
        }
        let next = self.agent.link.next().await;
        if matches!(next, Ok(Event::TurnEnded(_)) | Err(_)) {
            self.agent.phase = Phase::Idle;
        }
        next.map(Some)
    }

    /// Asks the agent to stop; the turn then ends with `Outcome::Interrupted`.
    pub async fn interrupt(&mut self) -> Result<(), Error> {
        self.agent.link.interrupt().await
    }
}

impl Link {
    async fn send(&mut self, text: &str) -> Result<(), Error> {
        match self {
            Link::Process(process) => process.send(text).await,
            Link::Script(script) => script.send(text),
        }
    }

    async fn next(&mut self) -> Result<Event, Error> {
        match self {
            Link::Process(process) => process.next().await,
            Link::Script(script) => script.next(),
        }
    }

    async fn interrupt(&mut self) -> Result<(), Error> {
        match self {
            Link::Process(process) => process.interrupt().await,
            Link::Script(script) => {
                script.interrupt();
                Ok(())
            }
        }
    }
}

struct Process {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
    stderr: Option<JoinHandle<String>>,
    parser: Parser,
    pending: VecDeque<Event>,
    session: Session,
    /// Keeps the tool server up while the agent may call it.
    _tools: ToolServer,
}

impl Process {
    fn spawn(mut command: Command, session: Session, tools: ToolServer) -> Result<Link, Error> {
        apart(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|error| Error::spawning(&command, error))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(Error::Spawn(io::Error::other("child has no pipes")));
        };
        let stderr = tokio::spawn(async move {
            let mut tail = VecDeque::new();
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tail.len() == STDERR_LINES {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
            Vec::from(tail).join("\n")
        });
        Ok(Link::Process(Box::new(Process {
            child,
            stdin,
            stdout: BufReader::new(stdout).lines(),
            stderr: Some(stderr),
            parser: Parser::default(),
            pending: VecDeque::new(),
            session,
            _tools: tools,
        })))
    }

    async fn send(&mut self, text: &str) -> Result<(), Error> {
        let line = json!({"type": "user", "message": {"role": "user", "content": text}});
        self.write(line).await
    }

    async fn interrupt(&mut self) -> Result<(), Error> {
        let id = Uuid::new_v4().to_string();
        let line = json!({"type": "control_request", "request_id": id, "request": {"subtype": "interrupt"}});
        self.write(line).await
    }

    async fn write(&mut self, line: serde_json::Value) -> Result<(), Error> {
        let line = format!("{line}\n");
        let written = async {
            self.stdin.write_all(line.as_bytes()).await?;
            self.stdin.flush().await
        };
        match written.await {
            Ok(()) => Ok(()),
            Err(_) => Err(self.refused().await),
        }
    }

    /// Why a process stopped taking input: a result it wrote before exiting may say, as a resume
    /// of an unknown session does at once, before any turn is written.
    async fn refused(&mut self) -> Error {
        while let Ok(Ok(Some(line))) = timeout(GRACE, self.stdout.next_line()).await {
            self.pending.extend(self.parser.parse(&line));
        }
        let written: Vec<Event> = self.pending.drain(..).collect();
        match written
            .into_iter()
            .find_map(|event| self.check(event).err())
        {
            Some(error) => error,
            None => self.exited().await,
        }
    }

    async fn next(&mut self) -> Result<Event, Error> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return self.check(event);
            }
            match self.stdout.next_line().await {
                Ok(Some(line)) => self.pending.extend(self.parser.parse(&line)),
                Ok(None) | Err(_) => return Err(self.exited().await),
            }
        }
    }

    /// A resume of a session the agent lacks fails with this message.
    fn check(&self, event: Event) -> Result<Event, Error> {
        match (&event, self.session) {
            (
                Event::TurnEnded(TurnEnd {
                    outcome: Outcome::Failed(reason),
                    ..
                }),
                Session::Resume(id),
            ) if reason.starts_with("No conversation found with session ID") => {
                Err(Error::UnknownSession(id))
            }
            _ => Ok(event),
        }
    }

    async fn exited(&mut self) -> Error {
        let code = match timeout(GRACE, self.child.wait()).await {
            Ok(Ok(status)) => status.code(),
            _ => None,
        };
        let stderr = match self.stderr.take() {
            Some(task) => timeout(GRACE, task).await.ok().and_then(Result::ok),
            None => None,
        };
        Error::Exited {
            code,
            stderr: stderr.unwrap_or_default(),
        }
    }

    async fn close(self, grace: Duration) {
        let Process {
            mut child, stdin, ..
        } = self;
        drop(stdin);
        if timeout(grace, child.wait()).await.is_err() {
            let _ = child.kill().await;
        }
    }
}

/// Starts the command apart from any Claude Code session quack itself runs in, and on the owner's
/// subscription.
pub(crate) fn apart(command: &mut Command) {
    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(inherited) {
            command.env_remove(&key);
        }
    }
    command.env_remove("ANTHROPIC_API_KEY");
}

/// Variables a parent Claude Code session sets, which would change how the child behaves.
fn inherited(key: &str) -> bool {
    matches!(key, "CLAUDECODE" | "CLAUDE_PID" | "CLAUDE_EFFORT") || key.starts_with("CLAUDE_CODE_")
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::{SessionId, Tool, ToolName};

    const SESSION: &str = "5534565d-8141-425e-b48c-6819417a4dee";

    fn init() -> String {
        json!({"type": "system", "subtype": "init", "session_id": SESSION, "tools": ["Read"]})
            .to_string()
    }

    fn result(subtype: &str, terminal: &str) -> String {
        json!({
            "type": "result",
            "subtype": subtype,
            "is_error": subtype != "success",
            "terminal_reason": terminal,
            "duration_ms": 10,
            "total_cost_usd": 0.0,
            "usage": {},
        })
        .to_string()
    }

    async fn tools() -> ToolServer {
        let tool = Tool::new("echo", "Echo.", "{}").unwrap();
        ToolServer::start(
            vec![tool],
            |_: ToolName, args: String| async move { Ok(args) },
        )
        .await
        .unwrap()
    }

    /// An agent whose process is `sh -c script`, with `lines` as `$1`, `$2`, ...
    async fn shell(session: Session, script: &str, lines: &[String]) -> Agent {
        let mut command = Command::new("sh");
        command.arg("-c").arg(script).arg("sh").args(lines);
        Agent::over(Process::spawn(command, session, tools().await).unwrap())
    }

    fn new() -> Session {
        Session::New(SESSION.parse().unwrap())
    }

    #[tokio::test]
    async fn a_program_not_on_path_is_not_found() {
        let command = Command::new("quack-no-such-agent");
        let spawned = Process::spawn(command, new(), tools().await);
        assert!(
            matches!(spawned, Err(Error::NotFound(program)) if program == "quack-no-such-agent")
        );
    }

    #[tokio::test]
    async fn a_repo_that_is_not_a_directory_is_refused() {
        let launch = Launch {
            repo: "/quack/no/such/repo".into(),
            session: new(),
            model: None,
            prompt: String::new(),
            builtins: vec![],
            denied: vec![],
        };
        assert!(matches!(
            Agent::start(&launch, &tools().await),
            Err(Error::Repo(_))
        ));
    }

    #[tokio::test]
    async fn the_owner_turn_is_one_json_line_on_stdin() {
        let mut agent = shell(new(), r#"read -r line; printf '%s\n' "$line" >&2"#, &[]).await;
        let mut turn = agent.turn("look at \"this\"").await.unwrap();
        let Err(Error::Exited { stderr, .. }) = turn.next().await else {
            panic!("the script should exit");
        };
        let sent: serde_json::Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(
            sent,
            json!({"type": "user", "message": {"role": "user", "content": "look at \"this\""}})
        );
    }

    #[tokio::test]
    async fn an_exit_mid_turn_is_an_error_with_the_status_and_stderr() {
        let script = r#"read line; printf '%s\n' "$1"; echo boom >&2; exit 3"#;
        let mut agent = shell(new(), script, &[init()]).await;
        let mut turn = agent.turn("hi").await.unwrap();
        assert!(matches!(turn.next().await, Ok(Some(Event::Init { .. }))));
        let failed = turn.next().await;
        assert!(
            matches!(&failed, Err(Error::Exited { code: Some(3), stderr }) if stderr == "boom"),
            "{failed:?}"
        );
    }

    #[tokio::test]
    async fn a_line_that_is_not_json_is_an_event_and_the_turn_goes_on() {
        let script = r#"read line; echo 'not json'; printf '%s\n' "$1"; cat >/dev/null"#;
        let mut agent = shell(new(), script, &[result("success", "completed")]).await;
        let mut turn = agent.turn("hi").await.unwrap();
        assert_eq!(
            turn.next().await.unwrap(),
            Some(Event::Unknown("not json".into()))
        );
        assert!(matches!(turn.next().await, Ok(Some(Event::TurnEnded(_)))));
        assert_eq!(turn.next().await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_resume_of_an_unknown_session_is_an_error() {
        let id: SessionId = "00000000-1111-4222-8333-444444444444".parse().unwrap();
        let line = include_str!("../fixtures/unknown-session.jsonl")
            .trim()
            .to_owned();
        let script = r#"printf '%s\n' "$1"; exit 1"#;
        let mut agent = shell(Session::Resume(id), script, &[line]).await;
        let mut turn = agent.turn("hi").await.unwrap();
        assert!(matches!(turn.next().await, Err(Error::UnknownSession(unknown)) if unknown == id));
    }

    #[tokio::test]
    async fn a_resume_that_failed_before_the_first_turn_is_an_unknown_session() {
        let id: SessionId = "00000000-1111-4222-8333-444444444444".parse().unwrap();
        let line = include_str!("../fixtures/unknown-session.jsonl")
            .trim()
            .to_owned();
        let script = r#"exec 0<&-; printf '%s\n' "$1"; exit 1"#;
        let mut agent = shell(Session::Resume(id), script, &[line]).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let refused = agent.turn("hi").await.err();
        assert!(
            matches!(refused, Some(Error::UnknownSession(unknown)) if unknown == id),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn an_unfinished_turn_is_interrupted_and_drained_before_the_next() {
        let script = r#"
            read first; printf '%s\n' "$1"
            read stop; case "$stop" in *'"interrupt"'*) printf '%s\n' "$2";; esac
            read second; printf '%s\n' "$3"
            cat >/dev/null"#;
        let lines = [
            init(),
            result("error_during_execution", "aborted_streaming"),
            result("success", "completed"),
        ];
        let mut agent = shell(new(), script, &lines).await;
        let mut first = agent.turn("one").await.unwrap();
        assert!(matches!(first.next().await, Ok(Some(Event::Init { .. }))));
        let mut second = agent.turn("two").await.unwrap();
        let Ok(Some(Event::TurnEnded(end))) = second.next().await else {
            panic!("the second turn should end");
        };
        assert_eq!(end.outcome, Outcome::Completed);
    }

    #[tokio::test]
    async fn close_ends_a_process_that_reads_until_stdin_closes() {
        let agent = shell(new(), "cat >/dev/null", &[]).await;
        let started = Instant::now();
        agent.close().await;
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn close_kills_a_process_that_outlives_its_grace() {
        let agent = shell(new(), "cat >/dev/null; exec sleep 30", &[]).await;
        let started = Instant::now();
        let Link::Process(process) = agent.link else {
            panic!("a shell agent is a process");
        };
        process.close(Duration::from_millis(200)).await;
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_parent_sessions_variables_are_not_inherited() {
        for key in [
            "CLAUDECODE",
            "CLAUDE_PID",
            "CLAUDE_EFFORT",
            "CLAUDE_CODE_SESSION_ID",
        ] {
            assert!(inherited(key), "{key}");
        }
        for key in ["PATH", "HOME", "CLAUDE_CONFIG_DIR"] {
            assert!(!inherited(key), "{key}");
        }
    }
}
