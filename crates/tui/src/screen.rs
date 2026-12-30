use std::collections::HashMap;
use std::time::Duration;

use host::{Body, Command, Gauge, Manifest, Remark, Span, View};
use ratatui::layout::Rect;

use crate::arrangement::{Arrangement, Zoom};
use crate::asking::Question;
use crate::board::{Board, Items, PaneId, Shown};
use crate::call;
use crate::conversation::{Agent, Conversation, Entry, Opener, Rows, Transcript};
use crate::draft::Draft;
use crate::focus::{CONVERSATION, Focus, INPUT, Mark, Verbs};
use crate::help;
use crate::input;
use crate::keymap::{self, Context, Hint, Keys, Pending};
use crate::layout::{self, Placement, Stop};
use crate::motion::{Motion, Moving};
use crate::search::Search;
use crate::select::Selection;
use crate::sheet::{self, Old};
use crate::source::Source;
use crate::style::{self, Look};
use crate::tuning::Tuning;

/// Everything on screen, as data the caller updates and keys change.
pub struct Screen {
    pub(crate) area: Rect,
    pub(crate) status: String,
    /// The status in measures, drawn in its place when there are any.
    pub(crate) gauges: Vec<Gauge>,
    pub(crate) panes: Vec<Shown>,
    pub(crate) sources: HashMap<String, Source>,
    pub(crate) conversation: Conversation,
    pub(crate) draft: Draft,
    /// Every command the owner can type: the skill's and the interface's.
    pub(crate) commands: Vec<Command>,
    /// The skill's commands as its manifest gave them.
    given: Vec<Command>,
    /// The style of the keys in use.
    pub(crate) keys: Keys,
    /// The names of the commands that belong to the skill.
    pub(crate) skilled: Vec<String>,
    /// The pane that last had focus before the input line, with its cursor and mark. It is the
    /// input line itself if no pane has had focus since the owner's last remark.
    pub(crate) visited: Focus,
    pub(crate) focus: Focus,
    pub(crate) pending: Pending,
    /// The digits typed in a row in an items pane, which name the item selected.
    pub(crate) number: String,
    pub(crate) reading: Reading,
    /// The owner's wishes about where the panes go, which the caller keeps.
    pub(crate) arrangement: Arrangement,
    pub(crate) zoom: Zoom,
    /// The panes that are zoomed on while they have focus.
    pub(crate) zooming: Vec<PaneId>,
    pub(crate) look: Look,
    /// Which of the lines a change removed the code pane shows.
    pub(crate) old: Old,
    /// The model the agent runs, once it has said.
    pub(crate) model: Option<String>,
    /// The ticks since the agent began its turn, which [`Screen::tick`] counts while it works: the
    /// spinner's frame, and the time the turn has taken.
    pub(crate) spin: usize,
    /// The last thing the agent did in its turn that it has not written about since.
    pub(crate) doing: Option<String>,
    pub(crate) search: Option<Search>,
    /// The text of the last search, which `C-s C-s` searches for again.
    pub(crate) last_query: String,
    /// The text chosen with the mouse, until the next key or press.
    pub(crate) selection: Option<Selection>,
    pub(crate) moving: Moving,
    /// The settings box, while it is open.
    pub(crate) tuning: Option<Tuning>,
    /// What an agent waits for the owner's leave for.
    pub(crate) question: Option<Question>,
}

/// How often the caller ticks the screen while the agent works.
pub const TICK: Duration = Duration::from_millis(100);

/// Where the owner reads the code the view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// In the code pane.
    Pane,
    /// In the owner's editor, with the code pane hidden.
    Editor,
    /// In the owner's editor, with the code pane shown as well.
    Both,
}

impl Screen {
    /// An empty screen of the given size offering the manifest's commands.
    pub fn new(manifest: &Manifest, width: u16, height: u16) -> Self {
        Self {
            area: Rect::new(0, 0, width, height),
            status: String::new(),
            gauges: Vec::new(),
            panes: Vec::new(),
            sources: HashMap::new(),
            conversation: Conversation::new(),
            draft: Draft::new(),
            commands: call::offered(Keys::default(), &manifest.commands),
            given: manifest.commands.clone(),
            keys: Keys::default(),
            skilled: manifest.commands.iter().map(|c| c.name.clone()).collect(),
            visited: Focus::Input,
            focus: Focus::Input,
            pending: Pending::Nothing,
            number: String::new(),
            reading: Reading::Pane,
            arrangement: Arrangement::default(),
            zoom: Zoom::Off,
            zooming: Vec::new(),
            look: Look::default(),
            old: Old::default(),
            model: None,
            spin: 0,
            doing: None,
            search: None,
            last_query: String::new(),
            selection: None,
            moving: Moving::default(),
            tuning: None,
            question: None,
        }
    }

    /// Whose habits the keys follow from now on. A chord half pressed is dropped.
    pub fn keys(&mut self, keys: Keys) {
        self.keys = keys;
        self.pending = Pending::Nothing;
        self.commands = call::offered(keys, &self.given);
    }

    /// How the screen is coloured. Files loaded after it are highlighted in its theme.
    pub fn look(&mut self, look: Look) {
        self.look = look;
        self.conversation.duck = look.duck;
        self.flock();
    }

    /// Has every pane say its scores with the duck the terminal shows.
    fn flock(&mut self) {
        for shown in &mut self.panes {
            if let Board::Items(items) = &mut shown.board {
                items.duck = self.look.duck;
            }
        }
    }

    /// Which of the lines a change removed are shown, as the owner last chose.
    pub fn old(&self) -> Old {
        self.old
    }

    /// The panes, by id, that are zoomed on for as long as they have focus.
    pub fn zooming(&mut self, panes: &[String]) {
        self.zooming = panes.iter().cloned().map(PaneId).collect();
        self.settle();
    }

    /// Whether a pane is zoomed whenever it has focus. The help is, and so are the panes in `zooming`.
    pub(crate) fn zooms(&self, id: &PaneId) -> bool {
        id.0 == help::PANE || self.zooming.contains(id)
    }

    /// The model the agent runs, as the agent names it.
    pub fn model(&mut self, name: &str) {
        self.model = Some(name.to_string());
    }

    /// Counts one [`TICK`]: of the agent's turn while it works, and of what moves on the screen.
    /// The caller ticks that often, and only while [`Screen::ticking`].
    pub fn tick(&mut self) {
        if self.spinning() {
            self.spin = self.spin.wrapping_add(1);
        }
        self.moving.step();
    }

    /// Whether a tick changes what is drawn.
    pub fn ticking(&self) -> bool {
        self.spinning() || self.moving.any()
    }

    /// Whether the spinner turns, which is while the agent works.
    pub fn spinning(&self) -> bool {
        self.conversation.agent != Agent::Idle
    }

    /// Where the owner now reads code; focus leaves a code pane that is hidden.
    pub fn read(&mut self, reading: Reading) {
        self.reading = reading;
        self.settle();
    }

    /// The owner's arrangement of the screen as the caller kept it, in place of the one in force.
    pub fn arrange(&mut self, arrangement: Arrangement) {
        self.arrangement = arrangement;
        self.zoom = Zoom::Off;
        self.settle();
    }

    /// After the panes, the arrangement, the zoom or the focus changed: a zoom on a place no
    /// longer there ends, a declined zoom is forgotten once focus has left its pane, focus leaves
    /// what is not drawn, and what is drawn counts as seen.
    pub(crate) fn settle(&mut self) {
        if matches!(self.zoom, Zoom::Pane(_) | Zoom::Conversation) && layout::zoomed(self).is_none()
        {
            self.zoom = Zoom::Off;
        }
        let stops = layout::stops(self);
        match &mut self.focus {
            Focus::List { back, .. } => {
                if !stops.contains(&back.stop(&self.panes)) {
                    **back = Focus::Input;
                }
            }
            focus => {
                if !stops.contains(&focus.stop(&self.panes)) {
                    *focus = Focus::Input;
                }
            }
        }
        // A search needs a focused pane, so it ends when focus returns to the input line.
        match self.focus.resting() {
            Focus::Input => self.stay(),
            place => self.visited = place.clone(),
        }
        if let Zoom::Declined(id) = &self.zoom
            && self.focus.resting().pane() != Some(id)
        {
            self.zoom = Zoom::Off;
        }
        if let Placement::Fits(areas) = layout::place(self.area, self) {
            for (n, _) in areas.panes {
                if let Some(shown) = self.panes.get_mut(n) {
                    shown.see();
                }
            }
        }
    }

    /// Attaches these lines to the owner's next remark, as marking them in a code pane does.
    pub fn attach(&mut self, span: Span) {
        self.draft.about = Some(span);
        self.home();
    }

    /// Pasted text, which goes into the input line as it is, newlines and all.
    /// During a search, pasted text is added to the query.
    pub fn paste(&mut self, text: &str) {
        if self.tuning.is_some() {
            self.dictate(text);
            return;
        }
        if self.search.is_some() {
            self.narrow(text);
            return;
        }
        self.home();
        self.draft.paste(text);
        self.reveal();
    }

    /// A command the skill drafted, in the input line with the cursor at its end for the owner to
    /// finish; text the owner had typed goes to the input's history, where Up brings it back.
    pub fn draft(&mut self, command: &str) {
        self.stay();
        if !self.draft.text.is_empty() {
            let (typed, about) = self.draft.take();
            self.draft.about = about;
            if !typed.trim().is_empty() {
                self.notice(
                    "What you had typed is kept: press Up in the input line to bring it back.",
                );
            }
        }
        self.paste(&format!("/{command}"));
    }

    /// The terminal's size, which key handling scrolls by; drawing uses the frame it is given.
    pub fn resize(&mut self, width: u16, height: u16) {
        self.area = Rect::new(0, 0, width, height);
        self.settle();
    }

    /// The skill's latest view. A code pane whose span changed scrolls to it; the rest keep their place.
    pub fn show(&mut self, view: View) {
        let mut before = std::mem::take(&mut self.panes);
        let mut finished = Vec::new();
        let counted = view.gauges.iter().find_map(|gauge| match gauge {
            Gauge::Counts(census) => Some(census.pane.clone()),
            Gauge::Bar(_) | Gauge::Level(_) => None,
        });
        self.panes = view
            .panes
            .into_iter()
            .map(|pane| {
                let old = before
                    .iter()
                    .position(|b| b.id.0 == pane.id)
                    .map(|n| before.swap_remove(n));
                if let (Body::Items(outline), Some(Board::Items(was))) =
                    (&pane.body, old.as_ref().map(|old| &old.board))
                {
                    finished.extend(Items::new(outline.clone()).finished(was));
                    let new = was.gained(outline);
                    if self.look.motion == Motion::On
                        && counted.as_ref() == Some(&pane.id)
                        && !new.is_empty()
                    {
                        let landed = outline.items.iter().filter(|i| new.contains(&i.id));
                        let scores = landed.filter_map(|item| item.score);
                        let loudest = scores.max_by_key(|score| style::waves(*score));
                        self.moving.landed(PaneId(pane.id.clone()), new, loudest);
                    }
                }
                if self.look.motion == Motion::On {
                    match (&pane.body, old.as_ref().map(Shown::body)) {
                        (Body::Code(now), Some(Body::Code(was))) if now.span == was.span => {}
                        (Body::Code(_), _) => self.moving.arrived(),
                        (now, Some(was)) if *now != was => {
                            self.moving.changed(PaneId(pane.id.clone()));
                        }
                        _ => {}
                    }
                }
                Shown::carry(pane, old)
            })
            .collect();
        // The help is the screen's own pane, which no view sends.
        if let Some(n) = before.iter().position(|b| b.id.0 == help::PANE) {
            self.panes.push(before.swap_remove(n));
        }
        self.flock();
        for label in finished {
            self.notice(&format!("Done: {}.", label.trim_end_matches('.')));
        }
        self.status = view.status;
        self.gauges = view.gauges;
        self.focus = std::mem::replace(&mut self.focus, Focus::Input).kept(&self.panes);
        self.settle();
    }

    /// The whole text of a file a code pane may show, highlighted by its extension.
    pub fn load(&mut self, path: &str, lines: &[String]) {
        let source = Source::new(path, lines, self.look.theme);
        if let Some(line) = source.stalled {
            self.notice(&format!(
                "The colours of {path} stop at line {line}: its syntax took too long to read \
                 there, so the rest of the file shows plain."
            ));
        }
        self.sources.insert(path.to_string(), source);
    }

    /// A chunk of the agent's reply.
    pub fn stream(&mut self, chunk: &str) {
        self.doing = None;
        self.conversation.stream(chunk);
    }

    /// The owner's remark has gone to the agent.
    pub fn said(&mut self, remark: Remark) {
        self.conversation.open(Opener::Remark(remark));
    }

    /// The owner's remark waits for the agent's turn to end; it shows pending below the reply.
    pub fn wait(&mut self, remark: Remark) {
        self.conversation.waiting.push_back(remark);
        self.conversation.scroll = crate::conversation::Scroll::Latest;
    }

    /// The earliest waiting remark has gone to the agent; it takes its place in the conversation.
    pub fn sent(&mut self) {
        self.conversation.sent();
    }

    /// The agent's block of text is complete; its next text starts a new paragraph.
    pub fn streamed(&mut self) {
        self.conversation.pause();
    }

    /// One line saying what tool the agent used.
    pub fn tool(&mut self, line: &str) {
        if self.spinning() {
            self.doing = Some(line.to_string());
        }
        self.conversation.push(Entry::Tool(line.to_string()));
    }

    /// What the aide said, once it has said it all.
    pub fn aside(&mut self, text: &str) {
        self.conversation.push(Entry::Aide(text.to_string()));
    }

    /// Tells the owner `text`, in which `{key name}` stands for the key of the command named.
    pub fn notice(&mut self, text: &str) {
        let spelled = keymap::spell(self.keys, text);
        self.conversation.push(Entry::Notice(spelled));
    }

    pub fn error(&mut self, text: &str) {
        let spelled = keymap::spell(self.keys, text);
        self.conversation.push(Entry::Error(spelled));
    }

    /// The conversation so far, for the caller to keep and give back with [`Screen::recall`].
    pub fn transcript(&self) -> Transcript {
        self.conversation.transcript()
    }

    /// A conversation the caller kept from an earlier run, in place of the one on screen.
    pub fn recall(&mut self, transcript: Transcript) {
        self.conversation.recall(transcript);
    }

    /// The agent is working on a turn.
    pub fn busy(&mut self) {
        if self.conversation.agent == Agent::Idle {
            self.conversation.agent = Agent::Thinking;
            self.spin = 0;
            self.doing = None;
        }
    }

    /// The agent's turn is over.
    pub fn idle(&mut self) {
        self.conversation.agent = Agent::Idle;
    }

    /// Whether to draw the opening screen: there is no code or items pane, the help is closed and
    /// nothing has been said yet.
    pub(crate) fn opening(&self) -> bool {
        let shows = self
            .panes
            .iter()
            .any(|p| p.id.0 == help::PANE || matches!(p.board, Board::Code(_) | Board::Items(_)));
        !shows && !self.conversation.begun()
    }

    /// Focus returns to the input line, which is home: where the owner's typing always goes.
    /// Leaves the input line for the pane that last had focus, if one is on screen.
    pub(crate) fn leave(&mut self) {
        if let Some(place) = self.standing() {
            self.focus = place;
            self.settle();
        }
    }

    pub(crate) fn home(&mut self) {
        self.focus = Focus::Input;
        self.settle();
    }

    /// Keeps the input's cursor row in view.
    pub(crate) fn reveal(&mut self) {
        let area = self.body(Stop::Input);
        let height = usize::from(area.height);
        self.draft.reveal(layout::field(area), height);
    }

    /// Each place focus can rest with its jump key after `C-x`: the conversation, the input line,
    /// then the view's panes in order. A pane's key comes from its id, which does not change,
    /// so the key stays whatever the pane's title becomes.
    pub(crate) fn jumps(&self) -> Vec<(Stop, char)> {
        let stops = [Stop::Conversation, Stop::Input]
            .into_iter()
            .chain((0..self.panes.len()).map(Stop::Pane));
        let names = [CONVERSATION, INPUT]
            .into_iter()
            .chain(self.panes.iter().map(|p| p.id.0.as_str()));
        stops
            .zip(keymap::jumps(self.keys, names))
            .filter_map(|(stop, key)| key.map(|key| (stop, key)))
            .collect()
    }

    /// The jump key of a stop, if it has one.
    pub(crate) fn jump_key(&self, stop: Stop) -> Option<char> {
        self.jumps()
            .into_iter()
            .find_map(|(s, key)| (s == stop).then_some(key))
    }

    /// The keymap contexts in force, most specific first.
    pub(crate) fn contexts(&self) -> Vec<Context> {
        if self.tuning.is_some() {
            return vec![Context::Tuning];
        }
        if self.search.is_some() {
            return vec![Context::Searching];
        }
        self.contexts_at(&self.focus)
    }

    /// The keys of the place the pane list was opened from that work only there.
    pub(crate) fn resting(&self) -> Vec<Hint> {
        let contexts = self.contexts_at(self.focus.resting());
        let hints = keymap::hints(self.keys, &contexts, Pending::Nothing);
        let own = |hint: &Hint| {
            !hint.context.everywhere() && !matches!(hint.context, Context::Pane | Context::Arrange)
        };
        hints.into_iter().filter(own).collect()
    }

    /// The keymap contexts in force were the focus this one, most specific first.
    fn contexts_at(&self, focus: &Focus) -> Vec<Context> {
        let mut contexts = match focus {
            Focus::Code {
                mark: Mark::From(_),
                ..
            } => vec![Context::Marking, Context::Code],
            Focus::Code {
                mark: Mark::Name(_),
                ..
            } => vec![Context::Pointing, Context::Code],
            Focus::Code { .. } => vec![Context::Code],
            Focus::Items {
                verbs: Verbs::Open(_),
                ..
            } => vec![Context::Choosing, Context::Items],
            Focus::Items { pane, .. } if self.scored(pane) => {
                vec![Context::Items, Context::Scored]
            }
            Focus::Items { .. } => vec![Context::Items],
            Focus::Prose { .. } => vec![Context::Prose],
            Focus::Conversation => vec![Context::Conversation],
            Focus::List { .. } => vec![Context::List],
            Focus::Input if self.draft.command().is_some() => {
                vec![Context::CommandLine, Context::Input]
            }
            Focus::Input => vec![Context::Input],
        };
        if *focus != Focus::Input {
            contexts.push(Context::Pane);
        }
        if self.question.is_some() {
            contexts.push(Context::Asked);
        }
        if self.conversation.agent != Agent::Idle {
            contexts.push(Context::Busy);
        }
        if self.reading != Reading::Pane {
            contexts.push(Context::Following);
        }
        if self.changed() {
            contexts.push(Context::Changed);
        }
        if self.conversation.folded() {
            contexts.push(Context::Folded);
        }
        if self.dug() {
            contexts.push(Context::Dug);
        }
        contexts.push(Context::Arrange);
        contexts.push(Context::Global);
        contexts
    }

    /// Whether the item selected in the pane has a score to raise or lower.
    fn scored(&self, pane: &PaneId) -> bool {
        self.panes.iter().any(|shown| match &shown.board {
            Board::Items(items) => {
                let current = items.current().filter(|_| shown.id == *pane);
                current.is_some_and(|item| {
                    let mut verbs = item.verbs.iter();
                    verbs.any(|verb| verb == input::LOUDER || verb == input::SOFTER)
                })
            }
            Board::Code(_) | Board::Prose(_) => false,
        })
    }

    /// Whether the code shown was dug into.
    fn dug(&self) -> bool {
        self.panes.iter().any(|pane| match &pane.board {
            Board::Code(code) => !code.excerpt.trail.is_empty(),
            Board::Items(_) | Board::Prose(_) => false,
        })
    }

    /// Whether the code shown is from a file the change removed lines of.
    pub(crate) fn changed(&self) -> bool {
        self.panes.iter().any(|pane| match &pane.board {
            Board::Code(code) => sheet::hunks(&code.excerpt.delta)
                .iter()
                .any(|hunk| !hunk.removed.is_empty()),
            Board::Items(_) | Board::Prose(_) => false,
        })
    }

    /// Where a stop is drawn at the current size, without its frame.
    pub(crate) fn body(&self, stop: Stop) -> Rect {
        let Placement::Fits(areas) = layout::place(self.area, self) else {
            return Rect::default();
        };
        match stop {
            Stop::Pane(n) => {
                let area = areas.panes.iter().find(|(i, _)| *i == n);
                let body =
                    area.map_or_else(Rect::default, |(_, area)| layout::body(*area, areas.chrome));
                match self.panes.get(n).map(|pane| &pane.board) {
                    Some(Board::Code(code)) => layout::dug(body, code).1,
                    _ => body,
                }
            }
            Stop::Conversation => areas
                .conversation
                .map_or_else(Rect::default, |area| layout::body(area, areas.chrome)),
            Stop::Input => layout::typing(areas.input, areas.chrome),
        }
    }

    /// The conversation's rows at the size of its pane, with the pane's width and height.
    pub(crate) fn talk(&self) -> (Rows, usize, usize) {
        let area = self.body(Stop::Conversation);
        let (width, height) = (usize::from(area.width), usize::from(area.height));
        (
            self.conversation.rows(width, layout::spacing(height)),
            width,
            height,
        )
    }

    /// The number of lines in a file, or `fallback` while it is not loaded.
    pub(crate) fn lines(&self, path: &str, fallback: usize) -> usize {
        self.sources.get(path).map_or(fallback, |s| s.lines.len())
    }
}

#[cfg(test)]
mod tests {
    use host::{Command, Manifest};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::Screen;
    use crate::conversation::Entry;
    use crate::focus::Focus;
    use crate::input::Intent;

    fn screen() -> Screen {
        let manifest = Manifest {
            name: "review".into(),
            prompt: String::new(),
            tools: Vec::new(),
            commands: vec![Command {
                name: "answer".into(),
                description: String::new(),
            }],
            builtins: Vec::new(),
            aide: None,
        };
        Screen::new(&manifest, 80, 24)
    }

    fn press(screen: &mut Screen, code: KeyCode) -> Option<Intent> {
        screen.press(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn typed(screen: &mut Screen, text: &str) {
        for c in text.chars() {
            press(screen, KeyCode::Char(c));
        }
    }

    #[test]
    fn a_drafted_command_waits_in_the_input_line_for_the_rest() {
        let mut screen = screen();
        screen.focus = Focus::Conversation;
        screen.draft("answer 1 2 ");
        assert_eq!(screen.draft.text, "/answer 1 2 ");
        assert_eq!(screen.focus, Focus::Input);
        typed(&mut screen, "keep it");
        assert!(matches!(
            press(&mut screen, KeyCode::Enter),
            Some(Intent::Command(line)) if line == "answer 1 2 keep it"
        ));
    }

    #[test]
    fn text_typed_before_a_draft_is_kept_in_the_history() {
        let mut screen = screen();
        typed(&mut screen, "why a trait?");
        screen.draft("answer 1 2 ");
        assert_eq!(screen.draft.text, "/answer 1 2 ");
        assert!(matches!(
            screen.conversation.entries().last(),
            Some(Entry::Notice(text)) if text.contains("press Up")
        ));
        press(&mut screen, KeyCode::Up);
        assert_eq!(screen.draft.text, "why a trait?");
        press(&mut screen, KeyCode::Down);
        assert_eq!(screen.draft.text, "/answer 1 2 ");
    }
}
