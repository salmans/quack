//! The config file and the settings: `quack config` makes and opens the file, and a mistake in
//! it stops quack before a session is touched. Every place is a temporary directory.

use std::path::Path;

use crate::app::{self, Kept};
use crate::config;
use crate::core::Parting;
use crate::editor::Editor;
use crate::settings::{Source, Values};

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
             the settings are model, follow, theme, highlight, zoom, changes, depth and aide.",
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
