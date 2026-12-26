use std::path::Path;
use std::time::Duration;

use agent::{Agent, Event, Script};
use host::Divergence;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use tokio::sync::mpsc;

use super::{Bench, Shelf, completed, fixture, rows, text, tool};
use crate::core::{Flow, Opening};
use crate::editor::Editor;
use crate::failure::Failure;
use crate::follow::Found;
use crate::notes::Notes;

pub(super) const PLAN: &str = r#"{
    "synopsis": "A temperature is a Celsius newtype in lib.rs, and scale.rs names the scales it converts between.",
    "parts": [
        {"title": "the newtype", "about": "How a temperature is kept valid.",
         "sections": [{"path": "lib.rs", "decisions": 2}]},
        {"title": "the scales", "about": "The scales a temperature converts between.",
         "sections": [{"path": "scale.rs", "decisions": 2}]}
    ],
    "left_out": [{"what": "CLAUDE.md", "why": "the project's rules, read and not reviewed"}]
}"#;

pub(super) const SHOW: &str =
    r#"{"path": "lib.rs", "first": 1, "last": 8, "title": "the Celsius newtype"}"#;

const FINDING: &str = r#"{
    "name": "the Celsius newtype",
    "path": "lib.rs", "first": 1, "last": 8,
    "rule": "Invariants live in types, not in call order.",
    "design": "Celsius::new refuses values below absolute zero and returns Result<Celsius, BelowZero>.",
    "premises": ["new is the only constructor"],
    "questions": []
}"#;

/// The agent's three turns of the short review: the plan, the first piece, a finding.
pub(super) fn script() -> Script {
    Script::new()
        .turn(
            [
                tool("Read", r#"{"file_path": "lib.rs"}"#),
                tool("mcp__skill__propose_plan", "{}"),
                text("I propose two parts: "),
                text("the newtype, then the scales."),
            ],
            completed(),
        )
        .turn(
            [
                tool("mcp__skill__show", "{}"),
                text("This is the Celsius newtype."),
            ],
            completed(),
        )
        .turn(
            [
                tool("mcp__skill__record_finding", "{}"),
                text("I recorded it as the Celsius newtype."),
            ],
            completed(),
        )
}

/// A bench walked to the first piece with one finding recorded.
pub(super) async fn walked(editor: Editor) -> Bench {
    let mut bench = Bench::new(script(), editor).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.line("Should new refuse impossible values?").await;
    assert!(bench.call("record_finding", FINDING).await.is_ok());
    bench.settle().await;
    bench
}

#[tokio::test]
async fn a_whole_short_review() {
    let script = script();
    let mut bench = Bench::new(script.clone(), Editor::Unset).await;
    let screen = bench.text();
    assert!(
        screen.contains("planning · batch empty · waiting for the agent's plan"),
        "{screen}"
    );
    assert!(screen.contains("Tell the agent below what to review"));

    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.text().contains("thinking · 0s"));
    let planned = bench.call("propose_plan", PLAN).await;
    assert!(
        planned
            .as_deref()
            .is_ok_and(|text| text.starts_with("The plan of 2 parts and 2 files awaits")),
        "{planned:?}"
    );
    bench.settle().await;
    let screen = bench.text();
    assert!(screen.contains("▌ Review lib.rs and scale.rs."), "{screen}");
    assert!(screen.contains("· Read lib.rs"), "{screen}");
    assert!(
        screen.contains("· propose_plan 2 parts, 2 files, 1 left out"),
        "{screen}"
    );
    assert!(screen.contains("I propose two parts: the newtype, then the scales."));
    assert!(screen.contains("a plan of 2 parts and 2 files awaits the owner"));
    assert!(screen.contains("Plan"));
    assert!(screen.contains("1. the newtype"), "{screen}");
    // The first part is open under the selection; the second keeps its file folded.
    assert!(screen.contains("  • lib.rs"), "{screen}");
    assert!(screen.contains("2. the scales"), "{screen}");
    assert!(!screen.contains("• scale.rs"), "{screen}");
    assert!(screen.contains("– Left out"), "{screen}");
    assert!(screen.contains("Synopsis"), "{screen}");
    assert!(!screen.contains("thinking · "));

    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    let screen = bench.text();
    assert!(screen.contains(" ▱▱ 0/2   ◆◆◆ thorough"), "{screen}");
    assert!(screen.contains("pub struct Celsius(f64);"), "{screen}");
    assert!(screen.contains("· show lib.rs:1-8 \"the Celsius newtype\""));
    assert!(screen.contains("This is the Celsius newtype."));

    bench.line("Should new refuse impossible values?").await;
    assert!(bench.call("record_finding", FINDING).await.is_ok());
    bench.settle().await;
    assert!(bench.text().contains("1. the Celsius newtype"));

    bench.focus("Batch").await;
    bench.keys(&[KeyCode::Enter, KeyCode::Enter]).await;
    let screen = bench.text();
    assert!(screen.contains("✓ 1. the Celsius newtype"), "{screen}");

    bench.focus_input().await;
    bench.line("/batch").await;
    let kept = bench.core.session_mut().dir().join("documents/batch.md");
    let document = std::fs::read_to_string(&kept).unwrap();
    assert!(document.contains("## 1. the Celsius newtype"), "{document}");
    assert!(document.contains("- Status: adopted"), "{document}");
    assert!(
        document.contains(
            "## Parts\n\n1. the newtype: lib.rs (current)\n2. the scales: scale.rs (pending)\n"
        ),
        "{document}"
    );
    assert!(
        document.contains("- CLAUDE.md: the project's rules, read and not reviewed.\n"),
        "{document}"
    );
    let screen = bench.text();
    assert!(screen.contains("batch.md is kept at"), "{screen}");

    let view = bench.core.session_mut().render().await.unwrap();
    assert_eq!(
        view.status,
        "part 1/2 · file 1/2 · piece 1 · batch ✓1 · the newtype · lib.rs"
    );
    assert_eq!(
        script.heard(),
        [
            "Review lib.rs and scale.rs.",
            "[tool] The owner accepted the plan. The walk starts in part 1 of 2, \"the \
             newtype\": How a temperature is kept valid. Begin with one line that \
             places this part, then show the first piece of lib.rs, section 1 of 2.",
            "Should new refuse impossible values?",
        ]
    );
}

/// The owner delegates the second part by picking its header in the plan pane, and the agent
/// hears it named with its file.
#[tokio::test]
async fn a_part_delegated_from_the_plan_pane_reaches_the_agent() {
    let script = script().turn([text("I will review scale.rs alone.")], completed());
    let mut bench = Bench::new(script.clone(), Editor::Unset).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;

    bench.focus("Plan").await;
    assert!(bench.text().contains("▸  ? lib.rs"), "{}", bench.text());
    bench
        .keys(&[KeyCode::Down, KeyCode::Enter, KeyCode::Enter])
        .await;
    bench.settle().await;
    assert_eq!(
        script.heard().last().map(String::as_str),
        Some(
            "[tool] The owner delegated part 2, \"the scales\", to you: scale.rs. Review them \
             alone against the project's rules, one file per turn: record what you find in each \
             and report on it in a few sentences."
        )
    );
    let screen = bench.text();
    assert!(screen.contains("– 2. the scales"), "{screen}");
}

#[tokio::test]
async fn a_remark_during_a_turn_waits_below_the_reply_until_it_is_sent() {
    let script = Script::new()
        .turn([text("first answer")], completed())
        .turn([text("second answer")], completed());
    let mut bench = Bench::new(script.clone(), Editor::Unset).await;
    bench.line("one").await;
    bench.line("two").await;
    let screen = bench.text();
    assert!(
        screen.contains("▌ two (waiting for the agent's turn to end)"),
        "{screen}"
    );
    assert!(
        !screen.contains("The agent is still on its turn"),
        "{screen}"
    );
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(script.heard(), ["one"]);

    // The reply shows to its last whole word while it streams.
    while !bench.text().contains("first") {
        let input = bench.next(Duration::from_secs(5)).await;
        assert!(matches!(bench.core.handle(input).await, Flow::Go));
    }
    let screen = bench.text();
    let reply = screen.find("first").unwrap();
    let waiting = screen.find("▌ two (waiting").unwrap();
    assert!(reply < waiting, "{screen}");

    bench.settle().await;
    assert_eq!(script.heard(), ["one", "two"]);
    let screen = bench.text();
    assert!(!screen.contains("(waiting"), "{screen}");
    let order =
        ["▌ one", "first answer", "▌ two", "second answer"].map(|text| screen.find(text).unwrap());
    assert!(order.is_sorted(), "{screen}");
}

#[tokio::test]
async fn an_action_during_a_turn_waits_with_a_notice() {
    let script = Script::new()
        .turn([text("first answer")], completed())
        .turn([text("second answer")], completed());
    let mut bench = Bench::new(script.clone(), Editor::Unset).await;
    bench.line("Review lib.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.line("/begin").await;
    let screen = bench.text();
    assert!(
        bench
            .said()
            .contains("The agent is still on its turn. This goes to it as soon as the turn"),
        "{screen}"
    );
    assert!(!screen.contains("(waiting"), "{screen}");
    bench.settle().await;
    assert_eq!(script.heard().len(), 2);
}

#[tokio::test]
async fn two_blocks_of_text_are_two_paragraphs() {
    let script = Script::new().turn(
        [
            text("The first block."),
            Event::TextEnded,
            text("The second."),
        ],
        completed(),
    );
    let mut bench = Bench::new(script, Editor::Unset).await;
    bench.line("go").await;
    bench.settle().await;
    let rows: Vec<String> = bench
        .rows()
        .iter()
        .map(|row| row.split('│').next().unwrap_or_default().trim().to_owned())
        .collect();
    let first = rows
        .iter()
        .position(|row| row == "The first block.")
        .unwrap_or_else(|| panic!("{}", bench.text()));
    assert_eq!(rows[first + 1], "");
    assert_eq!(rows[first + 2], "The second.");
}

#[tokio::test]
async fn an_interrupt_ends_the_turn_and_says_so() {
    let script = Script::new().turn([text("a long answer")], completed());
    let mut bench = Bench::new(script, Editor::Unset).await;
    bench.line("go on at length").await;
    let interrupt = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(matches!(bench.key(interrupt).await, Flow::Go));
    bench.settle().await;
    assert!(bench.text().contains("The agent's turn was interrupted."));
}

/// The owner adopts a finding whose question is unanswered: the skill refuses, and the owner's
/// next letter lands in the input line, not in the batch.
#[tokio::test]
async fn after_a_refused_verb_typing_goes_to_the_input_line() {
    let script = script()
        .turn([text("It asks a question.")], completed())
        .turn([text("Noted.")], completed());
    let mut bench = Bench::new(script, Editor::Unset).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.line("Should new refuse impossible values?").await;
    let asking = FINDING.replace(r#""questions": []"#, r#""questions": ["a trait?"]"#);
    assert!(bench.call("record_finding", &asking).await.is_ok());
    bench.settle().await;

    bench.focus("Batch").await;
    bench.keys(&[KeyCode::Enter, KeyCode::Enter]).await;
    let screen = bench.said();
    assert!(
        screen.contains("It cannot be adopted while a question is unanswered"),
        "{screen}"
    );
    bench.keys(&[KeyCode::Char('w'), KeyCode::Char('h')]).await;
    let rows = bench.rows();
    assert!(
        rows.iter().any(|row| row.starts_with("› wh")),
        "{}",
        bench.text()
    );
    assert!(rows.last().is_some_and(|row| row.starts_with(" input ")));
}

/// An adopted finding gives focus back to the input line as a refused one does.
#[tokio::test]
async fn after_an_accepted_verb_typing_goes_to_the_input_line() {
    let mut bench = walked(Editor::Unset).await;
    bench.focus("Batch").await;
    bench.keys(&[KeyCode::Enter, KeyCode::Enter]).await;
    assert!(bench.text().contains("✓ 1. the Celsius newtype"));
    bench.keys(&[KeyCode::Char('o'), KeyCode::Char('k')]).await;
    assert!(bench.rows().iter().any(|row| row.starts_with("› ok")));
}

/// Text pasted with newlines stays in the input line as one remark.
#[tokio::test]
async fn a_paste_is_one_remark() {
    let script = Script::new().turn([text("Read.")], completed());
    let mut bench = Bench::new(script.clone(), Editor::Unset).await;
    let pasted = crate::core::Input::Paste("first line\nsecond line".into());
    assert!(matches!(bench.core.handle(pasted).await, Flow::Go));
    bench.keys(&[KeyCode::Enter]).await;
    bench.settle().await;
    assert_eq!(script.heard(), ["first line\nsecond line"]);
}

#[tokio::test]
async fn open_hands_the_editor_the_findings_site() {
    let editor = Editor::read([Some("vi".into()), None]);
    let mut bench = walked(editor).await;
    bench.focus("Batch").await;
    bench.keys(&[KeyCode::Enter, KeyCode::Right]).await;
    let flow = bench
        .key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
        .await;
    let Flow::Edit(edit) = flow else {
        panic!("an edit was expected, not {flow:?}");
    };
    assert_eq!(edit.line(), "vi +1 lib.rs");
}

#[tokio::test]
async fn open_without_an_editor_is_a_notice() {
    let mut bench = walked(Editor::Unset).await;
    bench.focus("Batch").await;
    bench
        .keys(&[KeyCode::Enter, KeyCode::Right, KeyCode::Enter])
        .await;
    assert!(
        bench
            .text()
            .contains("No editor is set. Set VISUAL or EDITOR to open code from quack.")
    );
}

#[tokio::test]
async fn quit_ends_the_session() {
    let mut bench = Bench::new(Script::new(), Editor::Unset).await;
    let prefix = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
    let quit = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(matches!(bench.key(prefix).await, Flow::Go));
    assert!(matches!(
        bench.key(quit).await,
        Flow::End(crate::core::End::Quit)
    ));
}

/// The walked session closed and opened again, after `between` had its directory.
async fn reopened(between: impl FnOnce(&Path)) -> (Vec<String>, Bench) {
    let mut bench = walked(Editor::Unset).await;
    bench.focus_input().await;
    // What moves for a moment is not part of the panes.
    while bench.core.screen().ticking() {
        bench.core.handle(crate::core::Input::Tick).await;
    }
    let before = bench.rows();
    let Bench { core, shelf, .. } = bench;
    let session = core.close().await;
    let id = Failure::id(session.id()).unwrap();
    between(session.dir());
    drop(session);

    let runtime = host::Runtime::new().unwrap();
    let session = shelf
        .store
        .open(&runtime, id, Divergence::Refuse)
        .await
        .unwrap();
    let agent = Agent::scripted(Script::new());
    let channel = mpsc::unbounded_channel();
    let resumed = Bench::over(
        session,
        shelf,
        channel,
        agent,
        Editor::Unset,
        (Opening::Resumed, &Notes::default(), Found::Off),
    )
    .await;
    (before, resumed)
}

#[tokio::test]
async fn a_resumed_session_shows_the_same_panes() {
    let (before, resumed) = reopened(|_| {}).await;
    let after = rows(&resumed.core);
    // The panes sit above the conversation, which takes a quarter of the height.
    let panes = usize::from(super::HEIGHT - 2 - super::HEIGHT / 4);
    assert_eq!(after[..panes], before[..panes]);
    assert!(
        after[0].contains(" ▱▱ 0/2   ◆◆◆ thorough   ?1"),
        "{}",
        after[0]
    );
}

#[tokio::test]
async fn a_resumed_session_shows_the_conversation_it_had() {
    let (_, resumed) = reopened(|_| {}).await;
    let kept = resumed.core.screen().transcript().to_string();
    for said in [
        "Tell the agent below what to review",
        "Review lib.rs and scale.rs.",
        "This is the Celsius newtype.",
        "Should new refuse impossible values?",
        "is resumed, with its panes and its conversation as they were.",
    ] {
        assert!(kept.contains(said), "{said}: {kept}");
    }
    assert!(
        resumed
            .said()
            .contains("and its conversation as they were.")
    );
}

#[tokio::test]
async fn a_session_whose_conversation_was_not_kept_or_cannot_be_read_says_so() {
    let (_, resumed) =
        reopened(|dir| std::fs::remove_file(dir.join("conversation")).unwrap()).await;
    let said = resumed.said();
    assert!(said.contains("Its conversation was not kept"), "{said}");

    let (_, resumed) =
        reopened(|dir| std::fs::write(dir.join("conversation"), "not one").unwrap()).await;
    let said = resumed.said();
    assert!(
        said.contains("Its conversation could not be read"),
        "{said}"
    );
}

#[tokio::test]
async fn resume_and_list_find_the_latest_session_over_a_directory() {
    let shelf = Shelf::new();
    let first = shelf.create(&fixture()).await;
    let first = first.id().to_owned();
    let elsewhere = tempfile::tempdir().unwrap();
    drop(shelf.create(elsewhere.path()).await);
    let headers = shelf.store.over(&fixture()).await.unwrap();
    let ids: Vec<&str> = headers.iter().map(|header| header.id()).collect();
    assert_eq!(ids, [first.as_str()]);
    let latest = shelf.store.latest(&fixture()).await.unwrap();
    assert_eq!(latest.to_string(), first);
    let none = shelf.store.latest(&super::fixture().join("..")).await;
    assert!(matches!(none, Err(Failure::None(_))));
}

#[tokio::test]
async fn a_session_store_inside_the_reviewed_directory_is_refused() {
    let state = tempfile::tempdir().unwrap();
    let store = crate::store::Store::at(state.path().join("sessions"));
    let runtime = host::Runtime::new().unwrap();
    let refused = store
        .create(&runtime, &super::component(), state.path())
        .await;
    assert!(matches!(refused, Err(Failure::Inside { .. })));
}

#[tokio::test]
async fn the_status_line_is_recorded_beside_the_session_as_the_view_changes() {
    let mut bench = walked(Editor::Unset).await;
    let view = bench.core.session_mut().render().await.unwrap();
    let headers = bench.shelf.store.over(&fixture()).await.unwrap();
    assert_eq!(
        bench.shelf.store.status(&headers[0]).await.as_deref(),
        Some(view.status.as_str())
    );
    assert!(view.status.contains("batch ?1"), "{}", view.status);
}

#[tokio::test]
async fn a_session_never_shown_has_no_status_recorded() {
    let shelf = Shelf::new();
    drop(shelf.create(&fixture()).await);
    let headers = shelf.store.over(&fixture()).await.unwrap();
    assert_eq!(shelf.store.status(&headers[0]).await, None);
}

#[tokio::test]
async fn the_model_and_the_follow_choice_are_remembered_until_others_are_given() {
    use crate::follow::Choice;
    use crate::settings::{Key, Values};
    use crate::store::{remember, remembered};
    let shelf = Shelf::new();
    let session = shelf.create(&fixture()).await;
    let flags = |pairs: &[(Key, &str)]| {
        let mut values = Values::default();
        for (key, text) in pairs {
            values.set(*key, text).unwrap();
        }
        values
    };
    assert_eq!(remembered(&session).await, Values::default());
    let first = flags(&[
        (Key::Model, "haiku"),
        (Key::Follow, "none"),
        (Key::Theme, "light"),
    ]);
    remember(&session, &first).await.unwrap();
    let kept = remembered(&session).await;
    assert_eq!(kept.model, Some(agent::Model::new("haiku")));
    assert_eq!(kept.follow, Some(Choice::Off));
    assert_eq!(kept.theme, None);
    remember(&session, &flags(&[(Key::Model, "sonnet")]))
        .await
        .unwrap();
    let kept = remembered(&session).await;
    assert_eq!(kept.model, Some(agent::Model::new("sonnet")));
    assert_eq!(kept.follow, Some(Choice::Off));
}

#[tokio::test]
async fn outside_reasons_end_their_sentences_once() {
    let failed = agent::TurnEnd {
        outcome: agent::Outcome::Failed("the model is overloaded".into()),
        ..completed()
    };
    let denied = Event::ToolDenied {
        id: "toolu_1".into(),
        name: "Bash".into(),
        reason: "Bash is not among the allowed tools.".into(),
    };
    let script = Script::new().turn([denied], failed);
    let mut bench = Bench::new(script, Editor::Unset).await;
    bench.line("go").await;
    bench.settle().await;
    // The conversation's column, its wrapped rows joined.
    let screen = bench
        .rows()
        .iter()
        .map(|row| row.split('│').next().unwrap_or_default().trim())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        screen.contains("The agent's turn failed: the model is overloaded."),
        "{screen}"
    );
    assert!(
        screen.contains("not allowed to use Bash: Bash is not among the allowed tools."),
        "{screen}"
    );
    assert!(!screen.contains("tools.."), "{screen}");
}

#[tokio::test]
async fn the_model_the_agent_names_is_on_the_status_line() {
    let init = Event::Init {
        session: "5534565d-8141-425e-b48c-6819417a4dee".parse().unwrap(),
        tools: Vec::new(),
        model: Some("claude-haiku-5-5".to_owned()),
    };
    let script = Script::new().turn([init, text("Hello.")], completed());
    let mut bench = Bench::new(script, Editor::Unset).await;
    assert!(!bench.rows()[0].contains("claude-haiku-5-5"));
    bench.line("hi").await;
    bench.settle().await;
    assert!(
        bench.rows()[0].contains("claude-haiku-5-5"),
        "{}",
        bench.text()
    );
}

/// The owner answers a finding's second question from its row in the batch pane: RET opens the
/// row's verbs, RET again drafts the command in the input line, and the answer typed after it
/// answers the question.
#[tokio::test]
async fn a_question_is_answered_from_its_row_in_the_batch_pane() {
    let mut bench = Bench::new(script(), Editor::Unset).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.line("Should new refuse impossible values?").await;
    let asking = FINDING.replace(
        r#""questions": []"#,
        r#""questions": ["Clamp or refuse?", "Name the error BelowZero?"]"#,
    );
    let recorded = bench.call("record_finding", &asking).await;
    assert!(
        recorded.as_deref().is_ok_and(|text| text.ends_with(
            "It has 2 unanswered questions, which the owner answers on their rows in the batch \
             box."
        )),
        "{recorded:?}"
    );
    bench.settle().await;

    bench.focus("Batch").await;
    bench.keys(&[KeyCode::Down, KeyCode::Down]).await;
    let screen = bench.text();
    assert!(screen.contains("? 1. the Celsius newtype · 2"), "{screen}");
    assert!(
        screen.contains("▸  ? Name the error BelowZero?"),
        "the batch fills the screen while it has focus: {screen}"
    );
    bench.keys(&[KeyCode::Enter, KeyCode::Enter]).await;
    let rows = bench.rows();
    assert!(
        rows.iter().any(|row| row.contains("› /answer 1 2")),
        "{}",
        bench.text()
    );
    assert!(
        rows.last().is_some_and(|row| row.starts_with(" input ")),
        "{}",
        bench.text()
    );

    bench.line("yes, BelowZero").await;
    let screen = bench.text();
    assert!(screen.contains("▌ /answer 1 2 yes, BelowZero"), "{screen}");
    assert!(screen.contains("✓ Name the error"), "{screen}");
    let view = bench.core.session_mut().render().await.unwrap();
    let Some(host::Body::Items(batch)) = view.panes.last().map(|pane| &pane.body) else {
        panic!("the batch pane has items")
    };
    assert_eq!(batch.items[0].label, "1. the Celsius newtype · 1?");
    assert_eq!(batch.items[2].detail, ["→ yes, BelowZero"]);
}

#[tokio::test]
async fn a_kind_given_at_launch_reaches_the_skill_before_anything_else() {
    let shelf = Shelf::new();
    let session = shelf.create(&fixture()).await;
    let bench = Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(Script::new()),
        Editor::Unset,
        (
            Opening::New(vec!["kind pr".into()]),
            &Notes::default(),
            Found::Off,
        ),
    )
    .await;
    let screen = bench.rows().join(" ");
    let screen = screen.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(screen.contains("planning · a PR review"), "{screen}");
    assert!(
        screen.contains("This is a PR review: the batch is feedback for the change's author."),
        "{screen}"
    );
}

#[tokio::test]
async fn a_new_review_opens_blind_when_the_setting_says_so() {
    let shelf = Shelf::new();
    let mut session = shelf.create(&fixture()).await;
    let manifest = session.describe().await.unwrap();
    let blind = crate::settings::Blind::On.command();
    let Opening::New(commands) = Opening::New(Vec::new())
        .at(crate::settings::Blind::Off.command(), &manifest)
        .at(blind, &manifest)
    else {
        panic!("a new session stays one");
    };
    assert_eq!(commands, ["blind on"]);
    let bench = Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(Script::new()),
        Editor::Unset,
        (Opening::New(commands), &Notes::default(), Found::Off),
    )
    .await;
    assert!(
        bench
            .said()
            .contains("the agent's read stays hidden until you say"),
        "{}",
        bench.said()
    );
}

#[tokio::test]
async fn a_new_review_opens_at_the_depth_set_when_the_skill_has_a_command_for_it() {
    let shelf = Shelf::new();
    let mut session = shelf.create(&fixture()).await;
    let manifest = session.describe().await.unwrap();
    let opening = Opening::New(vec!["kind pr".into()]);
    let Opening::New(unknown) = opening.at(Some("deep"), &manifest) else {
        panic!("a new session stays one");
    };
    assert_eq!(unknown, ["kind pr"]);
    let opening = Opening::New(unknown).at(Some("skim"), &manifest);
    let mut bench = Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(Script::new()),
        Editor::Unset,
        (opening, &Notes::default(), Found::Off),
    )
    .await;
    assert!(
        bench
            .said()
            .contains("This is a skim: the plan has room for 12 stops."),
        "{}",
        bench.text()
    );
    let counted = bench.call("propose_plan", PLAN).await.unwrap_err();
    assert!(
        counted.starts_with("This is a skim, so the plan names the places it stops at"),
        "{counted}"
    );
    let place = r#"{"first": 5, "last": 7, "what": "Celsius::new", "weight": "key",
                    "why": "It is the only constructor, where the rule would be kept."}"#;
    let named = PLAN.replace(r#""decisions": 2"#, &format!(r#""places": [{place}]"#));
    bench.call("propose_plan", &named).await.unwrap();
    assert!(bench.text().contains("Plan · skim"), "{}", bench.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn next_previews_the_next_stop_until_the_agent_shows_a_piece() {
    let plan = r#"{
        "synopsis": "A temperature is a Celsius newtype.",
        "parts": [{"title": "the newtype", "about": "How a temperature is kept valid.",
            "sections": [{"path": "lib.rs", "places": [
                {"first": 1, "last": 8, "what": "Celsius", "why": "It holds the rule.", "weight": "key"},
                {"first": 10, "last": 14, "what": "the check", "why": "It decides.", "weight": "key"}
            ]}]}]
    }"#;
    let mut bench = Bench::new(script(), Editor::Unset).await;
    bench.line("Review lib.rs.").await;
    bench.call("propose_plan", plan).await.unwrap();
    bench.settle().await;
    bench.line("/begin").await;
    bench.call("show", SHOW).await.unwrap();
    bench.settle().await;
    bench.line("next").await;
    assert!(bench.text().contains("Next: the check"), "{}", bench.text());
    let other = r#"{"path": "lib.rs", "first": 3, "last": 6, "title": "another way in"}"#;
    bench.call("show", other).await.unwrap();
    let text = bench.text();
    assert!(text.contains("another way in"), "{text}");
    assert!(!text.contains("[d] Next:"), "{text}");
}

/// The ids of the batch's findings in the order it lists them.
async fn listed(bench: &mut Bench) -> Vec<String> {
    let view = bench.core.session_mut().render().await.unwrap();
    let batch = view.panes.into_iter().find(|pane| pane.id == "batch");
    match batch.unwrap().body {
        host::Body::Items(outline) => outline.items.into_iter().map(|item| item.id).collect(),
        _ => Vec::new(),
    }
}

#[tokio::test]
async fn the_owner_makes_a_finding_louder_and_the_document_and_the_agent_say_so() {
    let script = script();
    let mut bench = Bench::new(script.clone(), Editor::Unset).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    let mut finding: serde_json::Value = serde_json::from_str(FINDING).unwrap();
    finding["score"] = "minor".into();
    assert!(
        bench
            .call("record_finding", &finding.to_string())
            .await
            .is_ok()
    );
    finding["name"] = "the lost write".into();
    finding["score"] = "must-fix".into();
    let bare = bench.call("record_finding", &finding.to_string()).await;
    assert!(
        bare.is_err_and(|refused| refused.contains("score_reason")),
        "a loud score needs its reason"
    );
    finding["score_reason"] = "A full queue drops the write.".into();
    assert!(
        bench
            .call("record_finding", &finding.to_string())
            .await
            .is_ok()
    );
    bench.focus("Batch").await;
    assert_eq!(listed(&mut bench).await, ["2", "1"]);

    // From the lost write on top to the newtype under it, up by one step and then to the top.
    bench.keys(&[KeyCode::Char('1'), KeyCode::Char('+')]).await;
    let screen = bench.text();
    assert!(screen.contains("you said 3, should"), "{screen}");
    bench.focus_input().await;
    bench.line("/score 1 5").await;
    assert_eq!(listed(&mut bench).await, ["1", "2"]);
    bench.line("/batch").await;
    let kept = bench.core.session_mut().dir().join("documents/batch.md");
    let document = std::fs::read_to_string(&kept).unwrap();
    for line in [
        "- Score: the owner said 5, must fix; the agent said 2, minor\n",
        "- Score: 5, must fix: A full queue drops the write.\n",
    ] {
        assert!(document.contains(line), "{document}");
    }
    bench.line("Should new refuse impossible values?").await;
    bench.settle().await;
    let heard = script.heard();
    let told = heard.last().unwrap();
    assert_eq!(told.matches("The owner scored").count(), 1, "{told}");
    assert!(told.contains("must fix, where you said minor"), "{told}");
    bench.core.close().await;
}
