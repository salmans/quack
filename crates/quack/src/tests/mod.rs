//! The core driven with no terminal: a scripted or live agent, a real session over the composed
//! `review.wasm` (built by `just components`), and the screen drawn to ratatui's test backend.

mod aiding;
mod arranging;
mod changing;
mod check;
mod evals;
mod following;
mod handover;
mod live;
mod notes;
mod permitting;
mod review;
mod settings;

use std::path::{Path, PathBuf};
use std::time::Duration;

use agent::{Agent, Cost, Event, Outcome, Script, TurnEnd, Usage};
use host::Runtime;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tempfile::TempDir;
use tokio::sync::{mpsc, oneshot};

use crate::arrangement::Place;
use crate::component::Component;
use crate::core::{Call, Core, Flow, Input, Opening, Summons};
use crate::editor::Editor;
use crate::failure::Failure;
use crate::follow::{self, Address, Choice, Follower, Found, Kind, Known, Server};
use crate::notes::Notes;
use crate::store::Store;
use crate::talk::Talk;

pub(super) const WIDTH: u16 = 100;
pub(super) const HEIGHT: u16 = 40;

/// The fixture the reviews read: lib.rs of 24 lines, scale.rs of 29, and a CLAUDE.md.
pub(super) fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixture")
}

pub(super) fn component() -> Component {
    let wasm = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/quack/review.wasm");
    Component::locate(Some(wasm)).expect("run `just components` to build the review skill")
}

/// A store of sessions, and the arrangement of the screen, in a temporary directory of its own.
pub(super) struct Shelf {
    pub(super) store: Store,
    /// The directory, held for as long as the shelf lives.
    state: TempDir,
}

impl Shelf {
    /// Where the bench keeps the arrangement of the screen, beside its sessions.
    pub(super) fn config(&self) -> std::path::PathBuf {
        self.state.path().join("config.toml")
    }

    pub(super) fn arrangement(&self) -> std::path::PathBuf {
        self.state.path().join("arrangement")
    }

    pub(super) fn new() -> Shelf {
        let state = tempfile::tempdir().unwrap();
        let store = Store::at(state.path().join("sessions"));
        Shelf { store, state }
    }

    /// A new session over `dir` on the composed review skill.
    pub(super) async fn create(&self, dir: &Path) -> host::Session {
        let runtime = Runtime::new().unwrap();
        self.store
            .create(&runtime, &component(), dir)
            .await
            .unwrap()
    }
}

/// The channel everything reaches the core by.
pub(super) type Channel = (mpsc::UnboundedSender<Input>, mpsc::UnboundedReceiver<Input>);

/// A core over a session on a shelf, and the receiving end of its channel.
pub(super) struct Bench {
    pub(super) core: Core,
    inputs: mpsc::UnboundedReceiver<Input>,
    pub(super) inbox: mpsc::UnboundedSender<Input>,
    pub(super) shelf: Shelf,
}

impl Bench {
    /// A new session over the fixture, with a scripted agent and no editor following the code.
    pub(super) async fn new(script: Script, editor: Editor) -> Bench {
        Self::found(script, editor, Found::Off).await
    }

    /// A new session over the fixture, with a scripted agent and the follower as found.
    pub(super) async fn found(script: Script, editor: Editor, found: Found<Follower>) -> Bench {
        let summoned = follow::Script::new(Kind::Known(Known::Emacs));
        Self::summoning(script, editor, found, summoned).await
    }

    /// A new session over the fixture, with a scripted agent, the follower as found, and the
    /// Emacs that `C-x C-e` starts.
    pub(super) async fn summoning(
        script: Script,
        editor: Editor,
        found: Found<Follower>,
        summoned: follow::Script,
    ) -> Bench {
        let shelf = Shelf::new();
        let session = shelf.create(&fixture()).await;
        let agent = Agent::scripted(script);
        let channel = mpsc::unbounded_channel();
        let notes = Notes::default();
        let opening = (Opening::New(Vec::new()), &notes, found);
        let summoned = Follower::Script(summoned);
        Self::open(
            session,
            shelf,
            channel,
            (agent, None),
            editor,
            opening,
            summoned,
        )
        .await
    }

    /// A new session over the fixture, with a scripted agent and a scripted aide beside it.
    pub(super) async fn aided(script: Script, aide: Script) -> Bench {
        let shelf = Shelf::new();
        let session = shelf.create(&fixture()).await;
        let agents = (Agent::scripted(script), Some(Agent::scripted(aide)));
        let channel = mpsc::unbounded_channel();
        let notes = Notes::default();
        let opening = (Opening::New(Vec::new()), &notes, Found::Off);
        let summoned = Follower::Script(follow::Script::new(Kind::Known(Known::Emacs)));
        let editor = Editor::read([None, None]);
        Self::open(session, shelf, channel, agents, editor, opening, summoned).await
    }

    /// A core over the session, opened as `opening` with these notes in force and this follower.
    pub(super) async fn over(
        session: host::Session,
        shelf: Shelf,
        channel: Channel,
        agent: Agent,
        editor: Editor,
        opening: (Opening, &Notes, Found<Follower>),
    ) -> Bench {
        let summoned = Follower::Script(follow::Script::new(Kind::Known(Known::Emacs)));
        Self::open(
            session,
            shelf,
            channel,
            (agent, None),
            editor,
            opening,
            summoned,
        )
        .await
    }

    async fn open(
        mut session: host::Session,
        shelf: Shelf,
        (inbox, inputs): Channel,
        (agent, aide): (Agent, Option<Agent>),
        editor: Editor,
        (opening, notes, found): (Opening, &Notes, Found<Follower>),
        summoned: Follower,
    ) -> Bench {
        let manifest = session.describe().await.unwrap();
        let id = Failure::id(session.id()).unwrap();
        let restart = |_| Err(agent::Error::NotFound("claude".into()));
        let reports = inbox.clone();
        let choice = match summoned.kind() {
            Kind::Known(Known::Neovim) => Choice::Neovim(Address::Usual),
            Kind::Known(Known::Emacs) | Kind::Template => Choice::Emacs(Server::Usual),
        };
        let summons = Summons {
            choice,
            follower: summoned,
            inbox: inbox.clone(),
        };
        let errands = inbox.clone();
        let own = inbox.clone();
        let talk = Talk::spawn(agent, restart, id, move |news| {
            inbox.send(Input::Agent(news)).unwrap();
        });
        let aide = aide.map(|aide| {
            Talk::spawn(aide, restart, agent::SessionId::random(), move |news| {
                // A test may end before the aide's last report.
                let _heard = errands.send(Input::Aide(news));
            })
        });
        let found = found.spawn(move |report| {
            // A test may end before the follower's last report.
            let _reported = reports.send(Input::Follow(report));
        });
        let place = Place::at(shelf.arrangement());
        let mut core = Core::new(
            session,
            &manifest,
            crate::core::Agents { agent: talk, aide },
            editor,
            place,
            crate::core::Canvas {
                size: (WIDTH, HEIGHT),
                standing: crate::standing::Standing {
                    levels: crate::settings::Levels::default(),
                    file: shelf.config(),
                    guess: tui::Theme::Dark,
                    terminal: crate::standing::Terminal::default(),
                },
            },
            summons,
        );
        assert!(matches!(core.open(opening, notes, found).await, Flow::Go));
        Bench {
            core,
            inputs,
            inbox: own,
            shelf,
        }
    }

    /// The next input bound for the core, within `wait`.
    pub(super) async fn next(&mut self, wait: Duration) -> Input {
        tokio::time::timeout(wait, self.inputs.recv())
            .await
            .expect("nothing reached the core in time")
            .unwrap()
    }

    pub(super) async fn key(&mut self, key: KeyEvent) -> Flow {
        self.core.handle(Input::Key(key)).await
    }

    pub(super) async fn keys(&mut self, codes: &[KeyCode]) {
        for code in codes {
            let flow = self.key(KeyEvent::new(*code, KeyModifiers::NONE)).await;
            assert!(matches!(flow, Flow::Go), "{flow:?}");
        }
    }

    /// Types the line on the input line and sends it.
    pub(super) async fn line(&mut self, text: &str) -> Flow {
        for c in text.chars() {
            self.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .await;
        }
        self.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await
    }

    /// A call from the agent to a skill tool, as the tool server passes it on.
    pub(super) async fn call(&mut self, tool: &str, args: &str) -> Result<String, String> {
        let (reply, result) = oneshot::channel();
        let call = Call {
            tool: tool.parse().unwrap(),
            args: args.to_owned(),
            reply,
        };
        assert!(matches!(
            self.core.handle(Input::Call(call)).await,
            Flow::Go
        ));
        result.await.unwrap()
    }

    /// Hands the core whatever reaches it until nothing more does for a while.
    pub(super) async fn drain(&mut self) {
        while let Ok(Some(input)) =
            tokio::time::timeout(Duration::from_millis(200), self.inputs.recv()).await
        {
            assert!(matches!(self.core.handle(input).await, Flow::Go));
        }
    }

    /// Hands the core what the agent sends until it is idle.
    pub(super) async fn settle(&mut self) {
        while !self.core.idle() {
            let input = self.next(Duration::from_secs(5)).await;
            assert!(matches!(self.core.handle(input).await, Flow::Go));
        }
    }

    /// Presses Tab until the pane titled `title` has focus, which the hint line's name shows.
    pub(super) async fn focus(&mut self, title: &str) {
        for _ in 0..8 {
            let named = format!(" {title} ");
            if self
                .rows()
                .last()
                .is_some_and(|row| row.starts_with(&named))
            {
                return;
            }
            self.keys(&[KeyCode::Tab]).await;
        }
        panic!("no pane titled {title}:\n{}", self.text());
    }

    /// Presses Tab until the input line has focus, which its hint shows.
    pub(super) async fn focus_input(&mut self) {
        for _ in 0..8 {
            if self
                .rows()
                .last()
                .is_some_and(|row| row.starts_with(" input "))
            {
                return;
            }
            self.keys(&[KeyCode::Tab]).await;
        }
        panic!("the input line never had focus:\n{}", self.text());
    }

    pub(super) fn rows(&self) -> Vec<String> {
        rows(&self.core)
    }

    pub(super) fn text(&self) -> String {
        self.rows().join("\n")
    }

    /// The conversation's words in one line, whether it spans the screen or sits beside the side
    /// column, so a sentence wrapped across rows is found whole.
    pub(super) fn said(&self) -> String {
        let rows = self.rows();
        let left = rows
            .iter()
            .map(|row| row.split('│').next().unwrap_or_default());
        left.flat_map(str::split_whitespace)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The screen drawn at the bench's size, one string per row.
pub(super) fn rows(core: &Core) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
    terminal
        .draw(|frame| tui::draw(frame, core.screen()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..HEIGHT)
        .map(|y| {
            let row: String = (0..WIDTH).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect()
}

pub(super) fn completed() -> TurnEnd {
    TurnEnd {
        outcome: Outcome::Completed,
        duration: Duration::from_secs(1),
        usage: Usage::default(),
        cost: Cost::default(),
    }
}

pub(super) fn text(text: &str) -> Event {
    Event::Text(text.into())
}

pub(super) fn tool(name: &str, input: &str) -> Event {
    Event::ToolCalled {
        id: format!("toolu_{name}"),
        name: name.into(),
        input: input.into(),
    }
}
