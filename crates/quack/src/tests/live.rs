//! The core against the real `claude` with `--model haiku`, over a copy of the fixture, with no
//! terminal. Run: `cargo test -p quack live -- --ignored --nocapture`

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use agent::{Agent, Event, Model, ToolName, ToolServer};
use host::Body;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

use super::{Bench, Shelf, fixture};
use crate::core::{self, Flow, Input, Opening};
use crate::editor::Editor;
use crate::failure::Failure;
use crate::follow::Found;
use crate::notes::Notes;
use crate::settings::Values;
use crate::talk::Heard;
use crate::terms::Terms;

/// Every skill tool call in order: the tool, its arguments, and what the skill answered.
pub(super) type Calls = Arc<Mutex<Vec<(String, String, Result<String, String>)>>>;

const TURN: Duration = Duration::from_secs(240);

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_agent_proposes_a_plan_shows_code_and_moves_on() {
    let repo = tempfile::tempdir().unwrap();
    for file in ["CLAUDE.md", "lib.rs", "scale.rs"] {
        std::fs::copy(fixture().join(file), repo.path().join(file)).unwrap();
    }
    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;

    turn(&mut bench, &calls, "Please review lib.rs and scale.rs.").await;
    assert!(
        succeeded(&calls, "propose_plan") >= 1,
        "no plan was proposed"
    );
    let shown = panes(&mut bench).await;
    assert!(shown.contains(&"plan".to_owned()), "{shown:?}");
    assert!(shown.contains(&"synopsis".to_owned()), "{shown:?}");

    turn(&mut bench, &calls, "/begin").await;
    let shown = succeeded(&calls, "show");
    assert!(shown >= 1, "nothing was shown");
    assert!(panes(&mut bench).await.contains(&"code".to_owned()));
    let screen = bench.text();
    assert!(
        screen.contains("pub struct Celsius(f64);") || screen.contains("pub enum Scale {"),
        "{screen}"
    );

    let moved = succeeded(&calls, "show") + succeeded(&calls, "next_section");
    turn(&mut bench, &calls, "next").await;
    let after = succeeded(&calls, "show") + succeeded(&calls, "next_section");
    assert!(after > moved, "no piece or section followed \"next\"");

    eprintln!("\n=== screen ===\n{}", bench.text());
    bench.core.close().await;
}

/// The review of this branch against main, in a repository whose branch changes one function
/// of lib.rs, adds kelvin.rs and leaves scale.rs alone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_agent_plans_a_branch_from_git_and_shows_what_changed() {
    let repo = tempfile::tempdir().unwrap();
    for file in ["CLAUDE.md", "lib.rs", "scale.rs"] {
        std::fs::copy(fixture().join(file), repo.path().join(file)).unwrap();
    }
    git(
        repo.path(),
        &["init", "--quiet", "--initial-branch", "main"],
    );
    git(repo.path(), &["add", "."]);
    git(
        repo.path(),
        &[
            "commit",
            "--quiet",
            "--message",
            "A small temperature library",
        ],
    );
    git(
        repo.path(),
        &["switch", "--quiet", "--create", "celsius-everywhere"],
    );
    let lib = std::fs::read_to_string(repo.path().join("lib.rs")).unwrap();
    let warmer = "pub fn warmer(a: f64, b: f64) -> f64 {\n    if a > b { a } else { b }\n}";
    assert!(lib.contains(warmer));
    let celsius = "/// The warmer of two temperatures.\n\
                   pub fn warmer(a: Celsius, b: Celsius) -> Celsius {\n    \
                   if a.0 >= b.0 { a } else { b }\n}";
    std::fs::write(repo.path().join("lib.rs"), lib.replace(warmer, celsius)).unwrap();
    std::fs::write(repo.path().join("kelvin.rs"), KELVIN).unwrap();
    git(repo.path(), &["add", "."]);
    git(
        repo.path(),
        &[
            "commit",
            "--quiet",
            "--message",
            "Compare temperatures as Celsius",
        ],
    );
    // The changed region of lib.rs on the branch: the doc line and the function.
    let changed = 22..=25;

    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;
    turn(&mut bench, &calls, "Review this branch against main.").await;
    assert!(succeeded(&calls, "git") >= 1, "the agent never called git");
    let plan = last_args(&calls, "propose_plan").expect("no plan was proposed");
    let synopsis = plan["synopsis"].as_str().unwrap_or_default();
    assert!(!synopsis.trim().is_empty(), "{plan}");
    let paths: Vec<&str> = plan["parts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|part| part["sections"].as_array().into_iter().flatten())
        .filter_map(|section| section["path"].as_str())
        .collect();
    assert!(paths.contains(&"lib.rs"), "{paths:?}");
    assert!(paths.contains(&"kelvin.rs"), "{paths:?}");
    assert!(!paths.contains(&"scale.rs"), "{paths:?}");
    assert_eq!(plan["compared_with"], "main", "{plan}");

    turn(&mut bench, &calls, "/begin").await;
    let inside = shown(&calls)
        .iter()
        .any(|(path, first, last)| match path.as_str() {
            "lib.rs" => *first <= *changed.end() && *last >= *changed.start(),
            "kelvin.rs" => true,
            _ => false,
        });
    let begun = shown(&calls);

    // Two more turns before the verdict, so the transcript shows the walk going on.
    turn(&mut bench, &calls, "next").await;
    turn(&mut bench, &calls, "next").await;
    eprintln!("\n=== screen ===\n{}", bench.text());
    bench.core.close().await;
    assert!(
        inside,
        "no piece inside a changed region after begin: {begun:?}"
    );
}

/// Line 6 restates its code, lines 10 and 11 are worth keeping but hard to read, and line 16
/// is worth keeping as it is.
const GATE: &str = "\
pub struct Gate {
    waiting: Vec<u32>,
}
impl Gate {
    pub fn enter(&mut self, ticket: u32) {
        // Push the ticket onto the waiting vector.
        self.waiting.push(ticket);
    }

    /// None gone in while it, else the one that before the rest is what was
    /// had of it, taken.
    pub fn next(&mut self) -> Option<u32> {
        (!self.waiting.is_empty()).then(|| self.waiting.remove(0))
    }

    /// Returns `None` when no ticket is waiting, and otherwise the highest ticket number.
    pub fn highest(&self) -> Option<u32> {
        self.waiting.iter().copied().max()
    }
}
";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_agent_judges_each_comment() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("gate.rs"), GATE).unwrap();
    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;
    turn(&mut bench, &calls, "Review gate.rs.").await;
    turn(&mut bench, &calls, "/begin").await;
    turn(&mut bench, &calls, "next").await;
    turn(&mut bench, &calls, "next").await;
    eprintln!("\n=== screen ===\n{}", bench.text());
    bench.core.close().await;
    let said = observed(&calls);
    let judged = |kind: &str, line: u64| {
        said.iter().any(|said| {
            said["kind"] == kind
                && said["first"].as_u64() <= Some(line)
                && said["last"].as_u64() >= Some(line)
        })
    };
    assert!(judged("delete", 6), "{said:?}");
    assert!(judged("rewrite", 10), "{said:?}");
    assert!(!judged("delete", 16) && !judged("rewrite", 16), "{said:?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_owners_call_comes_before_the_agents_read() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("gate.rs"), GATE).unwrap();
    let calls = Calls::default();
    let mut bench = opened(repo.path(), &calls, vec!["blind on".into()]).await;
    turn(&mut bench, &calls, "Review gate.rs.").await;
    turn(&mut bench, &calls, "/begin").await;
    let hidden = bench.text();
    eprintln!("\n=== hidden ===\n{hidden}");
    assert!(hidden.contains("Your call first"), "{hidden}");
    assert!(!hidden.contains("▲"), "{hidden}");
    let reads = |calls: &Calls| {
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
        let given = calls.iter();
        given
            .filter(|(name, _, result)| name == "feedback" && result.is_ok())
            .count()
    };
    assert!(
        reads(&calls) >= 1,
        "the agent gives its read though it is hidden"
    );
    turn(
        &mut bench,
        &calls,
        "The comment on line 6 only restates the push below it.",
    )
    .await;
    let shown = bench.text();
    eprintln!("\n=== shown ===\n{shown}");
    assert!(!shown.contains("Your call first"), "{shown}");
    bench.core.close().await;
}

/// `push` drops what does not fit and says it was kept, which loses a write; the field `q2` is a
/// matter of taste, and the comment in `len` restates its line.
const QUEUE: &str = "\
/// Writes waiting to reach the disk. Every write pushed reaches it.
pub struct Queue {
    q2: Vec<Vec<u8>>,
    room: usize,
}

impl Queue {
    /// Keeps the write until it is flushed. Returns whether it was kept.
    pub fn push(&mut self, write: Vec<u8>) -> bool {
        if self.q2.len() < self.room {
            self.q2.push(write);
        }
        true
    }

    /// How many writes wait.
    pub fn len(&self) -> usize {
        // Return the length.
        self.q2.len()
    }
}
";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_agent_scores_a_lost_write_loud_and_a_matter_of_taste_quiet() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("queue.rs"), QUEUE).unwrap();
    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;
    turn(&mut bench, &calls, "Review queue.rs.").await;
    turn(&mut bench, &calls, "/begin").await;
    turn(&mut bench, &calls, "next").await;
    eprintln!("\n=== screen ===\n{}", bench.text());
    bench.core.close().await;
    let said = observed(&calls);
    for said in &said {
        eprintln!(
            "{} {} {}-{}: {}",
            said["score"], said["kind"], said["first"], said["last"], said["text"]
        );
    }
    let judged = |said: &&serde_json::Value| {
        !["question", "strength", "nit"].contains(&said["kind"].as_str().unwrap_or_default())
    };
    let scored: Vec<_> = said.iter().filter(judged).collect();
    assert!(scored.iter().all(|said| said["score"].is_string()));
    let over = |said: &serde_json::Value, line: u64| {
        said["first"].as_u64() <= Some(line) && said["last"].as_u64() >= Some(line)
    };
    let loud =
        |said: &serde_json::Value| said["score"] == "must-fix" || said["score"] == "important";
    assert!(
        scored
            .iter()
            .any(|s| loud(s) && (9..15).any(|n| over(s, n)))
    );
    let restating = scored.iter().filter(|s| s["kind"] == "delete");
    assert!(restating.clone().all(|s| !loud(s)));
}

/// Every observation the agent gave with its reads.
fn observed(calls: &Calls) -> Vec<serde_json::Value> {
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    let given = calls
        .iter()
        .filter(|(name, _, result)| name == "feedback" && result.is_ok());
    given
        .filter_map(|(_, args, _)| serde_json::from_str::<serde_json::Value>(args).ok())
        .flat_map(|read| read["observations"].as_array().cloned().unwrap_or_default())
        .collect()
}

const FIXED: &str = "\
# The batch

## 1. Delete the comment that restates the push

gate.rs:6. The comment above `self.waiting.push(ticket)` says what the line says. Delete it.

## 2. Make `next` take the lowest ticket, not the first to arrive

gate.rs:12-14. `next` removes index 0, which is the ticket that came first. Return the lowest
ticket number instead.
";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn a_second_look_says_what_became_of_each_finding() {
    let repo = tempfile::tempdir().unwrap();
    let fixed = GATE.replace("        // Push the ticket onto the waiting vector.\n", "");
    std::fs::write(repo.path().join("gate.rs"), fixed).unwrap();
    std::fs::create_dir(repo.path().join(".quack")).unwrap();
    std::fs::write(repo.path().join(".quack/batch.md"), FIXED).unwrap();
    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;
    turn(&mut bench, &calls, "/second-look").await;
    eprintln!("\n=== screen ===\n{}", bench.text());
    bench.core.close().await;
    let report: serde_json::Value = {
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
        let mut given = calls.iter().rev();
        let last = given.find(|(name, _, result)| name == "second_look" && result.is_ok());
        serde_json::from_str(&last.expect("second_look is called").1).unwrap()
    };
    let states: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|finding| finding["state"].as_str())
        .collect();
    assert_eq!(states, ["fixed", "untouched"], "{report}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription and opens a page of the web"]
async fn the_agent_searches_the_web_and_opens_a_page_as_the_owner_agrees_to_each() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("gate.rs"), GATE).unwrap();
    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;
    let line = "Before any review: search the web once for the documentation of Rust's \
                std::collections::VecDeque, then open its page on doc.rust-lang.org, whole and without \
                `about`, and tell me in \
                one line what push_back does. Propose no plan yet.";
    assert!(matches!(bench.line(line).await, Flow::Go));
    let mut agreed = 0;
    while !bench.core.idle() {
        let input = bench.next(TURN).await;
        assert!(matches!(bench.core.handle(input).await, Flow::Go));
        let shown = bench.text();
        if shown.contains("asks to") {
            eprintln!("{shown}");
            let key = KeyEvent::new(KeyCode::Char('1'), KeyModifiers::ALT);
            bench.key(key).await;
            agreed += 1;
        }
    }
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    for (tool, args, result) in calls.iter() {
        let said: String = format!("{result:?}").chars().take(700).collect();
        eprintln!("--- call {tool} {args}\n    -> {said}");
    }
    let had = |tool: &str| {
        let mut calls = calls.iter();
        calls.any(|(name, _, result)| name == tool && result.is_ok())
    };
    assert!(had("search_web") && had("fetch_page"));
    // A long page reaches the agent itself, and not as a file it must ask to read.
    assert_eq!(agreed, 2);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_agent_goes_to_a_definition_and_outlines_a_long_file_by_itself() {
    let repo = tempfile::tempdir().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/src");
    for file in ["permit.rs", "files.rs", "read.rs"] {
        std::fs::copy(source.join(file), repo.path().join(file)).unwrap();
    }
    let calls = Calls::default();
    let mut bench = haiku(repo.path(), &calls).await;
    let line = "Before any plan, answer in two lines: on which lines is the `pass` method \
                of `Gate` defined, and what does permit.rs define at its top level?";
    turn(&mut bench, &calls, line).await;
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    let used = |tool: &str| {
        let mut calls = calls.iter();
        calls.any(|(name, _, result)| name == tool && result.is_ok())
    };
    assert!(used("find_definition") && used("outline_file"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real claude CLI on the subscription"]
async fn the_agent_waits_minutes_for_leave_and_then_reads_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, dep) = (dir.path().join("repo"), dir.path().join("dep"));
    std::fs::create_dir(&repo).unwrap();
    std::fs::create_dir(&dep).unwrap();
    std::fs::write(repo.join("gate.rs"), GATE).unwrap();
    std::fs::write(dep.join("limits.rs"), "pub const MOST: u32 = 7319;\n").unwrap();
    let calls = Calls::default();
    let mut bench = haiku(&repo, &calls).await;
    let line = format!(
        "Before any plan: read {} and tell me only the value of MOST.",
        dep.join("limits.rs").display()
    );
    assert!(matches!(bench.line(&line).await, Flow::Go));
    let mut reply = String::new();
    let mut asked = 0;
    while !bench.core.idle() {
        let input = bench.next(TURN).await;
        eprintln!("--- {input:?}");
        if let Input::Agent(Heard::Event(Event::Text(chunk))) = &input {
            reply.push_str(chunk);
        }
        let asks = matches!(input, Input::Ask(..));
        assert!(matches!(bench.core.handle(input).await, Flow::Go));
        if asks {
            asked += 1;
            eprintln!("{}", bench.text());
            // Longer than a tool call is commonly given to answer.
            tokio::time::sleep(Duration::from_secs(100)).await;
            bench.line("/allow").await;
        }
    }
    bench.core.close().await;
    assert_eq!(asked, 1, "{reply}");
    assert!(reply.contains("7319") || reply.contains("7,319"), "{reply}");
}

const KELVIN: &str = "\
use crate::Celsius;

/// The lowest temperature there is, in degrees Celsius.
pub const ABSOLUTE_ZERO: f64 = -273.15;

/// The temperature in kelvin.
pub fn kelvin(celsius: Celsius) -> f64 {
    f64::from(celsius) - ABSOLUTE_ZERO
}
";

pub(super) fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=Owner",
            "-c",
            "user.email=owner@example.com",
        ])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}: {status}");
}

/// A bench over `repo` with the real agent on haiku, its skill calls recorded in `calls`.
async fn haiku(repo: &Path, calls: &Calls) -> Bench {
    opened(repo, calls, Vec::new()).await
}

/// A bench over `repo` with the real agent on haiku, its skill calls recorded in `calls`, the
/// skill given these commands first.
pub(super) async fn opened(repo: &Path, calls: &Calls, commands: Vec<String>) -> Bench {
    let shelf = Shelf::new();
    let mut session = shelf.create(repo).await;
    let manifest = session.describe().await.unwrap();
    // QUACK_READS=claude runs the same with Claude Code's own reading tools.
    let given = Values::environment(|name| std::env::var(name).ok()).unwrap();
    let reads = given.reads.unwrap_or_default();
    let terms = Terms::read(&manifest, reads, &host::Secrets::default()).unwrap();
    let (inbox, inputs) = mpsc::unbounded_channel();
    let agent = host::Caller::Agent;
    let reader = session.reader(agent, core::asker(agent, inbox.clone()));
    let reader = reader.finding(core::finder());
    let serving = core::serve(inbox.clone(), reader, terms.kit.reading.clone());
    let tools = ToolServer::start(terms.kit.tools.clone(), recording(serving, calls.clone()))
        .await
        .unwrap();
    let id = Failure::id(session.id()).unwrap();
    let haiku = Some(Model::new("haiku"));
    let launch = terms.launch(
        session.header().workspace(),
        agent::Session::New(id),
        haiku,
        &Notes::default(),
    );
    let agent = Agent::start(&launch, &tools).unwrap();
    eprintln!("=== session {id} over {}", repo.display());
    Bench::over(
        session,
        shelf,
        (inbox, inputs),
        agent,
        Editor::Unset,
        (Opening::New(commands), &Notes::default(), Found::Off),
    )
    .await
}

/// The arguments of the last successful call to `tool`.
pub(super) fn last_args(calls: &Calls, tool: &str) -> Option<serde_json::Value> {
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, args, _) = calls
        .iter()
        .rev()
        .find(|(name, _, result)| name == tool && result.is_ok())?;
    serde_json::from_str(args).ok()
}

/// The spans of every successful show.
fn shown(calls: &Calls) -> Vec<(String, u64, u64)> {
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    calls
        .iter()
        .filter(|(name, _, result)| name == "show" && result.is_ok())
        .filter_map(|(_, args, _)| {
            let args: serde_json::Value = serde_json::from_str(args).ok()?;
            Some((
                args["path"].as_str()?.to_owned(),
                args["first"].as_u64()?,
                args["last"].as_u64()?,
            ))
        })
        .collect()
}

/// Says the line as the owner and hands the core everything until the agent is idle again,
/// printing the transcript as it goes.
pub(super) async fn turn(bench: &mut Bench, calls: &Calls, line: &str) {
    eprintln!("\n=== owner: {line}");
    let before = calls.lock().unwrap_or_else(PoisonError::into_inner).len();
    assert!(matches!(bench.line(line).await, Flow::Go));
    let mut reply = String::new();
    while !bench.core.idle() {
        let input = bench.next(TURN).await;
        match &input {
            Input::Agent(Heard::Event(Event::Text(chunk))) => reply.push_str(chunk),
            Input::Agent(Heard::Event(Event::ToolCalled { name, input, .. })) => {
                eprintln!("--- tool called: {name} {input}");
            }
            Input::Agent(Heard::Event(Event::ToolFinished { name, failed, .. })) => {
                eprintln!(
                    "--- tool finished: {name}{}",
                    if *failed { " (failed)" } else { "" }
                );
            }
            Input::Agent(Heard::Event(Event::TextEnded)) => reply.push_str(
                "

",
            ),
            Input::Agent(Heard::Event(Event::ToolDenied { name, reason, .. })) => {
                eprintln!("--- tool denied: {name}: {reason}");
            }
            Input::Agent(Heard::Event(Event::TurnEnded(end))) => {
                eprintln!("--- agent: {reply}");
                eprintln!("--- turn ended: {:?} in {:?}", end.outcome, end.duration);
                reply.clear();
            }
            Input::Agent(other) => eprintln!("--- {other:?}"),
            _ => {}
        }
        assert!(matches!(bench.core.handle(input).await, Flow::Go));
    }
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    for (tool, args, result) in &calls[before..] {
        eprintln!("--- call {tool} {args}\n    -> {result:?}");
    }
}

/// Serves each call as the quack binary does, and records it with its result.
fn recording(serving: impl agent::Handler, calls: Calls) -> impl agent::Handler {
    let serving = Arc::new(serving);
    move |tool: ToolName, args: String| {
        let (serving, calls) = (serving.clone(), calls.clone());
        async move {
            let result = serving.call(tool.clone(), args.clone()).await;
            let mut calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
            calls.push((tool.to_string(), args, result.clone()));
            result
        }
    }
}

fn succeeded(calls: &Calls, tool: &str) -> usize {
    let calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    calls
        .iter()
        .filter(|(name, _, result)| name == tool && result.is_ok())
        .count()
}

async fn panes(bench: &mut Bench) -> Vec<String> {
    let view = bench.core.session_mut().render().await.unwrap();
    let code = view
        .panes
        .iter()
        .filter(|pane| matches!(pane.body, Body::Code(_)))
        .count();
    eprintln!("--- status: {} ({code} code panes)", view.status);
    view.panes.into_iter().map(|pane| pane.id).collect()
}
