use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use agent::{Agent, Launch, ToolServer};
use host::{Caller, Runtime, Session};
use tokio::sync::mpsc;

use crate::arrangement::Place;
use crate::check;
use crate::closing::Closing;
use crate::component::{self, Component};
use crate::config;
use crate::core::{self, Agents, Canvas, Core, End, Input, Opening, Parting, Summons};
use crate::editor::Editor;
use crate::failure::Failure;
use crate::follow;
use crate::invocation::{Invocation, Target, USAGE};
use crate::notes::{Places, Prepared, Scope};
use crate::settings::{self, Levels, Values};
use crate::shell::{self, Interrupt};
use crate::standing::{Standing, Terminal};
use crate::store::{self, Store};
use crate::talk::Talk;
use crate::terms::{Kit, Terms};
use tui::{Colour, Depth, Duck, Theme};

/// Carries out the command line and says what to tell the owner at the end.
pub(crate) async fn run(args: impl IntoIterator<Item = String>) -> Result<Parting, Failure> {
    match Invocation::parse(args).map_err(Failure::Usage)? {
        Invocation::Help => Ok(Parting::Plain(USAGE.to_owned())),
        Invocation::List => list().await,
        Invocation::Notes(scope) => {
            let places = Places::locate(component::DEFAULT, &here()?)?;
            notes(&places, scope, &Editor::from_env()).await
        }
        Invocation::Config => {
            let path = config::path()?;
            config::prepare(&path).await.map_err(Failure::Unmade)?;
            hand(&path, Kept::Settings, &Editor::from_env()).await
        }
        Invocation::Check(asked) => {
            let store = Store::locate()?;
            let id = match asked.target {
                Target::Session(id) => id,
                Target::Latest => store.latest(&here()?).await?,
            };
            check::check(&store, &runtime()?, id, asked.divergence).await
        }
        Invocation::Review(review) => {
            let standing = standing(review.flags).await?;
            let component = Component::locate(review.skill).map_err(Failure::Component)?;
            let store = Store::locate()?;
            let session = store.create(&runtime()?, &component, &review.dir).await?;
            let launched = review.kind.map(|kind| format!("kind {kind}"));
            start(
                session,
                standing,
                Opening::New(launched.into_iter().collect()),
            )
            .await
        }
        Invocation::Resume(resume) => {
            let standing = standing(resume.flags).await?;
            let store = Store::locate()?;
            let id = match resume.target {
                Target::Session(id) => id,
                Target::Latest => store.latest(&here()?).await?,
            };
            let session = store.open(&runtime()?, id, resume.divergence).await?;
            start(session, standing, Opening::Resumed).await
        }
    }
}

/// The settings the flags, the environment and the config file give, read before a session is
/// touched, so that a mistake in them stops quack first.
async fn standing(flags: Values) -> Result<Levels, Failure> {
    let path = config::path()?;
    gather(flags, &path, |name| std::env::var(name).ok()).await
}

/// The settings the flags, the environment as `read` gives it, and the config file at `config`
/// give.
pub(crate) async fn gather(
    flags: Values,
    config: &Path,
    read: impl Fn(&str) -> Option<String>,
) -> Result<Levels, Failure> {
    let environment = Values::environment(read).map_err(Failure::Setting)?;
    let file = config::read(config).await.map_err(Failure::Config)?;
    Ok(Levels {
        flag: flags,
        environment,
        file,
        ..Levels::default()
    })
}

/// Wires the session to the agent, the editor that follows the code and the terminal, and runs
/// it until it ends, with the settings `standing` gives and those remembered with the session.
async fn start(
    mut session: Session,
    standing: Levels,
    opening: Opening,
) -> Result<Parting, Failure> {
    let id = Failure::id(session.id())?;
    let remembered = store::remembered(&session).await;
    store::remember(&session, &standing.flag).await?;
    let standing = Standing {
        levels: Levels {
            remembered,
            ..standing
        },
        file: config::path()?,
        guess: Theme::guess(),
        terminal: Terminal {
            colour: Colour::detect(),
            depth: Depth::detect(),
            duck: Duck::detect(),
        },
    };
    let settings = standing.settings();
    let found = follow::reach(settings.follow.value.clone(), &settings.highlight).await;
    let manifest = session.describe().await.map_err(Failure::Host)?;
    let repo = session.header().workspace().to_owned();
    let places = Places::locate(&manifest.name, &repo)?;
    let notes = places
        .read()
        .await
        .map_err(|unread| Failure::Notes(id, unread))?;
    let terms = Terms::read(&manifest, settings.reads.value, &settings.never.value)
        .map_err(Failure::Manifest)?;
    let opening = opening
        .at(settings.blind.value.command(), &manifest)
        .at(Some(settings.depth.value.word()), &manifest);
    let (inbox, mut inputs) = mpsc::unbounded_channel();
    let serve = |caller: Caller, kit: &Kit| {
        let reader = session.reader(caller, core::asker(caller, inbox.clone()));
        let reader = reader.finding(core::finder());
        core::serve(inbox.clone(), reader, kit.reading.clone())
    };
    let serving = serve(Caller::Agent, &terms.kit);
    let tools = ToolServer::start(terms.kit.tools.clone(), serving)
        .await
        .map_err(|e| Failure::Agent(id, e))?;
    let conversation = match opening {
        Opening::New(_) => agent::Session::New(id),
        Opening::Resumed => agent::Session::Resume(id),
    };
    let launch = terms.launch(&repo, conversation, settings.model.value.clone(), &notes);
    let agent = Agent::start(&launch, &tools).map_err(|e| Failure::Agent(id, e))?;
    let restart = move |session| {
        Agent::start(
            &Launch {
                session,
                ..launch.clone()
            },
            &tools,
        )
    };
    let aide = match (&terms.aide, &settings.aide.value) {
        (Some(errands), settings::Aide::Runs(model)) => {
            let heard = inbox.clone();
            let serving = serve(Caller::Aide, &errands.kit);
            let aide = agent::SessionId::random();
            let launch = errands.launch(
                &repo,
                aide,
                model.clone(),
                &tui::help(&manifest, settings.keys.value),
            );
            let tools = ToolServer::start(errands.kit.tools.clone(), serving)
                .await
                .map_err(|e| Failure::Agent(id, e))?;
            let agent = Agent::start(&launch, &tools).map_err(|e| Failure::Agent(id, e))?;
            let restart = move |_| Agent::start(&launch, &tools);
            let talk = Talk::spawn(agent, restart, aide, move |said| {
                // The core has stopped listening only once the session has ended.
                let _heard = heard.send(Input::Aide(said));
            });
            Some((aide, talk))
        }
        (None, _) | (_, settings::Aide::Off) => None,
    };
    let (aide, errands) = aide.unzip();
    let reports = inbox.clone();
    let summons = Summons::editor(&settings, inbox.clone());
    let talk = Talk::spawn(agent, restart, id, move |heard| {
        // The core has stopped listening only once the session has ended.
        let _heard = inbox.send(Input::Agent(heard));
    });
    let found = found.spawn(move |report| {
        let _reported = reports.send(Input::Follow(report));
    });
    let size = crossterm::terminal::size().map_err(Failure::Terminal)?;
    let place = Place::locate()?;
    let mut core = Core::new(
        session,
        &manifest,
        Agents {
            agent: talk,
            aide: errands,
        },
        Editor::from_env(),
        place,
        Canvas { size, standing },
        summons,
    );
    let ended = shell::run(&mut core, &mut inputs, opening, &notes, found).await;
    let session = core.close().await;
    // The aide's conversation is never resumed, so nothing of it is kept.
    if let Some(aide) = aide {
        let _forgotten = aide.forget(&repo);
    }
    let end = ended.map_err(Failure::Terminal)?;
    let carried = match end {
        End::Erase => places
            .carry(&store::documents(&session))
            .await
            .map_err(Failure::Unmade)?,
        _ => Vec::new(),
    };
    let parting = end.parting(session.id(), session.dir(), &carried);
    if let End::Erase = end {
        let agents = id.forget(&repo);
        session.erase().await.map_err(Failure::Host)?;
        agents.map_err(|error| Failure::Forget(id, error))?;
    }
    Ok(parting)
}

/// Opens the notes of this scope in the owner's editor, making them first when they are missing,
/// and says where they are.
pub(crate) async fn notes(
    places: &Places,
    scope: Scope,
    editor: &Editor,
) -> Result<Parting, Failure> {
    let prepared = places.prepare(scope).await.map_err(Failure::Unmade)?;
    let mut parting = hand(prepared.path(), Kept::Notes, editor).await?;
    if let Prepared::Exposed(path) = &prepared {
        let dir = path.parent().unwrap_or(path);
        parting.add(&format!(
            "{} has a .gitignore of its own, so it does not ignore itself and git may show your \
             notes.",
            dir.display()
        ));
    }
    Ok(parting)
}

/// What the owner keeps in a file quack opens for them.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kept {
    Notes,
    Settings,
}

impl Kept {
    fn word(self) -> &'static str {
        match self {
            Kept::Notes => "notes",
            Kept::Settings => "settings",
        }
    }
}

/// Hands the terminal to the owner's editor on the file at `path` and says where it is after.
pub(crate) async fn hand(path: &Path, kept: Kept, editor: &Editor) -> Result<Parting, Failure> {
    let word = kept.word();
    Ok(match editor.open(path) {
        None => Parting::Plain(format!(
            "No editor is set, so your {word} are not opened. They are in {}; set VISUAL or \
             EDITOR to open them from quack.",
            path.display()
        )),
        Some(edit) => {
            let interrupt = Interrupt::install().map_err(Failure::Terminal)?;
            let outcome = shell::lend(edit, &interrupt).await;
            edited(outcome, path, kept)
        }
    })
}

/// What came of editing the file at `path`, with where it is.
fn edited(outcome: io::Result<ExitStatus>, path: &Path, kept: Kept) -> Parting {
    let place = format!("Your {} are in {}.", kept.word(), path.display());
    match outcome {
        Ok(status) if status.success() => Parting::Plain(place),
        Ok(status) => {
            Parting::Failure(format!("The editor ended with {} {place}", Closing(status)))
        }
        Err(error) => Parting::Failure(format!(
            "The editor could not be started: {} {place}",
            Closing(error)
        )),
    }
}

/// One line per session over the current directory: id, creation time, status line.
async fn list() -> Result<Parting, Failure> {
    let dir = here()?;
    let store = Store::locate()?;
    let headers = store.over(&dir).await?;
    if headers.is_empty() {
        return Ok(Parting::Plain(format!(
            "There are no sessions over {}.",
            dir.display()
        )));
    }
    let mut lines = Vec::new();
    for header in &headers {
        let status = store.status(header).await;
        lines.push(format!(
            "{}  {}  {}",
            header.id(),
            humantime::format_rfc3339_seconds(header.created()),
            status.as_deref().unwrap_or("no status is recorded yet")
        ));
    }
    Ok(Parting::Plain(lines.join("\n")))
}

fn runtime() -> Result<Runtime, Failure> {
    Runtime::new().map_err(Failure::Host)
}

fn here() -> Result<PathBuf, Failure> {
    std::env::current_dir().map_err(|e| Failure::Directory(PathBuf::from("."), e))
}
