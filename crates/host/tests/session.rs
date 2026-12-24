use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use host::{
    Action, Asker, Caller, Difference, Divergence, During, Effect, Error, Header, Leave,
    Permissions, Request, Runtime, Session, Wanted, Workspace,
};
use tempfile::TempDir;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
type Outcome = Fallible<()>;

// A workspace holding `notes.txt`, a session directory beside it, and the probe skill
// built by `just probe`, which counts calls, reads first lines, and traps on `trap`.
struct Fixture {
    dir: TempDir,
    workspace: Workspace,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Fallible<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("workspace");
        std::fs::create_dir(&root)?;
        std::fs::write(root.join("notes.txt"), "alpha\nbeta\n")?;
        Ok(Self {
            workspace: Workspace::open(&root)?,
            dir,
            runtime: Runtime::new()?,
        })
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("workspace")
    }

    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        std::fs::write(self.root().join(file), text)
    }

    fn parent(&self) -> PathBuf {
        self.dir.path().join("sessions")
    }

    // The directory of the session created, which `create` names by its id.
    fn sessions(&self) -> PathBuf {
        std::fs::read_dir(self.parent())
            .ok()
            .and_then(|mut dirs| dirs.next())
            .and_then(Result::ok)
            .map_or_else(|| self.parent(), |entry| entry.path())
    }

    fn events(&self) -> PathBuf {
        self.sessions().join("events.jsonl")
    }

    fn append(&self, bytes: &str) -> io::Result<()> {
        let mut log = OpenOptions::new().append(true).open(self.events())?;
        log.write_all(bytes.as_bytes())
    }

    // Rewrites the log as a different component would have written it.
    fn tamper(&self, from: &str, to: &str) -> io::Result<()> {
        let text = std::fs::read_to_string(self.events())?;
        assert!(text.contains(from), "{from} is not in the log:\n{text}");
        std::fs::write(self.events(), text.replacen(from, to, 1))
    }

    fn lines(&self) -> io::Result<Vec<String>> {
        let text = std::fs::read_to_string(self.events())?;
        Ok(text.lines().map(str::to_owned).collect())
    }

    async fn create(&self) -> Result<Session, Error> {
        let probe = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/quack/fixtures/probe.wasm");
        assert!(
            probe.exists(),
            "{} is missing; run `just probe`",
            probe.display()
        );
        Session::create(&self.runtime, self.parent(), probe, self.workspace.clone()).await
    }

    async fn open(&self) -> Result<Session, Error> {
        Session::open(&self.runtime, self.sessions(), Divergence::Refuse).await
    }

    async fn open_accepting(&self) -> Result<Session, Error> {
        Session::open(&self.runtime, self.sessions(), Divergence::Accept).await
    }

    // The difference replay finds when the session is opened refusing divergence.
    async fn difference(&self) -> Fallible<(usize, Difference)> {
        match self.open().await {
            Err(Error::Diverged {
                position,
                difference,
                ..
            }) => Ok((position.line(), difference)),
            Err(other) => Err(other.into()),
            Ok(_) => Err("a divergence was expected".into()),
        }
    }
}

// Runs the calls in order; what the skill answers each is not the point.
async fn calls(session: &mut Session, tools: &[(&str, &str)]) -> Result<(), Error> {
    for (tool, args) in tools {
        let _answer = session.call(tool, args).await?;
    }
    Ok(())
}

fn ok(text: &str) -> Result<String, String> {
    Ok(text.to_owned())
}

const FIRST_NOTE: &str =
    r#"{"read":{"path":"notes.txt","first":1,"last":1,"returned":{"Ok":["alpha"]}}}"#;

#[tokio::test]
async fn events_survive_close_and_reopen() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", ""), ("first", "notes.txt")]).await?;
    assert_eq!(
        session.act(Action::Command("go".into())).await?,
        Ok(vec![Effect::Notice("go".into())])
    );
    let before = session.render().await?;
    let id = session.id().to_owned();
    assert_eq!(session.dir(), fixture.sessions());
    drop(session);

    let mut session = fixture.open().await?;
    assert_eq!(session.render().await?, before);
    assert_eq!(session.id(), id);
    assert_eq!(session.dir(), fixture.sessions());
    assert_eq!(session.call("count", "").await?, ok("3"));
    Ok(())
}

#[tokio::test]
async fn reads_and_outcomes_are_recorded() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(
        &mut session,
        &[("count", ""), ("first", "notes.txt"), ("first", "nope.txt")],
    )
    .await?;
    assert_eq!(
        fixture.lines()?,
        [
            r#"{"call":{"tool":"count","args":"","reads":[],"returned":{"Ok":"1"}}}"#.to_owned(),
            format!(
                r#"{{"call":{{"tool":"first","args":"notes.txt","reads":[{FIRST_NOTE}],"returned":{{"Ok":"alpha"}}}}}}"#
            ),
            concat!(
                r#"{"call":{"tool":"first","args":"nope.txt","reads":["#,
                r#"{"read":{"path":"nope.txt","first":1,"last":1,"returned":{"Err":"Missing"}}}"#,
                r#"],"returned":{"Err":"Failure::Missing"}}}"#
            )
            .to_owned(),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_changed_file_does_not_diverge() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt")]).await?;
    drop(session);
    fixture.write("notes.txt", "gamma\n")?;

    let mut session = fixture.open().await?;
    assert_eq!(session.render().await?.status, "1 calls");
    assert_eq!(session.call("first", "notes.txt").await?, ok("gamma"));
    Ok(())
}

// Replay reads no file: with the workspace gone, any read would have answered `Missing`.
#[tokio::test]
async fn replay_reads_nothing_from_the_workspace() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt"), ("count", "")]).await?;
    let before = session.render().await?;
    drop(session);
    std::fs::remove_dir_all(fixture.root())?;

    let mut session = fixture.open().await?;
    assert_eq!(session.render().await?, before);
    assert_eq!(
        session.call("first", "notes.txt").await?,
        Err("Failure::Missing".into())
    );
    Ok(())
}

#[tokio::test]
async fn a_divergent_outcome_names_its_event() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(
        &mut session,
        &[("count", ""), ("first", "notes.txt"), ("count", "")],
    )
    .await?;
    drop(session);
    fixture.tamper(
        r#""returned":{"Ok":"alpha"}"#,
        r#""returned":{"Ok":"gamma"}"#,
    )?;

    assert_eq!(
        fixture.difference().await?,
        (
            2,
            Difference::Outcome {
                recorded: r#"{"returned":{"Ok":"gamma"}}"#.into(),
                replayed: r#"{"returned":{"Ok":"alpha"}}"#.into(),
            }
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_read_asked_differently_diverges() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", ""), ("first", "notes.txt")]).await?;
    drop(session);
    fixture.tamper(r#""path":"notes.txt""#, r#""path":"other.txt""#)?;

    assert_eq!(
        fixture.difference().await?,
        (
            2,
            Difference::Read {
                read: 1,
                recorded: r#"read {"path":"other.txt","first":1,"last":1}"#.into(),
                asked: r#"read {"path":"notes.txt","first":1,"last":1}"#.into(),
            }
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_read_beyond_the_recorded_diverges() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt")]).await?;
    drop(session);
    fixture.tamper(FIRST_NOTE, "")?;

    assert_eq!(
        fixture.difference().await?,
        (
            1,
            Difference::More {
                read: 1,
                asked: r#"read {"path":"notes.txt","first":1,"last":1}"#.into(),
            }
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_recorded_read_left_unasked_diverges() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt"), ("count", "")]).await?;
    drop(session);
    fixture.tamper(
        r#""args":"","reads":[]"#,
        &format!(r#""args":"","reads":[{FIRST_NOTE}]"#),
    )?;

    assert_eq!(
        fixture.difference().await?,
        (
            2,
            Difference::Fewer {
                read: 1,
                recorded: r#"read {"path":"notes.txt","first":1,"last":1}"#.into(),
            }
        )
    );
    Ok(())
}

#[tokio::test]
async fn accepting_divergence_opens_anyway() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt")]).await?;
    drop(session);
    fixture.tamper(
        r#""returned":{"Ok":"alpha"}"#,
        r#""returned":{"Ok":"gamma"}"#,
    )?;

    let mut session = fixture.open_accepting().await?;
    assert_eq!(session.render().await?.status, "1 calls");
    Ok(())
}

// A read the log does not hold is answered from the workspace, not refused.
#[tokio::test]
async fn accepting_divergence_answers_a_read_the_log_lacks() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt")]).await?;
    drop(session);
    fixture.tamper(FIRST_NOTE, "")?;

    assert!(matches!(fixture.open().await, Err(Error::Diverged { .. })));
    let mut session = fixture.open_accepting().await?;
    assert_eq!(session.render().await?.status, "1 calls");
    Ok(())
}

#[tokio::test]
async fn a_trap_is_recovered_and_state_kept() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", "")]).await?;
    assert!(session.act(Action::Command("go".into())).await?.is_ok());
    calls(&mut session, &[("count", "")]).await?;

    let Err(Error::Recovered { during, .. }) = session.call("trap", "").await else {
        panic!("a recovered trap was expected")
    };
    let During::Event(position) = during else {
        panic!("the trap was in an event, not {during}")
    };
    assert_eq!(position.line(), 4);
    assert_eq!(session.call("count", "").await?, ok("3"));
    let view = session.render().await?;
    assert_eq!(view.status, "3 calls");
    Ok(())
}

// The trapping event keeps the read it made; replay skips it, and the next event reads afresh.
#[tokio::test]
async fn a_trap_after_a_read_is_recovered() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("first", "notes.txt")]).await?;

    let Err(Error::Recovered { during, .. }) = session.call("first_then_trap", "notes.txt").await
    else {
        panic!("a recovered trap was expected")
    };
    assert_eq!(during.to_string(), "event 2");
    assert!(
        fixture.lines()?[1].starts_with(&format!(
            r#"{{"call":{{"tool":"first_then_trap","args":"notes.txt","reads":[{FIRST_NOTE}],"trapped":"#
        )),
        "{}",
        fixture.lines()?[1]
    );
    fixture.write("notes.txt", "gamma\n")?;
    assert_eq!(session.call("first", "notes.txt").await?, ok("gamma"));
    assert_eq!(session.render().await?.status, "2 calls");
    drop(session);

    let mut session = fixture.open().await?;
    assert_eq!(session.render().await?.status, "2 calls");
    Ok(())
}

#[tokio::test]
async fn the_trapping_event_is_skipped_on_reopen() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", "")]).await?;
    session.call("trap", "").await.unwrap_err();
    calls(&mut session, &[("count", "")]).await?;
    drop(session);
    assert!(
        fixture.lines()?[1]
            .starts_with(r#"{"call":{"tool":"trap","args":"","reads":[],"trapped":"#)
    );

    let mut session = fixture.open().await?;
    assert_eq!(session.render().await?.status, "2 calls");
    Ok(())
}

// Render is no event: a read from it is refused, so the component traps and is recovered.
#[tokio::test]
async fn a_read_outside_an_event_is_refused() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    session
        .act(Action::Command("read_in_render".into()))
        .await??;

    let Err(Error::Recovered { during, trap }) = session.render().await else {
        panic!("a recovered trap was expected")
    };
    assert_eq!(during, During::Render);
    assert_eq!(
        trap,
        "the component called line-count outside an event, where the host serves no reads"
    );
    assert_eq!(session.call("count", "").await?, ok("1"));
    Ok(())
}

// A last line without its newline is a write cut short by a crash: never acknowledged, so dropped.
#[tokio::test]
async fn a_torn_last_line_is_dropped() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", ""), ("count", "")]).await?;
    drop(session);
    fixture.append(r#"{"call":{"tool":"cou"#)?;

    let mut session = fixture.open().await?;
    assert_eq!(session.render().await?.status, "2 calls");
    assert_eq!(session.call("count", "").await?, ok("3"));
    drop(session);
    assert_eq!(fixture.lines()?.len(), 3);
    assert_eq!(fixture.open().await?.render().await?.status, "3 calls");
    Ok(())
}

// Checking replays as opening does, and leaves even a torn last line where it is.
#[tokio::test]
async fn checking_replays_and_writes_nothing() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", ""), ("count", "")]).await?;
    drop(session);
    fixture.append(r#"{"call":{"tool":"cou"#)?;
    let before = std::fs::read(fixture.events())?;

    let mut replayed =
        Session::check(&fixture.runtime, fixture.sessions(), Divergence::Refuse).await?;
    assert_eq!(replayed.render().await?.status, "2 calls");
    assert_eq!(std::fs::read(fixture.events())?, before);
    Ok(())
}

// A whole line that does not parse was written that way: refused, never repaired.
#[tokio::test]
async fn a_corrupt_whole_line_is_refused() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", "")]).await?;
    drop(session);
    fixture.append("not json\n")?;

    let Err(Error::Corrupt { line, .. }) = fixture.open().await else {
        panic!("a corrupt log was expected")
    };
    assert_eq!(line, 2);
    Ok(())
}

#[tokio::test]
async fn each_session_has_a_directory_named_by_its_id() -> Outcome {
    let fixture = Fixture::new()?;
    let first = fixture.create().await?;
    let second = fixture.create().await?;
    assert_ne!(first.id(), second.id());
    for session in [&first, &second] {
        assert_eq!(session.dir(), fixture.parent().join(session.id()));
    }
    Ok(())
}

#[tokio::test]
async fn a_header_reads_without_replay() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    calls(&mut session, &[("count", "")]).await?;
    let header = Header::read(session.dir()).await?;
    assert_eq!(header.id(), session.id());
    assert_eq!(header.workspace(), session.header().workspace());
    assert_eq!(header.created(), session.header().created());
    assert!(header.workspace().ends_with("workspace"));
    Ok(())
}

#[tokio::test]
async fn another_format_is_refused() -> Outcome {
    let fixture = Fixture::new()?;
    drop(fixture.create().await?);
    let header = fixture.sessions().join("session.json");
    let current = std::fs::read_to_string(&header)?;
    for found in [1, 3] {
        let text = current.replace("\"format\": 2", &format!("\"format\": {found}"));
        std::fs::write(&header, text)?;
        let Err(error @ Error::Format { .. }) = fixture.open().await else {
            panic!("format {found} was opened")
        };
        assert!(
            error.to_string().ends_with(&format!(
                "session.json: the session is in format {found}, and this host reads only \
                 format 2, whose log records what the skill read; start a new session"
            )),
            "{error}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_id_that_is_no_uuid_is_corrupt() -> Outcome {
    let fixture = Fixture::new()?;
    let id = fixture.create().await?.id().to_owned();
    let header = fixture.sessions().join("session.json");
    let text = std::fs::read_to_string(&header)?.replace(&id, "914d69b260b3368c");
    std::fs::write(&header, text)?;

    assert!(matches!(fixture.open().await, Err(Error::Corrupt { .. })));
    Ok(())
}

#[tokio::test]
async fn the_code_pane_reads_through_the_workspace() -> Outcome {
    let fixture = Fixture::new()?;
    let session = fixture.create().await?;
    assert_eq!(
        session.workspace().lines("notes.txt").await,
        Ok(vec!["alpha".to_owned(), "beta".to_owned()])
    );
    Ok(())
}

/// An asker that hands each request to the test.
fn asking() -> (Asker, Arc<Mutex<Vec<Request>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    let asker: Asker = Arc::new(move |request| {
        heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
    });
    (asker, asked)
}

async fn first(asked: &Mutex<Vec<Request>>) -> Request {
    loop {
        let next = asked.lock().unwrap_or_else(PoisonError::into_inner).pop();
        if let Some(request) = next {
            return request;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_reading_call_runs_beside_the_session_and_leaves_no_trace_in_it() -> Outcome {
    let fixture = Fixture::new()?;
    let mut session = fixture.create().await?;
    session.call("count", "").await??;
    let (asker, _) = asking();
    let reader = session.reader(Caller::Agent, asker);
    // Each call is the first its instance takes.
    for _ in 0..2 {
        assert_eq!(
            reader.call("peek", "notes.txt").await?,
            Ok("alpha, call 1".into())
        );
    }
    assert_eq!(fixture.lines()?.len(), 1);
    assert_eq!(session.call("count", "").await?, Ok("2".into()));
    // What was read is written down, and not what it said.
    let access = std::fs::read_to_string(fixture.sessions().join("access.jsonl"))?;
    assert_eq!(access.lines().count(), 2);
    assert!(
        access.contains("notes.txt") && access.contains("agent"),
        "{access}"
    );
    assert!(!access.contains("alpha"), "{access}");
    drop(session);
    let mut again = Session::open(&fixture.runtime, fixture.sessions(), Divergence::Refuse).await?;
    assert_eq!(again.call("count", "").await?, Ok("3".into()));
    Ok(())
}

#[tokio::test]
async fn a_reading_call_waits_for_the_owner_while_the_session_goes_on() -> Outcome {
    let fixture = Fixture::new()?;
    let outside = fixture.dir.path().join("dep");
    std::fs::create_dir(&outside)?;
    std::fs::write(outside.join("lib.rs"), "beyond\n")?;
    let path = outside.join("lib.rs").canonicalize()?;
    let peeked = path.display().to_string();
    let mut session = fixture.create().await?;
    let (asker, asked) = asking();
    let reader = session.reader(Caller::Aide, asker);
    let peek = || {
        let (reader, path) = (reader.clone(), peeked.clone());
        tokio::spawn(async move { reader.call("peek", &path).await })
    };

    let waiting = peek();
    let request = first(&asked).await;
    assert!(matches!(&request.wanted, Wanted::Path { path: asked, .. } if *asked == path));
    assert_eq!(session.call("count", "").await?, Ok("1".into()));
    assert!(!waiting.is_finished());
    request.refuse();
    assert_eq!(waiting.await??, Err("Failure::Refused".into()));

    let waiting = peek();
    first(&asked).await.allow();
    assert_eq!(waiting.await??, Ok("beyond, call 1".into()));

    // An event cannot wait for the owner, so it is held to what was granted.
    assert_eq!(
        session.call("first", &peeked).await?,
        Err("Failure::Refused".into())
    );
    session.permit().grant(path.parent().unwrap().to_owned());
    assert_eq!(session.call("first", &peeked).await?, Ok("beyond".into()));
    assert_eq!(peek().await??, Ok("beyond, call 1".into()));
    assert!(asked.lock().unwrap().is_empty());

    session.permit().revoke();
    session.permit().set(Permissions {
        outside: Leave::Refused,
        ..Permissions::default()
    });
    assert_eq!(peek().await??, Err("Failure::OutsideWorkspace".into()));
    assert!(asked.lock().unwrap().is_empty());
    let access = std::fs::read_to_string(fixture.sessions().join("access.jsonl"))?;
    assert!(access.contains(r#""allowed":false"#) && access.contains(r#""allowed":true"#));
    Ok(())
}

#[tokio::test]
async fn a_reading_call_that_is_given_up_leaves_a_request_nobody_waits_for() -> Outcome {
    let fixture = Fixture::new()?;
    let session = fixture.create().await?;
    let (asker, asked) = asking();
    let reader = session.reader(Caller::Agent, asker);
    let waiting = tokio::spawn(async move { reader.call("peek", "/").await });
    let request = first(&asked).await;
    assert!(!request.stale());
    waiting.abort();
    let _ended = waiting.await;
    assert!(request.stale());
    Ok(())
}
