use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::Arc;

use agent::{Builtin, Event, Handler, Outcome, ToolName};
use host::{
    Action, Asker, Body, Caller, Delta, Document, Effect, Error, Excerpt, Failure, Finder, Link,
    Manifest, Pointer, Reader as Reads, Remark, Request, Session, Span, View, Want as Access,
    Wanted,
};
use ratatui::crossterm::event::{KeyEvent, MouseEvent};
use tokio::sync::{mpsc, oneshot};
use tui::{Answer, Dial, Intent, Question, Reading, Screen, Subject, Takes, Transcript, Turn};

use crate::arrangement::Place;
use crate::clipboard;
use crate::closing::Closing;
use crate::editor::{Edit, Editor};
use crate::follow::{
    Choice, Errand, Fault, Follow, Follower, Found, Kind, Known, Marks, Order, Piece, Pointed,
    Report, Selected, Trouble, Want,
};
use crate::gist::gist;
use crate::notes::Notes;
use crate::settings::{Changes, Folders, Group, Key, Settings, Values};
use crate::standing::Standing;
use crate::store::{self, Refusal};
use crate::talk::{Heard, Talk};

const ENDED: &str = "The review session has ended, so no tool takes calls now.";
const FAILED: &str = "The skill failed on this call and was restarted from its log without it. \
                      Make the call again if it is still wanted.";
/// The row of the permissions box for what was granted while the session ran.
const GRANTED: &str = "session";

const RECOVERED: &str = "The skill stopped on an internal error and was restarted from its log. \
                         The session goes on.";

/// Everything that reaches the core, in the one order it is handled.
#[derive(Debug)]
pub(crate) enum Input {
    Key(KeyEvent),
    Mouse(MouseEvent),
    /// Text pasted into the terminal, whole.
    Paste(String),
    Resize(u16, u16),
    Call(Call),
    /// A reading tool was called and has answered.
    Read(Done),
    /// A reading tool waits for the owner's leave.
    Ask(Caller, Request),
    Agent(Heard),
    /// What the aide's task reports.
    Aide(Heard),
    /// What the editor that follows the code made of an order.
    Follow(Report),
    /// A beat of the spinner, which the terminal loop sends only while the screen spins.
    Tick,
}

/// A call from the agent to one of the skill's tools, with where its result goes.
#[derive(Debug)]
pub(crate) struct Call {
    pub(crate) tool: ToolName,
    pub(crate) args: String,
    pub(crate) reply: oneshot::Sender<Result<String, String>>,
}

/// A call of a reading tool that has been answered.
#[derive(Debug)]
pub(crate) struct Done {
    pub(crate) tool: ToolName,
    pub(crate) args: String,
    pub(crate) refused: bool,
}

/// What the terminal loop does after an input.
#[derive(Debug)]
pub(crate) enum Flow {
    Go,
    /// Hand the terminal to the editor, then report with [`Core::edited`].
    Edit(Edit),
    End(End),
}

/// Why a session ended.
#[derive(Debug)]
pub(crate) enum End {
    Quit,
    /// The owner ended the session, which is erased once the agent is closed.
    Erase,
    /// The session's instance no longer matches its log.
    Dead(String),
    /// The agent's process is gone.
    Lost(agent::Error),
}

/// What quack says once the terminal is restored.
#[derive(Debug, PartialEq)]
pub(crate) enum Parting {
    Plain(String),
    Failure(String),
}

impl Parting {
    /// Adds a sentence to what is said.
    pub(crate) fn add(&mut self, sentence: &str) {
        let (Self::Plain(text) | Self::Failure(text)) = self;
        text.push(' ');
        text.push_str(sentence);
    }
}

/// How the session came to the screen.
#[derive(Debug, Clone)]
pub(crate) enum Opening {
    /// A new session, with the commands the skill is given before anything else.
    New(Vec<String>),
    Resumed,
}

impl Opening {
    /// A new session opens with this command of a standing setting first, when the setting
    /// gives one and the skill has a command of that name.
    pub(crate) fn at(self, command: Option<&str>, manifest: &Manifest) -> Self {
        let known = |command: &str| {
            let name = command.split_whitespace().next();
            manifest
                .commands
                .iter()
                .any(|known| Some(&*known.name) == name)
        };
        match (self, command) {
            (Self::New(mut commands), Some(command)) if known(command) => {
                commands.insert(0, command.to_owned());
                Self::New(commands)
            }
            (opening, _) => opening,
        }
    }
}

/// What became of keeping the conversation with the session.
enum Kept {
    Nothing,
    /// The text last written.
    Text(String),
    /// The last write failed, which the owner was told.
    Failed,
}

/// Whether the agent is free, or in a turn with the turns that wait for it.
enum Agent {
    Idle,
    Turn { queued: VecDeque<Queued> },
}

/// The aide, which runs the owner's errands beside the agent: its handle, the errands it has not
/// finished, and what it has said of the one under way, which is shown once it is whole.
struct Aide {
    talk: Talk,
    errands: usize,
    said: String,
}

/// A turn that waits for the agent's current one to end.
enum Queued {
    /// The owner's remark, which the screen shows waiting.
    Remark(String),
    /// What the owner did in the interface, which the screen does not show as a turn.
    Action(String),
}

/// Where the owner reads the code: in the code pane, or in the editor that follows it.
enum Reader {
    Pane,
    Editor(Following),
}

/// The editor that follows the code, whether it answers, and what it was last sent.
struct Following {
    follow: Follow,
    reach: Reach,
    pane: Pane,
    /// The lines the editor was last told to show, until it was told to clear them.
    sent: Option<Box<Excerpt>>,
}

/// Whether the editor answers: it did last time, it was just asked to follow and has not
/// answered yet, or it failed and these kinds of fault have been noticed since.
enum Reach {
    Live,
    Asked,
    Down(Vec<Trouble>),
}

/// The code pane while the editor follows, as the owner last toggled it.
#[derive(Clone, Copy)]
enum Pane {
    Hidden,
    Shown,
}

/// The one owner of the session, the screen and the agent's handle. It decides what each input
/// does to them; the terminal and the processes are someone else's.
pub(crate) struct Core {
    session: Session,
    screen: Screen,
    talk: Talk,
    agent: Agent,
    aide: Option<Aide>,
    editor: Editor,
    reader: Reader,
    loaded: HashSet<String>,
    changes: Changes,
    standing: Standing,
    /// The code the view shows, with its pane's title.
    shown: Option<(Excerpt, String)>,
    /// The status line this run last recorded beside the session, for `quack list`.
    recorded: Option<String>,
    /// What the agent was refused in the turn under way, as the owner was told.
    denied: HashSet<String>,
    kept: Kept,
    /// Where the owner's arrangement of the screen is kept.
    place: Place,
    summons: Summons,
    /// What the agents wait for the owner's leave for, the one asked about first.
    requests: VecDeque<(Caller, Request)>,
}

/// What starts an editor following when the owner asks for it during a session: the choice that is
/// remembered with the session, the follower, and the inbox its reports reach the core by.
pub(crate) struct Summons {
    pub(crate) choice: Choice,
    pub(crate) follower: Follower,
    pub(crate) inbox: mpsc::UnboundedSender<Input>,
}

impl Summons {
    /// The editor the follow setting names, where it names one, else the one that
    /// [`Known::likely`] is the owner's, with the highlight in force.
    pub(crate) fn editor(settings: &Settings, inbox: mpsc::UnboundedSender<Input>) -> Self {
        let highlight = &settings.highlight.value;
        let named = match &settings.follow.value {
            Some(choice @ (Choice::Emacs(_) | Choice::Neovim(_))) => {
                Follower::chosen(choice, highlight).map(|follower| (choice.clone(), follower))
            }
            Some(Choice::Template(_) | Choice::Off) | None => None,
        };
        let likely = || Known::likely(settings.keys.value).usual(highlight);
        let (choice, follower) = named.unwrap_or_else(likely);
        Self {
            choice,
            follower,
            inbox,
        }
    }
}

/// Has what an agent waits for the owner's leave for reach the core.
pub(crate) fn asker(caller: Caller, inbox: mpsc::UnboundedSender<Input>) -> Asker {
    Arc::new(move |request| {
        // With the core gone the request is dropped, which refuses it.
        let _sent = inbox.send(Input::Ask(caller, request));
    })
}

/// Searches the web on the owner's subscription, for a query they have agreed to.
pub(crate) fn finder() -> Finder {
    Arc::new(|query| {
        Box::pin(async move {
            let found = agent::search(&query)
                .await
                .map_err(|error| format!("{error}."))?;
            let link = |(title, address)| Link { title, address };
            Ok(host::Found {
                links: found.links.into_iter().map(link).collect(),
                summary: found.summary,
            })
        })
    })
}

/// Serves the skill's tools. A call of one named in `reading` runs here, beside the session, and
/// the core is told of it after; any other is passed to the core, whose result it waits for.
pub(crate) fn serve(
    inbox: mpsc::UnboundedSender<Input>,
    reader: Reads,
    reading: Vec<String>,
) -> impl Handler {
    let reading: Arc<[String]> = reading.into();
    move |tool: ToolName, args: String| {
        let (inbox, reader, reading) = (inbox.clone(), reader.clone(), reading.clone());
        async move {
            if reading.iter().any(|name| name == tool.as_str()) {
                let result = reader.call(tool.as_str(), &args).await;
                let result = result
                    .unwrap_or_else(|error| Err(format!("The call failed: {}", Closing(error))));
                let refused = result.is_err();
                // The core has stopped listening only once the session has ended.
                let _told = inbox.send(Input::Read(Done {
                    tool,
                    args,
                    refused,
                }));
                return result;
            }
            let (reply, result) = oneshot::channel();
            if inbox.send(Input::Call(Call { tool, args, reply })).is_err() {
                return Err(ENDED.to_owned());
            }
            result.await.unwrap_or_else(|_| Err(ENDED.to_owned()))
        }
    }
}

/// The handles on the two agents a session runs: the agent, and the aide when there is one.
pub(crate) struct Agents {
    pub(crate) agent: Talk,
    pub(crate) aide: Option<Talk>,
}

/// How the screen starts: the terminal's size, and the settings.
pub(crate) struct Canvas {
    pub(crate) size: (u16, u16),
    pub(crate) standing: Standing,
}

impl Core {
    pub(crate) fn new(
        session: Session,
        manifest: &Manifest,
        Agents { agent: talk, aide }: Agents,
        editor: Editor,
        place: Place,
        canvas: Canvas,
        summons: Summons,
    ) -> Self {
        let (width, height) = canvas.size;
        let mut screen = Screen::new(manifest, width, height);
        let standing = canvas.standing;
        let settings = standing.settings();
        screen.look(standing.look(&settings));
        screen.keys(settings.keys.value);
        screen.zooming(settings.zoom.value.panes());
        session.permit().set(settings.permissions());
        Self {
            session,
            screen,
            talk,
            agent: Agent::Idle,
            aide: aide.map(|talk| Aide {
                talk,
                errands: 0,
                said: String::new(),
            }),
            editor,
            reader: Reader::Pane,
            loaded: HashSet::new(),
            changes: settings.changes.value,
            standing,
            shown: None,
            recorded: None,
            denied: HashSet::new(),
            kept: Kept::Nothing,
            place,
            summons,
            requests: VecDeque::new(),
        }
    }

    pub(crate) fn screen(&self) -> &Screen {
        &self.screen
    }

    #[cfg(test)]
    pub(crate) fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    #[cfg(test)]
    pub(crate) fn idle(&self) -> bool {
        matches!(self.agent, Agent::Idle)
    }

    /// Greets the owner, naming the notes in force and saying what was found of the editor, and
    /// shows the session's view, which a follower is sent to, in the arrangement kept, after
    /// giving the skill the commands it starts with.
    pub(crate) async fn open(&mut self, opening: Opening, notes: &Notes, found: Found) -> Flow {
        let id = self.session.id();
        let mut launched = Vec::new();
        let mut greeting = match opening {
            Opening::New(commands) => {
                launched = commands;
                format!(
                    "Session {id} has started. Tell the agent below what to review; Tab moves \
                     between panes, /help shows every key and command, and {{key quit}} quits."
                )
            }
            Opening::Resumed => {
                let kept = store::conversation(&self.session).await;
                let panes = format!("Session {id} is resumed, with its panes");
                match kept.as_deref().map(Transcript::parse) {
                    Some(Some(transcript)) => {
                        self.screen.recall(transcript);
                        format!("{panes} and its conversation as they were.")
                    }
                    Some(None) => format!(
                        "{panes} as they were. Its conversation could not be read, so it starts \
                         empty; the agent still has it."
                    ),
                    None => format!(
                        "{panes} as they were. Its conversation was not kept, so it starts \
                         empty; the agent still has it."
                    ),
                }
            }
        };
        if let Some(notes) = notes.in_force() {
            greeting.push_str(&format!(" {notes}"));
        }
        if let Some(sentence) = found.sentence() {
            greeting.push_str(&format!(" {sentence}"));
        }
        self.reader = match found {
            Found::Live(follow, _) => Reader::Editor(Following::new(follow, Reach::Live)),
            Found::Down(follow, fault) => {
                Reader::Editor(Following::new(follow, Reach::Down(vec![fault.trouble])))
            }
            Found::Off | Found::Unanswered(..) => Reader::Pane,
        };
        self.screen.read(self.reading());
        self.screen.notice(&greeting);
        match self.place.read().await {
            Ok(arrangement) => self.screen.arrange(arrangement),
            Err(notice) => self.screen.notice(&notice),
        }
        for line in launched {
            match self.act(Action::Command(line)).await {
                Flow::Go => {}
                flow => return flow,
            }
        }
        self.refresh().await
    }

    pub(crate) async fn handle(&mut self, input: Input) -> Flow {
        match input {
            Input::Key(key) => match self.screen.press(key) {
                Some(intent) => self.intend(intent).await,
                None => Flow::Go,
            },
            Input::Mouse(mouse) => match self.screen.mouse(mouse) {
                Some(intent) => self.intend(intent).await,
                None => Flow::Go,
            },
            Input::Paste(text) => {
                self.screen.paste(&text);
                Flow::Go
            }
            Input::Resize(width, height) => {
                self.screen.resize(width, height);
                Flow::Go
            }
            Input::Call(call) => self.call(call).await,
            Input::Read(done) => {
                self.line(&done.tool, &done.args, done.refused);
                Flow::Go
            }
            Input::Ask(caller, request) => {
                self.requests.push_back((caller, request));
                self.question();
                Flow::Go
            }
            Input::Agent(heard) => {
                let ended = matches!(heard, Heard::Event(Event::TurnEnded(_)));
                let flow = self.hear(heard);
                self.rest();
                if ended {
                    self.give_up(Caller::Agent);
                    self.transcribe().await;
                }
                flow
            }
            Input::Aide(heard) => {
                let ended = matches!(heard, Heard::Event(Event::TurnEnded(_)));
                self.aided(heard);
                self.rest();
                if ended {
                    self.give_up(Caller::Aide);
                    self.transcribe().await;
                }
                Flow::Go
            }
            Input::Follow(report) => self.followed(report).await,
            Input::Tick => {
                self.screen.tick();
                Flow::Go
            }
        }
    }

    /// Takes what came of the editor the last [`Flow::Edit`] ran.
    pub(crate) fn edited(&mut self, outcome: io::Result<ExitStatus>) {
        match outcome {
            Ok(status) if status.success() => {}
            Ok(status) => self
                .screen
                .notice(&format!("The editor ended with {}", Closing(status))),
            Err(error) => self.screen.error(&format!(
                "The editor could not be started: {}",
                Closing(error)
            )),
        }
    }

    /// Closes the agent and gives back the session, whose log is already on disk.
    pub(crate) async fn close(mut self) -> Session {
        self.transcribe().await;
        self.talk.close().await;
        if let Some(aide) = self.aide {
            aide.talk.close().await;
        }
        self.session
    }

    async fn intend(&mut self, intent: Intent) -> Flow {
        match intent {
            Intent::Say(remark) => self.act(Action::Said(remark)).await,
            Intent::Pick(pick) => self.act(Action::Picked(pick)).await,
            Intent::Command(line) => self.act(Action::Command(line)).await,
            Intent::Edit(span) => self.edit(&span).map_or(Flow::Go, Flow::Edit),
            Intent::Dig(pointer) => self.act(Action::Dug(pointer)).await,
            Intent::Back => self.act(Action::Back).await,
            Intent::Selection => {
                self.ask(Order::Select(Want::Attach), "selection to attach");
                Flow::Go
            }
            Intent::Bookmark(Some(span)) => self.act(Action::Bookmarked(span)).await,
            Intent::Bookmark(None) => {
                self.ask(Order::Select(Want::Bookmark), "selection to bookmark");
                Flow::Go
            }
            Intent::Hop(way) => self.act(Action::Hopped(way)).await,
            Intent::Wonder(question) => {
                match &self.aide {
                    Some(_) => self.errand(format!("The owner asks how to use quack: {question}")),
                    None => self.screen.notice(
                        "No aide runs in this session to answer that; /help alone shows every \
                         key and command.",
                    ),
                }
                Flow::Go
            }
            Intent::Point => {
                self.ask(Order::Point, "name at its point to dig into");
                Flow::Go
            }
            Intent::Toggle => {
                if let Reader::Editor(following) = &mut self.reader {
                    following.pane = match following.pane {
                        Pane::Hidden => Pane::Shown,
                        Pane::Shown => Pane::Hidden,
                    };
                }
                self.screen.read(self.reading());
                Flow::Go
            }
            Intent::Follow => {
                self.follow().await;
                Flow::Go
            }
            Intent::Old => {
                self.remark();
                Flow::Go
            }
            Intent::Arranged(arrangement) => {
                if let Err(failure) = self.place.write(&arrangement).await {
                    self.screen.error(&failure);
                }
                Flow::Go
            }
            Intent::Copy(text) => {
                if let Err(error) = clipboard::copy(&text) {
                    self.screen
                        .error(&format!("The selection could not be copied: {error}."));
                }
                Flow::Go
            }
            Intent::Yank => {
                match clipboard::paste() {
                    Ok(text) => self.screen.paste(&text),
                    Err(error) => self
                        .screen
                        .error(&format!("The clipboard could not be read: {error}.")),
                }
                Flow::Go
            }
            Intent::Settings => {
                self.tuned(Group::Settings, None);
                Flow::Go
            }
            Intent::Permissions => {
                self.tuned(Group::Permissions, None);
                Flow::Go
            }
            Intent::Answer(answer) => {
                self.answer(answer).await;
                Flow::Go
            }
            Intent::Tune(name, turn) => self.tune(&name, turn).await,
            Intent::Interrupt => {
                if let Agent::Turn { .. } = self.agent {
                    self.talk.interrupt();
                }
                if let Some(aide) = self.aide.as_ref().filter(|aide| aide.errands > 0) {
                    aide.talk.interrupt();
                }
                Flow::Go
            }
            Intent::Quit => Flow::End(End::Quit),
        }
    }

    /// Turns the setting of this name as the owner does in the settings box.
    async fn tune(&mut self, name: &str, turn: Turn) -> Flow {
        if name == GRANTED {
            self.regrant(turn);
            return Flow::Go;
        }
        let Some(key) = Key::find(name) else {
            return Flow::Go;
        };
        let theme = self.standing.settings().theme.value;
        let kept = match turn {
            Turn::Try(text) => {
                if let Ok(look) = self.standing.trying(key, &text) {
                    self.screen.look(look);
                }
                return Flow::Go;
            }
            Turn::Leave => {
                let settings = self.standing.settings();
                self.screen.look(self.standing.look(&settings));
                return Flow::Go;
            }
            Turn::Keep(text) => self.standing.keep(key, Some(&text)).await,
            Turn::Default => self.standing.keep(key, None).await,
        };
        match kept {
            Ok(said) => {
                // The code is highlighted in the theme it is loaded under.
                if self.standing.settings().theme.value != theme {
                    self.loaded.clear();
                }
                let flow = self.wear().await;
                self.tuned(key.group(), Some(said));
                flow
            }
            Err(why) => {
                self.screen.untuned(&why);
                Flow::Go
            }
        }
    }

    /// Puts the settings that hold at once in force on the screen.
    async fn wear(&mut self) -> Flow {
        let settings = self.standing.settings();
        self.screen.look(self.standing.look(&settings));
        self.screen.zooming(settings.zoom.value.panes());
        self.changes = settings.changes.value;
        self.session.permit().set(settings.permissions());
        self.question();
        self.screen.keys(settings.keys.value);
        self.summons.follower.paint(settings.highlight.value);
        self.refresh().await
    }

    async fn act(&mut self, action: Action) -> Flow {
        let remark = match &action {
            Action::Said(remark) => Some(remark.clone()),
            Action::Picked(_)
            | Action::Command(_)
            | Action::Dug(_)
            | Action::Back
            | Action::Bookmarked(_)
            | Action::Hopped(_) => None,
        };
        let flow = match self.session.act(action).await {
            Ok(Ok(effects)) => self.apply(effects, remark).await,
            Ok(Err(refusal)) => {
                self.screen.error(&refusal);
                Flow::Go
            }
            Err(error) => self.fault(error),
        };
        self.settle(flow).await
    }

    async fn call(&mut self, call: Call) -> Flow {
        let Call { tool, args, reply } = call;
        let (result, flow) = match self.session.call(tool.as_str(), &args).await {
            Ok(result) => (result, Flow::Go),
            Err(error) => (Err(FAILED.to_owned()), self.fault(error)),
        };
        self.line(&tool, &args, result.is_err());
        // The tool server may have stopped waiting; the call is in the log either way.
        let _delivered = reply.send(result);
        self.settle(flow).await
    }

    fn line(&mut self, tool: &ToolName, args: &str, refused: bool) {
        let line = gist(tool.as_str(), args, self.session.header().workspace());
        match refused {
            false => self.screen.tool(&line),
            true => self.screen.tool(&format!("{line}, refused")),
        }
    }

    /// Asks the owner about the first request that still waits and still needs their leave, and
    /// answers those that no longer do.
    fn question(&mut self) {
        let root = self.session.header().workspace();
        for (caller, request) in std::mem::take(&mut self.requests) {
            if request.stale() {
                continue;
            }
            match self.session.permit().covers(root, &request) {
                true => request.allow(),
                false => self.requests.push_back((caller, request)),
            }
        }
        let question = self.requests.front().map(|(caller, request)| {
            let who = match caller {
                Caller::Agent => "agent",
                Caller::Aide => "aide",
            };
            let (does, what, folder) = match &request.wanted {
                Wanted::Path { path, folder, want } => {
                    let does = match want {
                        Access::Read => "read",
                        Access::Search => "search",
                    };
                    let folder = folder.as_deref().map(short);
                    (does, Subject::Path(short(path)), folder)
                }
                Wanted::Page(address) => (
                    "open a page of the web",
                    Subject::Whole(address.clone()),
                    None,
                ),
                Wanted::Search(query) => {
                    ("search the web for", Subject::Whole(query.clone()), None)
                }
            };
            Question {
                wants: format!("The {who} asks to {does}"),
                what,
                folder,
                more: self.requests.len() - 1,
            }
        });
        self.screen.question(question);
    }

    /// Takes the owner's answer to the request asked about.
    async fn answer(&mut self, answer: Answer) {
        let Some((_, request)) = self.requests.pop_front() else {
            return;
        };
        let folder = match &request.wanted {
            Wanted::Path { folder, .. } => folder.clone(),
            Wanted::Page(_) | Wanted::Search(_) => None,
        };
        match (answer, folder) {
            (Answer::No, _) => request.refuse(),
            (Answer::Once, _) | (_, None) => request.allow(),
            (Answer::Session, Some(folder)) => {
                self.screen.notice(&format!(
                    "The agent may read {} while this session runs; /permissions takes it back.",
                    short(&folder)
                ));
                self.session.permit().grant(folder);
                request.allow();
            }
            (Answer::Always, Some(folder)) => {
                match self.open_up(&folder).await {
                    Ok(()) => self.screen.notice(&format!(
                        "The agent may read {} from now on; /permissions takes it back.",
                        short(&folder)
                    )),
                    Err(why) => self.screen.error(&format!(
                        "{why} The agent may read {} while this session runs.",
                        short(&folder)
                    )),
                }
                self.session.permit().grant(folder);
                request.allow();
            }
        }
        self.question();
    }

    /// Adds the directory to those the settings let the agent read.
    async fn open_up(&mut self, folder: &Path) -> Result<(), String> {
        let folders = self.standing.settings().folders.value.with(folder)?;
        let spelling = folders.spelling();
        self.standing.keep(Key::Folders, Some(&spelling)).await?;
        let permissions = self.standing.settings().permissions();
        self.session.permit().set(permissions);
        Ok(())
    }

    /// Stops asking for an agent whose turn is over, and which waits for no answer.
    fn give_up(&mut self, caller: Caller) {
        self.requests.retain(|(asked, _)| *asked != caller);
        self.question();
    }

    /// Opens the box of this group of settings, or shows them in it as they are now.
    fn tuned(&mut self, group: Group, said: Option<String>) {
        let mut dials = self.standing.dials(group);
        let title = match group {
            Group::Settings => "settings",
            Group::Permissions => {
                dials.push(self.granted());
                "permissions"
            }
        };
        self.screen.tune(title, dials, said);
    }

    /// The row of the permissions box for what was granted while the session ran.
    fn granted(&self) -> Dial {
        let granted = self.session.permit().granted();
        let paths: Vec<String> = granted.iter().map(|path| short(path)).collect();
        Dial {
            name: GRANTED.into(),
            value: (!paths.is_empty()).then(|| paths.join(", ")),
            otherwise: "nothing".into(),
            source: "this session".into(),
            about: "Directories the agent may read for as long as this session runs, which you \
                    allowed when it asked. A change holds at once."
                .into(),
            takes: Takes::Text(vec!["none".into(), "~/code/lib".into()]),
        }
    }

    /// Turns the row of what was granted.
    fn regrant(&mut self, turn: Turn) {
        let folders = match &turn {
            Turn::Try(_) | Turn::Leave => return,
            Turn::Keep(text) => Folders::parse(text.trim()),
            Turn::Default => Ok(Folders::default()),
        };
        match folders {
            Ok(folders) => {
                let permit = self.session.permit();
                permit.revoke();
                folders
                    .paths()
                    .into_iter()
                    .for_each(|path| permit.grant(path));
                self.question();
                self.tuned(
                    Group::Permissions,
                    Some("It holds until this session is quit.".into()),
                );
            }
            Err(why) => self.screen.untuned(&why),
        }
    }

    /// The one place that decides what each effect does; `remark` is what the owner said, when
    /// the effects answer a remark.
    async fn apply(&mut self, effects: Vec<Effect>, mut remark: Option<Remark>) -> Flow {
        let mut flow = Flow::Go;
        for effect in effects {
            match effect {
                Effect::Tell(text) => self.tell(text, remark.take()),
                Effect::Ask(text) => self.errand(text),
                Effect::Notice(text) => self.screen.notice(&text),
                Effect::Keep(document) => self.keep(&document).await,
                Effect::Draft(command) => self.screen.draft(&command),
                Effect::End => return Flow::End(End::Erase),
                Effect::Edit(span) => match (&flow, self.edit(&span)) {
                    (Flow::Go, Some(edit)) => flow = Flow::Edit(edit),
                    (_, Some(_)) => self.screen.notice(
                        "The skill asked to open more than one place in the editor, so only the \
                         first is opened.",
                    ),
                    (_, None) => {}
                },
            }
        }
        flow
    }

    /// Sends the text to the agent as the owner's turn, or queues it behind the turn under way;
    /// the remark it carries, if any, shows in the conversation as sent or as waiting.
    fn tell(&mut self, text: String, remark: Option<Remark>) {
        match (&mut self.agent, remark) {
            (Agent::Idle, remark) => {
                if let Some(remark) = remark {
                    self.screen.said(remark);
                }
                self.talk.turn(text);
                self.screen.busy();
                self.agent = Agent::Turn {
                    queued: VecDeque::new(),
                };
            }
            (Agent::Turn { queued }, Some(remark)) => {
                queued.push_back(Queued::Remark(text));
                self.screen.wait(remark);
            }
            (Agent::Turn { queued }, None) => {
                queued.push_back(Queued::Action(text));
                self.screen.notice(
                    "The agent is still on its turn. This goes to it as soon as the turn ends.",
                );
            }
        }
    }

    /// Sends the aide on an errand, which it runs beside the agent's turn; without an aide the
    /// agent takes it as a turn of its own. Nothing else reaches the aide: what the owner says
    /// goes to the agent alone.
    fn errand(&mut self, text: String) {
        match &mut self.aide {
            Some(aide) => {
                aide.talk.turn(text);
                aide.errands += 1;
                self.screen.busy();
            }
            None => self.tell(text, None),
        }
    }

    /// The one place that turns what the aide did into screen updates: its text is shown once
    /// whole, so that it never runs into the agent's reply.
    fn aided(&mut self, heard: Heard) {
        let Some(aide) = &mut self.aide else { return };
        let said = |aide: &mut Aide, screen: &mut Screen| {
            let said = std::mem::take(&mut aide.said);
            if !said.trim().is_empty() {
                screen.aside(said.trim());
            }
        };
        match heard {
            Heard::Event(Event::Text(chunk)) => aide.said.push_str(&chunk),
            Heard::Event(Event::TextEnded) => said(aide, &mut self.screen),
            Heard::Event(Event::ToolCalled { name, input, .. })
                if name.parse::<Builtin>().is_ok() =>
            {
                let line = gist(&name, &input, self.session.header().workspace());
                self.screen.tool(&line);
            }
            Heard::Event(Event::TurnEnded(end)) => {
                said(aide, &mut self.screen);
                aide.errands = aide.errands.saturating_sub(1);
                match end.outcome {
                    Outcome::Completed => {}
                    Outcome::Interrupted => {
                        self.screen.notice("The aide's errand was interrupted.")
                    }
                    Outcome::Failed(reason) => self
                        .screen
                        .error(&format!("The aide's errand failed: {}", Closing(reason))),
                }
            }
            Heard::Event(_) | Heard::Restarted => {}
            Heard::Lost(error) => {
                self.aide = None;
                self.screen.error(&format!(
                    "The aide is gone, so the agent runs its errands from here: {}",
                    Closing(error)
                ));
            }
        }
    }

    /// Shows the screen at work while the agent or the aide is, and at rest once neither is.
    fn rest(&mut self) {
        let errands = self.aide.as_ref().is_some_and(|aide| aide.errands > 0);
        match (&self.agent, errands) {
            (Agent::Idle, false) => self.screen.idle(),
            (Agent::Turn { .. }, _) | (_, true) => self.screen.busy(),
        }
    }

    /// The one place that decides where "open in the editor" goes: to Emacs or Neovim while it
    /// follows and answers, with no terminal handed over; otherwise to `$VISUAL` or `$EDITOR`,
    /// returned to run.
    fn edit(&mut self, span: &Span) -> Option<Edit> {
        if let Reader::Editor(following) = &self.reader
            && let (Reach::Live, Kind::Known(_)) = (&following.reach, following.follow.kind())
        {
            let piece = self.piece(span.clone(), place(span));
            following.follow.order(Order::Visit(piece));
            return None;
        }
        let edit = self.editor.at(self.session.header().workspace(), span);
        if edit.is_none() {
            self.screen
                .notice("No editor is set. Set VISUAL or EDITOR to open code from quack.");
        }
        edit
    }

    /// Asks the editor that follows a question, for what `wanted` names; its answer arrives
    /// later as a [`Report`]. A command template answers none.
    fn ask(&mut self, question: Order, wanted: &str) {
        match &self.reader {
            Reader::Editor(following) if matches!(following.follow.kind(), Kind::Known(_)) => {
                following.follow.order(question);
            }
            Reader::Editor(following) => self.screen.notice(&format!(
                "A {wanted} needs Emacs or Neovim to follow the code; {} only shows it.",
                following.follow.name()
            )),
            Reader::Pane => self.screen.notice(&format!(
                "No editor follows the code, so there is no {wanted}."
            )),
        }
    }

    /// Stops following while an editor answers, and otherwise asks the owner's editor to follow
    /// from the code on screen; either way the choice is remembered with the session for its next resume.
    async fn follow(&mut self) {
        let following = match &self.reader {
            Reader::Editor(Following {
                reach: Reach::Live,
                follow,
                ..
            }) => Some(follow),
            Reader::Editor(_) | Reader::Pane => None,
        };
        let choice = match following {
            Some(follow) => {
                follow.order(Order::Clear);
                let notice = format!(
                    "{} no longer follows the code, so it is shown in the pane; {{key follow}} \
                     has {} follow it again.",
                    follow.name(),
                    self.summons.follower.name()
                );
                self.reader = Reader::Pane;
                self.screen.notice(&notice);
                Choice::Off
            }
            None => {
                let inbox = self.summons.inbox.clone();
                let follow = Follow::spawn(self.summons.follower.clone(), move |report| {
                    // The core has stopped listening only once the session has ended.
                    let _reported = inbox.send(Input::Follow(report));
                });
                if self.shown.is_none() {
                    self.screen
                        .notice(&format!("The next piece is shown in {}.", follow.name()));
                }
                self.reader = Reader::Editor(Following::new(follow, Reach::Asked));
                self.pursue();
                self.summons.choice.clone()
            }
        };
        self.screen.read(self.reading());
        let remembered = Values {
            follow: Some(choice),
            ..Values::default()
        };
        if let Err(failure) = store::remember(&self.session, &remembered).await {
            self.screen.error(&failure.to_string());
        }
    }

    /// Takes what the editor made of an order: an answer brings it back if it was down, a fault
    /// takes it down with one notice per kind, and a selection is attached when it lies in the
    /// workspace.
    async fn followed(&mut self, report: Report) -> Flow {
        let Reader::Editor(following) = &mut self.reader else {
            return Flow::Go;
        };
        let name = following.follow.name().to_owned();
        let (selected, pointed) = match report {
            Report::Done => (None, None),
            Report::Selected(want, selected) => (Some((want, selected)), None),
            Report::Pointed(pointed) => (None, Some(pointed)),
            Report::Failed(errand, fault) => {
                let lost = match errand {
                    Errand::Follow => None,
                    Errand::Select => Some("what is selected, so nothing came of it"),
                    Errand::Point => Some("what name its point is on, so nothing was dug into"),
                };
                if let Some(lost) = lost {
                    self.screen
                        .notice(&format!("{name} did not say {lost}: {fault}"));
                }
                if let Some(notice) = following.fail(&fault, &name) {
                    self.screen.notice(&notice);
                }
                self.screen.read(self.reading());
                return Flow::Go;
            }
        };
        let back = match following.reach {
            Reach::Live => None,
            Reach::Asked => Some(format!(
                "{name} follows the code now, so the code pane is hidden; {{key code}} shows it \
                 and {{key follow}} stops following."
            )),
            Reach::Down(_) => Some(format!("{name} answers again and follows the code.")),
        };
        if let Some(back) = back {
            following.reach = Reach::Live;
            self.screen.notice(&back);
            self.screen.read(self.reading());
        }
        if let Some((want, selected)) = selected {
            match (
                selected.within(self.session.header().workspace()).await,
                want,
            ) {
                (Ok(inside), Want::Attach) => self.screen.attach(inside.span()),
                (Ok(inside), Want::Bookmark) => {
                    return self.act(Action::Bookmarked(inside.span())).await;
                }
                (Err(outside), want) => self.screen.notice(&outside.said(want, &name)),
            }
        }
        match pointed {
            None => Flow::Go,
            Some(Pointed::Nothing) => {
                self.screen.notice(&format!(
                    "The cursor in {name} is on no name of a file, so there is nothing to dig \
                     into: put it on one and press {{key dig}} again."
                ));
                Flow::Go
            }
            // A name pointed at outside the workspace is dug into by the name alone.
            Some(Pointed::Name { name, file, line }) => {
                let lines = Selected::Lines {
                    file,
                    first: line,
                    last: line,
                };
                let at = lines.within(self.session.header().workspace()).await;
                let at = at.ok().map(|inside| inside.span());
                self.act(Action::Dug(Pointer { name, at })).await
            }
        }
    }

    /// Where the screen reads code, from whether an editor follows, answers, and the toggle; a
    /// deleted file, which no editor can open, is read in the pane.
    fn reading(&self) -> Reading {
        match &self.reader {
            Reader::Editor(Following {
                reach: Reach::Live,
                pane,
                ..
            }) => match (pane, &self.shown) {
                (Pane::Shown, _) => Reading::Both,
                (Pane::Hidden, Some((shown, _))) if gone(shown) => Reading::Both,
                (Pane::Hidden, _) => Reading::Editor,
            },
            Reader::Editor(_) | Reader::Pane => Reading::Pane,
        }
    }

    /// Tells the editor about the code shown when it differs from what was last sent, and to
    /// clear it when there is none, or none an editor can open.
    fn pursue(&mut self) {
        let shown = self.shown.clone().filter(|(shown, _)| !gone(shown));
        let order = match (&self.reader, &shown) {
            (Reader::Pane, _) => return,
            (Reader::Editor(following), Some((shown, _)))
                if following.sent.as_deref() == Some(shown) =>
            {
                return;
            }
            (Reader::Editor(Following { sent: None, .. }), None) => return,
            (Reader::Editor(_), Some((shown, title))) => Order::Show(
                self.piece(shown.span.clone(), title.clone()),
                self.marks(shown),
            ),
            (Reader::Editor(_), None) => Order::Clear,
        };
        if let Reader::Editor(following) = &mut self.reader {
            following.follow.order(order);
            following.sent = shown.map(|(shown, _)| Box::new(shown));
        }
    }

    /// Has the editor mark the changes again, as after the owner chose which removed lines show.
    fn remark(&self) {
        if let Reader::Editor(following) = &self.reader
            && let Some((shown, title)) = &self.shown
            && !gone(shown)
        {
            let piece = self.piece(shown.span.clone(), title.clone());
            following
                .follow
                .order(Order::Mark(piece, self.marks(shown)));
        }
    }

    fn marks(&self, shown: &Excerpt) -> Marks {
        Marks {
            delta: shown.delta.clone(),
            old: self.screen.old(),
        }
    }

    fn piece(&self, span: Span, title: String) -> Piece {
        Piece {
            root: self.session.header().workspace().to_owned(),
            span,
            title,
        }
    }

    async fn keep(&mut self, document: &Document) {
        match store::keep(&self.session, document).await {
            Ok(path) => {
                self.screen
                    .notice(&format!("{} is kept at {}.", document.name, path.display()))
            }
            Err(Refusal::Name(name)) => self.screen.error(&format!(
                "The skill asked to keep a document named \"{name}\", which is not a plain file \
                 name, so it was not written."
            )),
            Err(Refusal::Write(path, error)) => self.screen.error(&format!(
                "{} could not be written: {}",
                path.display(),
                Closing(error)
            )),
        }
    }

    /// The one place that turns what the agent did into screen updates.
    fn hear(&mut self, heard: Heard) -> Flow {
        match heard {
            Heard::Event(event) => self.show(event),
            Heard::Restarted => self.screen.notice(
                "The agent had no conversation for this session, so a new one started under the \
                 same id.",
            ),
            Heard::Lost(error) => return Flow::End(End::Lost(error)),
        }
        Flow::Go
    }

    fn show(&mut self, event: Event) {
        match event {
            Event::Text(chunk) => self.screen.stream(&chunk),
            Event::TextEnded => self.screen.streamed(),
            Event::ToolCalled { name, input, .. } if name.parse::<Builtin>().is_ok() => {
                let line = gist(&name, &input, self.session.header().workspace());
                self.screen.tool(&line);
            }
            Event::ToolDenied { name, reason, .. } => {
                let notice = denial(&name, &reason);
                // A turn that is refused the same thing again says so once.
                if self.denied.insert(notice.clone()) {
                    self.screen.notice(&notice);
                }
            }
            Event::TurnEnded(end) => self.ended(end.outcome),
            Event::Init {
                model: Some(model), ..
            } => self.screen.model(&model),
            Event::Init { .. }
            | Event::ToolCalled { .. }
            | Event::ToolFinished { .. }
            | Event::Unknown(_) => {}
        }
    }

    /// A turn is over: say how it ended, then send the next queued turn if one waits.
    fn ended(&mut self, outcome: Outcome) {
        self.screen.idle();
        self.denied.clear();
        match outcome {
            Outcome::Completed => {}
            Outcome::Interrupted => self.screen.notice("The agent's turn was interrupted."),
            Outcome::Failed(reason) => self
                .screen
                .error(&format!("The agent's turn failed: {}", Closing(reason))),
        }
        if let Agent::Turn { queued } = &mut self.agent {
            let text = match queued.pop_front() {
                Some(Queued::Remark(text)) => {
                    self.screen.sent();
                    text
                }
                Some(Queued::Action(text)) => text,
                None => {
                    self.agent = Agent::Idle;
                    return;
                }
            };
            self.talk.turn(text);
            self.screen.busy();
        }
    }

    fn fault(&mut self, error: Error) -> Flow {
        match error {
            Error::Recovered { .. } => {
                self.screen.notice(RECOVERED);
                Flow::Go
            }
            Error::Dead(reason) => Flow::End(End::Dead(reason)),
            other => {
                self.screen
                    .error(&format!("The session failed on that: {}", Closing(other)));
                Flow::Go
            }
        }
    }

    /// Shows the view after an input, unless the input ended the session.
    async fn settle(&mut self, flow: Flow) -> Flow {
        if let Flow::End(_) = flow {
            return flow;
        }
        match self.refresh().await {
            Flow::Go => flow,
            ended => ended,
        }
    }

    async fn refresh(&mut self) -> Flow {
        let rendered = match self.session.render().await {
            Err(error @ Error::Recovered { .. }) => {
                self.fault(error);
                self.session.render().await
            }
            rendered => rendered,
        };
        match rendered {
            Ok(mut view) => {
                if self.changes == Changes::Off {
                    unmark(&mut view);
                }
                self.record(&view.status).await;
                self.load(&view).await;
                self.shown = view.panes.iter().find_map(|pane| match &pane.body {
                    Body::Code(excerpt) => Some((excerpt.clone(), titled(pane, excerpt))),
                    Body::Items(_) | Body::Prose(_) => None,
                });
                self.screen.show(view);
                self.screen.read(self.reading());
                self.pursue();
                Flow::Go
            }
            Err(error) => self.fault(error),
        }
    }

    /// Keeps the conversation beside the session when it differs from what was last kept, and
    /// says so the first time that fails. It is kept when a turn of the agent ends and when the
    /// session closes.
    async fn transcribe(&mut self) {
        let text = self.screen.transcript().to_string();
        if matches!(&self.kept, Kept::Text(kept) if *kept == text) {
            return;
        }
        match store::transcribe(&self.session, &text).await {
            Ok(()) => self.kept = Kept::Text(text),
            Err(failure) => {
                if !matches!(self.kept, Kept::Failed) {
                    self.screen.error(&format!(
                        "{failure} The conversation will be missing when this session is resumed."
                    ));
                }
                self.kept = Kept::Failed;
            }
        }
    }

    /// Records the status line beside the session when it differs from the one last recorded.
    async fn record(&mut self, status: &str) {
        if self.recorded.as_deref() == Some(status) {
            return;
        }
        if let Err(failure) = store::record(&self.session, status).await {
            self.screen.error(&failure.to_string());
        }
        self.recorded = Some(status.to_owned());
    }

    /// Reads each file a code pane shows, once; the reviewed tree does not change in a session. A
    /// deleted file's lines come with the view.
    async fn load(&mut self, view: &View) {
        for pane in &view.panes {
            if let Body::Code(Excerpt { span, delta, .. }) = &pane.body
                && self.loaded.insert(span.path.clone())
            {
                if let Delta::Deleted(lines) = delta {
                    self.screen.load(&span.path, lines);
                    continue;
                }
                match self.session.workspace().lines(&span.path).await {
                    Ok(lines) => self.screen.load(&span.path, &lines),
                    Err(failure) => self.screen.error(&unread(&span.path, &failure)),
                }
            }
        }
    }
}

impl Following {
    fn new(follow: Follow, reach: Reach) -> Self {
        Self {
            follow,
            reach,
            pane: Pane::Hidden,
            sent: None,
        }
    }

    /// Takes the editor down on a fault and says what to tell the owner: the first fault since
    /// it last answered, and then each new kind of fault once.
    fn fail(&mut self, fault: &Fault, name: &str) -> Option<String> {
        match &mut self.reach {
            Reach::Down(noticed) if noticed.contains(&fault.trouble) => return None,
            Reach::Down(noticed) => noticed.push(fault.trouble),
            Reach::Asked => {
                self.reach = Reach::Down(vec![fault.trouble]);
                return Some(format!(
                    "{name} did not answer, so the code stays in the pane: {fault} The next \
                     piece is sent to {name} again; start a server there with M-x server-start."
                ));
            }
            Reach::Live => self.reach = Reach::Down(vec![fault.trouble]),
        }
        Some(format!(
            "{name} stopped following the code, so it is shown in the pane: {fault} The next \
             piece is sent to {name} again."
        ))
    }
}

/// What the editor calls the code a pane shows: the pane's title, or, for code that was dug
/// into, the trail that led to it.
fn titled(pane: &host::Pane, excerpt: &Excerpt) -> String {
    match excerpt.trail.is_empty() {
        true => pane.title.clone(),
        false => excerpt.trail.join(" › "),
    }
}

/// Whether the lines are of a file the change deleted.
fn gone(shown: &Excerpt) -> bool {
    matches!(shown.delta, Delta::Deleted(_))
}

/// Takes from the view what the change did to each file it shows, but that one is deleted.
pub(crate) fn unmark(view: &mut View) {
    for pane in &mut view.panes {
        if let Body::Code(Excerpt { delta, .. }) = &mut pane.body
            && matches!(delta, Delta::Edited(_) | Delta::Created)
        {
            *delta = Delta::Unchanged;
        }
    }
}

/// A path as the owner reads it, from their home where it is under it.
fn short(path: &Path) -> String {
    let below = std::env::home_dir().and_then(|home| {
        let below = path.strip_prefix(home).ok()?;
        (!below.as_os_str().is_empty()).then(|| PathBuf::from("~").join(below))
    });
    below.as_deref().unwrap_or(path).display().to_string()
}

/// A span as the owner reads it: the file, then its line or lines.
pub(crate) fn place(span: &Span) -> String {
    match span.first == span.last {
        true => format!("{}:{}", span.path, span.first),
        false => format!("{}:{}-{}", span.path, span.first, span.last),
    }
}

fn unread(path: &str, failure: &Failure) -> String {
    let why = match failure {
        Failure::OutsideWorkspace | Failure::Kept | Failure::Refused => {
            "it is not to be read".to_owned()
        }
        Failure::Missing => "it does not exist".to_owned(),
        Failure::NotText => "it is not text".to_owned(),
        Failure::Unreadable => "it cannot be read".to_owned(),
        Failure::OutOfRange(lines) => format!("it has only {lines} lines"),
    };
    format!("The code pane cannot show {path}, because {why}.")
}

impl End {
    /// What to tell the owner about the session in `dir` once the terminal is restored.
    pub(crate) fn parting(&self, id: &str, dir: &Path, carried: &[String]) -> Parting {
        match self {
            Self::Quit => Parting::Plain(format!(
                "Session {id} is saved. Resume it with: quack resume {id}"
            )),
            Self::Erase if carried.is_empty() => Parting::Plain(format!(
                "Session {id} is ended and erased: its log, what it kept, the agent's \
                 transcript and the pull requests checked out for it are deleted."
            )),
            Self::Erase => Parting::Plain(format!(
                "Session {id} is ended and erased: its log, the agent's transcript and the pull \
                 requests checked out for it are deleted. What it kept is in {}, where \
                 /second-look in a new review finds the batch.",
                carried.join(" and ")
            )),
            Self::Dead(reason) => Parting::Failure(format!(
                "Session {id} cannot go on: {} Its log is kept in {}.",
                Closing(reason),
                dir.display()
            )),
            Self::Lost(agent::Error::NotFound(program)) => Parting::Failure(format!(
                "The agent cannot run because {program} is not on PATH. Session {id} is saved. \
                 Install Claude Code, then resume it with: quack resume {id}"
            )),
            Self::Lost(error) => Parting::Failure(format!(
                "The agent stopped: {} Session {id} is saved. Resume it with: quack resume \
                 {id}",
                Closing(error)
            )),
        }
    }
}

/// What the owner reads when the agent's own rules refuse it a tool. The agent runs with no one
/// to ask, where its rules let its built-in tools read only under the directory it works in, so
/// that refusal is said in those words; any other is its reason's first sentence.
fn denial(tool: &str, reason: &str) -> String {
    if reason.contains("don't ask mode") {
        return format!(
            "The agent was not allowed to use {tool} there: it reads only inside the directory \
             under review."
        );
    }
    let first = reason.split_inclusive(". ").next().unwrap_or(reason);
    format!(
        "The agent was not allowed to use {tool}: {}",
        Closing(first.trim())
    )
}

#[cfg(test)]
mod tests {
    use super::denial;

    #[test]
    fn a_refusal_of_the_agents_own_rules_is_one_sentence_the_owner_can_read() {
        let asked = "Permission to use Glob has been denied because Claude Code is running in \
                     don't ask mode. IMPORTANT: You *may* attempt to accomplish this action \
                     using other tools.";
        assert_eq!(
            denial("Glob", asked),
            "The agent was not allowed to use Glob there: it reads only inside the directory \
             under review."
        );
        assert_eq!(
            denial("Read", "The file is on the deny list. Ask the owner."),
            "The agent was not allowed to use Read: The file is on the deny list."
        );
    }
}
