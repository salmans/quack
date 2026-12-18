//! The owner's notes: `quack notes` makes and opens them, and a session names them when it opens.
//! Every place is a temporary directory; the owner's own configuration is never touched.

use std::path::Path;
use std::process::Command;

use agent::{Agent, Script};
use tempfile::TempDir;
use tokio::sync::mpsc;

use super::{Bench, Shelf, fixture};
use crate::app;
use crate::component::DEFAULT;
use crate::core::{Opening, Parting};
use crate::editor::Editor;
use crate::failure::Failure;
use crate::follow::Found;
use crate::notes::{Places, Scope};

/// A configuration directory and a project that is a git repository, both temporary.
struct Desk {
    config: TempDir,
    project: TempDir,
}

impl Desk {
    fn new() -> Desk {
        let desk = Desk {
            config: tempfile::tempdir().unwrap(),
            project: tempfile::tempdir().unwrap(),
        };
        desk.git(&["init", "--quiet"]);
        desk
    }

    fn places(&self) -> Places {
        Places::at(self.config.path().to_owned(), self.project.path(), DEFAULT).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(self.project.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
}

/// An editor that runs `script` with `sh`, the notes file as its first argument.
fn editor(dir: &Path, script: &str) -> Editor {
    let path = dir.join("editor.sh");
    std::fs::write(&path, script).unwrap();
    Editor::read([Some(format!("sh {}", path.display())), None])
}

#[tokio::test]
async fn notes_without_an_editor_are_made_and_their_path_said() {
    let desk = Desk::new();
    let parting = app::notes(&desk.places(), Scope::Project, &Editor::Unset)
        .await
        .unwrap();
    let path = desk.project.path().join(".quack/review.md");
    assert_eq!(
        parting,
        Parting::Plain(format!(
            "No editor is set, so your notes are not opened. They are in {}; set VISUAL or \
             EDITOR to open them from quack.",
            path.display()
        ))
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    assert_eq!(desk.git(&["status", "--porcelain"]), "");
}

#[tokio::test]
async fn notes_open_in_the_editor_and_git_never_sees_them() {
    let desk = Desk::new();
    let scripts = tempfile::tempdir().unwrap();
    let editor = editor(
        scripts.path(),
        "printf 'Start with the wit files.' > \"$1\"\n",
    );
    let parting = app::notes(&desk.places(), Scope::Project, &editor)
        .await
        .unwrap();
    let path = desk.project.path().join(".quack/review.md");
    assert_eq!(
        parting,
        Parting::Plain(format!("Your notes are in {}.", path.display()))
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "Start with the wit files."
    );
    assert_eq!(desk.git(&["status", "--porcelain"]), "");
}

#[tokio::test]
async fn global_notes_are_made_in_the_configuration_directory() {
    let desk = Desk::new();
    let parting = app::notes(&desk.places(), Scope::General, &Editor::Unset)
        .await
        .unwrap();
    let path = desk.config.path().join("review.md");
    assert!(
        matches!(&parting, Parting::Plain(text) if text.contains(&path.display().to_string())),
        "{parting:?}"
    );
    assert!(path.is_file());
    assert!(!desk.project.path().join(".quack").exists());
}

#[tokio::test]
async fn an_editor_that_fails_is_said_with_the_path() {
    let desk = Desk::new();
    let scripts = tempfile::tempdir().unwrap();
    let parting = app::notes(
        &desk.places(),
        Scope::Project,
        &editor(scripts.path(), "exit 3\n"),
    )
    .await
    .unwrap();
    let path = desk.project.path().join(".quack/review.md");
    assert_eq!(
        parting,
        Parting::Failure(format!(
            "The editor ended with exit status: 3. Your notes are in {}.",
            path.display()
        ))
    );
}

#[tokio::test]
async fn a_notes_directory_with_a_gitignore_of_its_own_is_left_alone_and_said() {
    let desk = Desk::new();
    let dir = desk.project.path().join(".quack");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join(".gitignore"), "secrets.md\n").unwrap();
    let parting = app::notes(&desk.places(), Scope::Project, &Editor::Unset)
        .await
        .unwrap();
    let Parting::Plain(text) = parting else {
        panic!("{parting:?}");
    };
    assert!(
        text.ends_with(&format!(
            "{} has a .gitignore of its own, so it does not ignore itself and git may show \
             your notes.",
            dir.display()
        )),
        "{text}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
        "secrets.md\n"
    );
    assert!(dir.join("review.md").is_file());
}

#[tokio::test]
async fn the_default_skills_notes_are_named_after_the_composed_skill() {
    let shelf = Shelf::new();
    let mut session = shelf.create(&fixture()).await;
    assert_eq!(session.describe().await.unwrap().name, DEFAULT);
}

#[tokio::test]
async fn the_opening_notice_names_the_notes_in_force() {
    let desk = Desk::new();
    let places = desk.places();
    std::fs::write(places.path(Scope::General), "Always ask about tests.").unwrap();
    let notes = places.read().await.unwrap();
    let shelf = Shelf::new();
    let session = shelf.create(&fixture()).await;
    let bench = Bench::over(
        session,
        shelf,
        mpsc::unbounded_channel(),
        Agent::scripted(Script::new()),
        Editor::Unset,
        (Opening::New(Vec::new()), &notes, Found::Off),
    )
    .await;
    let screen = bench.rows().join(" ");
    let screen = screen.split_whitespace().collect::<Vec<_>>().join(" ");
    let general = places.path(Scope::General);
    assert!(
        screen.contains(&format!(
            "C-x C-c quits. Your notes in {} are in force.",
            general.display()
        )),
        "{screen}"
    );
}

#[tokio::test]
async fn an_unreadable_notes_file_ends_the_start_by_name() {
    let desk = Desk::new();
    let path = desk.places().path(Scope::General);
    std::fs::create_dir(&path).unwrap();
    let unread = desk.places().read().await.unwrap_err();
    let id = agent::SessionId::random();
    let said = Failure::Notes(id, unread).to_string();
    let named = format!("The notes file {} cannot be read: ", path.display());
    assert!(said.starts_with(&named), "{said}");
    let resume = format!(". Fix or remove it, then resume with: quack resume {id}");
    assert!(said.ends_with(&resume), "{said}");
}

#[tokio::test]
async fn without_notes_the_opening_notice_says_nothing_of_them() {
    let bench = Bench::new(Script::new(), Editor::Unset).await;
    let screen = bench.text();
    assert!(screen.contains("C-x C-c quits."), "{screen}");
    assert!(!screen.contains("Your notes"), "{screen}");
}
