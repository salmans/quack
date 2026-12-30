//! The config file and the settings: `quack config` makes and opens the file, and a mistake in
//! it stops quack before a session is touched. Every place is a temporary directory.

use std::path::Path;

use crate::app::{self, Kept};
use crate::config;
use crate::core::Parting;
use crate::editor::Editor;
use crate::settings::{Group, Key, Source, Values};

use agent::Script;
use ratatui::crossterm::event::KeyCode;

use super::Bench;

/// An editor that runs `script` with `sh`, the file as its first argument.
fn editor(dir: &Path, script: &str) -> Editor {
    let path = dir.join("editor.sh");
    std::fs::write(&path, script).unwrap();
    Editor::read([Some(format!("sh {}", path.display())), None])
}

#[tokio::test]
async fn quack_config_makes_the_commented_file_opens_it_and_says_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config").join("quack").join("config.toml");
    let seen = dir.path().join("seen");
    let script = format!("cp \"$1\" {}\nexit 0\n", seen.display());
    config::prepare(&path).await.unwrap();
    let parting = app::hand(&path, Kept::Settings, &editor(dir.path(), &script))
        .await
        .unwrap();
    assert_eq!(
        parting,
        Parting::Plain(format!("Your settings are in {}.", path.display()))
    );
    let text = std::fs::read_to_string(&seen).unwrap();
    assert_eq!(text, config::template());
    for key in ["model", "follow", "theme", "highlight", "zoom"] {
        assert!(text.contains(&format!("# {key} = \"")), "{text}");
    }
}

#[tokio::test]
async fn a_mistake_in_the_config_file_stops_quack_with_one_sentence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "theme = \"dark\"\nfolow = \"none\"\n").unwrap();
    let failure = app::gather(Values::default(), &path, |_| None)
        .await
        .unwrap_err();
    assert_eq!(
        failure.to_string(),
        format!(
            "The config file {} has a mistake on line 2. There is no setting named \"folow\"; \
             the settings are model, follow, theme, highlight, zoom, changes, depth, aide, blind, accent, \
             motion, keys, reads, code, outside, folders, never, git, github, web and sites.",
            path.display()
        )
    );
}

#[tokio::test]
async fn the_file_gives_what_the_environment_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "theme = \"light\"\nmodel = \"opus\"\n").unwrap();
    let read = |name: &str| (name == "QUACK_MODEL").then(|| "haiku".to_owned());
    let levels = app::gather(Values::default(), &path, read).await.unwrap();
    let settings = levels.settle(tui::Theme::Dark);
    assert_eq!(settings.theme.source, Source::File);
    assert_eq!(settings.model.source, Source::Environment);
    assert_eq!(settings.model.value, Some(agent::Model::new("haiku")));
    let missing = dir.path().join("none.toml");
    assert!(
        app::gather(Values::default(), &missing, |_| None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn the_settings_box_changes_a_setting_at_once_and_keeps_it_in_the_file() {
    let mut bench = Bench::new(Script::new(), Editor::Unset).await;
    bench.line("/settings").await;
    let shown = bench.text();
    assert!(shown.contains("─ settings"), "{shown}");
    for key in Key::ALL {
        let named = format!("  {} ", key.name());
        let listed = shown.contains(&named) || shown.contains(&format!("▸ {} ", key.name()));
        assert_eq!(listed, key.group() == Group::Settings, "{named}\n{shown}");
    }
    let file = bench.shelf.config();
    // The theme is the third row; its next value is light.
    bench
        .keys(&[KeyCode::Down, KeyCode::Down, KeyCode::Right])
        .await;
    let shown = bench.text();
    assert!(shown.contains("‹ light ›"), "{shown}");
    assert!(
        shown.contains("Saved in the config file. It holds at once."),
        "{shown}"
    );
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(kept.contains("\ntheme = \"light\"\n"), "{kept}");
    bench.keys(&[KeyCode::Delete]).await;
    assert!(bench.text().contains("‹ dark ›"), "{}", bench.text());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), config::template());
    // What is typed for the model is kept, and a wrong value is said to be.
    bench
        .keys(&[KeyCode::Up, KeyCode::Up, KeyCode::Enter])
        .await;
    bench
        .keys(&"a b".chars().map(KeyCode::Char).collect::<Vec<_>>())
        .await;
    bench.keys(&[KeyCode::Enter]).await;
    assert!(
        bench.text().contains("The model must be one name"),
        "{}",
        bench.text()
    );
    bench
        .keys(&[KeyCode::Backspace, KeyCode::Backspace, KeyCode::Enter])
        .await;
    assert!(bench.text().contains("from the next time quack starts"));
    bench.keys(&[KeyCode::Esc]).await;
    assert!(!bench.text().contains("─ settings"), "{}", bench.text());
}
