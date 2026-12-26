use host::{
    Body, Census, Command, Count, Delta, Enter, Excerpt, Gauge, Item, Manifest, Outline, Pane,
    Place, Share, Span, Tone, View,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::board::Board;
use crate::{Intent, Screen, draw};

pub(crate) const PATH: &str = "src/walk.rs";
const SAMPLE: &str = include_str!("sample.txt");

/// A view under construction.
pub(crate) struct Views {
    view: View,
}

pub(crate) fn view(status: &str) -> Views {
    Views {
        view: View {
            status: status.to_string(),
            gauges: Vec::new(),
            panes: Vec::new(),
        },
    }
}

impl Views {
    pub(crate) fn code(self, first: u32, last: u32) -> Self {
        let span = Span {
            path: PATH.to_string(),
            first,
            last,
        };
        self.excerpt(span, Delta::Unchanged)
    }

    /// Lines of a file that the change did this to.
    pub(crate) fn changed(self, first: u32, last: u32, delta: Delta) -> Self {
        let span = Span {
            path: PATH.to_string(),
            first,
            last,
        };
        self.excerpt(span, delta)
    }

    fn excerpt(self, span: Span, delta: Delta) -> Self {
        self.pane(
            "piece",
            "piece",
            Body::Code(Excerpt {
                span,
                delta,
                places: Vec::new(),
                trail: Vec::new(),
                bookmarks: Vec::new(),
            }),
        )
    }

    /// The walk in gauges, and the places the review stops at in the code shown.
    pub(crate) fn measured(mut self) -> Self {
        self.view.gauges = vec![
            Gauge::Bar(Share {
                label: "files".into(),
                done: 6,
                all: 12,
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
                        count: 2,
                    },
                    Count {
                        tone: Tone::Pending,
                        count: 1,
                    },
                ],
            }),
        ];
        let place = |first, last, tone| Place { first, last, tone };
        for pane in &mut self.view.panes {
            if let Body::Code(excerpt) = &mut pane.body {
                excerpt.places = vec![
                    place(12, 20, Tone::Settled),
                    place(43, 58, Tone::Pending),
                    place(80, 84, Tone::Plain),
                ];
            }
        }
        self
    }

    /// The code shown was dug into through these titles, the last its own.
    pub(crate) fn dug(mut self, trail: &[&str]) -> Self {
        for pane in &mut self.view.panes {
            if let Body::Code(excerpt) = &mut pane.body {
                excerpt.trail = trail.iter().map(|title| title.to_string()).collect();
            }
        }
        self
    }

    /// The owner bookmarked these lines of the code shown.
    pub(crate) fn bookmarked(mut self, lines: &[u32]) -> Self {
        for pane in &mut self.view.panes {
            if let Body::Code(excerpt) = &mut pane.body {
                excerpt.bookmarks = lines.to_vec();
            }
        }
        self
    }

    pub(crate) fn items(self, id: &str, items: Vec<Item>) -> Self {
        self.pane(id, id, Body::Items(counted(items)))
    }

    pub(crate) fn prose(self, id: &str, text: &str) -> Self {
        self.pane(id, id, Body::Prose(text.to_string()))
    }

    pub(crate) fn build(self) -> View {
        self.view
    }

    fn pane(mut self, id: &str, title: &str, body: Body) -> Self {
        self.view.panes.push(Pane {
            id: id.to_string(),
            title: title.to_string(),
            body,
        });
        self
    }
}

/// The items under a count of them.
pub(crate) fn counted(items: Vec<Item>) -> Outline {
    Outline {
        tally: items.len().to_string(),
        items,
    }
}

pub(crate) fn finding(id: &str, label: &str, tone: Tone, detail: &[&str]) -> Item {
    Item {
        id: id.to_string(),
        label: label.to_string(),
        detail: detail.iter().map(|d| d.to_string()).collect(),
        tone,
        depth: 0,
        enter: Enter::Choose,
        score: None,
        verbs: vec!["adopt".to_string(), "reject".to_string()],
    }
}

/// The batch of four findings, one of each tone.
pub(crate) fn batch() -> Vec<Item> {
    vec![
        finding(
            "F1",
            "F1 advance skips empty sections",
            Tone::Pending,
            &["advance moves to the next section even when it has no pieces."],
        ),
        finding(
            "F2",
            "F2 Coverage::record overflows",
            Tone::Settled,
            &["last - first + 1 on u32."],
        ),
        finding("F3", "F3 name the cast in fraction", Tone::Plain, &[]),
        finding(
            "F4",
            "F4 rename Kind to Weight",
            Tone::Muted,
            &["rejected: Kind reads fine."],
        ),
    ]
}

/// A batch whose first finding heads two questions and has a long detail; its label ends in a
/// short tail that says how many questions it has, beside its meter.
pub(crate) fn questioned() -> Vec<Item> {
    let question = |id: &str, label: &str, tone: Tone| Item {
        depth: 1,
        verbs: vec!["answer".to_string()],
        ..finding(id, label, tone, &["Asked while the finding was recorded."])
    };
    vec![
        finding(
            "F1",
            "F1 skips · 2 questions",
            Tone::Pending,
            &[
                "advance moves to the next section even when that section has no pieces, so the \
                 walk ends early.",
                "Where: walk.rs:43, in the loop over sections.",
                "The fix looks past empty sections until one has a piece or none are left.",
            ],
        ),
        question("F1.1", "should advance skip them?", Tone::Pending),
        question("F1.2", "is an empty last section an error?", Tone::Plain),
        finding(
            "F2",
            "F2 Coverage::record overflows on the last line · 1 question",
            Tone::Plain,
            &["last - first + 1 on u32."],
        ),
        question("F2.1", "can last be below first?", Tone::Settled),
    ]
}

/// A plan of three parts and twelve files, walking the seventh, the `current` one counted from
/// 1, with two things left out: part headers, files under them, the left-out group.
pub(crate) fn plan(current: usize) -> Vec<Item> {
    const PARTS: [(&str, &str, &[&str]); 3] = [
        (
            "the contract",
            "What the walker and the view promise.",
            &["walker.wit", "skill.wit", "part.rs", "proposal.rs"],
        ),
        (
            "the review skill",
            "How tools, commands and verbs reach the walker.",
            &["view.rs", "pick.rs", "tools.rs", "review.rs", "command.rs"],
        ),
        (
            "the interface",
            "How the terminal draws the outline.",
            &["board.rs", "draw.rs", "layout.rs"],
        ),
    ];
    let row = |id: String, label: &str, tone: Tone, depth: u8, detail: Vec<String>| Item {
        id,
        label: label.to_string(),
        detail,
        tone,
        depth,
        enter: Enter::Choose,
        score: None,
        verbs: match tone {
            Tone::Plain | Tone::Pending => vec!["delegate".to_string()],
            Tone::Settled | Tone::Muted => Vec::new(),
        },
    };
    let mut items = Vec::new();
    let mut number = 0;
    for (part, (title, about, files)) in PARTS.iter().enumerate() {
        let first = number + 1;
        let done = (first..first + files.len())
            .filter(|n| *n < current)
            .count();
        let tone = if done == files.len() {
            Tone::Settled
        } else {
            Tone::Plain
        };
        let detail = vec![
            about.to_string(),
            format!("{done} of {} files done", files.len()),
        ];
        let label = format!("{}. {title}", part + 1);
        items.push(row(format!("part {}", part + 1), &label, tone, 0, detail));
        for file in *files {
            number += 1;
            let tone = match number.cmp(&current) {
                std::cmp::Ordering::Less => Tone::Settled,
                std::cmp::Ordering::Equal => Tone::Pending,
                std::cmp::Ordering::Greater => Tone::Plain,
            };
            let detail = vec![
                "120 lines, 3 places planned".to_string(),
                "40 lines shown, 12 skipped".to_string(),
            ];
            items.push(row(number.to_string(), file, tone, 1, detail));
        }
    }
    let left = vec!["2 things in scope that the walk will not visit.".to_string()];
    items.push(row("left out".into(), "Left out", Tone::Muted, 0, left));
    for (n, (what, why)) in [
        ("Cargo.lock and the bindings", "generated"),
        ("the snapshot files", "they follow from the interface"),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("left out {}", n + 1);
        items.push(row(id, what, Tone::Muted, 1, vec![why.to_string()]));
    }
    items
}

/// The walk inside the long plan, at the `current` file counted from 1, with the batch beside.
pub(crate) fn planned(current: usize) -> View {
    view("part 2/3 · file 7/12 · piece 2 · batch: 2 adopted, 1 open, 1 aside · the review skill · tools.rs")
        .code(43, 58)
        .items("plan", plan(current))
        .items("batch", batch())
        .measured()
        .build()
}

/// The usual view: the `advance` function, the batch, and a note.
pub(crate) fn walk() -> Views {
    view("walk · piece 3 of 9 · Plan::advance")
        .code(43, 58)
        .items("batch", batch())
}

pub(crate) fn manifest() -> Manifest {
    let command = |name: &str| Command {
        name: name.to_string(),
        description: String::new(),
    };
    Manifest {
        name: "review".to_string(),
        prompt: String::new(),
        tools: Vec::new(),
        commands: vec![command("next"), command("plan"), command("place")],
        builtins: Vec::new(),
        aide: None,
    }
}

/// A screen of the given size with the sample file loaded and `view` shown.
pub(crate) fn screen(width: u16, height: u16, view: View) -> Screen {
    let mut screen = Screen::new(&manifest(), width, height);
    let lines: Vec<String> = SAMPLE.lines().map(str::to_string).collect();
    screen.load(PATH, &lines);
    screen.show(view);
    screen
}

pub(crate) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub(crate) fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

pub(crate) fn meta(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
}

pub(crate) fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

/// Presses each key in turn and returns the intents they produced.
pub(crate) fn press(screen: &mut Screen, keys: &[KeyEvent]) -> Vec<Intent> {
    keys.iter().filter_map(|k| screen.press(*k)).collect()
}

/// Types the text into the input line.
pub(crate) fn typed(screen: &mut Screen, text: &str) {
    for c in text.chars() {
        screen.press(key(KeyCode::Char(c)));
    }
}

/// The first file row the first code pane shows.
pub(crate) fn top(screen: &Screen) -> usize {
    let n = 0;
    let height = usize::from(screen.body(crate::layout::Stop::Pane(n)).height);
    match &screen.panes[n].board {
        Board::Code(code) => code.window(&code.sheet(screen.old, screen.lines(PATH, 0)), height),
        Board::Items(_) | Board::Prose(_) => panic!("pane {n} is not code"),
    }
}

/// The screen drawn at its own size, one string per row with trailing spaces trimmed.
pub(crate) fn render(screen: &Screen) -> String {
    let (width, height) = (screen.area.width, screen.area.height);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| draw(frame, screen)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compares `actual` with the stored snapshot; `UPDATE_SNAPSHOTS=1` rewrites it.
pub(crate) fn snapshot(name: &str, actual: &str) {
    let path = format!(
        "{}/src/tests/snapshots/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, format!("{actual}\n")).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("no snapshot at {path}; run with UPDATE_SNAPSHOTS=1"));
    assert_eq!(
        actual,
        expected.trim_end_matches('\n'),
        "snapshot {name} differs"
    );
}
