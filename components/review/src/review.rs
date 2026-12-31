use crate::ahead::{self, Ahead, unshown};
use crate::bindings::exports::quack::skill::session::{Action, Aide, Effect, Manifest, Remark};
use crate::bindings::quack::batch::findings::Status;
use crate::bindings::quack::feedback::reads::{Author, Observation};
use crate::bindings::quack::skill::score::Score;
use crate::bindings::quack::skill::view::{Body, Gauge, Pane, Share, View};
use crate::bindings::quack::walk::walker::{self, Progress, Reference, Stage, Whereabouts};
use crate::blind::{self, Blind, Remarked, Switch};
use crate::bookmarks::{self, Marks, Toggled};
use crate::change;
use crate::command::{self, Command, Steps};
use crate::define::{self, Found};
use crate::depth::{Depth, Left, Room};
use crate::inner::Inner;
use crate::kind::{Choice, Kind};
use crate::look;
use crate::pace::{self, Leaning, Pace};
use crate::pick::{self, Listing, Opinions};
use crate::refusal::{Reader, Refusal};
use crate::score;
use crate::stops::{self, Stop};
use crate::text::{Asked, Closing, Known, Noted, Ordinal, Text};
use crate::tools::{self, Made, Reply, Terms};
use crate::view::{self, Seen, Spot};
use kit::types::Span;

/// The name an action digs into, when it digs.
fn dug(action: &Action) -> Option<String> {
    match action {
        Action::Dug(pointer) => Some(pointer.name.clone()),
        Action::Command(line) => match Command::parse(line) {
            Ok(Command::Dig(name)) => Some(name.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// Searches for the definition a dig asks for and lays the one it finds over the screen. A pull
/// request's code is not in the repository searched, so there the agent is asked.
async fn define(inner: &impl Inner, name: &str) -> Found {
    if inner.position().stage == Stage::Planning || inner.opened().is_some() {
        return Found::Nothing;
    }
    let found = define::find(inner, name).await;
    if let Found::One(reference) = &found {
        let laid = inner.refer(reference.clone(), Whereabouts::Workspace).await;
        if laid.is_err() {
            return Found::Nothing;
        }
        change::mark(inner).await;
    }
    found
}

/// What an action shows that has to be waited for, before the review's own state is taken up:
/// the next stop, the definition a dig finds by itself, or the bookmark gone to, laid over the screen in place
/// of a bookmark already there.
pub(crate) async fn go(inner: &impl Inner, action: &Action) -> Result<Found, Refusal> {
    if let Some(name) = dug(action) {
        return Ok(define(inner, &name).await);
    }
    if let Some(ahead) = ahead::open(inner, action).await {
        return Ok(Found::Ahead(ahead));
    }
    let to = match action {
        Action::Hopped(way) => Some(bookmarks::toward(inner, *way)?),
        Action::Picked(pick) if pick.pane == <Marks as pick::Listing>::PANE => {
            bookmarks::picked(inner, &pick.item, &pick.verb)
        }
        _ => None,
    };
    let Some(to) = to else {
        return Ok(Found::Nothing);
    };
    let reference = to.reference();
    // Going from one bookmark to another leaves one of them over the screen, not both.
    let shown = inner.position().trail.pop();
    let shown = shown.filter(|shown| shown.span != reference.span);
    if shown.is_some_and(|shown| bookmarks::holds(inner, &shown.span)) {
        inner.back()?;
    }
    inner.refer(reference, Whereabouts::Workspace).await?;
    Ok(Found::Nothing)
}

pub(crate) fn manifest(inner: &impl Inner) -> Manifest {
    let mut tools = tools::specs();
    tools.extend(inner.tools());
    Manifest {
        name: "review".into(),
        prompt: include_str!("../../../skill/review.md").into(),
        tools,
        commands: command::specs(),
        builtins: ["Read", "Grep", "Glob"].map(String::from).to_vec(),
        aide: Some(Aide {
            prompt: include_str!("../../../skill/aide.md").into(),
            tools: vec![tools::LAY.into()],
            builtins: ["Read", "Grep", "Glob"].map(String::from).to_vec(),
        }),
    }
}

/// What the owner did that the agent should hear with the owner's next message.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum News {
    Adopted(String),
    Reopened(String),
    Removed(String),
    /// The owner gave a finding a score, with the agent's own when it had one.
    Scored {
        name: String,
        score: Score,
        judged: Option<Score>,
    },
    SetAside {
        name: String,
        reason: Text,
    },
    Answered {
        name: String,
        question: Ordinal,
        answer: Text,
    },
    Finished,
    Dismissed {
        observation: Observation,
        reason: Option<Text>,
    },
    Restored(Observation),
    /// The owner said what kind of review this is.
    Chose(Kind),
    /// The owner said how deep the review goes, with what that leaves of the walk.
    Paced(Depth, Rest),
    /// The owner went back from what was dug into, and sees this.
    Back(Seen),
    /// The owner went to a bookmark of theirs, which is this reference.
    Hopped(Reference),
    /// The owner dug into a name and a search of the repository put its definition on screen.
    Dug(Reference),
    /// The aide put lines on screen on an errand of the owner's.
    Laid(Reference),
    /// The owner moved on, and a stop of the plan is on screen until the agent shows a piece.
    Previewed(Ahead),
    /// The owner reads each piece before the agent's read of it shows, or no longer does.
    Blind(Switch),
    /// The owner asks about a piece whose read they have not seen.
    Asking,
    /// The owner said what they make of the piece with this title before seeing its read.
    Called(String),
}

/// A file left of the walk, as a depth the owner chose leaves it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct File {
    ordinal: Ordinal,
    path: String,
    /// The places it has room for.
    places: u32,
    /// The places picked in the plan that are kept, when the plan named its places.
    picked: Vec<Stop>,
}

/// What a depth the owner chose applies to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Rest {
    /// The plan, which is still to be accepted.
    Plan,
    /// The files left of the walk, and the places the plan counted in them.
    Walk { files: Vec<File>, planned: u32 },
    /// Nothing: the walk has finished.
    Nothing,
}

impl News {
    fn line(&self) -> String {
        match self {
            Self::Adopted(name) => format!("[tool] The owner adopted \"{name}\"."),
            Self::Reopened(name) => format!("[tool] The owner reopened \"{name}\"."),
            Self::Removed(name) => format!(
                "[tool] The owner removed \"{name}\" from the batch. It is no longer a finding; \
                 do not record it again unless the owner asks."
            ),
            Self::Scored {
                name,
                score,
                judged,
            } => {
                let instead = match judged {
                    Some(judged) if judged != score => {
                        format!(", where you said {}", score::word(*judged))
                    }
                    _ => String::new(),
                };
                format!(
                    "[tool] The owner scored \"{name}\" {}{instead}. Their score stands; weigh \
                     it when you score what comes next.",
                    score::word(*score)
                )
            }
            Self::SetAside { name, reason } => {
                format!(
                    "[tool] The owner set \"{name}\" aside: {}",
                    Closing(reason.as_str())
                )
            }
            Self::Answered {
                name,
                question,
                answer,
            } => format!(
                "[tool] The owner answered question {question} of \"{name}\": {}",
                Closing(answer.as_str())
            ),
            Self::Finished => {
                "[tool] The walk has finished: every section is walked or delegated.".into()
            }
            Self::Dismissed {
                observation,
                reason,
            } => {
                let reason = match reason {
                    Some(reason) => format!(" Their reason: {}", Closing(reason.as_str())),
                    None => String::new(),
                };
                format!(
                    "[tool] The owner dismissed {}{reason} Take it as guidance \
                     for the rest of the review.",
                    whose(observation)
                )
            }
            Self::Restored(observation) => format!(
                "[tool] The owner restored {} It stands again.",
                whose(observation)
            ),
            Self::Chose(kind) => format!(
                "[tool] The owner chose {}: {}. Propose the plan with that kind.",
                kind.a(),
                kind.batch()
            ),
            Self::Paced(depth, Rest::Plan) => {
                let room = match depth.cap() {
                    Some(cap) => format!(
                        "Its plan has room for {cap} places in all: keep the ones that decide \
                         the rest and name what you drop in left_out with the reason. If the \
                         plan you proposed counts more, propose it again within that."
                    ),
                    None => "Its plan stops wherever there is a decision to look at.".into(),
                };
                format!(
                    "[tool] The owner chose {}. {room} {}",
                    depth.a(),
                    depth.writing()
                )
            }
            Self::Paced(depth, Rest::Walk { files, planned }) => {
                let room: u32 = files.iter().map(|file| file.places).sum();
                let each: Vec<String> = files
                    .iter()
                    .map(|file| {
                        let picked: Vec<String> = file
                            .picked
                            .iter()
                            .map(|stop| format!("{}-{} {}", stop.first, stop.last, stop.what))
                            .collect();
                        let File {
                            ordinal,
                            path,
                            places,
                            ..
                        } = file;
                        match picked.is_empty() {
                            true => format!("{ordinal}. {path} {places}"),
                            false => format!("{ordinal}. {path} {places} ({})", picked.join(", ")),
                        }
                    })
                    .collect();
                let which = match files.iter().any(|file| !file.picked.is_empty()) {
                    true => {
                        "The places named are the weightiest of those you picked and have not \
                         shown: show those."
                    }
                    false => {
                        "Pick for them the places that decide the rest: where a decision is \
                         made, a rule is kept or broken, an error is handled, or the change can \
                         be wrong; not the first ones of a file."
                    }
                };
                format!(
                    "[tool] The owner switched to {} for the rest of the walk. The files left \
                     have room for {} where the plan counted {planned}: {}. {which} Skip a file \
                     with no room whole, with one line saying what it holds, and move on. Lines \
                     the owner asks about are shown whatever the room. {}",
                    depth.a(),
                    view::count(room as usize, "place", "places"),
                    each.join("; "),
                    depth.writing()
                )
            }
            Self::Previewed(ahead) => ahead.news(),
            Self::Blind(Switch::On) => {
                "[tool] From here on the owner reads each piece before your read of it shows: \
                 the feedback box hides it until they say what they make of the piece. Call \
                 feedback as always. Keep the walk-through to what the piece is and does, with no \
                 ▲ line and no word on what another design would do better, and \
                 leave what may be wrong with it to your read."
                    .into()
            }
            Self::Blind(Switch::Off) => {
                "[tool] The owner sees your read of each piece at once again.".into()
            }
            Self::Asking => "[tool] The owner has not seen your read of this piece yet: answer \
                             without giving it away."
                .into(),
            Self::Called(title) => format!(
                "[tool] The owner said what follows before seeing your read of \"{title}\", \
                 which they see now. If it is their own read of the piece, compare the two in \
                 at most three marked lines: a + line for what they saw that you did not, once \
                 you have checked it in the code, a → line for what you saw that they did \
                 not, and one plain line if you both saw the same. Add what they caught to your \
                 read by calling feedback again. If it is a request and not a read, do what it \
                 asks."
            ),
            Self::Back(Seen::Piece(piece)) => format!(
                "[tool] The owner went back from what was dug into: the code pane shows the \
                 walk's piece, \"{}\", again.",
                piece.title
            ),
            Self::Back(Seen::Reference(reference)) => format!(
                "[tool] The owner went back from what was dug into: the code pane shows the \
                 reference \"{}\", lines {} to {} of {}, again.",
                reference.title, reference.span.first, reference.span.last, reference.span.path
            ),
            Self::Back(Seen::Nothing) => {
                "[tool] The owner went back from what was dug into: the code pane shows no \
                 code."
                    .into()
            }
            Self::Hopped(reference) => format!(
                "[tool] The owner went to a bookmark of theirs: the code pane shows lines {} to \
                 {} of {}, laid over what it showed.",
                reference.span.first, reference.span.last, reference.span.path
            ),
            Self::Dug(reference) => format!(
                "[tool] The owner dug into `{}`: a search of the repository found it defined in \
                 one place, and the code pane shows that, lines {} to {} of {}, laid over what \
                 it showed. You did not choose it, so read it before you speak of it.",
                reference.title, reference.span.first, reference.span.last, reference.span.path
            ),
            Self::Laid(reference) => format!(
                "[tool] The owner sent their aide to find code, and it put \"{}\", lines {} to \
                 {} of {}, on the code pane, laid over what it showed. You did not choose it, \
                 so read it before you speak of it.",
                reference.title, reference.span.first, reference.span.last, reference.span.path
            ),
            Self::Paced(depth, Rest::Nothing) => format!(
                "[tool] The owner switched to {}. {}",
                depth.a(),
                depth.writing()
            ),
        }
    }
}

/// An observation as a line of news names it: `your observation 4, a concern: "It ignores
/// errors."`, or `comment 4 by the reviewer ada: "Why a loop?"`.
fn whose(observation: &Observation) -> String {
    match &observation.author {
        Author::Agent => format!(
            "your observation {}, {}: {}",
            observation.number,
            view::a(observation.kind),
            Closing(&format!("\"{}\"", view::flat(&observation.text)))
        ),
        Author::Reviewer(name) => format!(
            "comment {} by the reviewer {name}: {}",
            observation.number,
            Closing(&format!("\"{}\"", view::flat(&observation.text)))
        ),
    }
}

/// The review's own state: news the agent has not heard yet, the kind of review, how deep it goes
/// and how the owner goes through it. The plan, the walk and the batch live in the inner
/// components.
#[derive(Debug, Default)]
pub(crate) struct Review {
    news: Vec<News>,
    kind: Choice,
    depth: Depth,
    /// The depth the plan was proposed at.
    planned: Depth,
    /// The room the files left have, once the owner changed the depth during the walk.
    room: Option<Room>,
    pace: Pace,
    synopsis: Synopsis,
    /// What was found for the action under way, until the action takes it.
    found: Found,
    blind: Blind,
    /// How many pieces the owner gave their own read of before seeing the agent's.
    calls: u32,
}

/// Where the synopsis pane is once the walk has begun; while planning it is always shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Synopsis {
    /// Put away, as it is when the walk begins: it is read once.
    #[default]
    Away,
    /// Shown again, as the owner asked.
    Shown,
}

impl Review {
    /// Takes in a tool's reply and returns the text for the agent, with what became of the kind
    /// it proposed.
    pub(crate) fn hear(&mut self, inner: &impl Inner, mut reply: Reply) -> String {
        self.news.extend(reply.news);
        match reply.made {
            Some(Made::Plan) => {
                self.planned = self.depth;
                self.room = None;
                if let Some(cap) = self.depth.cap() {
                    reply.text.push_str(&format!(
                        "\nIt is {}, whose plan has room for {cap} places in all.",
                        self.depth.a()
                    ));
                }
            }
            Some(Made::Piece) => {
                inner.stops(|stops| stops.ahead = None);
                self.pace.shown();
                reply.text.extend(astray(inner));
                reply.text.extend(self.roomy(inner));
            }
            None => {}
        }
        let Some(proposed) = reply.kind else {
            return reply.text;
        };
        let kind = match self.kind {
            Choice::Owner(chosen) => chosen,
            Choice::Unsaid | Choice::Proposed(_) => {
                self.kind = Choice::Proposed(proposed);
                proposed
            }
        };
        let said = match kind == proposed {
            true => format!("It is {}: {}.", kind.a(), kind.batch()),
            false => format!(
                "The owner chose {}, so it stays one: {}.",
                kind.a(),
                kind.batch()
            ),
        };
        format!("{}\n{said}", reply.text)
    }

    #[cfg(test)]
    pub(crate) fn kind(&self) -> Choice {
        self.kind
    }

    /// What a tool call is held to.
    pub(crate) fn terms(&self) -> Terms {
        Terms {
            kind: self.kind.kind(),
            depth: self.depth,
        }
    }

    /// The view, its plan named for the depth when the depth bounds it.
    pub(crate) fn view(&self, inner: &impl Inner) -> View {
        let mut view = view::render(inner, self.kind);
        let position = inner.position();
        let piece = position.piece.as_ref().map(|piece| &piece.span);
        let walking = position.stage == Stage::Walking && ahead::shown(inner).is_none();
        if walking && self.blind.hides(piece) {
            let feedback = view
                .panes
                .iter_mut()
                .find(|pane| pane.id == <Opinions as Listing>::PANE);
            if let Some(feedback) = feedback {
                feedback.body = Body::Items(blind::waiting());
            }
        }
        let summary = |pane: &&mut Pane| pane.id == view::SUMMARY_PANE;
        if let Some(done) = view.panes.iter_mut().find(summary)
            && let Body::Prose(text) = &mut done.body
        {
            if self.calls > 0 {
                text.push_str(&format!(
                    "\n+ You gave your own read first of {}.",
                    view::count(self.calls as usize, "piece", "pieces")
                ));
            }
            let verdicts = inner.verdicts(|verdicts| verdicts.clone());
            if !verdicts.is_empty() {
                text.push_str(&format!("\nThe second look: {}.", look::counts(&verdicts)));
            }
        }
        let planning = inner.position().stage == Stage::Planning;
        if !planning && self.synopsis == Synopsis::Away {
            view.panes.retain(|pane| pane.id != view::SYNOPSIS_PANE);
        }
        let plan = view.panes.iter_mut().find(|pane| pane.id == "plan");
        if let (Some(plan), Some(_)) = (plan, self.depth.cap()) {
            plan.title = format!("{} · {}", plan.title, self.depth.word());
        }
        if !view.gauges.is_empty() {
            let (done, all) = self.depth.level();
            let depth = Share {
                label: self.depth.word().into(),
                done,
                all,
            };
            // The run shows from its second piece, so that one piece passed says nothing.
            let run = self.pace.run().filter(|(_, length)| *length > 1);
            let pace = run.map(|(leaning, done)| {
                let label = match leaning {
                    Leaning::Lighter => "moving on",
                    Leaning::Deeper => "stopping",
                };
                Gauge::Level(Share {
                    label: label.into(),
                    done,
                    all: pace::RUN,
                })
            });
            let at = 1.min(view.gauges.len());
            view.gauges
                .splice(at..at, [Gauge::Level(depth)].into_iter().chain(pace));
        }
        view
    }

    /// What the agent hears of the room the current file has, after the owner changed the depth:
    /// how much, or that the piece just shown is past it.
    fn roomy(&self, inner: &impl Inner) -> Option<String> {
        let position = inner.position();
        let places = self.room.as_ref()?.of(position.at?.section)?;
        let room = view::count(places as usize, "place", "places");
        Some(match position.pieces > places {
            false => format!(" At {}, this file has room for {room}.", self.depth.a()),
            true => format!(
                " That is past the {room} {} leaves this file: unless the owner asked for this \
                 piece, skip what is left of the file with one line and call next_section.",
                self.depth.a()
            ),
        })
    }

    /// The owner says how deep the review goes, which they may do at any time: the plan is held
    /// to it, or the files left of the walk are given the room it leaves.
    pub(crate) fn pace(&mut self, inner: &impl Inner, depth: Depth) -> Vec<Effect> {
        self.depth = depth;
        self.pace.restart();
        self.news.retain(|news| !matches!(news, News::Paced(..)));
        let spot = Spot::read(inner);
        let then = "The agent hears it with your next message.";
        let (rest, said) = match spot.position.stage {
            Stage::Planning => {
                let room = match depth.cap() {
                    Some(cap) => format!("the plan has room for {cap} stops"),
                    None => "the plan stops wherever there is a decision to look at".into(),
                };
                (Rest::Plan, format!("This is {}: {room}.", depth.a()))
            }
            Stage::Walking => {
                let left = left(&spot);
                let planned: u32 = left.iter().map(|left| left.planned).sum();
                let paths: Vec<&str> = spot
                    .parts()
                    .iter()
                    .flat_map(|part| &part.sections)
                    .map(|section| section.path.as_str())
                    .collect();
                let path = |section: u32| paths.get(section as usize).copied().unwrap_or("");
                let (room, picked) = fit(inner, &left, path, self.planned, depth);
                let files = left.iter().zip(picked).map(|(left, picked)| File {
                    ordinal: Ordinal::of(left.section),
                    path: path(left.section).to_owned(),
                    places: room.of(left.section).unwrap_or(0),
                    picked,
                });
                let files: Vec<File> = files.collect();
                let kept = files
                    .iter()
                    .map(|file| (file.path.clone(), file.picked.clone()));
                let kept = (depth != self.planned).then(|| kept.collect());
                inner.stops(|stops| stops.keep(kept));
                let rest = Rest::Walk { files, planned };
                let said = format!(
                    "This is now {}: the {} left have room for {}, where the plan counted \
                     {planned}.",
                    depth.a(),
                    view::count(left.len(), "file", "files"),
                    view::count(room.total() as usize, "stop", "stops")
                );
                // At the depth it was planned at, the plan's own counts stand.
                self.room = (depth != self.planned).then_some(room);
                (rest, said)
            }
            Stage::Finished => (Rest::Nothing, format!("This is now {}.", depth.a())),
        };
        self.news.push(News::Paced(depth, rest));
        vec![Effect::Notice(format!("{said} {then}"))]
    }

    /// The owner digs into a name or a question: a definition the search found is on screen
    /// already, and the aide is sent for anything else.
    pub(crate) fn dig(
        &mut self,
        inner: &impl Inner,
        name: Text,
        at: Option<Span>,
    ) -> Result<Vec<Effect>, Refusal> {
        let stage = inner.position().stage;
        if stage == Stage::Planning {
            return Err(walker::Refusal::WrongStage(stage).into());
        }
        let found = std::mem::take(&mut self.found);
        let sees = Spot::read(inner).on_screen().map_or(String::new(), |span| {
            format!(
                " The code pane shows lines {} to {} of {}.",
                span.first, span.last, span.path
            )
        });
        if define::word(&name.to_string()).is_none() {
            return Ok(vec![Effect::Ask(format!(
                "The owner asks to dig: \"{name}\".{sees} Put the code that answers it on \
                 their screen, each thing worth seeing laid over the last, then say what it \
                 shows."
            ))]);
        }
        let at = at.map_or(String::new(), |at| {
            format!(", which they point at on line {} of {}", at.first, at.path)
        });
        let places = match found {
            Found::One(_) => {
                if let Seen::Reference(reference) = Spot::read(inner).seen() {
                    self.moved(News::Dug(reference));
                }
                return Ok(Vec::new());
            }
            Found::Several(hits) => {
                let places: Vec<String> = hits
                    .iter()
                    .map(|hit| format!("{}:{}", hit.path, hit.line))
                    .collect();
                format!(
                    " A search of the repository found definitions of that name at {}; put \
                     the one the code means on their screen.",
                    view::listed(&places.iter().map(String::as_str).collect::<Vec<_>>())
                )
            }
            Found::Nothing | Found::Ahead(_) => {
                " A search of the repository for its definition found none; find \
                               where it is defined and put that on their screen."
                    .to_owned()
            }
        };
        Ok(vec![Effect::Ask(format!(
            "The owner digs into `{name}`{at}.{sees}{places} Then say in a line or two what it \
             is."
        ))])
    }

    /// The owner goes back from what was dug into; the agent hears where to with their next
    /// message.
    pub(crate) fn back(
        &mut self,
        inner: &impl Inner,
        steps: Steps,
    ) -> Result<Vec<Effect>, Refusal> {
        match steps {
            Steps::One => inner.back()?,
            Steps::Some(steps) => {
                for _ in 0..steps {
                    inner.back()?;
                }
            }
            Steps::All => inner.surface()?,
        }
        self.moved(News::Back(Spot::read(inner).seen()));
        Ok(Vec::new())
    }

    /// The owner moves the walk on with the command, which the agent hears as their word.
    pub(crate) fn next(&mut self) -> Vec<Effect> {
        vec![self.tell("next".into())]
    }

    /// Turns the owner's reading of each piece before the agent's read on or off. The piece on
    /// screen keeps its read in sight.
    pub(crate) fn blind(&mut self, inner: &impl Inner, switch: Switch) -> Vec<Effect> {
        let said = match switch {
            Switch::On => {
                let seen = inner.position().piece.map(|piece| piece.span);
                self.blind = Blind::On(seen);
                "From the next piece on, the agent's read stays hidden until you say what you \
                 make of the piece; /reveal shows it without that, and /blind off ends it."
            }
            Switch::Off => {
                self.blind = Blind::Off;
                "The agent's read of each piece shows at once again."
            }
        };
        self.news.retain(|news| !matches!(news, News::Blind(_)));
        self.news.push(News::Blind(switch));
        vec![Effect::Notice(said.into())]
    }

    /// Shows the read the owner has not given their own for.
    pub(crate) fn reveal(&mut self, inner: &impl Inner) -> Vec<Effect> {
        let piece = inner.position().piece.map(|piece| piece.span);
        match self.blind.reveal(piece.as_ref()) {
            true => Vec::new(),
            false => vec![Effect::Notice(
                "No read is hidden: /blind on hides the agent's read of each piece until you \
                 give yours."
                    .into(),
            )],
        }
    }

    /// Asks for a second opinion on an observation.
    pub(crate) fn challenge(&mut self, noted: &Noted) -> Vec<Effect> {
        let observation = noted.observation();
        let whose = match noted.reviewer() {
            Some(name) => format!("a comment by the reviewer {name}"),
            None => format!("{} of the review agent's", view::a(observation.kind)),
        };
        vec![Effect::Ask(format!(
            "The owner asks for a second opinion on {whose}, on {}: \"{}\". Read those lines and \
             what they depend on, then argue the other side: say in at most four lines why it \
             may be wrong, overstated or not worth acting on, each reason resting on code you \
             read. If you find no sound reason against it, say in one line that it holds and \
             what convinced you.",
            view::place(&observation.site),
            view::flat(&observation.text)
        ))]
    }

    /// Asks for a second opinion on the agent's read of the piece on screen.
    pub(crate) fn doubt(&mut self, inner: &impl Inner) -> Vec<Effect> {
        let piece = inner.position().piece.map(|piece| piece.span);
        let hidden = self.blind.hides(piece.as_ref());
        let account = inner.accounts().into_iter().find_map(|account| {
            let here = Some(&account.piece.span) == piece.as_ref();
            let read = account.read.filter(|_| here)?;
            Some((account.piece, read))
        });
        let Some((piece, read)) = account.filter(|_| !hidden) else {
            return vec![Effect::Notice(
                "No read of the piece on screen is there to challenge yet.".into(),
            )];
        };
        let observations: Vec<String> = read
            .observations
            .iter()
            .map(|observation| {
                format!(
                    "{} on {}: {}",
                    view::a(observation.kind),
                    view::place(&observation.site),
                    view::flat(&observation.text)
                )
            })
            .collect();
        let observations = match observations.is_empty() {
            true => "It has no observations.".to_owned(),
            false => format!("Its observations: {}.", observations.join("; ")),
        };
        vec![Effect::Ask(format!(
            "The owner asks for a second opinion on the review agent's read of \"{}\", {}: \
             \"{}\" {observations} Read those lines and what they depend on, then argue the \
             other side: say in at most four lines what the read missed or got wrong, each \
             resting on code you read. If you find nothing, say in one line that the read holds.",
            piece.title,
            view::place(&piece.span),
            read.overall
        ))]
    }

    /// Asks the agent to check an earlier batch against the code as it is now.
    pub(crate) fn second_look(&mut self, inner: &impl Inner) -> Vec<Effect> {
        let batch = match inner.all().is_empty() {
            true => {
                "The batch is kept in .quack/batch.md: read it, and if it is not there say so \
                 and stop."
            }
            false => "The batch is this session's: call where_we_are for its findings.",
        };
        let then = match inner.position().stage {
            Stage::Planning => {
                "Then propose a plan whose places are the findings not fixed, each with what is \
                 still missing as its reason, and leave the fixed ones out. If every finding is \
                 fixed, say so and propose no plan."
            }
            Stage::Walking | Stage::Finished => {
                "Then show the owner each finding not fixed with refer, one a turn, and say \
                 what is still missing."
            }
        };
        vec![self.tell(format!(
            "[tool] The owner asks for a second look at the batch of an earlier review, now that \
             they have worked on it. {batch} For each finding, read the code as it is now and \
             decide whether it is fixed, partly fixed or untouched; report every one with \
             second_look. {then}"
        ))]
    }

    /// Ends the review, a batch with findings kept first for a second look.
    pub(crate) fn end(&self, inner: &impl Inner) -> Vec<Effect> {
        let kept = !inner.all().is_empty();
        let kept = kept.then(|| Effect::Keep(view::document(inner, self.kind)));
        kept.into_iter().chain([Effect::End]).collect()
    }

    /// Shows the synopsis pane during the walk, or puts it away again.
    pub(crate) fn synopsis(&mut self) -> Vec<Effect> {
        self.synopsis = match self.synopsis {
            Synopsis::Away => Synopsis::Shown,
            Synopsis::Shown => Synopsis::Away,
        };
        Vec::new()
    }

    /// The owner bookmarks lines, or takes the bookmarks on them off.
    pub(crate) fn bookmark(&mut self, inner: &impl Inner, span: Span) -> Vec<Effect> {
        let from = match Spot::read(inner).seen() {
            Seen::Piece(piece) => piece.title,
            Seen::Reference(reference) => reference.title,
            Seen::Nothing => String::new(),
        };
        let place = view::place(&span);
        let said = match inner.bookmarks(|bookmarks| bookmarks.toggle(span, from)) {
            Toggled::Set(number) => format!(
                "Bookmark {number} is {place}: {{key next-bookmark}} and \
                 {{key previous-bookmark}} go through your bookmarks, and {{key bookmark}} on its \
                 line takes it off."
            ),
            Toggled::Removed(1) => format!("The bookmark on {place} is taken off."),
            Toggled::Removed(count) => format!("The {count} bookmarks on {place} are taken off."),
        };
        vec![Effect::Notice(said)]
    }

    /// The owner went to a bookmark, which [`go`] laid over the screen; the agent hears where
    /// with their next message.
    pub(crate) fn hopped(&mut self, inner: &impl Inner) -> Vec<Effect> {
        if let Seen::Reference(reference) = Spot::read(inner).seen() {
            self.moved(News::Hopped(reference));
        }
        Vec::new()
    }

    /// Keeps only the last place the owner moved the code pane to themselves.
    fn moved(&mut self, news: News) {
        self.news
            .retain(|news| !matches!(news, News::Back(_) | News::Hopped(_) | News::Dug(_)));
        self.news.push(news);
    }

    /// Offers the owner the next depth the way their last pieces lean, when there is one.
    fn offer(&self, leaning: Leaning) -> Option<Effect> {
        let (depth, seen, more) = match leaning {
            Leaning::Lighter => (self.depth.lighter()?, "moved straight on from", "fewer"),
            Leaning::Deeper => (
                self.depth.deeper()?,
                "stopped to ask about or act on each of",
                "more",
            ),
        };
        Some(Effect::Notice(format!(
            "You {seen} the last {} pieces. Type /{} to stop at {more} places in the files \
             left, or carry on as you are.",
            pace::RUN,
            depth.word()
        )))
    }

    /// Keeps the batch as a document, without the findings a second look found fixed, which the
    /// owner hears. A PR review's comments go out without saying where each stands, so the owner
    /// hears which they have not adopted.
    pub(crate) fn keep(&self, inner: &impl Inner) -> Vec<Effect> {
        let mut effects = vec![Effect::Keep(view::document(inner, self.kind))];
        let (remaining, fixed) = look::remaining(inner);
        if !fixed.is_empty() {
            let numbers: Vec<String> = fixed
                .iter()
                .map(|finding| finding.number.to_string())
                .collect();
            effects.push(Effect::Notice(format!(
                "It leaves out {} the second look found fixed: {}. They stay in the batch pane, and another /second-look that finds one not fixed brings it back.",
                view::count(fixed.len(), "finding", "findings"),
                numbers.join(", ")
            )));
        }
        let open: Vec<String> = remaining
            .into_iter()
            .filter(|finding| finding.status == Status::Open)
            .map(|finding| finding.number.to_string())
            .collect();
        if self.kind.kind() == Kind::Pr && !open.is_empty() {
            effects.push(Effect::Notice(format!(
                "It includes {} you have not adopted: {}. Set aside or remove what the author \
                 should not read.",
                view::count(open.len(), "comment", "comments"),
                open.join(", ")
            )));
        }
        effects
    }

    /// The owner says what kind of review this is, which they may do until the walk starts.
    pub(crate) fn choose(
        &mut self,
        inner: &impl Inner,
        kind: Kind,
    ) -> Result<Vec<Effect>, Refusal> {
        if !matches!(inner.position().stage, Stage::Planning) {
            return Err(Refusal::KindFixed(self.kind.kind()));
        }
        self.kind = Choice::Owner(kind);
        self.news.push(News::Chose(kind));
        Ok(vec![Effect::Notice(format!(
            "This is {}: {}. The agent hears it with your next message.",
            kind.a(),
            kind.batch()
        ))])
    }

    /// The owner's action, after what `go` found for it.
    pub(crate) fn after(
        &mut self,
        inner: &impl Inner,
        action: Action,
        found: Found,
    ) -> Result<Vec<Effect>, String> {
        self.found = found;
        self.act(inner, action)
    }

    pub(crate) fn act(
        &mut self,
        inner: &impl Inner,
        action: Action,
    ) -> Result<Vec<Effect>, String> {
        let walking = matches!(inner.position().stage, Stage::Walking);
        let previewed = match std::mem::take(&mut self.found) {
            Found::Ahead(ahead) => {
                let notice = Effect::Notice(ahead.notice());
                self.news.push(News::Previewed(ahead));
                Some(notice)
            }
            found => {
                self.found = found;
                None
            }
        };
        let mut leaning = None;
        let acted = match action {
            Action::Said(remark) => {
                match remark.about.is_none() && pace::passing(&remark.text) {
                    true if walking => leaning = self.pace.pass(),
                    true => {}
                    false => self.pace.stop(),
                }
                self.said(inner, remark)
            }
            Action::Picked(chosen) => {
                self.pace.stop();
                pick::act(self, inner, chosen)
            }
            Action::Dug(pointer) => {
                self.pace.stop();
                let name = Text::new(&pointer.name).ok_or(Refusal::EmptyRemark);
                name.and_then(|name| self.dig(inner, name, pointer.at))
            }
            Action::Back => self.back(inner, Steps::One),
            Action::Bookmarked(span) => Ok(self.bookmark(inner, span)),
            Action::Hopped(_) => Ok(self.hopped(inner)),
            Action::Command(line) => Command::parse(&line).and_then(|command| {
                match command {
                    Command::Next if walking => leaning = self.pace.pass(),
                    _ if command.dwells() => self.pace.stop(),
                    _ => {}
                }
                command.run(self, inner)
            }),
        };
        let offer = leaning.and_then(|leaning| self.offer(leaning));
        acted
            .map(|effects| offer.into_iter().chain(effects).chain(previewed).collect())
            .map_err(|refusal| refusal.explain(Reader::Owner))
    }

    fn said(&mut self, inner: &impl Inner, remark: Remark) -> Result<Vec<Effect>, Refusal> {
        let text = Text::new(&remark.text).ok_or(Refusal::EmptyRemark)?;
        let piece = inner.position().piece;
        let hidden = ahead::shown(inner).is_none();
        let span = piece.as_ref().map(|piece| &piece.span).filter(|_| hidden);
        match self.blind.remarked(span, &remark.text) {
            Remarked::Usual => {}
            Remarked::Asking => self.news.push(News::Asking),
            Remarked::Called => {
                self.calls += 1;
                let title = piece.map_or(String::new(), |piece| piece.title);
                self.news.push(News::Called(title));
            }
        }
        let about = remark.about.map_or(String::new(), |span| {
            format!(" (about {}:{}-{})", span.path, span.first, span.last)
        });
        Ok(vec![self.tell(format!("{text}{about}"))])
    }

    pub(crate) fn begin(&mut self, inner: &impl Inner) -> Result<Vec<Effect>, Refusal> {
        inner.begin()?;
        let now = match Spot::read(inner).current() {
            Some(here) => format!(
                "The walk starts in {} Begin with one line that places this part, \
                 then show the first piece of {}.",
                here.chapter(),
                here.place()
            ),
            None => "Every section is delegated, so the walk has finished.".into(),
        };
        Ok(vec![self.tell(format!(
            "[tool] The owner accepted the plan. {now}"
        ))])
    }

    pub(crate) fn delegate(
        &mut self,
        inner: &impl Inner,
        target: Target,
    ) -> Result<Vec<Effect>, Refusal> {
        let before = Spot::read(inner);
        let mut text = match target {
            Target::Current => {
                let here = before.current().ok_or(Refusal::NoCurrentSection)?;
                handed(inner, &before, here.section.ordinal)?
            }
            Target::Section(ordinal) => handed(inner, &before, ordinal)?,
            Target::Part(ordinal) => handed_part(inner, &before, ordinal)?,
        };
        if let Some(moved) = moved(&before, &Spot::read(inner)) {
            text.push(' ');
            text.push_str(&moved);
        }
        Ok(vec![self.tell(text)])
    }

    pub(crate) fn adopt(
        &mut self,
        inner: &impl Inner,
        known: Known,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.adopt(known.number())?;
        self.news.push(News::Adopted(known.name().into()));
        Ok(Vec::new())
    }

    pub(crate) fn reopen(
        &mut self,
        inner: &impl Inner,
        known: Known,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.reopen(known.number())?;
        self.news.push(News::Reopened(known.name().into()));
        Ok(Vec::new())
    }

    /// Gives the finding the owner's score. The agent hears the last one given, however many
    /// steps led to it.
    pub(crate) fn rate(
        &mut self,
        inner: &impl Inner,
        known: Known,
        score: Score,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.rate(known.number(), score)?;
        let same = |news: &News| matches!(news, News::Scored { name, .. } if name == known.name());
        self.news.retain(|news| !same(news));
        self.news.push(News::Scored {
            name: known.name().into(),
            score,
            judged: known.finding().judged.as_ref().map(|judged| judged.score),
        });
        Ok(Vec::new())
    }

    pub(crate) fn remove(
        &mut self,
        inner: &impl Inner,
        known: Known,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.remove(known.number())?;
        self.news.push(News::Removed(known.name().into()));
        Ok(Vec::new())
    }

    pub(crate) fn set_aside(
        &mut self,
        inner: &impl Inner,
        known: Known,
        reason: Text,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.set_aside(known.number(), reason.as_str())?;
        self.news.push(News::SetAside {
            name: known.name().into(),
            reason,
        });
        Ok(Vec::new())
    }

    pub(crate) fn answer(
        &mut self,
        inner: &impl Inner,
        asked: Asked,
        answer: Text,
    ) -> Result<Vec<Effect>, Refusal> {
        let (known, question) = (asked.known(), asked.ordinal());
        inner.decide(known.number(), question.index(), answer.as_str())?;
        self.news.push(News::Answered {
            name: known.name().into(),
            question,
            answer,
        });
        Ok(Vec::new())
    }

    /// Confirms a recommendation or a comment fix for the batch and tells the agent to record it.
    pub(crate) fn confirm(
        &mut self,
        inner: &impl Inner,
        noted: Noted,
    ) -> Result<Vec<Effect>, Refusal> {
        let number = noted.number();
        inner.confirm(number)?;
        let text = view::flat(&noted.observation().text);
        Ok(vec![self.tell(match noted.reviewer() {
            None => format!(
                "[tool] The owner confirmed your {} {number}, \"{text}\", for the batch. Design it in \
                 full and record it with record_finding, naming observation {number}.",
                view::kind(noted.observation().kind)
            ),
            Some(name) => format!(
                "[tool] The owner confirmed comment {number} by the reviewer {name}, \"{}\", \
                 for the batch. Check it against the code, design the change in full and record \
                 it with record_finding, naming observation {number}.",
                text
            ),
        })])
    }

    pub(crate) fn dismiss(
        &mut self,
        inner: &impl Inner,
        noted: Noted,
        reason: Option<Text>,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.dismiss(noted.number(), reason.as_ref().map(Text::as_str))?;
        self.news.push(News::Dismissed {
            observation: noted.observation().clone(),
            reason,
        });
        Ok(Vec::new())
    }

    pub(crate) fn restore(
        &mut self,
        inner: &impl Inner,
        noted: Noted,
    ) -> Result<Vec<Effect>, Refusal> {
        inner.restore(noted.number())?;
        self.news.push(News::Restored(noted.observation().clone()));
        Ok(Vec::new())
    }

    /// A message for the agent, after the news it has not heard yet.
    fn tell(&mut self, text: String) -> Effect {
        let mut lines: Vec<String> = self.news.drain(..).map(|news| news.line()).collect();
        lines.push(text);
        Effect::Tell(lines.join("\n"))
    }
}

/// What the agent hears when the piece just shown is none of the places it picked in the file,
/// and some of those are still to show.
fn astray(inner: &impl Inner) -> Option<String> {
    let span = inner.position().piece?.span;
    let picked = inner.stops(|stops| stops.of(&span.path).to_vec());
    if picked.is_empty() || picked.iter().any(|stop| stop.meets(&span)) {
        return None;
    }
    let waiting: Vec<String> = unshown(inner, &span.path)
        .iter()
        .map(|stop| format!("{}-{} {}", stop.first, stop.last, stop.what))
        .collect();
    (!waiting.is_empty()).then(|| {
        format!(
            " It is none of the places you picked in this file, of which these wait: {}. Show \
             those next, unless the owner asked for this one.",
            waiting.join(", ")
        )
    })
}

/// The room `depth` leaves the sections left of a plan made at `from`, and the stops kept in
/// each. Where the plan named its places, the weightiest not yet shown are kept; where it only
/// counted them, each section keeps its share.
fn fit<'a>(
    inner: &impl Inner,
    left: &[Left],
    path: impl Fn(u32) -> &'a str,
    from: Depth,
    depth: Depth,
) -> (Room, Vec<Vec<Stop>>) {
    let scaled = Room::scale(left, from, depth);
    let named = left
        .iter()
        .all(|left| inner.stops(|stops| !stops.of(path(left.section)).is_empty()));
    let waiting: Vec<Vec<Stop>> = left
        .iter()
        .map(|left| unshown(inner, path(left.section)))
        .collect();
    let shown: u32 = left.iter().map(|left| left.shown).sum();
    let keep = scaled.total().saturating_sub(shown) as usize;
    let all: usize = waiting.iter().map(Vec::len).sum();
    if !named {
        return (scaled, left.iter().map(|_| Vec::new()).collect());
    }
    if keep >= all {
        return (scaled, waiting);
    }
    let sections: Vec<(u32, &[Stop])> = left
        .iter()
        .zip(&waiting)
        .map(|(left, stops)| (left.section, stops.as_slice()))
        .collect();
    let kept = stops::kept(&sections, keep);
    let room = left.iter().zip(&kept).map(|(left, (section, kept))| {
        let kept = u32::try_from(kept.len()).unwrap_or(u32::MAX);
        (*section, left.shown + kept)
    });
    let room = Room::given(room.collect());
    (room, kept.into_iter().map(|(_, kept)| kept).collect())
}

/// The sections still to be walked, as a change of depth weighs them.
fn left(spot: &Spot) -> Vec<Left> {
    let sections = spot.parts().iter().flat_map(|part| &part.sections);
    let left = (0..).zip(sections).filter_map(|(index, section)| {
        let shown = match section.progress {
            Progress::Current => spot.position.pieces,
            Progress::Pending => 0,
            Progress::Walked | Progress::Delegated => return None,
        };
        Some(Left {
            section: index,
            planned: section.decisions,
            shown,
        })
    });
    left.collect()
}

/// What the owner hands to the agent to review alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The current section.
    Current,
    /// A section, by its place across the plan.
    Section(Ordinal),
    /// Every section of a part still to be walked.
    Part(Ordinal),
}

/// Delegates one section and says so to the agent.
fn handed(inner: &impl Inner, before: &Spot, ordinal: Ordinal) -> Result<String, Refusal> {
    inner.delegate(ordinal.index())?;
    let path = usize::try_from(ordinal.index())
        .ok()
        .and_then(|index| before.parts().iter().flat_map(|p| &p.sections).nth(index))
        .map_or("", |section| section.path.as_str());
    let then = match before.position.stage {
        Stage::Planning => {
            "The plan is not accepted yet, so findings cannot be recorded; review it once the \
             owner begins the walk."
        }
        Stage::Walking | Stage::Finished => {
            "Review it alone against the project's rules, record what you find, and report in a \
             few sentences."
        }
    };
    Ok(format!(
        "[tool] The owner delegated section {ordinal}, {path}, to you. {then}"
    ))
}

/// Delegates what is left of a part and says so to the agent, naming its files.
fn handed_part(inner: &impl Inner, before: &Spot, ordinal: Ordinal) -> Result<String, Refusal> {
    inner.delegate_part(ordinal.index())?;
    let part = usize::try_from(ordinal.index())
        .ok()
        .and_then(|index| before.parts().get(index));
    let (title, files) = part.map_or((String::new(), Vec::new()), |part| {
        let files = part
            .sections
            .iter()
            .filter(|s| matches!(s.progress, Progress::Pending | Progress::Current))
            .map(|s| s.path.as_str())
            .collect();
        (part.title.clone(), files)
    });
    let then = match before.position.stage {
        Stage::Planning => {
            "The plan is not accepted yet, so findings cannot be recorded; review them once the \
             owner begins the walk."
        }
        Stage::Walking | Stage::Finished => {
            "Review them alone against the project's rules, one file per turn: record what you \
             find in each and report on it in a few sentences."
        }
    };
    Ok(format!(
        "[tool] The owner delegated part {ordinal}, \"{title}\", to you: {}. {then}",
        view::listed(&files)
    ))
}

/// What the agent hears when a delegation moved the walk on: where it is now, and the part it
/// entered when it entered one.
fn moved(before: &Spot, after: &Spot) -> Option<String> {
    let then = before.current()?.section.ordinal;
    match after.current() {
        Some(now) if now.section.ordinal == then => None,
        Some(now) => Some(match after.crossing(before) {
            Some(crossing) => format!(
                "{crossing} When the walk goes on, begin with one line that places \
                 this part, then show the first piece of {}.",
                now.place()
            ),
            None => format!("The walk moves on to {}.", now.place()),
        }),
        None => Some("The walk has finished: every section is walked or delegated.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::skill::session::Way;
    use crate::bindings::quack::batch::findings::Status;
    use crate::bindings::quack::feedback::reads::{Kind, State};
    use crate::fake::{Fake, ready, sketch, span};
    use crate::inner::Walk;

    fn command(review: &mut Review, fake: &Fake, line: &str) -> Result<Vec<Effect>, String> {
        review.act(fake, Action::Command(line.into()))
    }

    #[test]
    fn a_pr_reviews_comments_leave_out_what_a_second_look_found_fixed() {
        let fake = Fake::walking()
            .with(sketch(1, "Name the error").status(Status::Adopted))
            .with(sketch(2, "Bound the loop"));
        let mut review = Review {
            kind: Choice::Owner(crate::kind::Kind::Pr),
            ..Review::default()
        };
        let report = r#"{"findings": [
            {"name": "Name the error", "path": "a.rs", "first": 4, "last": 6, "state": "fixed",
             "note": "The error has a type now."}]}"#;
        ready(crate::tools::call(
            &fake,
            review.terms(),
            "second_look",
            report,
        ))
        .unwrap();
        let kept = command(&mut review, &fake, "batch").unwrap();
        let [
            Effect::Keep(document),
            Effect::Notice(fixed),
            Effect::Notice(open),
        ] = &kept[..]
        else {
            panic!("{kept:?}");
        };
        assert_eq!(
            document.text.matches("### Line").count(),
            1,
            "{}",
            document.text
        );
        assert!(fixed.starts_with("It leaves out 1 finding the second look found fixed: 1."));
        assert!(
            open.starts_with("It includes 1 comment you have not adopted: 2."),
            "{open}"
        );
    }

    #[test]
    fn keeping_a_pr_reviews_batch_names_the_comments_not_adopted() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "b").status(Status::Adopted))
            .with(sketch(3, "c").status(Status::SetAside("no".into())));
        let mut review = Review {
            kind: Choice::Owner(crate::kind::Kind::Pr),
            ..Review::default()
        };
        let kept = command(&mut review, &fake, "batch").unwrap();
        assert_eq!(
            kept[1..],
            [Effect::Notice(
                "It includes 1 comment you have not adopted: 1. Set aside or remove what the \
                 author should not read."
                    .into()
            )]
        );
        review.kind = Choice::Unsaid;
        assert_eq!(command(&mut review, &fake, "batch").unwrap().len(), 1);
    }

    fn say(review: &mut Review, fake: &Fake, text: &str) -> Result<Vec<Effect>, String> {
        review.act(
            fake,
            Action::Said(Remark {
                text: text.into(),
                about: None,
            }),
        )
    }

    fn tell(text: &str) -> Result<Vec<Effect>, String> {
        Ok(vec![Effect::Tell(text.into())])
    }

    #[test]
    fn manifest_names_the_skill_its_prompt_and_its_builtins() {
        let manifest = manifest(&Fake::default());
        assert_eq!(manifest.name, "review");
        assert!(manifest.prompt.starts_with("# An interactive review"));
        assert_eq!(manifest.builtins, ["Read", "Grep", "Glob"]);
        assert_eq!(manifest.tools.len(), 14);
        let aide = manifest.aide.unwrap();
        assert_eq!(aide.tools, ["lay"]);
        assert!(
            aide.prompt
                .starts_with("# The aide of an interactive review")
        );
        assert_eq!(manifest.commands.len(), 25);
    }

    #[test]
    fn remark_goes_to_the_agent_as_written() {
        assert_eq!(
            say(&mut Review::default(), &Fake::walking(), "  why a trait?  "),
            tell("why a trait?")
        );
    }

    #[test]
    fn remark_about_selected_lines_names_them() {
        let remark = Remark {
            text: "why?".into(),
            about: Some(span("a.rs", 4, 9)),
        };
        assert_eq!(
            Review::default().act(&Fake::walking(), Action::Said(remark)),
            tell("why? (about a.rs:4-9)")
        );
    }

    #[test]
    fn empty_remark_is_refused() {
        assert_eq!(
            say(&mut Review::default(), &Fake::walking(), " \n"),
            Err("There is nothing to send: the remark is empty.".into())
        );
    }

    #[test]
    fn begin_tells_the_agent_the_first_file() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::planned(&["a.rs", "b.rs"]),
                "begin"
            ),
            tell(
                "[tool] The owner accepted the plan. The walk starts in part 1 of 1, \"the \
                  whole\": Everything in scope. Begin with one line that places this \
                  part, then show the first piece of a.rs, section 1 of 2."
            )
        );
    }

    #[test]
    fn begin_past_a_delegated_part_names_the_part_it_starts_in() {
        let fake = Fake::outlined(crate::fake::two_parts());
        fake.delegate_part(0).unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "begin"),
            tell(
                "[tool] The owner accepted the plan. The walk starts in part 2 of 2, \"the host \
                  side\": How the host runs it. Begin with one line that places this \
                  part, then show the first piece of c.rs, section 3 of 3."
            )
        );
    }

    #[test]
    fn begin_with_every_section_delegated_says_the_walk_has_finished() {
        let fake = Fake::planned(&["a.rs"]);
        fake.delegate(0).unwrap();
        let effects = command(&mut Review::default(), &fake, "begin").unwrap();
        assert_eq!(
            effects.last(),
            Some(&Effect::Tell(
                "[tool] The owner accepted the plan. Every section is delegated, so the walk \
                 has finished."
                    .into()
            ))
        );
    }

    #[test]
    fn begin_without_a_plan_says_to_wait_for_one() {
        assert_eq!(
            command(&mut Review::default(), &Fake::default(), "begin"),
            Err("There is no plan yet. Wait for the agent to propose one.".into())
        );
    }

    #[test]
    fn begin_while_walking_says_the_walk_is_under_way() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "begin"),
            Err("The plan is already accepted and the walk is under way.".into())
        );
    }

    #[test]
    fn delegate_the_current_section_says_what_is_current_now() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "delegate"),
            tell(
                "[tool] The owner delegated section 1, a.rs, to you. Review it alone against \
                  the project's rules, record what you find, and report in a few sentences. \
                  The walk moves on to b.rs, section 2 of 3."
            )
        );
    }

    #[test]
    fn delegate_a_later_section_names_only_it() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "delegate 3"),
            tell(
                "[tool] The owner delegated section 3, c.rs, to you. Review it alone against \
                  the project's rules, record what you find, and report in a few sentences."
            )
        );
    }

    #[test]
    fn delegate_the_last_current_section_says_the_walk_has_finished() {
        let fake = Fake::walking();
        fake.delegate(1).unwrap();
        fake.delegate(2).unwrap();
        let Ok(effects) = command(&mut Review::default(), &fake, "delegate 1") else {
            panic!("delegate refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(text.ends_with(" The walk has finished: every section is walked or delegated."));
    }

    #[test]
    fn delegate_while_planning_says_findings_wait_for_the_walk() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::planned(&["a.rs", "b.rs"]),
                "delegate 2"
            ),
            tell(
                "[tool] The owner delegated section 2, b.rs, to you. The plan is not accepted \
                  yet, so findings cannot be recorded; review it once the owner begins the walk."
            )
        );
    }

    #[test]
    fn delegate_without_a_number_and_no_current_section_asks_for_one() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::planned(&["a.rs"]),
                "delegate"
            ),
            Err(
                "No section is current, so name what to delegate: a section by its number, as \
                 in delegate 2, or a part, as in delegate part 1."
                    .into()
            )
        );
    }

    #[test]
    fn delegate_the_last_section_of_a_part_says_the_part_the_walk_enters() {
        let fake = Fake::walking().shown(1, 3);
        fake.advance().unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "delegate"),
            tell(
                "[tool] The owner delegated section 2, b.rs, to you. Review it alone against \
                  the project's rules, record what you find, and report in a few sentences. \
                  Part 1, \"the contract\", is finished. Now in part 2 of 2, \"the host side\": \
                  How the host runs it. When the walk goes on, begin with one line \
                  that places this part, then show the first piece of c.rs, section 3 of 3."
            )
        );
    }

    #[test]
    fn delegate_a_later_part_names_its_files_and_keeps_the_walk_where_it_is() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "delegate part 2"),
            tell(
                "[tool] The owner delegated part 2, \"the host side\", to you: c.rs. Review them \
                  alone against the project's rules, one file per turn: record what you find in \
                  each and report on it in a few sentences."
            )
        );
    }

    #[test]
    fn delegate_the_last_part_says_the_walk_has_finished() {
        let fake = Fake::walking();
        fake.delegate_part(1).unwrap();
        let Ok(effects) = command(&mut Review::default(), &fake, "delegate part 1") else {
            panic!("delegate refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(
            text.ends_with(
                "report on it in a few sentences. The walk has finished: every section is \
                 walked or delegated."
            ),
            "{text}"
        );
    }

    #[test]
    fn delegate_a_part_while_planning_says_findings_wait_for_the_walk() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::outlined(crate::fake::two_parts()),
                "delegate part 1"
            ),
            tell(
                "[tool] The owner delegated part 1, \"the contract\", to you: a.rs and b.rs. The \
                  plan is not accepted yet, so findings cannot be recorded; review them once the \
                  owner begins the walk."
            )
        );
    }

    #[test]
    fn delegate_a_part_with_nothing_left_is_refused_counting_from_one() {
        let fake = Fake::walking();
        fake.delegate_part(1).unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "delegate part 2"),
            Err(
                "Part 2 is not in the plan or has no file left to walk. Pick a part with a file \
                 that is pending or current."
                    .into()
            )
        );
    }

    #[test]
    fn names_are_listed_as_a_sentence_lists_them() {
        assert_eq!(view::listed(&["a.rs"]), "a.rs");
        assert_eq!(view::listed(&["a.rs", "b.rs"]), "a.rs and b.rs");
        assert_eq!(
            view::listed(&["a.rs", "b.rs", "c.rs"]),
            "a.rs, b.rs and c.rs"
        );
    }

    #[test]
    fn delegate_a_walked_section_is_refused_counting_from_one() {
        let fake = Fake::walking().shown(1, 3);
        fake.advance().unwrap();
        assert_eq!(
            command(&mut Review::default(), &fake, "delegate 1"),
            Err(
                "Section 1 is not in the plan or is already walked or delegated. Pick a section \
                 that is pending or current."
                    .into()
            )
        );
    }

    #[test]
    fn delegate_once_finished_says_the_walk_has_finished() {
        assert_eq!(
            command(&mut Review::default(), &Fake::finished(), "delegate 1"),
            Err("The walk has finished: every section is walked or delegated.".into())
        );
    }

    #[test]
    fn aside_by_quoted_name_sets_the_finding_aside() {
        let fake = Fake::walking().with(sketch(1, "the fold"));
        let effects = command(&mut Review::default(), &fake, "aside \"The Fold\" not now");
        assert_eq!(effects, Ok(Vec::new()));
        assert_eq!(fake.finding(1).status, Status::SetAside("not now".into()));
    }

    #[test]
    fn aside_by_number_sets_the_finding_aside() {
        let fake = Fake::walking().with(sketch(1, "a")).with(sketch(2, "b"));
        command(&mut Review::default(), &fake, "aside 2 later").unwrap();
        assert_eq!(fake.finding(2).status, Status::SetAside("later".into()));
    }

    #[test]
    fn aside_of_an_unknown_finding_says_how_to_name_one() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "aside 4 later"),
            Err(
                "There is no finding 4. Name a finding by its number or by its name in quotes."
                    .into()
            )
        );
    }

    #[test]
    fn aside_without_a_reason_shows_the_usage() {
        let fake = Fake::walking().with(sketch(1, "a"));
        assert_eq!(
            command(&mut Review::default(), &fake, "aside 1"),
            Err(
                "Usage: aside <finding> <reason...>. Sets a finding aside with the reason; a \
                 finding is its number or its name in double quotes."
                    .into()
            )
        );
    }

    #[test]
    fn adopt_by_command_does_what_the_pick_does_and_waits_for_the_next_tell() {
        let fake = Fake::walking().with(sketch(1, "the fold"));
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "adopt \"The Fold\""),
            Ok(Vec::new())
        );
        assert_eq!(fake.finding(1).status, Status::Adopted);
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell("[tool] The owner adopted \"the fold\".\nnext")
        );
    }

    #[test]
    fn adopt_by_command_with_an_unanswered_question_is_refused_as_the_pick_is() {
        let fake = Fake::walking().with(sketch(1, "a").question("a trait?", None));
        assert_eq!(
            command(&mut Review::default(), &fake, "adopt 1"),
            Err(
                "It cannot be adopted while a question is unanswered: \"a trait?\". Select the \
                 question under the finding in the batch box and press RET to answer it, or use \
                 the answer command."
                    .into()
            )
        );
    }

    #[test]
    fn adopt_by_command_of_an_adopted_finding_is_refused_as_the_pick_is() {
        let fake = Fake::walking().with(sketch(1, "a").status(Status::Adopted));
        assert_eq!(
            command(&mut Review::default(), &fake, "adopt 1"),
            Err(
                "That item does not offer \"adopt\" now; it offers reopen, open, remove, louder."
                    .into()
            )
        );
    }

    #[test]
    fn reopen_by_command_returns_the_finding_to_open_and_tells_the_agent() {
        let fake = Fake::walking().with(sketch(1, "a").status(Status::SetAside("no".into())));
        let mut review = Review::default();
        command(&mut review, &fake, "reopen 1").unwrap();
        assert_eq!(fake.finding(1).status, Status::Open);
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell("[tool] The owner reopened \"a\".\nnext")
        );
    }

    #[test]
    fn a_score_of_the_owners_stands_and_the_agent_hears_the_last_one_once() {
        let fake = Fake::walking()
            .with(sketch(1, "a").judged(Score::Minor))
            .with(sketch(2, "b"));
        let mut review = Review::default();
        for line in ["score 1 3", "score 2 1", "score \"a\" 5"] {
            assert_eq!(command(&mut review, &fake, line), Ok(Vec::new()));
        }
        let finding = fake.finding(1);
        assert_eq!(score::standing(&finding), Some(Score::MustFix));
        assert_eq!(finding.judged.map(|j| j.score), Some(Score::Minor));
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell(
                "[tool] The owner scored \"b\" optional. Their score stands; weigh it when you \
                 score what comes next.\n\
                 [tool] The owner scored \"a\" must fix, where you said minor. Their score \
                 stands; weigh it when you score what comes next.\nnext"
            )
        );
    }

    #[test]
    fn remove_by_command_takes_the_finding_out_and_tells_the_agent_not_to_record_it_again() {
        let fake = Fake::walking().with(sketch(1, "a")).with(sketch(2, "b"));
        let mut review = Review::default();
        command(&mut review, &fake, "remove 1").unwrap();
        let numbers: Vec<_> = crate::inner::Batch::all(&fake)
            .iter()
            .map(|f| f.number)
            .collect();
        assert_eq!(numbers, [2]);
        assert_eq!(
            say(&mut review, &fake, "next"),
            tell(
                "[tool] The owner removed \"a\" from the batch. It is no longer a finding; do \
                 not record it again unless the owner asks.\nnext"
            )
        );
    }

    #[test]
    fn adopt_by_command_of_an_unknown_finding_says_how_to_name_one() {
        assert_eq!(
            command(
                &mut Review::default(),
                &Fake::walking(),
                "adopt \"nothing\""
            ),
            Err(
                "No finding is named \"nothing\". Name a finding by its number or by its name in \
                 quotes."
                    .into()
            )
        );
    }

    #[test]
    fn answer_records_the_answer_to_the_question_counted_from_one() {
        let fake = Fake::walking().with(sketch(1, "a").question("q1", None).question("q2", None));
        command(&mut Review::default(), &fake, "answer 1 2 use a trait").unwrap();
        assert_eq!(
            fake.finding(1).questions[1].answer.as_deref(),
            Some("use a trait")
        );
    }

    #[test]
    fn answer_past_the_last_question_names_it_from_one() {
        let fake = Fake::walking().with(sketch(1, "a").question("q1", None));
        assert_eq!(
            command(&mut Review::default(), &fake, "answer 1 2 yes"),
            Err(
                "That finding has no question 2. Questions are counted from 1 in the order \
                 they were listed."
                    .into()
            )
        );
    }

    fn answers(fake: &Fake, number: u32) -> Vec<Option<String>> {
        fake.finding(number)
            .questions
            .into_iter()
            .map(|question| question.answer)
            .collect()
    }

    /// Finding 1 with one question answered and one not; finding 2 with two unanswered.
    fn asking() -> Fake {
        Fake::walking()
            .with(
                sketch(1, "the fold")
                    .question("a trait?", Some("yes"))
                    .question("rename it?", None),
            )
            .with(
                sketch(2, "echo")
                    .question("keep the field?", None)
                    .question("check it?", None),
            )
    }

    #[test]
    fn answer_without_the_question_answers_the_finding_s_only_unanswered_one() {
        let fake = asking();
        command(&mut Review::default(), &fake, "answer 1 Yes, keep it").unwrap();
        assert_eq!(
            answers(&fake, 1),
            [Some("yes".into()), Some("Yes, keep it".into())]
        );
    }

    #[test]
    fn answer_alone_answers_the_batch_s_only_unanswered_question() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "the field").question("keep it?", None));
        let mut review = Review::default();
        command(
            &mut review,
            &fake,
            "answer I think the field should remain and checked",
        )
        .unwrap();
        assert_eq!(
            answers(&fake, 2),
            [Some("I think the field should remain and checked".into())]
        );
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner answered question 1 of \"the field\": I think the field \
                 should remain and checked.\ngo on"
            )
        );
    }

    #[test]
    fn a_quoted_answer_is_recorded_without_its_quotes() {
        let fake = Fake::walking().with(sketch(1, "a").question("keep it?", None));
        command(&mut Review::default(), &fake, "answer 1 \"keep it\"").unwrap();
        assert_eq!(answers(&fake, 1), [Some("keep it".into())]);
    }

    #[test]
    fn the_owner_s_first_attempts_now_answer_or_say_the_line() {
        let fake = Fake::walking().with(sketch(1, "the field").question("keep it?", None));
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "answer"),
            Err("Type the answer after the question: answer 1 1 followed by your answer.".into())
        );
        command(
            &mut review,
            &fake,
            "answer 1 \"I think the field should remain\"",
        )
        .unwrap();
        assert_eq!(
            answers(&fake, 1),
            [Some("I think the field should remain".into())]
        );
    }

    #[test]
    fn answer_with_the_question_named_changes_an_answer_given() {
        let fake = asking();
        command(&mut Review::default(), &fake, "answer 1 1 no").unwrap();
        assert_eq!(answers(&fake, 1), [Some("no".into()), None]);
    }

    #[test]
    fn a_bare_answer_lists_every_unanswered_question_with_its_line() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer"),
            Err(
                "Type the answer too. These questions are waiting for one; type the line for one \
                 of them followed by your answer.\n\
                 Finding 1, \"the fold\", asks \"rename it?\": type answer 1 2 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
    }

    #[test]
    fn an_answer_that_fits_several_questions_in_the_batch_lists_them() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer yes"),
            Err(
                "More than one question is waiting for an answer, so say which one this \
                 answers: type the line for it followed by your answer.\n\
                 Finding 1, \"the fold\", asks \"rename it?\": type answer 1 2 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
    }

    #[test]
    fn an_answer_that_fits_several_questions_of_a_finding_lists_them() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer \"echo\" yes"),
            Err(
                "Finding 2, \"echo\", has more than one question waiting for an answer, so say \
                 which one this answers: type the line for it followed by your answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
    }

    #[test]
    fn a_finding_without_an_answer_lists_its_questions_waiting() {
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer 2"),
            Err(
                "Type the answer too. These questions are waiting for one; type the line for one \
                 of them followed by your answer.\n\
                 Finding 2, \"echo\", asks \"keep the field?\": type answer 2 1 followed by your \
                 answer.\n\
                 Finding 2, \"echo\", asks \"check it?\": type answer 2 2 followed by your answer."
                    .into()
            )
        );
        assert_eq!(
            command(&mut Review::default(), &asking(), "answer 2 1"),
            Err("Type the answer after the question: answer 2 1 followed by your answer.".into())
        );
    }

    #[test]
    fn an_answer_with_no_question_waiting_says_how_to_change_one() {
        let fake = Fake::walking()
            .with(sketch(1, "a"))
            .with(sketch(2, "b").question("keep it?", Some("yes")));
        assert_eq!(
            command(&mut Review::default(), &fake, "answer yes"),
            Err(
                "No question in the batch is waiting for an answer. To change an answer, name \
                 the finding and the question, as in answer 1 2 followed by the new answer."
                    .into()
            )
        );
        assert_eq!(
            command(&mut Review::default(), &fake, "answer 2 no"),
            Err(
                "Finding 2, \"b\", has no question waiting for an answer. To change an answer, \
                 name the question too, as in answer 2 1 followed by the new answer."
                    .into()
            )
        );
        assert_eq!(
            command(&mut Review::default(), &fake, "answer 1 no"),
            Err("Finding 1, \"a\", has no questions.".into())
        );
    }

    #[test]
    fn adopt_with_two_unanswered_questions_points_at_each_row() {
        let fake = Fake::walking().with(sketch(1, "a").question("q1?", None).question("q2?", None));
        assert_eq!(
            command(&mut Review::default(), &fake, "adopt 1"),
            Err(
                "It cannot be adopted while questions are unanswered: \"q1?\", \"q2?\". Select \
                 each question under the finding in the batch box and press RET to answer it, \
                 or use the answer command."
                    .into()
            )
        );
    }

    #[test]
    fn owner_actions_wait_for_the_next_tell_in_order() {
        let fake = Fake::walking()
            .with(sketch(1, "a").question("q", None))
            .with(sketch(2, "b"));
        let mut review = Review::default();
        command(&mut review, &fake, "answer 1 1 yes").unwrap();
        command(&mut review, &fake, "aside \"b\" not now").unwrap();
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner answered question 1 of \"a\": yes.\n\
                  [tool] The owner set \"b\" aside: not now.\n\
                  go on"
            )
        );
        assert_eq!(say(&mut review, &fake, "next"), tell("next"));
    }

    #[test]
    fn digging_asks_the_aide_for_the_definition_and_is_refused_before_the_walk() {
        let fake = Fake::walking().shown(4, 9);
        let mut review = Review::default();
        let pointer = crate::bindings::exports::quack::skill::session::Pointer {
            name: "apply".into(),
            at: Some(span("a.rs", 6, 6)),
        };
        let effects = review.act(&fake, Action::Dug(pointer)).unwrap();
        let [Effect::Ask(told)] = &effects[..] else {
            panic!("{effects:?}");
        };
        assert!(
            told.starts_with(
                "The owner digs into `apply`, which they point at on line 6 of a.rs. The code \
                 pane shows lines 4 to 9 of a.rs. A search of the repository for its definition \
                 found none"
            ),
            "{told}"
        );
        let refused = command(&mut review, &Fake::planned(&["a.rs"]), "dig apply");
        assert!(refused.is_err_and(|said| said.starts_with("The walk has not begun")));
    }

    #[test]
    fn a_dig_the_search_settles_is_on_screen_without_the_agent_who_hears_of_it_later() {
        let hit = "b.rs\x003\x00fn apply() {\n";
        let body = "b.rs\x003\x00fn apply() {\nb.rs\x004\x00    1\nb.rs\x005\x00}\n";
        let fake = Fake::walking()
            .shown(4, 9)
            .answering(Ok(hit.into()))
            .answering(Ok(body.into()));
        let mut review = Review::default();
        let action = || Action::Command("dig Ledger::apply".into());
        let found = ready(go(&fake, &action())).unwrap();
        assert_eq!(review.after(&fake, action(), found), Ok(Vec::new()));
        let trail = fake.position().trail;
        assert_eq!(trail.len(), 1);
        assert_eq!(trail[0].span, span("b.rs", 3, 5));
        assert_eq!(trail[0].title, "Ledger::apply");
        let told = say(&mut review, &fake, "what is this?").unwrap();
        let [Effect::Tell(told)] = &told[..] else {
            panic!("{told:?}");
        };
        assert!(
            told.contains(
                "[tool] The owner dug into `Ledger::apply`: a search of the repository found \
                 it defined in one place, and the code pane shows that, lines 3 to 5 of b.rs"
            ),
            "{told}"
        );
    }

    #[test]
    fn a_dig_with_several_definitions_or_a_question_goes_to_the_aide() {
        let two = "a.rs\x003\x00fn apply() {}\nb.rs\x009\x00fn apply() {}\n";
        let fake = Fake::walking().shown(4, 9).answering(Ok(two.into()));
        let mut review = Review::default();
        let action = || Action::Command("dig apply".into());
        let found = ready(go(&fake, &action())).unwrap();
        let effects = review.after(&fake, action(), found).unwrap();
        let [Effect::Ask(told)] = &effects[..] else {
            panic!("{effects:?}");
        };
        assert!(
            told.contains("found definitions of that name at a.rs:3 and b.rs:9;"),
            "{told}"
        );
        assert_eq!(fake.position().trail, []);

        let asks = || Action::Command("dig what calls apply".into());
        let found = ready(go(&fake, &asks())).unwrap();
        let effects = review.after(&fake, asks(), found).unwrap();
        let [Effect::Ask(told)] = &effects[..] else {
            panic!("{effects:?}");
        };
        assert!(
            told.starts_with("The owner asks to dig: \"what calls apply\". The code pane shows"),
            "{told}"
        );
    }

    #[test]
    fn what_the_aide_lays_is_on_screen_and_the_agent_hears_of_it_with_the_next_remark() {
        let fake = Fake::walking().shown(4, 9);
        let mut review = Review::default();
        let args = r#"{"path": "b.rs", "first": 2, "last": 6, "title": "Ledger::apply"}"#;
        let reply = ready(tools::call(&fake, review.terms(), "lay", args)).unwrap();
        review.hear(&fake, reply);
        assert_eq!(fake.position().trail[0].title, "Ledger::apply");
        let told = say(&mut review, &fake, "is that right?").unwrap();
        let [Effect::Tell(told)] = &told[..] else {
            panic!("{told:?}");
        };
        assert!(
            told.starts_with(
                "[tool] The owner sent their aide to find code, and it put \"Ledger::apply\", \
                 lines 2 to 6 of b.rs, on the code pane"
            ),
            "{told}"
        );
        assert!(told.ends_with("is that right?"), "{told}");
    }

    #[test]
    fn going_back_shows_what_lay_under_and_the_agent_hears_only_where_the_owner_ended() {
        let fake =
            Fake::walking()
                .shown(4, 9)
                .referred("c.rs", 2, 6)
                .dug("b.rs", 1, 3, "Ledger::apply");
        let mut review = Review::default();
        assert_eq!(review.act(&fake, Action::Back), Ok(Vec::new()));
        assert_eq!(fake.position().trail.len(), 1);
        assert_eq!(command(&mut review, &fake, "back all"), Ok(Vec::new()));
        assert_eq!(fake.position().trail, []);
        assert_eq!(
            command(&mut review, &fake, "back"),
            Err(
                "There is nothing to go back from: the code pane shows the walk's own piece."
                    .into()
            )
        );
        let said = Action::Said(Remark {
            text: "ok".into(),
            about: None,
        });
        assert_eq!(
            review.act(&fake, said),
            tell(
                "[tool] The owner went back from what was dug into: the code pane shows the \
                 walk's piece, \"the fold\", again.\nok"
            )
        );
    }

    #[test]
    fn a_bookmark_is_set_gone_to_over_the_screen_and_taken_off_by_the_owner() {
        let fake = Fake::walking().shown(4, 9);
        let mut review = Review::default();
        let act = |review: &mut Review, action: Action| {
            ready(go(&fake, &action))?;
            Ok::<_, Refusal>(review.act(&fake, action))
        };
        let hop = |way| Action::Hopped(way);
        assert_eq!(
            act(&mut review, hop(Way::Next)).unwrap_err(),
            Refusal::NoBookmarks
        );
        assert_eq!(
            act(&mut review, Action::Bookmarked(span("c.rs", 2, 2))).unwrap(),
            Ok(vec![Effect::Notice(
                "Bookmark 1 is c.rs:2: {key next-bookmark} and {key previous-bookmark} go \
                 through your bookmarks, and {key bookmark} on its line takes it off."
                    .into()
            )])
        );
        act(&mut review, Action::Bookmarked(span("b.rs", 1, 3)))
            .unwrap()
            .unwrap();
        act(&mut review, hop(Way::Next)).unwrap().unwrap();
        act(&mut review, hop(Way::Next)).unwrap().unwrap();
        let trail = fake.position().trail;
        assert_eq!(trail.len(), 1, "{trail:?}");
        assert_eq!(trail[0].title, "bookmark 2");
        assert_eq!(trail[0].span, span("b.rs", 1, 3));
        let view = review.view(&fake);
        let marks = view.panes.iter().find(|pane| pane.id == "marks").unwrap();
        assert_eq!(marks.title, "Bookmarks");
        assert_eq!(
            act(&mut review, Action::Bookmarked(span("b.rs", 2, 2))).unwrap(),
            Ok(vec![Effect::Notice(
                "The bookmark on b.rs:2 is taken off.".into()
            )])
        );
        let said = Action::Said(Remark {
            text: "ok".into(),
            about: None,
        });
        assert_eq!(
            act(&mut review, said).unwrap(),
            tell(
                "[tool] The owner went to a bookmark of theirs: the code pane shows lines 1 to \
                 3 of b.rs, laid over what it showed.\nok"
            )
        );
    }

    #[test]
    fn the_synopsis_is_put_away_once_the_walk_begins_and_comes_back_on_asking() {
        let shown = |review: &Review, fake: &Fake| {
            let view = review.view(fake);
            view.panes.iter().any(|pane| pane.id == "synopsis")
        };
        let mut review = Review::default();
        assert!(shown(&review, &Fake::planned(&["a.rs"])));
        let fake = Fake::walking();
        assert!(!shown(&review, &fake));
        assert_eq!(command(&mut review, &fake, "synopsis"), Ok(Vec::new()));
        assert!(shown(&review, &fake));
        command(&mut review, &fake, "synopsis").unwrap();
        assert!(!shown(&review, &fake));
    }

    #[test]
    fn next_and_bookmark_are_commands_too() {
        let fake = Fake::walking().shown(4, 9);
        let mut review = Review::default();
        assert_eq!(command(&mut review, &fake, "next"), tell("next"));
        let set = command(&mut review, &fake, "bookmark").unwrap();
        let [Effect::Notice(said)] = &set[..] else {
            panic!("{set:?}");
        };
        assert!(said.starts_with("Bookmark 1 is a.rs:4-9:"), "{said}");
        let off = command(&mut review, &fake, "bookmark a.rs:5");
        assert_eq!(
            off,
            Ok(vec![Effect::Notice(
                "The bookmark on a.rs:5 is taken off.".into()
            )])
        );
        assert_eq!(
            command(&mut review, &Fake::walking(), "bookmark"),
            Err(
                "No code is on screen to bookmark: name the lines, as /bookmark src/a.rs:12."
                    .into()
            )
        );
    }

    #[test]
    fn news_goes_ahead_of_a_begin() {
        let fake = Fake::planned(&["a.rs"]);
        let mut review = Review::default();
        review.hear(
            &Fake::default(),
            Reply {
                text: String::new(),
                news: Some(News::Reopened("a".into())),
                kind: None,
                made: None,
            },
        );
        let effects = command(&mut review, &fake, "begin").unwrap();
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(text.starts_with("[tool] The owner reopened \"a\".\n[tool] The owner accepted"));
    }

    #[test]
    fn a_finished_walk_is_told_with_the_next_remark() {
        let mut review = Review::default();
        let text = review.hear(
            &Fake::default(),
            Reply {
                text: "a.rs is walked.".into(),
                news: Some(News::Finished),
                kind: None,
                made: None,
            },
        );
        assert_eq!(text, "a.rs is walked.");
        assert_eq!(
            say(&mut review, &Fake::finished(), "and now?"),
            tell("[tool] The walk has finished: every section is walked or delegated.\nand now?")
        );
    }

    use crate::kind::Kind as ReviewKind;

    fn proposed(review: &mut Review, kind: ReviewKind) -> String {
        review.hear(
            &Fake::default(),
            Reply {
                text: "The plan awaits.".into(),
                news: None,
                kind: Some(kind),
                made: Some(Made::Plan),
            },
        )
    }

    #[test]
    fn a_review_nobody_named_is_a_code_review() {
        assert_eq!(Review::default().kind().kind(), ReviewKind::Code);
    }

    #[test]
    fn the_agent_proposes_the_kind_and_hears_it_back() {
        let mut review = Review::default();
        assert_eq!(
            proposed(&mut review, ReviewKind::Pr),
            "The plan awaits.\nIt is a PR review: the batch is feedback for the change's author."
        );
        assert_eq!(review.kind(), Choice::Proposed(ReviewKind::Pr));
        proposed(&mut review, ReviewKind::Code);
        assert_eq!(review.kind(), Choice::Proposed(ReviewKind::Code));
    }

    #[test]
    fn the_owners_kind_stands_over_the_agents_proposal_and_reaches_the_agent() {
        let fake = Fake::planned(&["a.rs"]);
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "kind pr"),
            Ok(vec![Effect::Notice(
                "This is a PR review: the batch is feedback for the change's author. The agent \
                 hears it with your next message."
                    .into()
            )])
        );
        assert_eq!(
            proposed(&mut review, ReviewKind::Code),
            "The plan awaits.\nThe owner chose a PR review, so it stays one: the batch is \
             feedback for the change's author."
        );
        assert_eq!(review.kind(), Choice::Owner(ReviewKind::Pr));
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner chose a PR review: the batch is feedback for the change's \
                 author. Propose the plan with that kind.\ngo on"
            )
        );
    }

    #[test]
    fn the_kind_is_settled_once_the_walk_starts() {
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &Fake::walking(), "kind pr"),
            Err(
                "This is a code review and stays one: the kind is settled once the walk starts."
                    .into()
            )
        );
        assert_eq!(review.kind(), Choice::Unsaid);
    }

    #[test]
    fn kind_takes_code_or_pr() {
        let fake = Fake::default();
        assert!(command(&mut Review::default(), &fake, "kind code").is_ok());
        assert!(
            command(&mut Review::default(), &fake, "kind mine")
                .is_err_and(|refusal| refusal.starts_with("Usage: kind <code | pr>."))
        );
    }

    #[test]
    fn batch_keeps_the_document() {
        let fake = Fake::walking().with(sketch(1, "a"));
        assert_eq!(
            command(&mut Review::default(), &fake, "batch"),
            Ok(vec![Effect::Keep(crate::view::document(
                &fake,
                Choice::Unsaid
            ))])
        );
    }

    #[test]
    fn unknown_command_lists_the_commands() {
        assert_eq!(
            command(&mut Review::default(), &Fake::walking(), "go"),
            Err(
                "There is no command \"go\". The commands are begin, delegate, adopt, reopen, \
                 remove, aside, score, answer, batch, dismiss, restore, kind, skim, standard, thorough, dig, back, \
                 bookmark, next, synopsis, blind, reveal, challenge, second-look, end."
                    .into()
            )
        );
    }

    /// The fold read: 1 a concern, 2 a recommendation.
    fn read() -> Fake {
        Fake::walking().shown(1, 9).read(
            "Sound, with one doubt.",
            &[
                (2, 3, Kind::Concern, "It ignores errors."),
                (5, 5, Kind::Recommendation, "Return a Result."),
            ],
        )
    }

    #[test]
    fn batch_with_a_number_confirms_the_recommendation_as_the_verb_does() {
        let fake = read();
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "batch 2"),
            tell(
                "[tool] The owner confirmed your recommendation 2, \"Return a Result.\", for the \
                 batch. Design it in full and record it with record_finding, naming observation 2."
            )
        );
        assert_eq!(fake.observation(2).state, State::Confirmed);
        assert_eq!(
            command(&mut review, &fake, "batch"),
            Ok(vec![Effect::Keep(crate::view::document(
                &fake,
                Choice::Unsaid
            ))])
        );
    }

    #[test]
    fn batch_with_the_number_of_a_concern_is_refused_as_the_pick_is() {
        assert_eq!(
            command(&mut Review::default(), &read(), "batch 1"),
            Err(
                "That item does not offer \"batch\" now; it offers dismiss, open, challenge."
                    .into()
            )
        );
    }

    #[test]
    fn a_command_naming_no_observation_says_how_to_name_one() {
        assert_eq!(
            command(&mut Review::default(), &read(), "dismiss 9"),
            Err(
                "There is no observation 9. Name an observation by the number it has in the \
                 feedback box."
                    .into()
            )
        );
    }

    #[test]
    fn dismiss_with_a_reason_tells_it_with_the_next_remark_as_guidance() {
        let fake = read();
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "dismiss 1 we log them upstream"),
            Ok(Vec::new())
        );
        assert_eq!(
            fake.observation(1).state,
            State::Dismissed(Some("we log them upstream".into()))
        );
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner dismissed your observation 1, a concern: \"It ignores errors.\" \
                 Their reason: we log them upstream. Take it as guidance for the rest of the \
                 review.\ngo on"
            )
        );
    }

    #[test]
    fn restore_by_command_stands_the_observation_again() {
        let fake = read();
        let mut review = Review::default();
        command(&mut review, &fake, "dismiss 2").unwrap();
        command(&mut review, &fake, "restore 2").unwrap();
        assert_eq!(fake.observation(2).state, State::Standing);
        assert_eq!(
            say(&mut review, &fake, "go on"),
            tell(
                "[tool] The owner dismissed your observation 2, a recommendation: \"Return a \
                 Result.\" Take it as guidance for the rest of the review.\n\
                 [tool] The owner restored your observation 2, a recommendation: \"Return a \
                 Result.\" It stands again.\n\
                 go on"
            )
        );
        assert_eq!(
            command(&mut review, &fake, "restore 2"),
            Err("That item does not offer \"restore\" now; it offers batch, dismiss, open, challenge.".into())
        );
    }

    #[test]
    fn a_confirmation_goes_after_the_news_the_agent_has_not_heard() {
        let fake = read();
        let mut review = Review::default();
        command(&mut review, &fake, "dismiss 1").unwrap();
        let Ok(effects) = command(&mut review, &fake, "batch 2") else {
            panic!("batch refused")
        };
        let [Effect::Tell(text)] = effects.as_slice() else {
            panic!("one tell expected")
        };
        assert!(
            text.starts_with("[tool] The owner dismissed your observation 1")
                && text.contains("\n[tool] The owner confirmed your recommendation 2"),
            "{text}"
        );
    }
}

#[cfg(test)]
mod pacing {
    use super::*;
    use crate::bindings::quack::skill::view::Body;
    use crate::fake::{Fake, ready};

    fn act(review: &mut Review, fake: &Fake, action: Action) -> Vec<Effect> {
        review.act(fake, action).unwrap()
    }

    fn command(review: &mut Review, fake: &Fake, line: &str) -> Vec<Effect> {
        act(review, fake, Action::Command(line.into()))
    }

    fn say(review: &mut Review, fake: &Fake, text: &str) -> Vec<Effect> {
        let about = None;
        let text = text.into();
        act(review, fake, Action::Said(Remark { text, about }))
    }

    /// The agent shows these lines of the current file, and hears this.
    fn show(review: &mut Review, fake: &Fake, path: &str, first: u32) -> String {
        let args = format!(
            r#"{{"path": "{path}", "first": {first}, "last": {}, "title": "t{first}"}}"#,
            first + 1
        );
        let reply = ready(tools::call(fake, review.terms(), "show", &args));
        review.hear(fake, reply.unwrap())
    }

    /// The agent shows a piece and the owner leaves it with these words, `times` over.
    fn leave(review: &mut Review, fake: &Fake, words: &[&str], times: u32) -> Vec<Effect> {
        let mut last = Vec::new();
        for n in 0..times {
            show(review, fake, "a.rs", 1 + 2 * n);
            for word in words {
                last = say(review, fake, word);
            }
        }
        last
    }

    #[test]
    fn a_depth_chosen_while_planning_bounds_the_plan_and_reaches_the_agent() {
        let fake = Fake::default();
        let mut review = Review::default();
        assert_eq!(
            command(&mut review, &fake, "standard"),
            [Effect::Notice(
                "This is a standard review: the plan has room for 30 stops. The agent hears it \
                 with your next message."
                    .into()
            )]
        );
        command(&mut review, &fake, "skim");
        assert_eq!(
            say(&mut review, &fake, "Review this."),
            [Effect::Tell(
                "[tool] The owner chose a skim. Its plan has room for 12 places in all: keep \
                 the ones that decide the rest and name what you drop in left_out with the \
                 reason. If the plan you proposed counts more, propose it again within that. \
                 At a skim, write the ◆ line and at most one more marked line of a piece, with \
                 no fold unless the owner asks, and give only concerns and recommendations in \
                 your read.\nReview this."
                    .into()
            )]
        );
        let plan = |places: u32| {
            let named: Vec<String> = (0..places)
                .map(|n| {
                    format!(
                        r#"{{"first": {}, "last": {}, "what": "p{n}", "why": "It decides.",
                            "weight": "key"}}"#,
                        1 + 2 * n,
                        2 + 2 * n
                    )
                })
                .collect();
            let args = format!(
                r#"{{"synopsis": "It.", "parts": [{{"title": "all", "about": "It.",
                    "sections": [{{"path": "a.rs", "places": [{}]}}]}}]}}"#,
                named.join(",")
            );
            ready(tools::call(&fake, review.terms(), "propose_plan", &args))
                .map_err(|refusal| refusal.explain(Reader::Agent))
        };
        assert_eq!(
            plan(13).unwrap_err(),
            "This is a skim, whose plan has room for 12 places in all, and this one counts 13. \
             Keep the places that decide the rest, name what you drop in left_out with the \
             reason, and propose the plan again. Only the owner makes the review deeper."
        );
        let counted = r#"{"synopsis": "It.", "parts": [{"title": "all", "about": "It.",
                          "sections": [{"path": "a.rs", "decisions": 2}]}]}"#;
        let only = ready(tools::call(&fake, review.terms(), "propose_plan", counted));
        assert_eq!(
            only.unwrap_err().explain(Reader::Agent),
            "This is a skim, so the plan names the places it stops at and why each deserves the \
             owner's attention, and it only counts those of a.rs. Give them in places, each \
             with its lines, what is there, why, and its weight."
        );
        let heard = review.hear(&fake, plan(12).unwrap());
        assert!(
            heard.ends_with("\nIt is a skim, whose plan has room for 12 places in all."),
            "{heard}"
        );
        assert_eq!(review.view(&fake).panes[0].title, "Plan · skim");
    }

    #[test]
    fn a_review_where_nobody_said_is_thorough_and_bounds_nothing() {
        let fake = Fake::planned(&["a.rs"]);
        let review = Review::default();
        assert_eq!(review.terms().depth, Depth::Thorough);
        assert_eq!(review.view(&fake).panes[0].title, "Plan");
    }

    #[test]
    fn a_depth_chosen_during_the_walk_gives_the_files_left_their_room() {
        let fake = Fake::walking();
        let mut review = Review::default();
        show(&mut review, &fake, "a.rs", 1);
        assert_eq!(
            command(&mut review, &fake, "skim"),
            [Effect::Notice(
                "This is now a skim: the 3 files left have room for 2 stops, where the plan \
                 counted 6. The agent hears it with your next message."
                    .into()
            )]
        );
        assert_eq!(
            say(&mut review, &fake, "next"),
            [Effect::Tell(
                "[tool] The owner switched to a skim for the rest of the walk. The files left \
                 have room for 2 places where the plan counted 6: 1. a.rs 1; 2. b.rs 1; 3. c.rs \
                 0. Pick for them the places that decide the rest: where a decision is made, a \
                 rule is kept or broken, an error is handled, or the change can be wrong; not \
                 the first ones of a file. Skip a file with no room whole, with one line saying \
                 what it holds, and move on. Lines the owner asks about are \
                 shown whatever the room. At a skim, write the ◆ line and at most one more \
                 marked line of a piece, with no fold unless the owner asks, and give only \
                 concerns and recommendations in your read.\nnext"
                    .into()
            )]
        );
        let past = show(&mut review, &fake, "a.rs", 5);
        assert!(
            past.ends_with(
                " That is past the 1 place a skim leaves this file: unless the owner asked for \
                 this piece, skip what is left of the file with one line and call next_section."
            ),
            "{past}"
        );
        command(&mut review, &fake, "thorough");
        let roomy = show(&mut review, &fake, "a.rs", 9);
        assert!(!roomy.contains("room for"), "{roomy}");
        command(&mut review, &fake, "standard");
        let half = show(&mut review, &fake, "a.rs", 13);
        assert!(
            half.contains(" That is past the 3 places a standard review"),
            "{half}"
        );
    }

    #[test]
    fn a_lighter_depth_keeps_the_weightiest_places_the_plan_picked() {
        let fake = Fake::default();
        let mut review = Review::default();
        let place = |first: u32, what: &str, weight: &str| {
            format!(
                r#"{{"first": {first}, "last": {}, "what": "{what}", "why": "It decides.",
                    "weight": "{weight}"}}"#,
                first + 1
            )
        };
        let args = format!(
            r#"{{"synopsis": "It.", "parts": [{{"title": "all", "about": "It.", "sections": [
                {{"path": "a.rs", "places": [{}, {}, {}]}},
                {{"path": "b.rs", "places": [{}, {}]}}]}}]}}"#,
            place(1, "the type", "notable"),
            place(11, "the check", "key"),
            place(21, "the getter", "minor"),
            place(1, "the caller", "minor"),
            place(11, "the retry", "key"),
        );
        let reply = ready(tools::call(&fake, review.terms(), "propose_plan", &args));
        review.hear(&fake, reply.unwrap());
        let plan = review.view(&fake).panes.remove(0);
        let Body::Items(outline) = plan.body else {
            panic!("the plan is a list");
        };
        assert_eq!(
            outline.items[1].detail[2..],
            [
                "1-2 the type (notable): It decides.",
                "11-12 the check (key): It decides.",
                "21-22 the getter (minor): It decides."
            ]
        );
        command(&mut review, &fake, "begin");
        assert!(!show(&mut review, &fake, "a.rs", 1).contains("none of the places"));
        let astray = show(&mut review, &fake, "a.rs", 41);
        assert!(
            astray.ends_with(
                " It is none of the places you picked in this file, of which these wait: 11-12 \
                 the check, 21-22 the getter. Show those next, unless the owner asked for this \
                 one."
            ),
            "{astray}"
        );
        command(&mut review, &fake, "skim");
        let Effect::Tell(told) = say(&mut review, &fake, "next").remove(0) else {
            panic!("the agent is told");
        };
        assert!(
            told.contains(
                "have room for 3 places where the plan counted 5: 1. a.rs 3 (11-12 the check); \
                 2. b.rs 0. The places named are the weightiest of those you picked and have \
                 not shown: show those."
            ),
            "{told}"
        );
    }

    #[test]
    fn pieces_passed_in_a_row_are_offered_a_lighter_depth_once_and_not_below_a_skim() {
        let fake = Fake::walking();
        let mut review = Review::default();
        assert_eq!(
            leave(&mut review, &fake, &["next"], 3),
            [Effect::Tell("next".into())]
        );
        assert_eq!(
            leave(&mut review, &fake, &["okay, next"], 1),
            [
                Effect::Notice(
                    "You moved straight on from the last 4 pieces. Type /standard to stop at \
                     fewer places in the files left, or carry on as you are."
                        .into()
                ),
                Effect::Tell("okay, next".into())
            ]
        );
        assert_eq!(leave(&mut review, &fake, &["next"], 4).len(), 1);
        command(&mut review, &fake, "skim");
        let skimmed = leave(&mut review, &fake, &["next"], 6);
        assert!(matches!(&skimmed[..], [Effect::Tell(_)]), "{skimmed:?}");
    }

    #[test]
    fn the_depth_and_a_run_of_pieces_left_alike_are_gauges_beside_the_walk() {
        let fake = Fake::walking();
        let mut review = Review::default();
        let levels = |review: &Review| -> Vec<(String, u32, u32)> {
            let gauges = review.view(&fake).gauges.into_iter();
            let levels = gauges.filter_map(|gauge| match gauge {
                Gauge::Level(share) => Some((share.label, share.done, share.all)),
                Gauge::Bar(_) | Gauge::Counts(_) => None,
            });
            levels.collect()
        };
        assert!(matches!(review.view(&fake).gauges[0], Gauge::Bar(_)));
        assert_eq!(levels(&review), [("thorough".into(), 3, 3)]);
        leave(&mut review, &fake, &["next"], 1);
        assert_eq!(levels(&review), [("thorough".into(), 3, 3)]);
        leave(&mut review, &fake, &["next"], 2);
        assert_eq!(
            levels(&review),
            [("thorough".into(), 3, 3), ("moving on".into(), 3, 4)]
        );
        // Once the offer is made, the run says no more.
        leave(&mut review, &fake, &["next"], 1);
        assert_eq!(levels(&review), [("thorough".into(), 3, 3)]);
        command(&mut review, &fake, "skim");
        assert_eq!(levels(&review), [("skim".into(), 1, 3)]);
    }

    #[test]
    fn pieces_asked_about_in_a_row_are_offered_a_deeper_one() {
        let fake = Fake::walking();
        let mut review = Review::default();
        command(&mut review, &fake, "standard");
        let asked = leave(&mut review, &fake, &["Why a loop here?", "next"], 4);
        assert_eq!(
            asked[0],
            Effect::Notice(
                "You stopped to ask about or act on each of the last 4 pieces. Type /thorough \
                 to stop at more places in the files left, or carry on as you are."
                    .into()
            )
        );
        let mixed = leave(&mut review, &fake, &["next"], 3);
        assert!(matches!(&mixed[..], [Effect::Tell(_)]), "{mixed:?}");
    }

    #[test]
    fn nothing_is_offered_before_the_walk() {
        let fake = Fake::planned(&["a.rs"]);
        let mut review = Review::default();
        for _ in 0..6 {
            assert_eq!(say(&mut review, &fake, "next").len(), 1);
        }
    }
}
