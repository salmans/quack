//! The owner's arrangement of the screen is kept once for every session: saved when it changes,
//! restored at start, its unknown panes kept, and a damaged file ignored with a notice.

use agent::Agent;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

use super::review::{PLAN, SHOW, script, walked};
use super::{Bench, Shelf, fixture};
use crate::core::{Flow, Opening};
use crate::editor::Editor;
use crate::follow::Found;
use crate::notes::Notes;

/// Presses `C-x` and then `second`.
async fn chord(bench: &mut Bench, second: KeyEvent) {
    let ctrl_x = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
    assert!(matches!(bench.key(ctrl_x).await, Flow::Go));
    assert!(matches!(bench.key(second).await, Flow::Go));
}

fn char(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

/// A bench over a new session whose shelf already keeps `kept` as the arrangement.
async fn kept(kept: &str) -> Bench {
    let shelf = Shelf::new();
    std::fs::write(shelf.arrangement(), kept).unwrap();
    let session = shelf.create(&fixture()).await;
    Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(script()),
        Editor::Unset,
        (Opening::New(Vec::new()), &Notes::default(), Found::Off),
    )
    .await
}

/// Walks the bench to the first piece.
async fn walk(bench: &mut Bench) {
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
}

#[tokio::test]
async fn the_arrangement_is_saved_when_it_changes_and_only_then() {
    let mut bench = walked(Editor::Unset).await;
    let path = bench.shelf.arrangement();
    assert!(!path.exists(), "nothing was arranged yet");
    chord(&mut bench, char('0')).await;
    chord(
        &mut bench,
        KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL),
    )
    .await;
    bench
        .key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL))
        .await;
    bench
        .key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL))
        .await;
    assert!(!path.exists(), "keys that changed nothing wrote nothing");
    chord(&mut bench, char('b')).await;
    chord(&mut bench, char('0')).await;
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("pane \"batch\" hidden\n"), "{saved}");
    assert!(
        bench.text().contains(" hidden  [b] Batch"),
        "{}",
        bench.text()
    );
    chord(&mut bench, char('}')).await;
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.starts_with("# "), "{saved}");
    assert!(saved.contains("\nside 35%\n"), "{saved}");
}

#[tokio::test]
async fn the_arrangement_is_restored_at_start_and_keeps_panes_it_does_not_know() {
    let mut bench = kept("conversation hidden\npane \"elsewhere\" hidden share 30%\n").await;
    walk(&mut bench).await;
    let shown = bench.text();
    assert!(!shown.contains("[c] conversation"), "{shown}");
    assert!(shown.contains("[b] Batch"), "{shown}");
    chord(&mut bench, char('c')).await;
    assert!(bench.text().contains("[c] conversation"));
    let saved = std::fs::read_to_string(bench.shelf.arrangement()).unwrap();
    assert!(!saved.contains("conversation hidden"), "{saved}");
    assert!(
        saved.contains("pane \"elsewhere\" hidden share 30%"),
        "{saved}"
    );
}

#[tokio::test]
async fn a_damaged_arrangement_is_ignored_with_one_notice_and_replaced_at_the_next_change() {
    let mut bench = kept("side wide\n").await;
    let said = bench.said();
    assert_eq!(said.matches("cannot be used").count(), 1, "{said}");
    assert!(
        said.contains("The mistake is on line 1: \"wide\" is not a percentage from 20% to 70%."),
        "{said}"
    );
    walk(&mut bench).await;
    assert!(bench.text().contains("[c] conversation"));
    chord(&mut bench, char('c')).await;
    chord(&mut bench, char('0')).await;
    let saved = std::fs::read_to_string(bench.shelf.arrangement()).unwrap();
    assert!(saved.contains("conversation hidden"), "{saved}");
    assert!(saved.parse::<tui::Arrangement>().is_ok(), "{saved}");
}
