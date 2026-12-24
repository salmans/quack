//! Drives the real `claude` on the owner's subscription with `--model haiku`.
//! Run: `cargo test -p agent --test live -- --ignored --nocapture`

use std::{
    error::Error,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use agent::{
    Agent, Builtin, Event, Launch, Model, Outcome, Session, SessionId, Tool, ToolName, ToolServer,
};

type Calls = Arc<Mutex<Vec<(String, String)>>>;
type Tried<T = ()> = Result<T, Box<dyn Error>>;

const PROMPT: &str = "You are under test. When the owner names a tool, call it exactly once with \
the arguments given, then reply in one short sentence.";

async fn server(calls: Calls) -> Tried<ToolServer> {
    let tools = vec![
        Tool::new(
            "note",
            "Write a note down.",
            r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#,
        )?,
        Tool::new(
            "tally",
            "Add a number to the tally.",
            r#"{"type":"object","properties":{"n":{"type":"integer"}},"required":["n"]}"#,
        )?,
    ];
    Ok(
        ToolServer::start(tools, move |tool: ToolName, args: String| {
            let mut calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
            calls.push((tool.to_string(), args));
            async move {
                match tool.as_str() {
                    "tally" => Err("the tally is closed today".to_owned()),
                    _ => Ok("noted".to_owned()),
                }
            }
        })
        .await?,
    )
}

fn launch(repo: &std::path::Path, session: Session) -> Launch {
    Launch {
        repo: repo.to_owned(),
        session,
        model: Some(Model::new("haiku")),
        prompt: PROMPT.into(),
        builtins: vec![Builtin::Read, Builtin::Grep, Builtin::Glob],
        denied: Vec::new(),
    }
}

async fn run(agent: &mut Agent, text: &str) -> Tried<Vec<Event>> {
    let mut turn = agent.turn(text).await?;
    let mut events = vec![];
    loop {
        let next = tokio::time::timeout(Duration::from_secs(120), turn.next()).await;
        match next?? {
            Some(event) => {
                if !matches!(event, Event::Text(_)) {
                    eprintln!("{event:?}");
                }
                events.push(event);
            }
            None => return Ok(events),
        }
    }
}

fn finished(events: &[Event], tool: &str) -> Vec<bool> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ToolFinished { name, failed, .. } if name == tool => Some(*failed),
            _ => None,
        })
        .collect()
}

fn completed(events: &[Event]) -> bool {
    matches!(events.last(), Some(Event::TurnEnded(end)) if end.outcome == Outcome::Completed)
}

fn reply(events: &[Event]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
#[ignore = "runs the real claude CLI on the subscription"]
async fn two_turns_call_each_tool_and_a_resumed_process_remembers_them() -> Tried {
    let repo = tempfile::tempdir()?;
    std::fs::write(repo.path().join("README.md"), "A small repository.\n")?;
    let calls = Calls::default();
    let tools = server(calls.clone()).await?;
    let id = SessionId::random();

    let mut agent = Agent::start(&launch(repo.path(), Session::New(id)), &tools)?;
    let first = run(&mut agent, "Call the note tool with text \"alpha-7\".").await?;
    assert!(
        matches!(first.first(), Some(Event::Init { session, tools, .. }) if *session == id
            && tools.iter().any(|t| t == "mcp__skill__note"))
    );
    assert_eq!(finished(&first, "mcp__skill__note"), [false]);
    assert!(completed(&first));

    let second = run(&mut agent, "Call the tally tool with n = 3.").await?;
    assert!(finished(&second, "mcp__skill__tally").contains(&true));
    assert!(completed(&second));
    agent.close().await;

    let received = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(received[0], ("note".into(), r#"{"text":"alpha-7"}"#.into()));
    let tally = ("tally".to_owned(), r#"{"n":3}"#.to_owned());
    assert!(received.len() >= 2 && received[1..].iter().all(|call| *call == tally));

    let mut resumed = Agent::start(&launch(repo.path(), Session::Resume(id)), &tools)?;
    let third = run(
        &mut resumed,
        "Without calling any tool: what text did you pass to the note tool earlier? Reply with only that text.",
    )
    .await?;
    assert!(matches!(third.first(), Some(Event::Init { session, .. }) if *session == id));
    assert!(completed(&third));
    assert!(reply(&third).contains("alpha-7"), "{}", reply(&third));
    resumed.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "runs the real claude CLI on the subscription"]
async fn an_interrupt_ends_a_running_turn_and_the_process_takes_another() -> Tried {
    let repo = tempfile::tempdir()?;
    let tools = server(Calls::default()).await?;
    let mut agent = Agent::start(
        &launch(repo.path(), Session::New(SessionId::random())),
        &tools,
    )?;
    let mut turn = agent
        .turn("Without tools, write a 500-word story about a duck.")
        .await?;
    while !matches!(turn.next().await?, Some(Event::Text(_))) {}
    turn.interrupt().await?;
    let mut end = None;
    while let Some(event) = turn.next().await? {
        if let Event::TurnEnded(turn_end) = event {
            end = Some(turn_end.outcome);
        }
    }
    assert_eq!(end, Some(Outcome::Interrupted));
    let next = run(&mut agent, "Reply with just the word PONG.").await?;
    assert!(completed(&next));
    assert!(reply(&next).contains("PONG"));
    agent.close().await;
    Ok(())
}
