//! Drives the real terminal with a scripted review: the opening screen until the first remark, then
//! a code pane on this crate's own input handling, a plan, a batch of findings with questions, a
//! note, a burst of tool lines and agent text streamed on a timer, with the spinner turning while
//! the agent works. The arrangement of the screen lasts as long as the demo runs. `C-x C-c` quits.

use std::collections::VecDeque;
use std::io;
use std::time::{Duration, Instant};

use host::{
    Body, Census, Command, Count, Delta, Enter, Excerpt, Gauge, Hunk, Item, Manifest, Outline,
    Pane, Score, Share, Span, Tone, View,
};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use ratatui::crossterm::execute;
use tui::{Colour, Intent, Look, Screen, Theme, draw};

const PATH: &str = "crates/tui/src/input.rs";
const SOURCE: &str = include_str!("../src/input.rs");
const TICK: Duration = Duration::from_millis(45);
/// How often the spinner turns, as in a session.
const SPIN: Duration = tui::TICK;
/// What the agent reads before it first explains, as a burst of tool lines.
const BURST: &[&str] = &[
    "Glob crates/tui/src/*.rs",
    "Grep \"fn press\" in crates/tui/src",
    "Read crates/tui/src/lib.rs",
    "Read crates/tui/src/keymap.rs:1-120",
    "Read crates/tui/src/keymap.rs:120-300",
    "Read crates/tui/src/screen.rs",
    "Grep \"Intent::\" in crates/tui/src",
    "Read crates/tui/src/input.rs",
];

/// The functions the walk shows, in order, with what the agent says about each.
const PIECES: &[(&str, &str)] = &[
    (
        "pub fn press",
        "◆ `press` is where every key lands.\n\
         ∵ one table decides keys and hints, so ==the two cannot disagree==\n\
         1. drops key releases\n\
         2. takes a pending `C-x` prefix\n\
         3. asks the keymap what the key means here\n\
         ▲ an unbound printable key moves focus to the input line\n\
         ▸ Why focus moves\n\
         A letter typed over a pane is almost always the start of a remark, so it goes to the input \
         line and focus goes there with it.\n\
         ▸ What a prefix does\n\
         After `C-x` the next key is looked up among the two-key chords only, and the prefix is \
         forgotten whether or not one was found.",
    ),
    (
        "fn send",
        "◆ `send` is `RET` on the input line.\n\
         1. `/` and a command → runs it\n\
         2. `/` and anything else → an error, the line kept\n\
         3. other text → a remark to the agent\n\
         ▸ What a remark carries\n\
         The code lines attached to the input line go with it, and are detached once it is sent.",
    ),
    (
        "fn scroll",
        "◆ `scroll` moves whichever pane has focus.\n\
         ∵ the page size comes from the layout that draws the pane\n\
         ▸ On a resize\n\
         The size is asked for at each key, so a resized terminal pages by its new height.",
    ),
];

enum Step {
    Busy,
    /// A beat with nothing new, while the agent thinks.
    Wait,
    Tool(String),
    Chunk(String),
    Idle,
}

struct Script {
    /// Whether the walk has begun; until the first remark the screen is at its opening.
    begun: bool,
    lines: Vec<String>,
    piece: usize,
    findings: Vec<Item>,
    /// The names dug into over the piece, the last of which is on screen.
    dug: Vec<String>,
    /// The lines the owner bookmarked.
    bookmarks: Vec<u32>,
    queue: VecDeque<Step>,
}

impl Script {
    fn new() -> Self {
        Self {
            begun: false,
            lines: SOURCE.lines().map(str::to_string).collect(),
            piece: 0,
            findings: findings(),
            dug: Vec::new(),
            bookmarks: Vec::new(),
            queue: VecDeque::new(),
        }
    }

    fn view(&self) -> View {
        let (name, _) = PIECES[self.piece];
        let status = format!(
            "walk · piece {} of {} · {}",
            self.piece + 1,
            PIECES.len(),
            name.trim_start_matches("pub ").trim_start_matches("fn ")
        );
        let pane = |id: &str, body| Pane {
            id: id.to_string(),
            title: id.to_string(),
            body,
        };
        View {
            status,
            gauges: vec![
                Gauge::Bar(Share {
                    label: "files".into(),
                    done: narrow(self.piece),
                    all: narrow(PIECES.len()),
                }),
                Gauge::Level(Share {
                    label: "standard".into(),
                    done: 2,
                    all: 3,
                }),
                Gauge::Counts(Census {
                    pane: "batch".into(),
                    counts: vec![
                        Count {
                            tone: Tone::Settled,
                            count: narrow(self.findings.len()),
                        },
                        Count {
                            tone: Tone::Pending,
                            count: 1,
                        },
                    ],
                }),
            ],
            panes: vec![
                pane("piece", Body::Code(self.shown(name))),
                pane(
                    "plan",
                    Body::Items(Outline {
                        items: plan(self.piece),
                        tally: format!("{}/{}", self.piece, PIECES.len()),
                    }),
                ),
                pane(
                    "batch",
                    Body::Items(Outline {
                        items: self.findings.clone(),
                        tally: self.findings.len().to_string(),
                    }),
                ),
                pane("notes", Body::Prose(NOTES.to_string())),
            ],
        }
    }

    /// The piece, or the definition last dug into over it with the trail that led there.
    fn shown(&self, piece: &str) -> Excerpt {
        let Some(name) = self.dug.last() else {
            return self.excerpt(piece);
        };
        let title = piece.trim_start_matches("pub ").trim_start_matches("fn ");
        let trail = [title.to_string()].into_iter().chain(self.dug.clone());
        Excerpt {
            span: self.span(&self.definition(name).unwrap_or_default()),
            delta: Delta::Unchanged,
            places: Vec::new(),
            trail: trail.collect(),
            bookmarks: self.bookmarks.clone(),
        }
    }

    /// The text that opens the definition of `name` in the source, when it defines it.
    fn definition(&self, name: &str) -> Option<String> {
        let kinds = ["fn", "struct", "enum", "trait", "const", "type"];
        let opens = kinds.iter().map(|kind| format!("{kind} {name}"));
        let ends = |line: &str, at: usize| {
            let next = line[at..].chars().next();
            !next.is_some_and(|c| c.is_alphanumeric() || c == '_')
        };
        opens.into_iter().find(|open| {
            self.lines.iter().any(|line| {
                line.find(open.as_str())
                    .is_some_and(|at| ends(line, at + open.len()))
            })
        })
    }

    /// The function whose signature contains `needle`, as if a change had just rewritten the line
    /// after its signature and dropped one above it.
    fn excerpt(&self, needle: &str) -> Excerpt {
        let span = self.span(needle);
        let hunk = |first, added, removed: &[&str]| Hunk {
            first,
            added,
            removed: removed.iter().map(|line| line.to_string()).collect(),
        };
        let delta = Delta::Edited(vec![
            hunk(span.first, 0, &["    #[inline]"]),
            hunk(span.first + 1, 1, &["        todo!()"]),
        ]);
        Excerpt {
            span,
            delta,
            places: Vec::new(),
            trail: Vec::new(),
            bookmarks: self.bookmarks.clone(),
        }
    }

    /// The lines of the function whose signature contains `needle`, up to its closing brace.
    fn span(&self, needle: &str) -> Span {
        let first = self
            .lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or(0);
        let indent = self.lines[first].len() - self.lines[first].trim_start().len();
        let close = format!("{}}}", " ".repeat(indent));
        let last = self.lines[first..]
            .iter()
            .position(|l| *l == close)
            .map_or(first, |n| first + n);
        Span {
            path: PATH.to_string(),
            first: u32::try_from(first + 1).unwrap_or(1),
            last: u32::try_from(last + 1).unwrap_or(1),
        }
    }

    fn say(&mut self, tools: Vec<String>, text: &str) {
        self.queue.push_back(Step::Busy);
        for _ in 0..20 {
            self.queue.push_back(Step::Wait);
        }
        for tool in tools {
            self.queue.push_back(Step::Tool(tool));
            for _ in 0..4 {
                self.queue.push_back(Step::Wait);
            }
        }
        for word in text.split_inclusive(' ') {
            self.queue.push_back(Step::Chunk(word.to_string()));
        }
        self.queue.push_back(Step::Idle);
    }

    fn explain(&mut self) {
        let span = self.span(PIECES[self.piece].0);
        let tool = format!("Read {PATH}:{}-{}", span.first, span.last);
        self.say(vec![tool], PIECES[self.piece].1);
    }

    fn tick(&mut self, screen: &mut Screen) {
        match self.queue.pop_front() {
            Some(Step::Busy) => screen.busy(),
            Some(Step::Wait) => {}
            Some(Step::Tool(line)) => screen.tool(&line),
            Some(Step::Chunk(text)) => screen.stream(&text),
            Some(Step::Idle) => screen.idle(),
            None => {}
        }
    }

    /// Plays the skill's and the agent's part for one intent; false once the owner quits.
    fn handle(&mut self, intent: Intent, screen: &mut Screen) -> bool {
        match intent {
            Intent::Quit => return false,
            Intent::Settings | Intent::Permissions | Intent::Answer(_) | Intent::Tune(..) => {
                screen.notice("This demo has no settings to show.");
            }
            Intent::Interrupt => {
                self.queue.clear();
                screen.idle();
                screen.notice("interrupted");
            }
            Intent::Say(remark) if !self.begun => {
                self.begun = true;
                screen.said(remark);
                screen.show(self.view());
                let mut tools: Vec<String> = BURST.iter().map(|t| t.to_string()).collect();
                let span = self.span(PIECES[0].0);
                tools.push(format!("Read {PATH}:{}-{}", span.first, span.last));
                self.say(tools, PIECES[0].1);
            }
            Intent::Say(remark) => {
                screen.said(remark.clone());
                let about = remark
                    .about
                    .map(|s| format!(" Lines {} to {} are", s.first, s.last))
                    .unwrap_or_else(|| " That is".to_string());
                let reply = format!(
                    "Good question.{about} part of the piece on screen; this demo answers every \
                     remark the same way, but a real agent would read them and reply here, \
                     streaming as it goes.\n\nEach remark opens a turn under a rule, and while \
                     a long reply scrolls its remark stays pinned at the top. In the conversation \
                     M-{{ and M-}} go back and on a turn; on the input line M-{{ goes to the start \
                     of the latest one."
                );
                self.say(Vec::new(), &reply);
            }
            Intent::Pick(pick) => {
                if let Some(item) = self.findings.iter_mut().find(|i| i.id == pick.item) {
                    item.tone = match pick.verb.as_str() {
                        "adopt" | "answer" => Tone::Settled,
                        "reject" => Tone::Muted,
                        _ => Tone::Pending,
                    };
                }
                screen.show(self.view());
                screen.notice(&format!("{} {}", pick.verb, pick.item));
            }
            Intent::Edit(span) => {
                screen.notice(&format!(
                    "would open $EDITOR at {}:{}",
                    span.path, span.first
                ));
            }
            Intent::Selection | Intent::Toggle | Intent::Follow => {
                screen.notice("No editor follows the code in this demo.");
            }
            // The demo keeps the arrangement only for as long as it runs.
            Intent::Arranged(_) | Intent::Old => {}
            Intent::Copy(text) => {
                screen.notice(&format!("would copy {} characters", text.chars().count()));
            }
            Intent::Yank => screen.notice("The demo does not read the clipboard."),
            Intent::Dig(pointer) => match self.definition(&pointer.name) {
                Some(_) => {
                    self.dug.push(pointer.name);
                    screen.show(self.view());
                }
                None => screen.notice(&format!(
                    "{} is not defined in this file, which is all the demo can dig into.",
                    pointer.name
                )),
            },
            Intent::Point | Intent::Bookmark(None) => {
                screen.notice("No editor follows the code in this demo.");
            }
            Intent::Bookmark(Some(span)) => {
                match self.bookmarks.iter().position(|line| *line == span.first) {
                    Some(at) => drop(self.bookmarks.remove(at)),
                    None => self.bookmarks.push(span.first),
                }
                screen.show(self.view());
            }
            Intent::Hop(_) => screen.notice("The demo flags bookmarks and goes to none."),
            Intent::Wonder(question) => {
                screen.aside(&format!(
                    "The demo has no aide to answer \"{question}\"; ==/help== alone shows every \
                     key and command."
                ));
            }
            Intent::Back => {
                self.dug.pop();
                screen.show(self.view());
            }
            Intent::Command(name) => match name.as_str() {
                "next" if self.piece + 1 < PIECES.len() => {
                    self.piece += 1;
                    self.dug.clear();
                    self.findings.push(found(self.piece));
                    screen.show(self.view());
                    self.explain();
                }
                "next" => screen.notice("that was the last piece"),
                "crash" => panic!("crash requested; the terminal should be restored"),
                _ => screen.notice(&format!("/{name} is not scripted in this demo")),
            },
        }
        true
    }
}

/// What the notes pane says; it is folded in the side column until it has focus.
const NOTES: &str = "This demo plays a scripted review of the interface's own key handling. \
                     Arrange the screen as you like: C-x C-b lists the panes, C-x 0 hides the \
                     focused one, C-x 1 zooms on it, C-x and an arrow moves it, C-x ^ and C-x - \
                     size it, C-x { and C-x } size the side column, and C-x + puts it all back.";

/// The plan of the walk: one part per piece, headed by the part, with the current one pending.
fn plan(current: usize) -> Vec<Item> {
    let mut items = vec![Item {
        id: "part".to_string(),
        label: "1. input handling".to_string(),
        detail: vec![
            "How a key becomes an intent for the caller.".to_string(),
            format!("{current} of {} pieces done", PIECES.len()),
        ],
        tone: Tone::Plain,
        depth: 0,
        enter: Enter::Choose,
        score: None,
        verbs: Vec::new(),
    }];
    for (n, (name, _)) in PIECES.iter().enumerate() {
        let tone = match n.cmp(&current) {
            std::cmp::Ordering::Less => Tone::Settled,
            std::cmp::Ordering::Equal => Tone::Pending,
            std::cmp::Ordering::Greater => Tone::Plain,
        };
        items.push(Item {
            id: n.to_string(),
            label: name.trim_start_matches("pub ").to_string(),
            detail: Vec::new(),
            tone,
            depth: 1,
            enter: Enter::Choose,
            score: None,
            verbs: Vec::new(),
        });
    }
    items
}

/// A finding that joins the batch as the walk goes on to its next piece.
fn found(piece: usize) -> Item {
    let id = format!("N{piece}");
    Item {
        label: format!("{id} a finding of piece {piece}"),
        detail: vec!["It landed as the walk went on.".to_string()],
        id,
        tone: Tone::Settled,
        depth: 0,
        enter: Enter::Choose,
        score: None,
        verbs: vec!["adopt".to_string(), "reject".to_string()],
    }
}

fn findings() -> Vec<Item> {
    let item = |id: &str, label: &str, tone: Tone, detail: &[&str]| Item {
        id: id.to_string(),
        label: label.to_string(),
        detail: detail.iter().map(|d| d.to_string()).collect(),
        tone,
        depth: 0,
        enter: Enter::Choose,
        score: None,
        verbs: vec!["adopt".to_string(), "reject".to_string()],
    };
    let scored = |score, item: Item| Item {
        score: Some(score),
        ..item
    };
    let question = |id: &str, label: &str| Item {
        depth: 1,
        verbs: vec!["answer".to_string()],
        ..item(id, label, Tone::Pending, &[])
    };
    vec![
        scored(
            Score::MustFix,
            item(
                "F1",
                "F1 press drops C-x · 2 questions",
                Tone::Pending,
                &[
                    "A mistyped second key after C-x is swallowed silently; a notice would say so.",
                    "Where: crates/tui/src/input.rs, in press.",
                    "Rule: what the owner typed is never lost without a sign.",
                ],
            ),
        ),
        question("F1.1", "should the notice name the key?"),
        question("F1.2", "is Esc after C-x a mistake?"),
        scored(
            Score::Important,
            item(
                "F2",
                "F2 unknown command keeps the line",
                Tone::Settled,
                &["Adopted: the owner fixes the name instead of retyping it."],
            ),
        ),
        scored(
            Score::Minor,
            item(
                "F3",
                "F3 name the page size",
                Tone::Plain,
                &["height - 2 appears twice."],
            ),
        ),
        scored(
            Score::Optional,
            item(
                "F4",
                "F4 split apply into two",
                Tone::Muted,
                &["Rejected: one match reads as the keymap's table of ops."],
            ),
        ),
    ]
}

fn manifest() -> Manifest {
    let command = |name: &str, description: &str| Command {
        name: name.to_string(),
        description: description.to_string(),
    };
    Manifest {
        name: "review".to_string(),
        prompt: String::new(),
        tools: Vec::new(),
        commands: vec![
            command("next", "move to the next piece"),
            command("plan", "show the plan"),
            command(
                "crash",
                "panic on purpose, to check the terminal comes back",
            ),
        ],
        builtins: Vec::new(),
        aide: None,
    }
}

fn run(terminal: &mut DefaultTerminal) -> io::Result<()> {
    let size = terminal.size()?;
    let mut screen = Screen::new(&manifest(), size.width, size.height);
    screen.look(look());
    screen.model("demo-model");
    let mut script = Script::new();
    screen.load(PATH, &script.lines);
    screen.show(View {
        status: "demo · nothing shown yet".to_string(),
        gauges: Vec::new(),
        panes: Vec::new(),
    });
    screen.notice("This is the demo. Type a remark and press RET to start the scripted walk.");
    let mut next = Instant::now();
    let mut beat = Instant::now() + SPIN;
    loop {
        terminal.draw(|frame| draw(frame, &screen))?;
        // With nothing scripted and nothing moving, the demo waits for a key and draws nothing.
        let wake = match (script.queue.is_empty(), screen.ticking()) {
            (true, false) => None,
            (true, true) => Some(beat),
            (false, false) => Some(next),
            (false, true) => Some(next.min(beat)),
        };
        let wait = wake.map_or(Duration::from_secs(3600), |at| {
            at.saturating_duration_since(Instant::now())
        });
        if event::poll(wait)? {
            match event::read()? {
                Event::Key(key) => {
                    if let Some(intent) = screen.press(key)
                        && !script.handle(intent, &mut screen)
                    {
                        return Ok(());
                    }
                }
                Event::Mouse(mouse) => {
                    if let Some(intent) = screen.mouse(mouse)
                        && !script.handle(intent, &mut screen)
                    {
                        return Ok(());
                    }
                }
                Event::Resize(width, height) => screen.resize(width, height),
                _ => {}
            }
        } else {
            let now = Instant::now();
            if now >= next {
                script.tick(&mut screen);
                next = now + TICK;
            }
            if now >= beat {
                screen.tick();
                beat = now + SPIN;
            }
        }
    }
}

fn main() -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    execute!(io::stdout(), EnableMouseCapture)?;
    let result = run(&mut terminal);
    // A terminal that is gone cannot be given its modes back.
    let _gone = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

/// The look a session would have without a config file: `QUACK_THEME`, else the terminal's guess.
fn look() -> Look {
    let theme = std::env::var("QUACK_THEME").ok();
    Look {
        theme: theme
            .as_deref()
            .and_then(Theme::parse)
            .unwrap_or_else(Theme::guess),
        colour: Colour::detect(),
        duck: tui::Duck::detect(),
        motion: tui::Motion::On,
        ..Look::default()
    }
}

fn narrow(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
