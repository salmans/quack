//! The core and an editor that follows the code, scripted: what it is sent, when, and what the
//! screen does with its answers.

use std::time::Duration;

use agent::{Agent, Script};
use host::Divergence;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

use super::review::{PLAN, SHOW, script};
use super::{Bench, fixture, text};
use crate::editor::Editor;
use crate::failure::Failure;
use crate::follow::{self, Fault, Follower, Found, Kind, Known, Pointed, Selected};
use crate::notes::Notes;

const SECOND: &str = r#"{"path": "lib.rs", "first": 10, "last": 16, "title": "the conversion"}"#;

fn scripted(kind: Kind) -> follow::Script {
    follow::Script::new(kind)
}

/// A bench walked to the first piece with Emacs following, scripted.
async fn shown(editor: &follow::Script) -> Bench {
    let found = Found::Live(Follower::Script(editor.clone()), None);
    walked(found, scripted(Kind::Known(Known::Emacs))).await
}

/// A bench walked to the first piece with the follower as found and the Emacs `C-x C-e` starts.
async fn walked(found: Found<Follower>, summoned: follow::Script) -> Bench {
    let script = script().turn([text("And the conversion.")], super::completed());
    let mut bench = Bench::summoning(script, Editor::Unset, found, summoned).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.drain().await;
    bench
}

/// `C-x C-e`, which starts following in Emacs or stops following.
async fn follow(bench: &mut Bench) {
    let prefix = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
    bench.key(prefix).await;
    let flow = bench
        .key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL))
        .await;
    assert!(matches!(flow, crate::core::Flow::Go), "{flow:?}");
}

async fn ctrl_x(bench: &mut Bench, c: char) {
    let prefix = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
    bench.key(prefix).await;
    bench.keys(&[KeyCode::Char(c)]).await;
}

#[tokio::test]
async fn a_piece_is_sent_once_and_a_new_one_replaces_it() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    assert_eq!(editor.sent(), ["show lib.rs:1-8 the Celsius newtype"]);

    bench.line("Should new refuse impossible values?").await;
    bench.settle().await;
    bench.drain().await;
    assert_eq!(editor.sent().len(), 1, "{:?}", editor.sent());

    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    assert_eq!(
        editor.sent(),
        [
            "show lib.rs:1-8 the Celsius newtype",
            "show lib.rs:10-16 the conversion"
        ]
    );
}

#[tokio::test]
async fn a_reference_is_followed_and_the_next_piece_takes_its_place() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    let reference = r#"{"path": "scale.rs", "first": 1, "last": 4, "title": "the scales"}"#;
    assert!(bench.call("refer", reference).await.is_ok());
    bench.drain().await;
    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    assert_eq!(
        editor.sent(),
        [
            "show lib.rs:1-8 the Celsius newtype",
            "show scale.rs:1-4 the Celsius newtype › the scales",
            "show lib.rs:10-16 the conversion"
        ]
    );
}

#[tokio::test]
async fn the_code_pane_is_hidden_and_its_place_is_on_the_status_line() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let bench = shown(&editor).await;
    let screen = bench.said();
    assert!(!screen.contains("pub struct Celsius(f64);"), "{screen}");
    assert!(bench.rows()[0].contains("lib.rs:1-8"), "{screen}");
    assert!(
        screen
            .contains("Each piece is shown in Emacs, so the code pane is hidden; C-x p shows it."),
        "{screen}"
    );
}

#[tokio::test]
async fn a_view_without_a_piece_clears_the_editor() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    assert!(bench.call("next_section", "{}").await.is_ok());
    bench.drain().await;
    assert_eq!(editor.sent().last().map(String::as_str), Some("clear"));
    let before = editor.sent().len();
    bench.line("Go on.").await;
    bench.settle().await;
    bench.drain().await;
    assert_eq!(editor.sent().len(), before, "{:?}", editor.sent());
}

#[tokio::test]
async fn a_failing_editor_is_noticed_once_and_the_pane_comes_back_until_it_answers() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    editor.fail(Some(Fault::refused("can't find socket".into())));
    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    let screen = bench.said();
    assert!(
        screen.contains(
            "Emacs stopped following the code, so it is shown in the pane: can't find socket."
        ),
        "{screen}"
    );
    assert!(screen.contains("impl From<Celsius> for f64"), "{screen}");

    assert!(bench.call("show", SHOW).await.is_ok());
    bench.drain().await;
    let screen = bench.said();
    assert_eq!(screen.matches("stopped following").count(), 1, "{screen}");

    editor.fail(Some(Fault::slow(Duration::from_secs(3))));
    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    assert!(
        bench.said().contains("it did not answer within 3 seconds."),
        "{}",
        bench.said()
    );

    editor.fail(None);
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.drain().await;
    let screen = bench.said();
    assert!(
        screen.contains("Emacs answers again and follows the code."),
        "{screen}"
    );
    assert!(!screen.contains("pub struct Celsius(f64);"), "{screen}");
    assert_eq!(editor.sent().len(), 5, "{:?}", editor.sent());
}

#[tokio::test]
async fn the_toggle_shows_and_hides_the_code_pane() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    ctrl_x(&mut bench, 'p').await;
    assert!(bench.said().contains("pub struct Celsius(f64);"));
    ctrl_x(&mut bench, 'p').await;
    assert!(!bench.said().contains("pub struct Celsius(f64);"));
    assert_eq!(editor.sent().len(), 1);
}

/// The follow choice remembered with the bench's session, spelled.
async fn remembered(bench: &mut Bench) -> Option<String> {
    let values = crate::store::remembered(bench.core.session_mut()).await;
    values.follow.map(|choice| choice.spelling())
}

#[tokio::test]
async fn emacs_is_asked_to_follow_from_the_pane_and_remembered() {
    let emacs = scripted(Kind::Known(Known::Emacs));
    let mut bench = walked(Found::Off, emacs.clone()).await;
    assert!(bench.said().contains("pub struct Celsius(f64);"));
    follow(&mut bench).await;
    bench.drain().await;
    assert_eq!(emacs.sent(), ["show lib.rs:1-8 the Celsius newtype"]);
    let screen = bench.said();
    assert!(screen.contains("Emacs follows the code now"), "{screen}");
    assert!(!screen.contains("pub struct Celsius(f64);"), "{screen}");
    assert_eq!(remembered(&mut bench).await.as_deref(), Some("emacs"));

    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    assert_eq!(
        emacs.sent().last().unwrap(),
        "show lib.rs:10-16 the conversion"
    );
}

#[tokio::test]
async fn following_stops_on_the_same_key_and_is_remembered_off() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    follow(&mut bench).await;
    bench.drain().await;
    assert_eq!(editor.sent().last().unwrap(), "clear");
    let screen = bench.said();
    assert!(
        screen.contains("Emacs no longer follows the code"),
        "{screen}"
    );
    assert!(screen.contains("pub struct Celsius(f64);"), "{screen}");
    assert_eq!(remembered(&mut bench).await.as_deref(), Some("none"));

    let sent = editor.sent().len();
    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    assert_eq!(editor.sent().len(), sent);
}

#[tokio::test]
async fn an_emacs_asked_that_does_not_answer_leaves_the_pane_and_is_tried_again() {
    let emacs = scripted(Kind::Known(Known::Emacs));
    emacs.fail(Some(Fault::refused("can't find socket".into())));
    let mut bench = walked(Found::Off, emacs.clone()).await;
    follow(&mut bench).await;
    bench.drain().await;
    let screen = bench.said();
    assert!(
        screen.contains("Emacs did not answer, so the code stays in the pane"),
        "{screen}"
    );
    assert!(screen.contains("pub struct Celsius(f64);"), "{screen}");

    emacs.fail(None);
    assert!(bench.call("show", SECOND).await.is_ok());
    bench.drain().await;
    assert_eq!(
        emacs.sent().last().unwrap(),
        "show lib.rs:10-16 the conversion"
    );
    assert!(
        bench
            .said()
            .contains("Emacs answers again and follows the code.")
    );
}

#[tokio::test]
async fn the_editors_selection_attaches_inside_the_workspace_only() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    editor.select(Selected::Lines {
        file: fixture().join("scale.rs"),
        first: 3,
        last: 5,
    });
    ctrl_x(&mut bench, 'a').await;
    bench.drain().await;
    assert_eq!(editor.sent().last().map(String::as_str), Some("select"));
    let screen = bench.said();
    assert!(screen.contains("› [scale.rs:3-5]"), "{screen}");

    let detach = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    bench.key(detach).await;
    editor.select(Selected::Lines {
        file: "/etc/hosts".into(),
        first: 1,
        last: 2,
    });
    ctrl_x(&mut bench, 'a').await;
    bench.drain().await;
    let screen = bench.said();
    assert!(
        screen.contains("is outside the reviewed directory, so its lines were not attached."),
        "{screen}"
    );
    assert!(!screen.contains("[/etc/hosts"), "{screen}");

    editor.select(Selected::Nothing);
    ctrl_x(&mut bench, 'a').await;
    bench.drain().await;
    assert!(
        bench.said().contains(
            "The window of Emacs that you read in shows no file, so nothing was attached."
        )
    );
}

#[tokio::test]
async fn a_template_follower_has_no_selection_and_open_uses_the_editor() {
    let editor = scripted(Kind::Template);
    let vi = Editor::read([Some("vi".into()), None]);
    let found = Found::Live(Follower::Script(editor.clone()), None);
    let mut bench = Bench::found(script(), vi, found).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.drain().await;
    ctrl_x(&mut bench, 'a').await;
    assert!(
        bench.said().contains(
            "A selection to attach needs Emacs or Neovim to follow the code; the scripted editor \
             only shows it."
        ),
        "{}",
        bench.said()
    );
    assert_eq!(editor.sent(), ["show lib.rs:1-8 the Celsius newtype"]);

    ctrl_x(&mut bench, 'p').await;
    bench.focus("the Celsius newtype").await;
    bench
        .key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL))
        .await;
    let flow = bench
        .key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
        .await;
    assert!(matches!(flow, crate::core::Flow::Edit(_)), "{flow:?}");
}

#[tokio::test]
async fn open_goes_to_emacs_while_it_follows() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let vi = Editor::read([Some("vi".into()), None]);
    let found = Found::Live(Follower::Script(editor.clone()), None);
    let mut bench = Bench::found(script(), vi, found).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    ctrl_x(&mut bench, 'p').await;
    bench.focus("the Celsius newtype").await;
    bench
        .key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL))
        .await;
    let flow = bench
        .key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
        .await;
    assert!(matches!(flow, crate::core::Flow::Go), "{flow:?}");
    bench.drain().await;
    assert_eq!(
        editor.sent().last().map(String::as_str),
        Some("visit lib.rs:1")
    );
}

#[tokio::test]
async fn a_resumed_session_sends_its_piece_once() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let bench = shown(&editor).await;
    let Bench { core, shelf, .. } = bench;
    let session = core.close().await;
    let id = Failure::id(session.id()).unwrap();
    drop(session);

    let again = scripted(Kind::Known(Known::Emacs));
    let runtime = host::Runtime::new().unwrap();
    let session = shelf
        .store
        .open(&runtime, id, Divergence::Refuse)
        .await
        .unwrap();
    let found = Found::Live(Follower::Script(again.clone()), None);
    let mut resumed = Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(Script::new()),
        Editor::Unset,
        (crate::core::Opening::Resumed, &Notes::default(), found),
    )
    .await;
    resumed.drain().await;
    resumed.focus_input().await;
    resumed.drain().await;
    assert_eq!(again.sent(), ["show lib.rs:1-8 the Celsius newtype"]);
}

#[tokio::test]
async fn an_emacs_chosen_but_down_shows_the_pane_and_is_tried_at_the_next_piece() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let fault = Fault::refused("can't find socket".into());
    let found = Found::Down(Follower::Script(editor.clone()), fault);
    let mut bench = Bench::found(script(), Editor::Unset, found).await;
    let screen = bench.said();
    assert!(
        screen.contains("Emacs did not answer (can't find socket), so the code is shown in"),
        "{screen}"
    );
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.drain().await;
    assert_eq!(editor.sent(), ["show lib.rs:1-8 the Celsius newtype"]);
    let screen = bench.said();
    assert!(
        screen.contains("Emacs answers again and follows the code."),
        "{screen}"
    );
    assert!(!screen.contains("pub struct Celsius(f64);"), "{screen}");
}

/// The agent's read of the newtype: a concern on the constructor and a strength.
const READ: &str = r#"{
    "overall": "A thin newtype over f64 that keeps no rule of its own yet.",
    "observations": [
        {"first": 5, "last": 7, "kind": "concern",
         "text": "new accepts a temperature below absolute zero."},
        {"first": 1, "last": 2, "kind": "strength",
         "text": "The doc comment names the unit."}
    ]
}"#;

#[tokio::test]
async fn the_feedback_box_shows_the_read_and_open_sends_an_observations_lines_to_emacs() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    let given = bench.call("feedback", READ).await;
    assert!(
        given
            .as_deref()
            .is_ok_and(|text| text.starts_with("The feedback box now shows your read")),
        "{given:?}"
    );
    bench.drain().await;
    bench.focus("Feedback").await;
    let screen = bench.text();
    assert!(screen.contains("◆ A thin newtype"), "{screen}");
    assert!(screen.contains("• 1 ▲ new accepts"), "{screen}");
    assert!(screen.contains("• 2 + The doc"), "{screen}");
    assert!(screen.contains("comment names the unit."), "{screen}");
    assert!(screen.contains("· feedback"), "{screen}");
    assert!(!screen.contains("1 concern"), "{screen}");

    bench
        .keys(&[
            KeyCode::Down,
            KeyCode::Enter,
            KeyCode::Right,
            KeyCode::Enter,
        ])
        .await;
    bench.drain().await;
    assert_eq!(
        editor.sent().last().map(String::as_str),
        Some("visit lib.rs:5"),
        "{:?}",
        editor.sent()
    );
}

#[tokio::test]
async fn the_name_at_the_editors_point_is_dug_into_and_going_back_shows_the_piece_again() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let agent = script()
        .turn([text("And the conversion.")], super::completed())
        .turn([text("Scale is the unit.")], super::completed());
    let found = Found::Live(Follower::Script(editor.clone()), None);
    let mut bench = Bench::summoning(
        agent.clone(),
        Editor::Unset,
        found,
        scripted(Kind::Known(Known::Emacs)),
    )
    .await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.drain().await;

    editor.point(Pointed::Name {
        name: "Scale".into(),
        file: fixture().join("scale.rs"),
        line: 3,
    });
    let meta = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT);
    bench.key(meta('.')).await;
    bench.drain().await;
    // The search finds the one definition, so the editor shows it and the agent hears nothing.
    let told = agent.heard().len();
    let sent = editor.sent();
    assert_eq!(
        sent[sent.len() - 2..],
        ["point", "show scale.rs:2-6 the Celsius newtype › Scale"]
    );
    assert_eq!(told, 2, "{:?}", agent.heard());

    bench.key(meta(',')).await;
    bench.drain().await;
    assert_eq!(
        editor.sent().last().map(String::as_str),
        Some("show lib.rs:1-8 the Celsius newtype")
    );
    bench.key(meta(',')).await;
    assert!(!bench.said().contains("nothing to go back from"));

    editor.point(Pointed::Nothing);
    bench.key(meta('.')).await;
    bench.drain().await;
    let screen = bench.said();
    assert!(screen.contains("is on no name of a file"), "{screen}");
}

#[tokio::test]
async fn a_bookmark_set_at_the_editors_point_is_gone_to_and_come_back_from() {
    let editor = scripted(Kind::Known(Known::Emacs));
    let mut bench = shown(&editor).await;
    editor.select(Selected::Lines {
        file: fixture().join("scale.rs"),
        first: 3,
        last: 3,
    });
    ctrl_x(&mut bench, '\'').await;
    bench.drain().await;
    let screen = bench.said();
    assert!(screen.contains("Bookmark 1 is scale.rs:3"), "{screen}");

    ctrl_x(&mut bench, ']').await;
    bench.drain().await;
    assert_eq!(
        editor.sent().last().map(String::as_str),
        Some("show scale.rs:3-3 the Celsius newtype › bookmark 1")
    );
    let back = KeyEvent::new(KeyCode::Char(','), KeyModifiers::ALT);
    bench.key(back).await;
    bench.drain().await;
    assert_eq!(
        editor.sent().last().map(String::as_str),
        Some("show lib.rs:1-8 the Celsius newtype")
    );

    ctrl_x(&mut bench, '\'').await;
    bench.drain().await;
    let screen = bench.said();
    assert!(
        screen.contains("The bookmark on scale.rs:3 is taken off."),
        "{screen}"
    );
    ctrl_x(&mut bench, ']').await;
    assert!(bench.said().contains("You have no bookmarks yet"));
}

#[tokio::test]
async fn neovim_follows_as_emacs_does_and_is_named_in_what_is_said() {
    let neovim = scripted(Kind::Known(Known::Neovim));
    let mut bench = walked(Found::Off, neovim.clone()).await;
    follow(&mut bench).await;
    bench.drain().await;
    assert_eq!(neovim.sent(), ["show lib.rs:1-8 the Celsius newtype"]);
    let screen = bench.said();
    assert!(
        screen.contains(
            "Neovim follows the code now, so the code pane is hidden; C-x p shows it and C-x C-e \
             stops following."
        ),
        "{screen}"
    );
    assert_eq!(remembered(&mut bench).await.as_deref(), Some("nvim"));

    neovim.select(Selected::Lines {
        file: fixture().join("scale.rs"),
        first: 3,
        last: 5,
    });
    ctrl_x(&mut bench, 'a').await;
    bench.drain().await;
    assert!(
        bench.said().contains("› [scale.rs:3-5]"),
        "{}",
        bench.said()
    );
    let detach = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    bench.key(detach).await;
    neovim.select(Selected::Nothing);
    ctrl_x(&mut bench, 'a').await;
    bench.drain().await;
    let screen = bench.said();
    assert!(
        screen.contains(
            "The window of Neovim that you read in shows no file, so nothing was attached."
        ),
        "{screen}"
    );

    follow(&mut bench).await;
    let screen = bench.said();
    assert!(
        screen.contains(
            "Neovim no longer follows the code, so it is shown in the pane; C-x C-e has Neovim \
             follow it again."
        ),
        "{screen}"
    );
    assert_eq!(remembered(&mut bench).await.as_deref(), Some("none"));
}

#[tokio::test]
async fn with_vims_keys_the_editor_is_summoned_and_named_by_vims_keys() {
    let neovim = scripted(Kind::Known(Known::Neovim));
    let mut bench = walked(Found::Off, neovim.clone()).await;
    // The keys are the twelfth setting of the box; vim is the value after emacs.
    bench.line("/settings").await;
    bench.keys(&[KeyCode::Down; 11]).await;
    bench.keys(&[KeyCode::Right]).await;
    let shown = bench.text();
    assert!(shown.contains("‹ vim ›"), "{shown}");
    assert!(shown.contains("It holds at once."), "{shown}");
    let kept = std::fs::read_to_string(bench.shelf.config()).unwrap();
    assert!(kept.contains("\nkeys = \"vim\"\n"), "{kept}");
    bench.keys(&[KeyCode::Esc]).await;
    assert!(!bench.text().contains("─ settings"), "{}", bench.text());

    // A character is still typed in the input line, and Esc leaves it for the panes.
    bench.keys(&[KeyCode::Char('j'), KeyCode::Char(' ')]).await;
    assert!(bench.said().contains("› j"), "{}", bench.said());
    bench.keys(&[KeyCode::Backspace, KeyCode::Backspace]).await;
    bench
        .keys(&[KeyCode::Esc, KeyCode::Char(' '), KeyCode::Char('E')])
        .await;
    bench.drain().await;
    assert_eq!(neovim.sent(), ["show lib.rs:1-8 the Celsius newtype"]);
    let screen = bench.said();
    assert!(
        screen.contains(
            "Neovim follows the code now, so the code pane is hidden; Space p shows it and \
             Space E stops following."
        ),
        "{screen}"
    );
    // The keys of the other style do nothing now.
    let before = neovim.sent().len();
    follow(&mut bench).await;
    bench.drain().await;
    assert_eq!(neovim.sent().len(), before);
}
