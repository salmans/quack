//! Counts calls, reads a file's first line through the workspace, traps on demand, also after a
//! read; after the command `read_in_render`, its render reads too.

wit_bindgen::generate!({
    world: "quack:skill/skill",
    path: "../../../../wit",
    generate_all,
});

use std::cell::{Cell, RefCell};

use exports::quack::skill::session::{Action, Effect, Guest, Manifest};
use quack::skill::tools::{Manner, Tool};
use quack::skill::view::{Body, Pane, View};
use quack::workspace::files;
use quack::workspace::types::Span;

thread_local! {
    static CALLS: Cell<u32> = const { Cell::new(0) };
    static COMMANDS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Probe;

export!(Probe);

impl Guest for Probe {
    fn describe() -> Manifest {
        Manifest {
            name: "probe".into(),
            prompt: String::new(),
            tools: [
                ("count", Manner::Acts),
                ("first", Manner::Acts),
                ("trap", Manner::Acts),
                ("first_then_trap", Manner::Acts),
                ("peek", Manner::Reads),
            ]
            .map(|(name, manner)| Tool {
                name: name.into(),
                description: String::new(),
                schema: r#"{"type":"string"}"#.into(),
                manner,
            })
            .to_vec(),
            commands: Vec::new(),
            builtins: Vec::new(),
            aide: None,
        }
    }

    async fn call(tool: String, args: String) -> Result<String, String> {
        let calls = CALLS.get() + 1;
        CALLS.set(calls);
        match tool.as_str() {
            "count" => Ok(calls.to_string()),
            "first" => first(args).await,
            "peek" => first(args)
                .await
                .map(|line| format!("{line}, call {calls}")),
            "trap" => panic!("asked to trap"),
            "first_then_trap" => {
                let _first = first(args).await;
                panic!("asked to trap after a read")
            }
            _ => Err(format!("unknown tool: {tool}")),
        }
    }

    async fn act(action: Action) -> Result<Vec<Effect>, String> {
        match action {
            Action::Command(name) => {
                COMMANDS.with_borrow_mut(|c| c.push(name.clone()));
                Ok(vec![Effect::Notice(name)])
            }
            _ => Err("the probe takes only commands".into()),
        }
    }

    fn render() -> View {
        if COMMANDS.with_borrow(|c| c.iter().any(|c| c == "read_in_render")) {
            let _count = wit_bindgen::block_on(files::line_count("notes.txt".into()));
        }
        View {
            status: format!("{} calls", CALLS.get()),
            gauges: Vec::new(),
            panes: vec![Pane {
                id: "commands".into(),
                title: "Commands".into(),
                body: Body::Prose(COMMANDS.with_borrow(|c| c.join(" "))),
            }],
        }
    }
}

async fn first(path: String) -> Result<String, String> {
    let span = Span {
        path,
        first: 1,
        last: 1,
    };
    match files::read(span).await {
        Ok(lines) => Ok(lines.concat()),
        Err(failure) => Err(format!("{failure:?}")),
    }
}
