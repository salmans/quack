//! `quack check` over a session recorded with the composed review skill: as recorded, after its
//! log is edited by hand, and accepting that; the session's directory never changes.

use std::path::{Path, PathBuf};

use agent::SessionId;
use host::{Divergence, Runtime};

use super::review::walked;
use crate::check::check;
use crate::core::Parting;
use crate::editor::Editor;
use crate::failure::Failure;

/// Every file under `dir` with its bytes, in path order.
fn bytes(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => dirs.push(path),
                false => files.push((path.clone(), std::fs::read(&path).unwrap())),
            }
        }
    }
    files.sort();
    files
}

#[tokio::test]
async fn check_reports_a_session_as_recorded_then_its_divergence_and_never_writes() {
    let mut bench = walked(Editor::Unset).await;
    let session = bench.core.session_mut();
    let id: SessionId = Failure::id(session.id()).unwrap();
    let dir = session.dir().to_owned();
    let store = &bench.shelf.store;
    let runtime = Runtime::new().unwrap();

    let before = bytes(&dir);
    let Ok(Parting::Plain(said)) = check(store, &runtime, id, Divergence::Refuse).await else {
        panic!("the session does not open as recorded");
    };
    assert!(
        said.starts_with(&format!(
            "Session {id} replays as recorded.\n\nStatus: part 1/2 · file 1/2"
        )),
        "{said}"
    );
    assert!(said.contains("batch: 1 open"), "{said}");
    assert!(said.contains("\n  ? 1. the Celsius newtype"), "{said}");
    println!("{said}");
    assert_eq!(bytes(&dir), before);

    let events = dir.join("events.jsonl");
    let log = std::fs::read_to_string(&events).unwrap();
    assert!(log.contains("awaits"));
    std::fs::write(&events, log.replacen("awaits", "waits", 1)).unwrap();
    let before = bytes(&dir);
    let refused = check(store, &runtime, id, Divergence::Refuse).await;
    let Err(failure @ Failure::Diverged(..)) = refused else {
        panic!("an edited log replays: {refused:?}");
    };
    let refusal = failure.to_string();
    assert!(
        refusal.starts_with(&format!(
            "Session {id} no longer replays as it was recorded: event 2"
        )),
        "{refusal}"
    );
    println!("{refusal}");
    assert_eq!(bytes(&dir), before);

    let Ok(Parting::Plain(said)) = check(store, &runtime, id, Divergence::Accept).await else {
        panic!("the session does not open accepting divergence");
    };
    assert!(
        said.starts_with(&format!(
            "Session {id} no longer replays as it was recorded: event 2"
        )),
        "{said}"
    );
    assert!(
        said.contains("It opens with the changed component"),
        "{said}"
    );
    assert!(said.contains("\n\nStatus: part 1/2"), "{said}");
    println!("{said}");
    assert_eq!(bytes(&dir), before);
}
