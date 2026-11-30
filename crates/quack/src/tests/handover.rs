//! The terminal's interrupt while the editor holds the terminal: quack lives on, the editor
//! decides. Scripts stand in for the editor.

use std::os::unix::process::ExitStatusExt;
use std::path::Path;

use host::Span;

use crate::editor::Editor;
use crate::shell::{Interrupt, hand_over};

/// The outcome of handing the terminal to `sh` running `script`.
async fn edit_with(script: &str) -> std::io::Result<std::process::ExitStatus> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("editor.sh");
    std::fs::write(&path, script)?;
    let editor = Editor::read([Some(format!("sh {}", path.display())), None]);
    let span = Span {
        path: "lib.rs".into(),
        first: 1,
        last: 1,
    };
    let Some(edit) = editor.at(Path::new("/"), &span) else {
        panic!("the editor is set");
    };
    let interrupt = Interrupt::install()?;
    hand_over(edit, &interrupt).await
}

#[tokio::test]
async fn an_interrupt_during_the_editor_spares_quack_and_reaches_the_editor_as_usual() {
    // The script interrupts quack, then itself: quack lives on, and the script dies of it as a
    // process with the default action does.
    let status = edit_with("kill -INT $PPID\nsleep 0.3\nkill -INT $$\nsleep 3\nexit 0\n")
        .await
        .unwrap();
    assert_eq!(
        status.signal(),
        Some(signal_hook::consts::SIGINT),
        "{status}"
    );
}

/// Run in a pseudo-terminal that sends C-c once "editor ready" is printed, so the interrupt comes
/// from the terminal to quack and the editor together.
#[tokio::test]
#[ignore = "needs a pseudo-terminal that types C-c"]
async fn the_terminals_interrupt_is_the_editors_to_handle() {
    let script = "trap 'echo editor got the interrupt; exit 7' INT\necho editor ready\n\
                  sleep 10 & wait\nexit 0\n";
    let status = edit_with(script).await.unwrap();
    assert_eq!(status.code(), Some(7), "{status}");
    println!("quack survived; the editor exited with {status}");
}
