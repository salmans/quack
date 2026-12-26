use std::error::Error;
use std::fs;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::Command;

use host::{
    Action, Body, Delta, Divergence, Document, Effect, Excerpt, Hunk, Pick, Place, Remark, Runtime,
    Score, Session, Span, Tone, View, Workspace,
};
use tempfile::TempDir;

type Fallible<T> = Result<T, Box<dyn Error>>;
type Outcome = Fallible<()>;

/// The composed review in a session of its own, kept apart from the workspace it reviews.
struct Review {
    runtime: Runtime,
    _sessions: TempDir,
    session: Session,
}

impl Review {
    async fn over(workspace: &Path) -> Fallible<Self> {
        let crate_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let wasm = crate_root.join("../../target/quack/review.wasm");
        assert!(
            wasm.exists(),
            "{} is missing; run `just components`",
            wasm.display()
        );
        let runtime = Runtime::new()?;
        let sessions = tempfile::tempdir()?;
        let workspace = Workspace::open(workspace)?;
        let session = Session::create(&runtime, sessions.path(), wasm, workspace).await?;
        Ok(Self {
            runtime,
            _sessions: sessions,
            session,
        })
    }

    /// The same session closed and opened again, as a resume does.
    async fn reopen(mut self) -> Fallible<Self> {
        let dir = self.session.dir().to_owned();
        self.session = Session::open(&self.runtime, dir, Divergence::Refuse).await?;
        Ok(self)
    }

    fn log(&self) -> Fallible<String> {
        Ok(fs::read_to_string(self.session.dir().join("events.jsonl"))?)
    }
}

impl Deref for Review {
    type Target = Session;

    fn deref(&self) -> &Session {
        &self.session
    }
}

impl DerefMut for Review {
    fn deref_mut(&mut self) -> &mut Session {
        &mut self.session
    }
}

/// The composed review over `tests/fixture`: lib.rs has 24 lines, table.rs 100.
async fn review() -> Fallible<Review> {
    let crate_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Review::over(&crate_root.join("tests/fixture")).await
}

const PLAN: &str = r#"{
    "synopsis": "A temperature is a Celsius newtype in lib.rs; table.rs lists the lines it is converted on.",
    "parts": [
    {"title": "the temperatures", "about": "How a temperature is kept and converted.",
     "sections": [
        {"path": "lib.rs", "decisions": 2},
        {"path": "table.rs", "decisions": 1}
    ]}
]}"#;

/// The newtype, then the table, with something named as left out.
const PARTS: &str = r#"{
    "synopsis": "The newtype keeps a temperature valid; the table holds the conversions it serves.",
    "parts": [
        {"title": "the newtype", "about": "How a temperature is kept valid.",
         "sections": [{"path": "lib.rs", "decisions": 1}]},
        {"title": "the table", "about": "The conversions the newtype serves.",
         "sections": [{"path": "table.rs", "decisions": 2}]}
    ],
    "left_out": [{"what": "the build files", "why": "nothing to decide there"}]
}"#;

const FINDING: &str = r#"{
    "name": "the Celsius newtype",
    "path": "lib.rs", "first": 1, "last": 8,
    "rule": "Invariants live in types.",
    "design": "Celsius::new refuses values below absolute zero and returns Result<Celsius, BelowZero>.",
    "premises": ["new is the only constructor"],
    "questions": []
}"#;

/// A read with no observations.
const SOUND: &str = r#"{"overall": "Sound; nothing to flag."}"#;

fn piece(path: &str, first: u32, last: u32, title: &str) -> String {
    format!(r#"{{"path": "{path}", "first": {first}, "last": {last}, "title": "{title}"}}"#)
}

fn command(line: &str) -> Action {
    Action::Command(line.into())
}

fn said(text: &str) -> Action {
    Action::Said(Remark {
        text: text.into(),
        about: None,
    })
}

fn pick(pane: &str, item: &str, verb: &str) -> Action {
    Action::Picked(Pick {
        pane: pane.into(),
        item: item.into(),
        verb: verb.into(),
    })
}

fn tell(text: &str) -> Vec<Effect> {
    vec![Effect::Tell(text.into())]
}

fn ids(view: &View) -> Vec<&str> {
    view.panes.iter().map(|pane| pane.id.as_str()).collect()
}

fn items(view: &View, pane: &str) -> Vec<host::Item> {
    match view.panes.iter().find(|p| p.id == pane).map(|p| &p.body) {
        Some(Body::Items(outline)) => outline.items.clone(),
        other => panic!("{pane}: items expected, got {other:?}"),
    }
}

#[tokio::test]
async fn describe_offers_the_tools_the_commands_and_the_prompt() -> Outcome {
    let manifest = review().await?.describe().await?;
    assert_eq!(manifest.name, "review");
    assert_eq!(manifest.prompt, include_str!("../../../skill/review.md"));
    let tools: Vec<&str> = manifest.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        tools,
        [
            "propose_plan",
            "show",
            "refer",
            "skip",
            "next_section",
            "feedback",
            "record_finding",
            "amend_finding",
            "check_premise",
            "where_we_are",
            "open_pull_request",
            "second_look",
            "lay",
            "Read",
            "Grep",
            "Glob",
            "git",
            "fetch_page",
            "search_web",
            "outline_file",
            "find_definition",
        ]
    );
    for tool in &manifest.tools {
        assert!(!tool.description.is_empty(), "{}", tool.name);
        assert!(tool.schema.starts_with('{'), "{}", tool.name);
        assert!(tool.schema.contains(r#""type":"object""#), "{}", tool.name);
    }
    let commands: Vec<&str> = manifest.commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        commands,
        [
            "begin",
            "delegate",
            "adopt",
            "reopen",
            "remove",
            "aside",
            "score",
            "answer",
            "batch",
            "dismiss",
            "restore",
            "kind",
            "skim",
            "standard",
            "thorough",
            "dig",
            "back",
            "bookmark",
            "next",
            "synopsis",
            "blind",
            "reveal",
            "challenge",
            "second-look",
            "end"
        ]
    );
    assert_eq!(manifest.builtins, ["Read", "Grep", "Glob"]);
    Ok(())
}

// One short review from the empty plan to the batch document, through the composed component.
#[tokio::test]
async fn a_whole_short_session() -> Outcome {
    let mut skill = review().await?;

    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "planning · batch empty · waiting for the agent's plan"
    );
    assert_eq!(
        view.panes[0].body,
        Body::Prose("The review is waiting for the agent to propose a plan.".into())
    );

    assert_eq!(
        skill.call("propose_plan", PLAN).await?,
        Ok(
            "The plan of 1 part and 2 files awaits the owner's acceptance:\n\
            Part 1, \"the temperatures\":\n\
            1. lib.rs: 24 lines, 2 places planned\n\
            2. table.rs: 100 lines, 1 place planned\n\
            Nothing is left out.\n\
            The owner sees the plan and the synopsis in their own boxes, so do not say them \
            again: give the point on a ◆ line, what is left out, if anything, and why, ask \
            whether to begin, and stop."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "planning · batch empty · a plan of 1 part and 2 files awaits the owner"
    );
    assert_eq!(ids(&view), ["plan", "synopsis", "batch"]);
    assert_eq!(view.panes[1].title, "Synopsis");
    assert_eq!(
        view.panes[1].body,
        Body::Prose(
            "A temperature is a Celsius newtype in lib.rs; table.rs lists the lines it is \
             converted on."
                .into()
        )
    );

    assert_eq!(
        skill.act(command("begin")).await?,
        Ok(tell(
            "[tool] The owner accepted the plan. The walk starts in part 1 of 1, \"the \
             temperatures\": How a temperature is kept and converted. Begin with one line \
             that places this part, then show the first piece of lib.rs, section 1 \
             of 2."
        ))
    );

    assert_eq!(
        skill
            .call("show", &piece("lib.rs", 1, 8, "the Celsius newtype"))
            .await?,
        Ok(
            "The owner now sees \"the Celsius newtype\", lines 1 to 8 of lib.rs. It is piece 1 \
            of this section, where the plan counted 2 places."
                .into()
        )
    );
    assert_eq!(
        skill.call("feedback", SOUND).await?,
        Ok(
            "The feedback box now shows your read of \"the Celsius newtype\": the overall \
             sentence and no observations. Now write the walk-through of the piece to the owner \
             as your message, which they have not had yet: the point on a ◆ line, why on a ∵ \
             line, the steps if it has any, and the depth in folds. Do not mention the read; the \
             owner sees it."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "part 1/1 · file 1/2 · piece 1 · batch empty · the temperatures · lib.rs"
    );
    assert_eq!(ids(&view), ["code", "plan", "feedback", "batch"]);
    assert_eq!(
        view.panes[0].body,
        Body::Code(Excerpt {
            span: Span {
                path: "lib.rs".into(),
                first: 1,
                last: 8
            },
            delta: Delta::Unchanged,
            trail: Vec::new(),
            bookmarks: Vec::new(),
            places: vec![Place {
                first: 1,
                last: 8,
                tone: Tone::Pending,
            }],
        })
    );

    assert_eq!(
        skill
            .call("skip", r#"{"path": "lib.rs", "first": 10, "last": 20}"#)
            .await?,
        Ok("Lines 10 to 20 of lib.rs are skipped as plumbing.".into())
    );
    assert_eq!(
        items(&skill.render().await?, "plan")[1].detail,
        ["24 lines, 2 places planned", "8 lines shown, 11 skipped"]
    );

    assert_eq!(
        skill.call("record_finding", FINDING).await?,
        Ok(
            "Recorded finding 1, \"the Celsius newtype\". It stays open until the owner adopts \
            it in the batch box."
                .into()
        )
    );
    assert_eq!(
        skill
            .call(
                "check_premise",
                r#"{"finding": "the celsius newtype", "premise": 1, "outcome": "holds",
                    "evidence": "lib.rs:5 is the only Self( outside From"}"#
            )
            .await?,
        Ok(
            "Premise 1 of \"the Celsius newtype\" holds: lib.rs:5 is the only Self( outside \
            From."
                .into()
        )
    );
    let batch = items(&skill.render().await?, "batch");
    assert_eq!(batch[0].label, "1. the Celsius newtype");
    assert_eq!(batch[0].tone, Tone::Pending);
    assert_eq!(batch[0].verbs, ["adopt", "open", "remove", "louder"]);

    assert_eq!(
        skill.act(pick("batch", "1", "adopt")).await?,
        Ok(Vec::new())
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "part 1/1 · file 1/2 · piece 1 · batch ✓1 · the temperatures · lib.rs"
    );
    let batch = items(&view, "batch");
    assert_eq!(batch[0].tone, Tone::Settled);
    assert_eq!(batch[0].verbs, ["reopen", "open", "remove", "louder"]);

    assert_eq!(
        skill.act(said("go on")).await?,
        Ok(tell(
            "[tool] The owner adopted \"the Celsius newtype\".\ngo on"
        ))
    );

    assert_eq!(
        skill.call("next_section", "{}").await?,
        Ok(
            "lib.rs is walked. 1 of 2 planned places shown. 5 lines of lib.rs were neither \
             shown nor skipped. Now at table.rs, section 2 of 2: show its first piece."
                .into()
        )
    );
    assert_eq!(
        skill.render().await?.status,
        "part 1/1 · file 2/2 · no piece yet · batch ✓1 · the temperatures · table.rs"
    );

    assert_eq!(
        skill
            .call("show", &piece("table.rs", 1, 10, "the first rows"))
            .await?,
        Ok(
            "The owner now sees \"the first rows\", lines 1 to 10 of table.rs. It is piece 1 \
            of this section, where the plan counted 1 place."
                .into()
        )
    );
    skill.call("feedback", SOUND).await??;
    assert_eq!(
        skill.call("next_section", "{}").await?,
        Ok(
            "table.rs is walked. 90 lines of table.rs were neither shown nor skipped. That was \
             the last section: the walk has finished."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "finished · batch ✓1 · every file walked or delegated"
    );
    assert_eq!(ids(&view), ["plan", "feedback", "batch", "summary"]);
    let tones: Vec<Tone> = items(&view, "plan").into_iter().map(|i| i.tone).collect();
    // The part, its first file, the lines skipped in it and the second file.
    assert_eq!(
        tones,
        [Tone::Settled, Tone::Settled, Tone::Muted, Tone::Settled]
    );

    assert_eq!(
        skill.act(said("thanks")).await?,
        Ok(tell(
            "[tool] The walk has finished: every section is walked or delegated.\nthanks"
        ))
    );

    assert_eq!(
        skill.act(command("batch")).await?,
        Ok(vec![Effect::Keep(Document {
            name: "batch.md".into(),
            text: "WHERE WE ARE: finished · every section walked or delegated · 1 finding, \
                   1 adopted\n\
                   \n\
                   # Synopsis\n\
                   \n\
                   A temperature is a Celsius newtype in lib.rs; table.rs lists the lines it is \
                   converted on.\n\
                   \n\
                   # Coverage\n\
                   \n\
                   ## Parts\n\
                   \n\
                   1. the temperatures: lib.rs (walked), table.rs (walked)\n\
                   \n\
                   ## Left out\n\
                   \n\
                   Nothing was left out.\n\
                   \n\
                   # Review batch\n\
                   \n\
                   ## 1. the Celsius newtype\n\
                   \n\
                   - Status: adopted\n\
                   - Site: lib.rs:1-8\n\
                   - Rule: Invariants live in types.\n\
                   - Design: Celsius::new refuses values below absolute zero and returns \
                   Result<Celsius, BelowZero>.\n\
                   - Premise 1: new is the only constructor (holds: lib.rs:5 is the only Self( \
                   outside From)\n\
                   \n\
                   # Observations\n\
                   \n\
                   No observation is left outside the batch.\n"
                .into(),
        })])
    );
    Ok(())
}

// A plan of two parts with something left out: the walk crosses into the second part, the
// owner delegates that part by pick, and the batch document says what was covered.
#[tokio::test]
async fn two_parts_walked_across_and_one_delegated() -> Outcome {
    let mut skill = review().await?;

    assert_eq!(
        skill.call("propose_plan", PARTS).await?,
        Ok(
            "The plan of 2 parts and 2 files awaits the owner's acceptance:\n\
            Part 1, \"the newtype\":\n\
            1. lib.rs: 24 lines, 1 place planned\n\
            Part 2, \"the table\":\n\
            2. table.rs: 100 lines, 2 places planned\n\
            1 thing is left out.\n\
            The owner sees the plan and the synopsis in their own boxes, so do not say them \
            again: give the point on a ◆ line, what is left out, if anything, and why, ask \
            whether to begin, and stop."
                .into()
        )
    );
    let rows: Vec<(String, String, u8, Vec<String>)> = items(&skill.render().await?, "plan")
        .into_iter()
        .map(|item| (item.id, item.label, item.depth, item.verbs))
        .collect();
    let delegate = || vec!["delegate".to_owned()];
    assert_eq!(
        rows,
        [
            ("part 1".into(), "1. the newtype".into(), 0, delegate()),
            ("1".into(), "lib.rs".into(), 1, delegate()),
            ("part 2".into(), "2. the table".into(), 0, delegate()),
            ("2".into(), "table.rs".into(), 1, delegate()),
            ("left out".into(), "Left out".into(), 0, Vec::new()),
            ("left out 1".into(), "the build files".into(), 1, Vec::new()),
        ]
    );

    assert_eq!(
        skill.act(command("begin")).await?,
        Ok(tell(
            "[tool] The owner accepted the plan. The walk starts in part 1 of 2, \"the \
             newtype\": How a temperature is kept valid. Begin with one line that places \
             this part, then show the first piece of lib.rs, section 1 of 2."
        ))
    );
    assert_eq!(
        skill.render().await?.status,
        "part 1/2 · file 1/2 · no piece yet · batch empty · the newtype · lib.rs"
    );
    skill
        .call("show", &piece("lib.rs", 1, 8, "the Celsius newtype"))
        .await??;
    skill.call("feedback", SOUND).await??;
    skill
        .call("skip", r#"{"path": "lib.rs", "first": 9, "last": 24}"#)
        .await??;

    assert_eq!(
        skill.call("next_section", "{}").await?,
        Ok(
            "lib.rs is walked. Part 1, \"the newtype\", is finished. Now in part 2 of 2, \"the \
             table\": The conversions the newtype serves. Begin with one line that places \
             this part, then show the first piece of table.rs, section 2 of 2."
                .into()
        )
    );
    assert_eq!(
        skill.render().await?.status,
        "part 2/2 · file 2/2 · no piece yet · batch empty · the table · table.rs"
    );

    assert_eq!(
        skill.act(pick("plan", "part 2", "delegate")).await?,
        Ok(tell(
            "[tool] The owner delegated part 2, \"the table\", to you: table.rs. Review them \
             alone against the project's rules, one file per turn: record what you find in each \
             and report on it in a few sentences. The walk has finished: every section is \
             walked or delegated."
        ))
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "finished · batch empty · every file walked or delegated"
    );
    let tones: Vec<Tone> = items(&view, "plan").into_iter().map(|i| i.tone).collect();
    assert_eq!(
        tones,
        [
            Tone::Settled,
            Tone::Settled,
            Tone::Muted,
            Tone::Muted,
            Tone::Muted,
            Tone::Muted,
            Tone::Muted
        ]
    );

    let summary = skill.call("where_we_are", "{}").await??;
    assert!(
        summary.starts_with(
            "Synopsis:\nThe newtype keeps a temperature valid; the table holds the conversions \
             it serves.\n\nfinished · "
        ),
        "{summary}"
    );
    assert!(
        summary.contains(
            "Part 2 of 2, \"the table\", 1 of 1 file done: The conversions the newtype serves.\n\
             2. table.rs (delegated)"
        ),
        "{summary}"
    );
    assert!(
        summary.ends_with(
            "Left out:\nthe build files: nothing to decide there.\n\n\
             Feedback:\n\
             \"the Celsius newtype\" (lib.rs:1-8): Sound; nothing to flag."
        ),
        "{summary}"
    );

    assert_eq!(
        skill.act(command("batch")).await?,
        Ok(vec![Effect::Keep(Document {
            name: "batch.md".into(),
            text: "WHERE WE ARE: finished · every section walked or delegated · no findings\n\
                   \n\
                   # Synopsis\n\
                   \n\
                   The newtype keeps a temperature valid; the table holds the conversions it \
                   serves.\n\
                   \n\
                   # Coverage\n\
                   \n\
                   ## Parts\n\
                   \n\
                   1. the newtype: lib.rs (walked)\n\
                   2. the table: table.rs (delegated)\n\
                   \n\
                   ## Left out\n\
                   \n\
                   - the build files: nothing to decide there.\n\
                   \n\
                   # Review batch\n\
                   \n\
                   The batch is empty.\n\
                   \n\
                   # Observations\n\
                   \n\
                   No observation is left outside the batch.\n"
                .into(),
        })])
    );
    Ok(())
}

#[tokio::test]
async fn a_plan_with_an_untitled_part_is_refused_saying_which() -> Outcome {
    let mut skill = review().await?;
    let untitled = PARTS.replace(r#""title": "the table""#, r#""title": "  ""#);
    assert_eq!(
        skill.call("propose_plan", &untitled).await?,
        Err(
            "Part 2 of the plan has no title. Give every part a short title of a few words and \
             propose the plan again."
                .into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_plan_without_a_synopsis_is_refused_saying_what_belongs_in_one() -> Outcome {
    let mut skill = review().await?;
    let blank = PLAN.replace(
        "A temperature is a Celsius newtype in lib.rs; table.rs lists the lines it is converted on.",
        " ",
    );
    assert_eq!(
        skill.call("propose_plan", &blank).await?,
        Err(
            "The plan has no synopsis. Write in synopsis the big picture a reader needs before \
             the parts: the main things and what each is for, how they fit together, the terms \
             the walk will use, and where each part sits in that picture; then propose the plan \
             again."
                .into()
        )
    );
    let missing = r#"{"parts": [{"title": "t", "about": "a",
                                  "sections": [{"path": "lib.rs", "decisions": 1}]}]}"#;
    assert_eq!(
        skill.call("propose_plan", missing).await?,
        Err(
            "The arguments to propose_plan do not fit its schema: missing field `synopsis`. Call \
             propose_plan again with each field as its schema describes it."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(ids(&view), ["plan"]);
    Ok(())
}

// The agent shows a piece of table.rs, puts lines of lib.rs, already walked, in front of the
// owner for reference, and the next show takes the code pane back; nothing counts as walked.
#[tokio::test]
async fn a_reference_shows_a_walked_file_without_walking_it() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    skill
        .call("show", &piece("lib.rs", 1, 8, "the Celsius newtype"))
        .await??;
    skill.call("next_section", "{}").await??;
    skill
        .call("show", &piece("table.rs", 1, 10, "the first rows"))
        .await??;
    skill.call("feedback", SOUND).await??;
    let before = skill.render().await?;
    let plan = items(&before, "plan");
    assert_eq!(
        before.status,
        "part 1/1 · file 2/2 · piece 1 · batch empty · the temperatures · table.rs"
    );

    assert_eq!(
        skill
            .call("refer", &piece("lib.rs", 10, 14, "the conversion to f64"))
            .await?,
        Ok(
            "The owner now sees \"the conversion to f64\", lines 10 to 14 of lib.rs, for \
             reference; it does not count as walked. The walk's piece, \"the first rows\", is \
             unchanged and comes back with the next show."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "part 1/1 · file 2/2 · reference · batch empty · the temperatures · table.rs"
    );
    assert_eq!(ids(&view), ["code", "plan", "feedback", "batch", "trail"]);
    assert_eq!(view.panes[0].title, "Reference: the conversion to f64");
    assert_eq!(
        view.panes[0].body,
        Body::Code(Excerpt {
            span: Span {
                path: "lib.rs".into(),
                first: 10,
                last: 14
            },
            delta: Delta::Unchanged,
            trail: vec!["the first rows".into(), "the conversion to f64".into()],
            bookmarks: Vec::new(),
            places: vec![Place {
                first: 1,
                last: 8,
                tone: Tone::Settled,
            }],
        })
    );
    assert_eq!(items(&view, "plan"), plan);
    let summary = skill.call("where_we_are", "{}").await??;
    assert!(
        summary.contains(
            "· table.rs · piece 1: the first rows · section 2 of 2 · reference on screen: the \
             conversion to f64 ·"
        ),
        "{summary}"
    );

    assert_eq!(
        skill
            .call("show", &piece("table.rs", 11, 20, "the next rows"))
            .await?,
        Ok(
            "The owner now sees \"the next rows\", lines 11 to 20 of table.rs. It is piece 2 \
            of this section, where the plan counted 1 place."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "part 1/1 · file 2/2 · piece 2 · batch empty · the temperatures · table.rs"
    );
    assert_eq!(view.panes[0].title, "the next rows");
    assert_eq!(
        view.panes[0].body,
        Body::Code(Excerpt {
            span: Span {
                path: "table.rs".into(),
                first: 11,
                last: 20
            },
            delta: Delta::Unchanged,
            trail: Vec::new(),
            bookmarks: Vec::new(),
            places: vec![
                Place {
                    first: 1,
                    last: 10,
                    tone: Tone::Settled,
                },
                Place {
                    first: 11,
                    last: 20,
                    tone: Tone::Pending,
                },
            ],
        })
    );
    assert_eq!(
        items(&view, "plan")[1].detail,
        ["24 lines, 2 places planned", "8 lines shown, 0 skipped"]
    );
    Ok(())
}

#[tokio::test]
async fn a_reference_before_the_owner_begins_is_refused() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    assert_eq!(
        skill
            .call("refer", &piece("lib.rs", 1, 8, "the newtype"))
            .await?,
        Err(
            "The walk has not begun: the owner has not accepted a plan. If you have not \
             proposed one, call propose_plan; otherwise stop and wait for the owner to accept \
             it."
            .into()
        )
    );
    assert_eq!(ids(&skill.render().await?), ["plan", "synopsis", "batch"]);
    Ok(())
}

#[tokio::test]
async fn show_before_the_owner_begins_is_refused() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    assert_eq!(
        skill.call("show", &piece("lib.rs", 1, 8, "x")).await?,
        Err(
            "The walk has not begun: the owner has not accepted a plan. If you have not \
             proposed one, call propose_plan; otherwise stop and wait for the owner to accept \
             it."
            .into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn a_piece_over_the_limit_is_refused() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("delegate 1")).await??;
    skill.act(command("begin")).await??;
    assert_eq!(
        skill
            .call("show", &piece("table.rs", 1, 90, "all rows"))
            .await?,
        Err(
            "That piece is too long: a piece may span at most 80 lines. Show one function or \
             one type, and name plumbing with skip."
                .into()
        )
    );
    assert_eq!(skill.render().await?.panes.len(), 3);
    Ok(())
}

#[tokio::test]
async fn adopt_with_an_unanswered_question_is_refused() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    let asking = FINDING.replace(r#""questions": []"#, r#""questions": ["Clamp or refuse?"]"#);
    skill.call("record_finding", &asking).await??;
    assert_eq!(
        skill.act(pick("batch", "1", "adopt")).await?,
        Err(
            "It cannot be adopted while a question is unanswered: \"Clamp or refuse?\". \
             Select the question under the finding in the batch box and press RET to answer \
             it, or use the answer command."
                .into()
        )
    );
    skill
        .act(command("answer \"the Celsius newtype\" 1 refuse"))
        .await??;
    assert_eq!(
        skill.act(pick("batch", "1", "adopt")).await?,
        Ok(Vec::new())
    );
    Ok(())
}

// The adopt command runs what the pick runs: the same refusal, the same status, the same news.
#[tokio::test]
async fn adopt_by_command_behaves_as_the_pick() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    let asking = FINDING.replace(r#""questions": []"#, r#""questions": ["Clamp or refuse?"]"#);
    skill.call("record_finding", &asking).await??;
    assert_eq!(
        skill.act(command("adopt 1")).await?,
        Err(
            "It cannot be adopted while a question is unanswered: \"Clamp or refuse?\". \
             Select the question under the finding in the batch box and press RET to answer \
             it, or use the answer command."
                .into()
        )
    );
    skill
        .act(command("answer \"the Celsius newtype\" 1 refuse"))
        .await??;
    assert_eq!(
        skill.act(command("adopt \"the celsius newtype\"")).await?,
        Ok(Vec::new())
    );
    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "part 1/1 · file 1/2 · no piece yet · batch ✓1 · the temperatures · lib.rs"
    );
    assert_eq!(
        items(&view, "batch")[0].verbs,
        ["reopen", "open", "remove", "louder"]
    );
    assert_eq!(
        skill.act(command("adopt 1")).await?,
        Err(
            "That item does not offer \"adopt\" now; it offers reopen, open, remove, louder."
                .into()
        )
    );
    skill.act(command("reopen 1")).await??;
    assert_eq!(
        skill.act(said("go on")).await?,
        Ok(tell(
            "[tool] The owner answered question 1 of \"the Celsius newtype\": refuse.\n\
             [tool] The owner adopted \"the Celsius newtype\".\n\
             [tool] The owner reopened \"the Celsius newtype\".\n\
             go on"
        ))
    );
    Ok(())
}

/// A finding whose two questions the owner answers in the batch box.
fn asking() -> String {
    FINDING.replace(
        r#""questions": []"#,
        r#""questions": ["Clamp or refuse?", "Name the error BelowZero?"]"#,
    )
}

// Each question is a row under its finding; picking answer on one drafts the command for it, and
// the drafted line with the answer typed after it answers it.
#[tokio::test]
async fn a_question_is_answered_from_its_row() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    assert_eq!(
        skill.call("record_finding", &asking()).await?,
        Ok(
            "Recorded finding 1, \"the Celsius newtype\". It stays open until the owner adopts \
             it in the batch box. It has 2 unanswered questions, which the owner answers on \
             their rows in the batch box."
                .into()
        )
    );
    let row = |item: &host::Item| {
        (
            item.id.clone(),
            item.label.clone(),
            item.depth,
            item.tone,
            item.verbs.clone(),
        )
    };
    let batch = items(&skill.render().await?, "batch");
    assert_eq!(
        batch.iter().map(row).collect::<Vec<_>>(),
        [
            (
                "1".into(),
                "1. the Celsius newtype · 2?".into(),
                0,
                Tone::Pending,
                ["adopt", "open", "remove", "louder"]
                    .map(String::from)
                    .to_vec()
            ),
            (
                "1 question 1".into(),
                "Clamp or refuse?".into(),
                1,
                Tone::Pending,
                vec!["answer".into()]
            ),
            (
                "1 question 2".into(),
                "Name the error BelowZero?".into(),
                1,
                Tone::Pending,
                vec!["answer".into()]
            ),
        ]
    );
    assert!(
        !batch[0].detail.iter().any(|line| line.contains("Clamp")),
        "{:?}",
        batch[0].detail
    );

    let drafted = skill.act(pick("batch", "1 question 2", "answer")).await?;
    assert_eq!(drafted, Ok(vec![Effect::Draft("answer 1 2 ".into())]));
    skill.act(command("answer 1 2 yes, BelowZero")).await??;
    let batch = items(&skill.render().await?, "batch");
    assert_eq!(batch[0].label, "1. the Celsius newtype · 1?");
    assert_eq!(batch[2].tone, Tone::Settled);
    assert_eq!(batch[2].detail, ["→ yes, BelowZero"]);

    assert_eq!(
        skill.act(pick("batch", "1", "adopt")).await?,
        Err(
            "It cannot be adopted while a question is unanswered: \"Clamp or refuse?\". \
             Select the question under the finding in the batch box and press RET to answer \
             it, or use the answer command."
                .into()
        )
    );
    skill.act(command("answer refuse")).await??;
    let batch = items(&skill.render().await?, "batch");
    assert_eq!(batch[0].label, "1. the Celsius newtype");
    assert_eq!(
        skill.act(pick("batch", "1", "adopt")).await?,
        Ok(Vec::new())
    );
    assert_eq!(
        skill.act(said("go on")).await?,
        Ok(tell(
            "[tool] The owner answered question 2 of \"the Celsius newtype\": yes, BelowZero.\n\
             [tool] The owner answered question 1 of \"the Celsius newtype\": refuse.\n\
             [tool] The owner adopted \"the Celsius newtype\".\n\
             go on"
        ))
    );
    Ok(())
}

// A session recorded before questions had rows of their own holds picks and commands of these
// exact shapes, as they stand in its log; they are accepted, do what they did, and replay.
#[tokio::test]
async fn the_shapes_a_session_in_progress_recorded_still_replay() -> Outcome {
    let recorded = |line: &str| serde_json::from_str::<Action>(line);
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    assert!(matches!(
        skill
            .act(recorded(r#"{"Command":"begin"}"#)?)
            .await?
            .as_deref(),
        Ok([Effect::Tell(_)])
    ));
    let one = FINDING.replace(r#""questions": []"#, r#""questions": ["Clamp or refuse?"]"#);
    skill.call("record_finding", &one).await??;
    let two = asking().replace("the Celsius newtype", "the error type");
    skill.call("record_finding", &two).await??;
    assert_eq!(
        skill
            .act(recorded(
                r#"{"Command":"answer 1 1 Yes, keep it and check it"}"#
            )?)
            .await?,
        Ok(Vec::new())
    );
    assert_eq!(
        skill
            .act(recorded(
                r#"{"Picked":{"pane":"batch","item":"1","verb":"adopt"}}"#
            )?)
            .await?,
        Ok(Vec::new())
    );
    assert_eq!(
        skill
            .act(recorded(
                r#"{"Picked":{"pane":"batch","item":"1","verb":"reopen"}}"#
            )?)
            .await?,
        Ok(Vec::new())
    );
    assert_eq!(
        skill
            .act(recorded(
                r#"{"Picked":{"pane":"batch","item":"2","verb":"open"}}"#
            )?)
            .await?,
        Ok(vec![Effect::Edit(Span {
            path: "lib.rs".into(),
            first: 1,
            last: 8
        })])
    );
    skill
        .act(recorded(r#"{"Command":"answer 2 2 no"}"#)?)
        .await??;
    let batch = items(&skill.render().await?, "batch");
    assert_eq!(batch[0].label, "1. the Celsius newtype");
    assert_eq!(batch[0].tone, Tone::Pending);
    assert_eq!(batch[1].detail, ["→ Yes, keep it and check it"]);
    assert_eq!(batch[2].label, "2. the error type · 1?");

    let log = skill.log()?;
    for shape in [
        r#"{"Picked":{"pane":"batch","item":"1","verb":"adopt"}}"#,
        r#"{"Command":"answer 1 1 Yes, keep it and check it"}"#,
        r#"{"Command":"begin"}"#,
    ] {
        assert!(log.contains(shape), "{shape} is not in the log:\n{log}");
    }
    let mut skill = skill.reopen().await?;
    assert_eq!(items(&skill.render().await?, "batch"), batch);
    Ok(())
}

#[tokio::test]
async fn a_path_outside_the_workspace_is_refused() -> Outcome {
    let mut skill = review().await?;
    assert_eq!(
        skill
            .call(
                "propose_plan",
                r#"{"synopsis": "s", "parts": [{"title": "t", "about": "a",
                               "sections": [{"path": "../review.rs", "decisions": 1}]}]}"#
            )
            .await?,
        Err(
            "The owner has not let you have ../review.rs; a call of Read on it asks them to. \
             Check the path with Glob and propose the plan again; paths are relative to the workspace root."
                .into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn malformed_arguments_name_the_field() -> Outcome {
    let mut skill = review().await?;
    assert_eq!(
        skill
            .call(
                "propose_plan",
                r#"{"synopsis": "s",
                    "parts": [{"title": "t", "about": "a", "sections": [{"decisions": 1}]}]}"#
            )
            .await?,
        Err(
            "The arguments to propose_plan do not fit its schema: parts[0].sections[0]: missing \
             field `path`. Call propose_plan again with each field as its schema describes it."
                .into()
        )
    );
    assert_eq!(
        skill
            .call(
                "propose_plan",
                r#"{"synopsis": "s",
                    "parts": [{"title": "t", "about": "a", "sections": [{"path": "lib.rs"}]}]}"#
            )
            .await?,
        Err(
            "The plan names no place in lib.rs. Give in places each place of it you picked for \
             the owner, or name the file in left_out with the reason."
                .into()
        )
    );
    Ok(())
}

#[tokio::test]
async fn open_hands_the_editor_the_site() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    skill.call("record_finding", FINDING).await??;
    assert_eq!(
        skill.act(pick("batch", "1", "open")).await?,
        Ok(vec![Effect::Edit(Span {
            path: "lib.rs".into(),
            first: 1,
            last: 8
        })])
    );
    Ok(())
}

/// Runs git to set a repository up, apart from the owner's configuration.
fn setup(root: &Path, args: &[&str]) -> Fallible<String> {
    let output = Command::new("git")
        .current_dir(root)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Quack")
        .env("GIT_AUTHOR_EMAIL", "quack@example.com")
        .env("GIT_COMMITTER_NAME", "Quack")
        .env("GIT_COMMITTER_EMAIL", "quack@example.com")
        .args(["-c", "commit.gpgSign=false"])
        .args(args)
        .output()?;
    assert!(output.status.success(), "{args:?}: {output:?}");
    Ok(String::from_utf8(output.stdout)?)
}

fn git(args: &[&str]) -> String {
    serde_json::json!({ "args": args }).to_string()
}

/// A repository on `main` whose second commit adds a line to lib.rs and adds new.rs; the id of
/// its first commit.
fn repository(root: &Path) -> Fallible<String> {
    setup(root, &["init", "-q", "-b", "main"])?;
    fs::write(root.join("lib.rs"), "fn one() {}\n")?;
    setup(root, &["add", "."])?;
    setup(root, &["commit", "-q", "-m", "first"])?;
    let base = setup(root, &["rev-parse", "HEAD"])?;
    fs::write(root.join("lib.rs"), "fn one() {}\nfn two() {}\n")?;
    fs::write(root.join("new.rs"), "fn three() {}\n")?;
    setup(root, &["add", "."])?;
    setup(root, &["commit", "-q", "-m", "second"])?;
    Ok(base.trim().to_owned())
}

const NOT_A_REPOSITORY: &str = "The workspace is not in a git repository, so it has no history to \
    read. Say so to the owner, and review the files they named directly with Read, Grep and Glob.";

// The agent reads a change through git while planning, and a writing command is refused.
#[tokio::test]
async fn git_reads_the_history_and_refuses_to_write() -> Outcome {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let base = repository(root)?;
    let base = base.as_str();
    let mut skill = Review::over(root).await?;

    assert_eq!(
        skill
            .call("git", &git(&["diff", "--name-status", base, "HEAD"]))
            .await?,
        Ok("M\tlib.rs\nA\tnew.rs\n".into())
    );
    let diff = skill
        .call("git", &git(&["diff", base, "HEAD", "--", "lib.rs"]))
        .await??;
    assert!(diff.contains("\n fn one() {}\n+fn two() {}\n"), "{diff}");
    assert_eq!(
        skill
            .call("git", &git(&["log", "--format=%s", "--", "new.rs"]))
            .await?,
        Ok("second\n".into())
    );

    let refused = skill.call("git", &git(&["checkout", base])).await?;
    let refused = refused.expect_err("checkout ran");
    assert!(
        refused.starts_with(
            "The git tool refused it: git checkout is not a command that only reads, so it \
             does not run here."
        ),
        "{refused}"
    );
    assert!(
        refused.ends_with(
            "The tool only reads; the owner makes any change to the repository themselves."
        ),
        "{refused}"
    );
    assert_eq!(
        setup(root, &["rev-parse", "HEAD"])?,
        setup(root, &["rev-parse", "main"])?
    );
    assert_eq!(setup(root, &["status", "--porcelain"])?, "");
    Ok(())
}

#[tokio::test]
async fn git_outside_a_repository_says_to_review_the_files_directly() -> Outcome {
    let dir = tempfile::tempdir()?;
    let mut skill = Review::over(dir.path()).await?;
    assert_eq!(
        skill.call("git", &git(&["status"])).await?,
        Err(NOT_A_REPOSITORY.into())
    );
    Ok(())
}

// What the review read is in its log, so a resume replays it whatever became of the repository,
// and the events after the resume read the repository as it is now.
#[tokio::test]
async fn a_resume_does_not_read_the_changed_repository() -> Outcome {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("repository");
    fs::create_dir(&root)?;
    let base = repository(&root)?;
    let mut skill = Review::over(&root).await?;
    let plan = r#"{"synopsis": "lib.rs gains a function and new.rs a third.",
                   "parts": [{"title": "the change", "about": "Two functions and a file.",
                              "sections": [
        {"path": "lib.rs", "decisions": 1},
        {"path": "new.rs", "decisions": 1}
    ]}]}"#;
    skill.call("propose_plan", plan).await??;
    let diff = skill.call("git", &git(&["diff", &base, "HEAD"])).await??;
    skill.act(command("begin")).await??;
    skill
        .call("show", &piece("lib.rs", 1, 2, "the two functions"))
        .await??;
    skill
        .call("git", &git(&["show", "--stat", "HEAD"]))
        .await??;
    let before = skill.render().await?;
    assert!(diff.starts_with("diff --git a/lib.rs b/lib.rs\n"), "{diff}");
    assert!(
        skill.log()?.contains(&format!(
            r#"{{"git":{{"args":["diff","{base}","HEAD"],"returned":{{"Ok":{}}}}}}}"#,
            serde_json::to_string(&diff)?
        )),
        "{}",
        skill.log()?
    );

    fs::remove_file(root.join("new.rs"))?;
    fs::write(
        root.join("lib.rs"),
        "fn one() {}\nfn two() {}\nfn four() {}\n",
    )?;
    setup(&root, &["commit", "-q", "-a", "-m", "third"])?;
    setup(&root, &["checkout", "-q", "-b", "elsewhere", &base])?;
    fs::remove_dir_all(root.join(".git"))?;
    let mut skill = skill.reopen().await?;
    assert_eq!(skill.render().await?, before);
    assert_eq!(
        skill.call("git", &git(&["log", "-1"])).await?,
        Err(NOT_A_REPOSITORY.into())
    );

    fs::remove_dir_all(&root)?;
    let mut skill = skill.reopen().await?;
    assert_eq!(skill.render().await?, before);
    Ok(())
}

// The agent's scores and the owner's are in the log like the rest: a session opened again lists
// the same findings in the same order, with the same scores.
#[tokio::test]
async fn scores_and_their_order_replay() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    let scored = |name: &str, score: &str| {
        FINDING
            .replace("the Celsius newtype", name)
            .replacen('{', &format!("{{{score},"), 1)
    };
    let loud = r#""score": "must-fix", "score_reason": "A write is lost.""#;
    for (name, score) in [
        ("quiet", r#""score": "optional""#),
        ("small", r#""score": "minor""#),
        ("loud", loud),
    ] {
        skill.call("record_finding", &scored(name, score)).await??;
    }
    skill.act(command("score 1 5")).await??;
    skill.act(pick("batch", "3", "softer")).await??;
    let view = skill.render().await?;
    let listed: Vec<_> = items(&view, "batch")
        .into_iter()
        .map(|item| (item.id, item.score))
        .collect();
    assert_eq!(
        listed,
        [
            ("1".into(), Some(Score::MustFix)),
            ("3".into(), Some(Score::Important)),
            ("2".into(), Some(Score::Minor)),
        ]
    );
    let mut skill = skill.reopen().await?;
    assert_eq!(skill.render().await?, view);
    Ok(())
}

// The owner digs into a name one place defines: git finds it, in a file not yet committed too,
// and it is on screen with no word to the agent; a name two places define goes to the agent.
#[tokio::test]
async fn a_dig_is_settled_by_a_search_of_the_repository_and_replays_without_it() -> Outcome {
    let dir = tempfile::tempdir()?;
    let root = dir.path().to_path_buf();
    repository(&root)?;
    let more = "fn one() {}\n\npub fn four(x: u8) -> u8 {\n    x + 1\n}\n\nfn five() {}\n";
    fs::write(root.join("more.rs"), more)?;
    let mut skill = Review::over(&root).await?;
    let plan = r#"{"synopsis": "lib.rs gains a function and new.rs a third.",
                   "parts": [{"title": "the change", "about": "Two functions and a file.",
                              "sections": [
        {"path": "lib.rs", "decisions": 1},
        {"path": "new.rs", "decisions": 1}
    ]}]}"#;
    skill.call("propose_plan", plan).await??;
    skill.act(command("begin")).await??;
    skill
        .call("show", &piece("lib.rs", 1, 2, "the two functions"))
        .await??;

    assert_eq!(skill.act(command("dig four")).await?, Ok(Vec::new()));
    let view = skill.render().await?;
    let Body::Code(excerpt) = &view.panes[0].body else {
        panic!("{view:?}");
    };
    let found = Span {
        path: "more.rs".into(),
        first: 3,
        last: 5,
    };
    assert_eq!(excerpt.span, found);
    assert_eq!(excerpt.trail, ["the two functions", "four"]);

    let told = skill.act(command("dig one")).await??;
    let [Effect::Ask(told)] = &told[..] else {
        panic!("{told:?}");
    };
    assert!(
        told.contains("found definitions of that name at lib.rs:1 and more.rs:1;"),
        "{told}"
    );

    fs::remove_dir_all(&root)?;
    let mut skill = skill.reopen().await?;
    assert_eq!(skill.render().await?, view);
    Ok(())
}

/// The code pane's file and what changed in it.
fn delta(view: &View) -> (&str, &Delta) {
    match &view.panes[0].body {
        Body::Code(excerpt) => (&excerpt.span.path, &excerpt.delta),
        other => panic!("no code is shown but {other:?}"),
    }
}

// A branch's change is marked against where it left main, not against what main became; work not
// committed and a file not tracked count, a deleted file is shown as it was, and a resumed
// session marks the same without the repository.
#[tokio::test]
async fn a_change_is_marked_from_where_it_left_its_base_and_replays_without_the_repository()
-> Outcome {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("repository");
    fs::create_dir(&root)?;
    setup(&root, &["init", "-q", "-b", "main"])?;
    fs::write(root.join("a.rs"), "one\ntwo\nthree\nfour\n")?;
    fs::write(root.join("old.rs"), "x\n-y\n")?;
    setup(&root, &["add", "."])?;
    setup(&root, &["commit", "-q", "-m", "first"])?;
    setup(&root, &["checkout", "-q", "-b", "topic"])?;
    fs::write(root.join("a.rs"), "one\n2\n2.5\nthree\nfour\n")?;
    fs::write(root.join("made.rs"), "new\n")?;
    setup(&root, &["rm", "-q", "old.rs"])?;
    setup(&root, &["add", "."])?;
    setup(&root, &["commit", "-q", "-m", "second"])?;
    setup(&root, &["checkout", "-q", "main"])?;
    fs::write(root.join("a.rs"), "main moved on\none\ntwo\nthree\nfour\n")?;
    setup(&root, &["commit", "-q", "-a", "-m", "third"])?;
    setup(&root, &["checkout", "-q", "topic"])?;
    fs::write(root.join("a.rs"), "one\n2\n2.5\nthree\n")?;
    fs::write(root.join("untracked.rs"), "newer\n")?;

    let mut skill = Review::over(&root).await?;
    let plan = r#"{"synopsis": "It.", "compared_with": "main", "parts": [{"title": "all",
                   "about": "It.", "sections": [{"path": "a.rs", "decisions": 1}]}]}"#;
    let planned = skill.call("propose_plan", plan).await??;
    assert!(
        planned.contains(
            "\nThe lines changed since main are marked for the owner, with the lines they replaced."
        ),
        "{planned}"
    );
    skill.act(command("begin")).await??;
    skill
        .call("show", &piece("a.rs", 1, 4, "the numbers"))
        .await??;
    let hunk = |first, added, removed: &str| Hunk {
        first,
        added,
        removed: vec![removed.into()],
    };
    let edited = Delta::Edited(vec![hunk(2, 2, "two"), hunk(5, 0, "four")]);
    assert_eq!(delta(&skill.render().await?), ("a.rs", &edited));
    for (path, expected) in [
        ("made.rs", Delta::Created),
        ("untracked.rs", Delta::Created),
        ("old.rs", Delta::Deleted(vec!["x".into(), "-y".into()])),
    ] {
        skill.call("refer", &piece(path, 1, 1, "another")).await??;
        assert_eq!(delta(&skill.render().await?), (path, &expected));
    }
    let missing = skill.call("refer", &piece("no.rs", 1, 1, "none")).await?;
    assert!(missing.is_err(), "{missing:?}");

    let before = skill.render().await?;
    fs::remove_dir_all(&root)?;
    let mut skill = skill.reopen().await?;
    assert_eq!(skill.render().await?, before);
    Ok(())
}

/// The agent's read of the Celsius newtype: a concern and a recommendation.
const READ: &str = r#"{
    "overall": "A thin newtype over f64 that does not yet keep any rule of its own.",
    "observations": [
        {"first": 5, "last": 7, "kind": "concern",
         "text": "new accepts any f64, so a temperature below absolute zero can be built."},
        {"first": 5, "last": 7, "kind": "recommendation",
         "text": "Make new refuse values below absolute zero and return a Result."}
    ]
}"#;

// The agent reads a piece; the owner confirms its recommendation, which the agent records as a
// finding, and dismisses its concern with a reason the agent hears with the next remark; a
// piece the agent gives no read of is named in the reply of the show after it.
#[tokio::test]
async fn the_agents_read_reaches_the_feedback_box_and_its_recommendation_the_batch() -> Outcome {
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(command("begin")).await??;
    skill
        .call("show", &piece("lib.rs", 1, 8, "the Celsius newtype"))
        .await??;
    let view = skill.render().await?;
    assert_eq!(
        view.panes[2].body,
        Body::Prose(
            "The agent's read of the piece on screen shows here: what it makes of the piece, and \
             its observations, which you may batch, dismiss or open."
                .into()
        )
    );

    assert_eq!(
        skill.call("feedback", READ).await?,
        Ok(
            "The feedback box now shows your read of \"the Celsius newtype\": the overall \
             sentence, observation 1 (a concern) and observation 2 (a recommendation). The owner \
             confirms or dismisses each recommendation there, and you will be told when they \
             confirm one. Now write the walk-through of the piece to the owner as your message, \
             which they have not had yet: the point on a ◆ line, why on a ∵ line, the steps if \
             it has any, and the depth in folds. Do not mention the read; the owner sees it."
                .into()
        )
    );
    let view = skill.render().await?;
    assert_eq!(ids(&view), ["code", "plan", "feedback", "batch"]);
    assert_eq!(view.panes[2].title, "Feedback");
    let rows: Vec<(String, String, u8, Tone, Vec<String>)> = items(&view, "feedback")
        .into_iter()
        .map(|item| (item.id, item.label, item.depth, item.tone, item.verbs))
        .collect();
    let verbs = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (
                "read lib.rs:1-8".into(),
                "◆ A thin newtype over f64 that does not yet keep any rule of its own.".into(),
                0,
                Tone::Plain,
                verbs(&[])
            ),
            (
                "1".into(),
                "1 ▲ new accepts any f64, so a temperature below absolute zero can be \
                 built."
                    .into(),
                1,
                Tone::Plain,
                verbs(&["dismiss", "open", "challenge"])
            ),
            (
                "2".into(),
                "2 → Make new refuse values below absolute zero and return a \
                 Result."
                    .into(),
                1,
                Tone::Pending,
                verbs(&["batch", "dismiss", "open", "challenge"])
            ),
        ]
    );
    assert_eq!(
        items(&view, "feedback")[0].detail,
        ["the Celsius newtype, lib.rs:1-8"]
    );

    assert_eq!(
        skill.act(pick("feedback", "2", "batch")).await?,
        Ok(tell(
            "[tool] The owner confirmed your recommendation 2, \"Make new refuse values below \
             absolute zero and return a Result.\", for the batch. Design it in full and record \
             it with record_finding, naming observation 2."
        ))
    );
    let from = FINDING.replace(r#""questions": []"#, r#""questions": [], "observation": 2"#);
    assert_eq!(
        skill.call("record_finding", &from).await?,
        Ok(
            "Recorded finding 1, \"the Celsius newtype\". It comes from your recommendation 2, \
             which the feedback box now marks as recorded. It stays open until the owner adopts \
             it in the batch box."
                .into()
        )
    );
    let view = skill.render().await?;
    let feedback = items(&view, "feedback");
    assert_eq!(
        feedback[2].label,
        "2 → Make new refuse values below absolute zero and return a Result. → finding 1"
    );
    assert_eq!(feedback[2].tone, Tone::Settled);
    assert_eq!(feedback[2].verbs, ["open"]);
    assert_eq!(items(&view, "batch")[0].label, "1. the Celsius newtype");

    assert_eq!(
        skill
            .act(command(
                "dismiss 1 the parser upstream already refuses those"
            ))
            .await?,
        Ok(Vec::new())
    );
    let feedback = items(&skill.render().await?, "feedback");
    assert_eq!(feedback[2].id, "1");
    assert_eq!(feedback[2].tone, Tone::Muted);
    assert_eq!(feedback[2].verbs, ["restore", "open"]);
    assert_eq!(
        skill.act(pick("feedback", "1", "open")).await?,
        Ok(vec![Effect::Edit(Span {
            path: "lib.rs".into(),
            first: 5,
            last: 7
        })])
    );
    assert_eq!(
        skill.act(said("go on")).await?,
        Ok(tell(
            "[tool] The owner dismissed your observation 1, a concern: \"new accepts any f64, so \
             a temperature below absolute zero can be built.\" Their reason: the parser upstream \
             already refuses those. Take it as guidance for the rest of the review.\ngo on"
        ))
    );

    skill
        .call("show", &piece("lib.rs", 10, 14, "the conversion to f64"))
        .await??;
    assert_eq!(
        skill
            .call("show", &piece("lib.rs", 16, 20, "the display"))
            .await?,
        Ok(
            "The owner now sees \"the display\", lines 16 to 20 of lib.rs. It is piece 3 of this \
             section, where the plan counted 2 places. You gave no read of the previous piece, \
             \"the conversion to f64\". Give your read of each piece with feedback before you go \
             on from it."
                .into()
        )
    );
    let summary = skill.call("where_we_are", "{}").await??;
    assert!(
        summary.ends_with(
            "Shown without a read: \"the conversion to f64\" (lib.rs:10-14) and \"the display\" \
             (lib.rs:16-20)."
        ),
        "{summary}"
    );

    // The pane holds only the read of the piece on screen, and an earlier read survives reopening.
    let view = skill.render().await?;
    assert!(matches!(&view.panes[2].body, Body::Prose(_)));
    let mut skill = skill.reopen().await?;
    skill
        .call("show", &piece("lib.rs", 1, 8, "the Celsius newtype"))
        .await??;
    assert_eq!(items(&skill.render().await?, "feedback"), feedback);
    Ok(())
}

// A session recorded before the feedback tool existed holds shows with no read between them,
// findings the agent recorded on its own, picks, answers and moves of the walk, in the shapes
// its log has. Each is accepted as it was, and the walk and the batch end where they did.
#[tokio::test]
async fn a_session_recorded_without_reads_replays_to_the_same_walk_and_batch() -> Outcome {
    let recorded = |line: &str| serde_json::from_str::<Action>(line);
    let mut skill = review().await?;
    skill.call("propose_plan", PLAN).await??;
    skill.act(recorded(r#"{"Command":"begin"}"#)?).await??;
    for (first, last, title) in [(1, 8, "the newtype"), (10, 14, "the conversion")] {
        let shown = skill
            .call("show", &piece("lib.rs", first, last, title))
            .await?;
        assert!(shown.is_ok(), "{shown:?}");
    }
    skill
        .call("skip", r#"{"path": "lib.rs", "first": 15, "last": 24}"#)
        .await??;
    skill.call("record_finding", &asking()).await??;
    let two = FINDING.replace("the Celsius newtype", "the conversion");
    skill.call("record_finding", &two).await??;
    skill
        .call(
            "check_premise",
            r#"{"finding": "the conversion", "premise": 1, "outcome": "holds",
                "evidence": "lib.rs:5"}"#,
        )
        .await??;
    skill
        .act(recorded(r#"{"Command":"answer 1 1 refuse"}"#)?)
        .await??;
    skill
        .act(recorded(
            r#"{"Picked":{"pane":"batch","item":"1 question 2","verb":"answer"}}"#,
        )?)
        .await??;
    skill
        .act(recorded(r#"{"Command":"answer 1 2 yes"}"#)?)
        .await??;
    assert_eq!(
        skill
            .act(recorded(
                r#"{"Picked":{"pane":"batch","item":"1","verb":"adopt"}}"#
            )?)
            .await?,
        Ok(Vec::new())
    );
    skill
        .act(recorded(r#"{"Command":"aside 2 not now"}"#)?)
        .await??;
    let moved = skill.call("next_section", "{}").await?;
    assert!(
        moved
            .as_deref()
            .is_ok_and(|text| text.starts_with("lib.rs is walked.")),
        "{moved:?}"
    );
    skill
        .call("show", &piece("table.rs", 1, 10, "the first rows"))
        .await??;
    skill
        .call(
            "amend_finding",
            &two.replace(r#""name""#, r#""finding": "the conversion", "name""#),
        )
        .await??;
    skill.act(recorded(r#"{"Command":"batch"}"#)?).await??;

    let view = skill.render().await?;
    assert_eq!(
        view.status,
        "part 1/1 · file 2/2 · piece 1 · batch ✓1 –1 · the temperatures · table.rs"
    );
    let plan: Vec<(String, Tone)> = items(&view, "plan")
        .into_iter()
        .map(|item| (item.label, item.tone))
        .collect();
    assert_eq!(
        plan,
        [
            ("1. the temperatures".to_owned(), Tone::Plain),
            ("lib.rs".to_owned(), Tone::Settled),
            ("Lines 15 to 24, skipped.".to_owned(), Tone::Muted),
            ("table.rs".to_owned(), Tone::Pending),
        ]
    );
    let batch: Vec<(String, Tone)> = items(&view, "batch")
        .into_iter()
        .map(|item| (item.label, item.tone))
        .collect();
    assert_eq!(
        batch,
        [
            ("1. the Celsius newtype".to_owned(), Tone::Settled),
            ("Clamp or refuse?".to_owned(), Tone::Settled),
            ("Name the error BelowZero?".to_owned(), Tone::Settled),
            ("2. the conversion".to_owned(), Tone::Muted),
        ]
    );
    assert_eq!(
        items(&view, "plan")[1].detail,
        ["24 lines, 2 places planned", "13 lines shown, 10 skipped"]
    );

    let mut skill = skill.reopen().await?;
    let again = skill.render().await?;
    assert_eq!(again.status, view.status);
    for pane in ["plan", "batch"] {
        assert_eq!(items(&again, pane), items(&view, pane), "{pane}");
    }
    Ok(())
}

/// Opens a real pull request of a small public repository: GitHub is asked through `gh`, the
/// head is fetched and checked out, and a reopened session replays it without either.
#[tokio::test]
#[ignore = "reaches GitHub with gh and git"]
async fn a_pull_request_is_opened_from_github_and_replays_without_it() -> Outcome {
    let dir = tempfile::tempdir()?;
    let cloned = Command::new("git")
        .current_dir(dir.path())
        .args(["clone", "--quiet", "--depth", "1"])
        .args(["https://github.com/octocat/Hello-World.git", "clone"])
        .status()?;
    assert!(cloned.success());
    let clone = dir.path().join("clone");
    let mut review = Review::over(&clone).await?;
    let reply = review
        .call("open_pull_request", r##"{"reference": "#1"}"##)
        .await?
        .map_err(|refusal| format!("refused: {refusal}"))?;
    println!("{reply}");
    assert!(reply.starts_with("Pull request #1 by "), "{reply}");
    assert!(
        reply.contains("Its code is checked out in .quack/changes/pull-1."),
        "{reply}"
    );
    assert!(clone.join(".quack/changes/pull-1/README").exists());
    let status = Command::new("git")
        .current_dir(&clone)
        .args(["status", "--porcelain"])
        .output()?;
    assert_eq!(String::from_utf8_lossy(&status.stdout), "");
    let lines = review
        .call(
            "git",
            r#"{"args": ["ls-tree", "--name-only", "FETCH_HEAD"]}"#,
        )
        .await?;
    assert!(lines.is_ok(), "{lines:?}");
    let log = review.log()?;
    assert!(
        log.contains(r#""get""#) && log.contains(r#""checkout""#),
        "{log}"
    );

    // With the checkout gone, a reopened session still knows the pull request from its log.
    fs::remove_dir_all(clone.join(".quack"))?;
    let mut review = review.reopen().await?;
    let summary = review.call("where_we_are", "{}").await?.unwrap_or_default();
    assert!(
        summary.contains("The pull request under review:\nPull request #1 by "),
        "{summary}"
    );
    Ok(())
}
