//! What the agents may reach: their reads beside the session, the question to the owner and each
//! answer to it, and the permissions box. The files outside the review are in a directory of
//! their own.

use std::path::PathBuf;
use std::time::Duration;

use agent::{Handler, Script};
use host::Caller;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tempfile::TempDir;
use tokio::task::JoinHandle;

use super::{Bench, completed, text};
use crate::config;
use crate::core;
use crate::editor::Editor;

type Answer = Result<String, String>;

impl Bench {
    /// A call of a reading tool as the tool server makes it, which may wait for the owner.
    fn reads(&mut self, caller: Caller, tool: &str, args: serde_json::Value) -> JoinHandle<Answer> {
        let inbox = self.inbox.clone();
        let session = self.core.session_mut();
        let reader = session.reader(caller, core::asker(caller, inbox.clone()));
        let reading = [
            "Read",
            "Grep",
            "Glob",
            "git",
            "fetch_page",
            "search_web",
            "outline_file",
            "find_definition",
        ]
        .map(String::from)
        .to_vec();
        let reader = reader.finding(std::sync::Arc::new(|query| {
            Box::pin(async move {
                Ok(host::Found {
                    links: Vec::new(),
                    summary: format!("Looked for {query}."),
                })
            })
        }));
        let serving = core::serve(inbox, reader, reading);
        let tool = tool.parse().unwrap();
        tokio::spawn(async move { serving.call(tool, args.to_string()).await })
    }

    async fn meta(&mut self, c: char) {
        let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT);
        self.key(key).await;
    }

    fn asks(&self) -> bool {
        self.text().contains("asks to")
    }
}

/// A bench, and a project beside it with a source file and a secret.
async fn bench(script: Script) -> (Bench, TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap().join("dep");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\n").unwrap();
    std::fs::write(project.join("src/lib.rs"), "pub fn beyond() {}\n").unwrap();
    std::fs::write(project.join(".env"), "KEY=1\n").unwrap();
    let bench = Bench::new(script, Editor::read([None, None])).await;
    (bench, dir, project)
}

fn file(path: &std::path::Path) -> serde_json::Value {
    serde_json::json!({ "file_path": path })
}

async fn answered(call: JoinHandle<Answer>) -> Answer {
    let wait = Duration::from_secs(10);
    tokio::time::timeout(wait, call).await.unwrap().unwrap()
}

#[tokio::test]
async fn a_read_of_the_code_asks_nothing_and_shows_as_a_line() {
    let (mut bench, _dir, _) = bench(Script::new()).await;
    let args = serde_json::json!({"file_path": "lib.rs", "offset": 1, "limit": 2});
    let read = answered(bench.reads(Caller::Agent, "Read", args)).await;
    assert!(read.unwrap().starts_with("     1\t"));
    let found = bench.reads(
        Caller::Agent,
        "Grep",
        serde_json::json!({"pattern": "struct Celsius"}),
    );
    assert_eq!(answered(found).await.unwrap(), "lib.rs\n");
    bench.drain().await;
    assert!(!bench.asks());
    let said = bench.said();
    assert!(said.contains("Read lib.rs:1-2"), "{said}");
    assert!(said.contains("Grep \"struct Celsius\""), "{said}");
}

#[tokio::test]
async fn the_owner_is_asked_about_a_file_elsewhere_while_the_session_goes_on() {
    let (mut bench, _dir, project) = bench(Script::new()).await;
    let lib = file(&project.join("src/lib.rs"));
    let call = bench.reads(Caller::Agent, "Read", lib.clone());
    bench.drain().await;
    let shown = bench.text();
    assert!(shown.contains("The agent asks to read"), "{shown}");
    assert!(shown.contains("dep/src/lib.rs"), "{shown}");
    // The review goes on meanwhile: another call is served and the owner types.
    assert!(bench.call("where_we_are", "{}").await.is_ok());
    assert!(!call.is_finished());
    bench.meta('0').await;
    let refused = answered(call).await.unwrap_err();
    assert!(refused.contains("did not let you"), "{refused}");

    // Leave for once covers one call and is asked again for the next.
    for _ in 0..2 {
        let call = bench.reads(Caller::Aide, "Read", lib.clone());
        bench.drain().await;
        assert!(bench.text().contains("The aide asks to read"));
        bench.line("/allow").await;
        assert!(answered(call).await.unwrap().contains("beyond"));
        bench.drain().await;
        assert!(!bench.asks());
    }
}

#[tokio::test]
async fn leave_for_the_session_covers_the_project_but_never_a_secret() {
    let (mut bench, _dir, project) = bench(Script::new()).await;
    let search = serde_json::json!({"pattern": "KEY|beyond", "path": project});
    let first = bench.reads(Caller::Agent, "Read", file(&project.join("src/lib.rs")));
    let second = bench.reads(Caller::Agent, "Grep", search);
    bench.drain().await;
    assert!(bench.text().contains("1 more after this"));
    bench.meta('2').await;
    // The one that waited behind it is covered as well.
    assert!(answered(first).await.unwrap().contains("beyond"));
    let found = answered(second).await.unwrap();
    assert!(
        found.contains("lib.rs") && !found.contains(".env"),
        "{found}"
    );
    let secret = bench.reads(Caller::Agent, "Read", file(&project.join(".env")));
    let refused = answered(secret).await.unwrap_err();
    assert!(refused.contains("The owner keeps"), "{refused}");
    // What is granted can be shown to the owner as well.
    let refer = serde_json::json!({"path": project.join("src/lib.rs"), "first": 1, "last": 1,
                                   "title": "beyond"});
    bench.drain().await;
    assert!(!bench.asks());
    let early = bench.call("refer", &refer.to_string()).await.unwrap_err();
    assert!(early.contains("has not begun"), "{early}");

    bench.line("/permissions").await;
    let shown = bench.text();
    assert!(
        shown.contains("permissions") && shown.contains("dep"),
        "{shown}"
    );
    for name in [
        "code", "outside", "folders", "never", "git", "github", "web", "sites", "session",
    ] {
        assert!(shown.contains(name), "{name} is not in\n{shown}");
    }
    bench.keys(&[KeyCode::Up; 10]).await;
    bench.keys(&[KeyCode::Down; 8]).await;
    bench.keys(&[KeyCode::Delete, KeyCode::Esc]).await;
    let again = bench.reads(Caller::Agent, "Read", file(&project.join("src/lib.rs")));
    bench.drain().await;
    assert!(bench.asks(), "{}", bench.text());
    again.abort();
}

#[tokio::test]
async fn leave_from_now_on_is_kept_in_the_config_file() {
    let (mut bench, _dir, project) = bench(Script::new()).await;
    let call = bench.reads(Caller::Agent, "Read", file(&project.join("src/lib.rs")));
    bench.drain().await;
    bench.meta('3').await;
    assert!(answered(call).await.is_ok());
    let kept = config::read(&bench.shelf.config()).await.unwrap();
    assert_eq!(kept.folders.unwrap().paths(), [project]);
}

#[tokio::test]
async fn a_change_in_the_permissions_box_holds_at_once() {
    let (mut bench, _dir, project) = bench(Script::new()).await;
    bench.line("/permissions").await;
    // The code from allow to ask, and the files elsewhere from ask to deny.
    bench
        .keys(&[KeyCode::Right, KeyCode::Down, KeyCode::Right, KeyCode::Esc])
        .await;
    let outside = bench.reads(Caller::Agent, "Read", file(&project.join("src/lib.rs")));
    let refused = answered(outside).await.unwrap_err();
    assert!(refused.contains("outside the workspace"), "{refused}");
    let inside = bench.reads(
        Caller::Agent,
        "Read",
        serde_json::json!({"file_path": "lib.rs"}),
    );
    bench.drain().await;
    assert!(bench.asks());
    // Turned back while it waits, the call goes on without an answer.
    bench.line("/permissions").await;
    bench.keys(&[KeyCode::Left]).await;
    assert!(answered(inside).await.is_ok());
    assert!(!bench.asks());
}

#[tokio::test]
async fn a_question_goes_when_the_turn_that_asked_it_ends() {
    let script = Script::new().turn([text("Done.")], completed());
    let (mut bench, _dir, project) = bench(script).await;
    let call = bench.reads(Caller::Agent, "Read", file(&project.join("src/lib.rs")));
    bench.drain().await;
    assert!(bench.asks());
    bench.line("Never mind.").await;
    bench.settle().await;
    bench.drain().await;
    assert!(!bench.asks(), "{}", bench.text());
    assert!(answered(call).await.is_err());
}

#[tokio::test]
async fn what_was_read_and_allowed_is_written_beside_the_session() {
    let (mut bench, _dir, project) = bench(Script::new()).await;
    let call = bench.reads(Caller::Aide, "Read", file(&project.join("src/lib.rs")));
    bench.drain().await;
    bench.meta('1').await;
    assert!(answered(call).await.is_ok());
    let session = bench.core.close().await;
    let access = std::fs::read_to_string(session.dir().join("access.jsonl")).unwrap();
    let line: serde_json::Value = serde_json::from_str(access.trim()).unwrap();
    assert_eq!(
        (&line["caller"], &line["tool"]),
        (&"aide".into(), &"Read".into())
    );
    assert_eq!(line["asked"][0]["allowed"], true);
    assert!(!access.contains("beyond"), "{access}");
}

#[tokio::test]
async fn each_search_of_the_web_is_shown_word_for_word_and_agreed_to_once() {
    let (mut bench, _dir, _) = bench(Script::new()).await;
    let query = serde_json::json!({"query": "serde   untagged enum error"});
    for _ in 0..2 {
        let call = bench.reads(Caller::Agent, "search_web", query.clone());
        bench.drain().await;
        let shown = bench.text();
        assert!(
            shown.contains("The agent asks to search the web for"),
            "{shown}"
        );
        assert!(shown.contains("│ serde untagged enum error "), "{shown}");
        // Leave for longer is not offered, and not given when it is asked for.
        assert!(!shown.contains("M-2") && !shown.contains("M-3"), "{shown}");
        bench.meta('2').await;
        assert!(!call.is_finished());
        bench.meta('1').await;
        let found = answered(call).await.unwrap();
        assert!(
            found.contains("Looked for serde untagged enum error."),
            "{found}"
        );
    }
    bench.drain().await;
    let said = bench.said();
    assert!(said.contains("search_web \"serde"), "{said}");
}

#[tokio::test]
async fn a_page_is_asked_about_by_its_whole_address_and_the_web_can_be_turned_off() {
    let (mut bench, _dir, _) = bench(Script::new()).await;
    let page = serde_json::json!({"address": "https://example.com/a?b=c#d"});
    let call = bench.reads(Caller::Agent, "fetch_page", page.clone());
    bench.drain().await;
    let shown = bench.text();
    assert!(
        shown.contains("The agent asks to open a page of the web"),
        "{shown}"
    );
    assert!(shown.contains("https://example.com/a?b=c "), "{shown}");
    bench.line("/deny").await;
    let refused = answered(call).await.unwrap_err();
    assert!(refused.contains("did not agree"), "{refused}");

    bench.line("/permissions").await;
    bench.keys(&[KeyCode::Down; 6]).await;
    bench.keys(&[KeyCode::Right, KeyCode::Esc]).await;
    for (tool, args) in [
        ("fetch_page", page),
        ("search_web", serde_json::json!({"query": "serde"})),
    ] {
        let call = bench.reads(Caller::Agent, tool, args);
        let refused = answered(call).await.unwrap_err();
        assert!(refused.contains("turned the web off"), "{refused}");
    }
    let kept = config::read(&bench.shelf.config()).await.unwrap();
    assert_eq!(kept.web, Some(host::Consent::Refused));
}

#[tokio::test]
async fn a_definition_outside_the_review_is_found_once_its_directory_is_agreed_to() {
    let (mut bench, _dir, project) = bench(Script::new()).await;
    std::fs::write(
        project.join("src/a.rs"),
        "mod far {\n    fn beyond() {}\n}\n",
    )
    .unwrap();
    let args = serde_json::json!({"name": "beyond", "path": project});
    let call = bench.reads(Caller::Agent, "find_definition", args);
    bench.drain().await;
    assert!(
        bench.text().contains("The agent asks to search"),
        "{}",
        bench.text()
    );
    bench.meta('1').await;
    // The files in it are read without a second question.
    let found = answered(call).await.unwrap();
    assert!(found.contains("src/lib.rs:1  pub fn beyond()"), "{found}");
    assert!(found.contains("src/a.rs:2  in far: fn beyond()"), "{found}");
    bench.drain().await;
    assert!(!bench.asks());
    assert!(bench.said().contains("find_definition beyond"));

    let args = serde_json::json!({"path": project.join("src/a.rs")});
    let call = bench.reads(Caller::Agent, "outline_file", args);
    bench.drain().await;
    assert!(bench.asks());
    bench.meta('1').await;
    let outline = answered(call).await.unwrap();
    assert!(outline.contains("1-3  mod far\n"), "{outline}");
}
