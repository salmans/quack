//! A review of a change in a git repository: what is marked, and where its code is read.

use std::path::Path;
use std::process::Command;

use agent::{Agent, Script};
use host::{Body, Delta, Excerpt, Pane, Span, View};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

use super::{Bench, Shelf, completed, text};
use crate::core::{Opening, unmark};
use crate::editor::Editor;
use crate::follow::{self, Follower, Found, Kind, Known};
use crate::notes::Notes;

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Quack",
            "-c",
            "user.email=quack@example.com",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
}

/// A repository whose work not committed yet rewrites a line of a.rs and deletes b.rs.
fn repository(root: &Path) {
    std::fs::write(
        root.join("a.rs"),
        "fn one() {}\nfn old() {}\nfn three() {}\n",
    )
    .unwrap();
    std::fs::write(root.join("b.rs"), "fn gone() {}\n").unwrap();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "first"]);
    std::fs::write(
        root.join("a.rs"),
        "fn one() {}\nfn new() {}\nfn three() {}\n",
    )
    .unwrap();
    std::fs::remove_file(root.join("b.rs")).unwrap();
}

#[tokio::test]
async fn the_editor_marks_the_change_and_a_deleted_file_is_read_in_the_pane() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    repository(&root);
    let shelf = Shelf::new();
    let session = shelf.create(&root).await;
    let editor = follow::Script::new(Kind::Known(Known::Emacs));
    let found = Found::Live(Follower::Script(editor.clone()), None);
    let notes = Notes::default();
    let script = Script::new()
        .turn([text("The plan.")], completed())
        .turn([text("The piece.")], completed());
    let mut bench = Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(script),
        Editor::Unset,
        (Opening::New(Vec::new()), &notes, found),
    )
    .await;
    bench.line("Review what is not committed.").await;
    let plan = r#"{"synopsis": "A rename.", "compared_with": "HEAD", "parts": [{"title": "all",
                   "about": "It.", "sections": [{"path": "a.rs", "decisions": 1}]}]}"#;
    bench.call("propose_plan", plan).await.unwrap();
    bench.settle().await;
    bench.line("/begin").await;
    let show = r#"{"path": "a.rs", "first": 1, "last": 3, "title": "the rename"}"#;
    bench.call("show", show).await.unwrap();
    bench.settle().await;
    bench.drain().await;
    assert_eq!(editor.sent(), ["show a.rs:1-3 the rename, changed"]);
    assert!(!bench.text().contains("fn old()"), "{}", bench.text());

    for c in ['x', 'd'] {
        bench
            .key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
            .await;
    }
    bench.drain().await;
    assert_eq!(editor.sent()[1..], ["mark a.rs Whole"]);

    let refer = r#"{"path": "b.rs", "first": 1, "last": 1, "title": "what went"}"#;
    bench.call("refer", refer).await.unwrap();
    bench.drain().await;
    assert_eq!(editor.sent()[2..], ["clear"]);
    let screen = bench.text();
    assert!(screen.contains("-fn gone() {}"), "{screen}");

    bench.call("show", show).await.unwrap();
    bench.drain().await;
    assert_eq!(editor.sent()[3..], ["show a.rs:1-3 the rename, changed"]);
    assert!(!bench.text().contains("fn new()"), "{}", bench.text());
}

#[test]
fn with_the_marks_off_only_a_deleted_file_is_still_told_apart() {
    let after = |delta| {
        let span = Span {
            path: "a.rs".into(),
            first: 1,
            last: 1,
        };
        let mut view = View {
            status: String::new(),
            gauges: Vec::new(),
            panes: vec![Pane {
                id: "code".into(),
                title: String::new(),
                body: Body::Code(Excerpt {
                    span,
                    delta,
                    trail: Vec::new(),
                    bookmarks: Vec::new(),
                    places: Vec::new(),
                }),
            }],
        };
        unmark(&mut view);
        match view.panes.remove(0).body {
            Body::Code(excerpt) => excerpt.delta,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(after(Delta::Edited(Vec::new())), Delta::Unchanged);
    assert_eq!(after(Delta::Created), Delta::Unchanged);
    let gone = Delta::Deleted(vec!["x".into()]);
    assert_eq!(after(gone.clone()), gone);
}
