//! Prints the key screens as still frames, in real colour, straight to the terminal: the opening,
//! a walk with its code pane, a walk while the editor follows, the batch with its verbs open, a
//! busy turn, three turns with the last reply under its pinned remark, a finding with its
//! questions, and the screen arranged: a pane hidden, a pane zoomed, the pane list, and a pane
//! moved with the side column widened, and a walk-through in marked lines over the feedback. `cargo run -p tui --example gallery [width] [height]`; the
//! size defaults to the terminal's. `QUACK_THEME` and `NO_COLOR` apply as they do in a session.

use std::io::{self, Write};

use host::{
    Body, Census, Command, Count, Delta, Enter, Excerpt, Gauge, Hunk, Item, Manifest, Outline,
    Pane, Remark, Share, Span, Tone, View,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::crossterm::terminal;
use ratatui::style::{Color, Modifier};
use tui::{Colour, Look, Reading, Screen, Theme, draw};

const PATH: &str = "crates/tui/src/board.rs";
const SOURCE: &str = include_str!("../src/board.rs");

fn main() -> io::Result<()> {
    let (width, height) = size();
    let mut out = io::stdout().lock();
    for (caption, screen) in scenes(width, height) {
        writeln!(out, "\x1b[0m\n{caption}\n")?;
        out.write_all(ansi(&drawn(&screen, (width, height))).as_bytes())?;
    }
    writeln!(out, "\x1b[0m")?;
    out.flush()
}

/// The width and height the arguments give, else the terminal's, less the rows of a caption.
fn size() -> (u16, u16) {
    let (columns, rows) = terminal::size().unwrap_or((80, 24));
    let mut args = std::env::args().skip(1).map(|a| a.parse::<u16>().ok());
    let width = args.next().flatten().unwrap_or(columns);
    let height = args.next().flatten().unwrap_or(rows.saturating_sub(3));
    (width.max(60), height.max(16))
}

fn scenes(width: u16, height: u16) -> Vec<(&'static str, Screen)> {
    vec![
        (
            "1. The opening, before the agent has proposed anything.",
            opening(width, height),
        ),
        (
            "2. A walk with the code pane, the reply still streaming.",
            walk(width, height),
        ),
        (
            "3. The same walk while the editor follows the code.",
            following(width, height),
        ),
        (
            "4. The batch focused with its verbs open.",
            choosing(width, height),
        ),
        (
            "5. A busy turn: a burst of tool lines, an error and a remark waiting.",
            busy(width, height),
        ),
        (
            "6. Three turns, the last reply following under its pinned remark.",
            turns(width, height),
        ),
        (
            "7. A finding with a long detail, capped so that its questions stay in view.",
            questioned(width, height),
        ),
        (
            "8. The batch hidden with C-x 0, named in the strip with what changed since.",
            hidden(width, height),
        ),
        ("9. The plan zoomed with C-x 1.", zoomed(width, height)),
        (
            "10. The pane list, opened with C-x C-b.",
            listed(width, height),
        ),
        (
            "11. The plan moved to the main column with C-x ←, the side column widened with C-x }.",
            rearranged(width, height),
        ),
        (
            "12. A walk-through in marked lines, its first fold opened with C-o, over the feedback.",
            marked(width, height),
        ),
        (
            "13. A changed file: what is new, what was modified, and the lines that are gone.",
            changed(width, height),
        ),
    ]
}

/// The walk over a file that a change edited: in the piece, above it and below it.
fn changed(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    let span = span("fn window");
    let hunk = |first, added, removed: &[&str]| Hunk {
        first,
        added,
        removed: removed.iter().map(|line| line.to_string()).collect(),
    };
    let delta = Delta::Edited(vec![
        hunk(span.first.saturating_sub(6), 2, &[]),
        hunk(span.first + 1, 2, &["        let top = self.top;"]),
        hunk(
            span.last,
            0,
            &["            // Clamped below.", "            .max(0)"],
        ),
        hunk(span.last + 3, 0, &["    /// Moves the cursor."]),
    ]);
    let mut view = view();
    view.panes[0].body = Body::Code(Excerpt {
        span,
        delta,
        places: Vec::new(),
        trail: Vec::new(),
        bookmarks: Vec::new(),
    });
    screen.show(view);
    screen
}

fn opening(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(View {
        status: "planning · nothing proposed yet".to_string(),
        gauges: Vec::new(),
        panes: vec![pane("plan", Body::Prose("Nothing is proposed yet.".into()))],
    });
    screen.notice("Session 5534565d has started. Tell the agent below what to look at.");
    screen
}

fn walk(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(view());
    screen.said(Remark {
        text: "why does the window keep the span a third of the way down?".to_string(),
        about: Some(span("fn window")),
    });
    screen.busy();
    screen.tool(&format!("Read {PATH}"));
    screen.stream("So the lines **before** the span stay in sight: the reader sees what leads ");
    screen.stream("into it. A span taller than the pane starts at the top instead");
    screen.tick();
    screen
}

fn following(width: u16, height: u16) -> Screen {
    let mut screen = walk(width, height);
    screen.read(Reading::Editor);
    screen
}

fn choosing(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(view());
    let press = |screen: &mut Screen, code, modifiers| {
        screen.press(KeyEvent::new(code, modifiers));
    };
    press(&mut screen, KeyCode::Char('x'), KeyModifiers::CONTROL);
    press(&mut screen, KeyCode::Char('b'), KeyModifiers::NONE);
    press(&mut screen, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut screen, KeyCode::Char('f'), KeyModifiers::CONTROL);
    screen
}

fn busy(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(view());
    screen.said(Remark {
        text: "what happens to the selection when the items change?".to_string(),
        about: None,
    });
    screen.busy();
    for name in [
        "fn carry",
        "fn pending",
        "fn current",
        "fn step",
        "fn page",
        "fn block",
        "fn headed",
    ] {
        let at = span(name);
        screen.tool(&format!("Read {PATH}:{}-{}", at.first, at.last));
    }
    screen.stream("It follows the first pending item until you move it; then it stays on ");
    screen.stream("the item you chose, found again by its id. ");
    screen.error("The skill refused the call: there is no finding F9.");
    screen.stream("Paging is kept only while the same item stays selected");
    screen.wait(Remark {
        text: "and if the chosen item is gone?".to_string(),
        about: None,
    });
    screen.tick();
    screen.tick();
    screen.read(Reading::Editor);
    screen
}

fn turns(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(view());
    screen.notice("Session 5534565d has started. Tell the agent below what to look at.");
    screen.said(Remark {
        text: "what does the window keep in view?".to_string(),
        about: Some(span("fn window")),
    });
    screen.busy();
    screen.stream("The span, a third of the way down, with what leads into it above.");
    screen.idle();
    for c in "/next".chars() {
        screen.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    screen.press(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    screen.busy();
    for name in ["fn carry", "fn pending", "fn current", "fn step", "fn page"] {
        let at = span(name);
        screen.tool(&format!("Read {PATH}:{}-{}", at.first, at.last));
    }
    screen.stream("This piece is how the selection is carried from one view to the next.");
    screen.idle();
    screen.said(Remark {
        text: "and when the chosen item is gone from the new view?".to_string(),
        about: None,
    });
    screen.busy();
    let reply = [
        "Then the selection falls back to the first pending item, as it does at the start.",
        "The id is looked up in the new items; a miss is not an error, because the skill may \
         drop or merge items between views.",
        "Paging is reset with it, since the detail it paged belongs to the item that is gone.",
        "A test of the fall-back would pin this down; the tests now cover only an item that \
         stays. ",
    ];
    for (n, paragraph) in reply.iter().enumerate() {
        if n > 0 {
            screen.streamed();
        }
        screen.stream(paragraph);
    }
    screen.tick();
    screen
}

fn questioned(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    let mut view = view();
    view.panes[2] = pane("batch", counted(questions()));
    screen.show(view);
    screen
}

/// The walk with a note beside it, four panes in all.
fn four() -> View {
    let mut view = view();
    view.panes.push(pane(
        "notes",
        Body::Prose("The board keeps what the owner did in each pane across views.".into()),
    ));
    view
}

fn hidden(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(four());
    keys(&mut screen, &[ctrl('x'), plain('b'), ctrl('x'), plain('0')]);
    let mut changed = four();
    let mut findings = batch();
    findings[2].tone = Tone::Settled;
    changed.panes[2] = pane("batch", counted(findings));
    screen.show(changed);
    screen
}

fn zoomed(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(four());
    keys(&mut screen, &[ctrl('x'), plain('l'), ctrl('x'), plain('1')]);
    screen
}

fn listed(width: u16, height: u16) -> Screen {
    let mut screen = hidden(width, height);
    keys(&mut screen, &[ctrl('x'), ctrl('b'), ctrl('n'), ctrl('n')]);
    screen
}

fn rearranged(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    screen.show(four());
    let left = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
    keys(
        &mut screen,
        &[
            ctrl('x'),
            plain('l'),
            ctrl('x'),
            left,
            ctrl('x'),
            plain('}'),
            ctrl('x'),
            plain('}'),
            ctrl('g'),
        ],
    );
    screen
}

/// A walk-through as the agent writes it, and the feedback's headlines with one selected.
fn marked(width: u16, height: u16) -> Screen {
    let mut screen = blank(width, height);
    let mut view = view();
    let feedback = vec![
        item(
            "read",
            "◆ Sound, with one doubt about tall spans.",
            Tone::Plain,
            0,
            &["keeping the span in sight, crates/tui/src/board.rs:40-52"],
            &[],
        ),
        item(
            "1",
            "1 ▲ A span taller than the pane hides its end",
            Tone::Plain,
            1,
            &[
                "With 10 rows and a span of 14 the last 4 rows are never drawn.",
                "crates/tui/src/board.rs:44",
            ],
            &["dismiss", "open"],
        ),
        item(
            "2",
            "2 → Say so in the title bar",
            Tone::Pending,
            1,
            &["crates/tui/src/board.rs:40"],
            &["batch", "dismiss", "open"],
        ),
        item(
            "3",
            "3 + The thirds rule is in one place",
            Tone::Plain,
            1,
            &["crates/tui/src/board.rs:41"],
            &["dismiss", "open"],
        ),
    ];
    view.panes.insert(2, pane("feedback", counted(feedback)));
    screen.show(view);
    screen.said(Remark {
        text: "next".to_string(),
        about: None,
    });
    screen.stream(
        "◆ `window` picks the **first row** the code pane draws.\n\
         ∵ the lines above a span say how the code got there\n\
         1. puts the span a third of the way down\n\
         2. too near the top → starts at line 1\n\
         3. taller than the pane → starts at the span\n\
         ▲ the span's ==last rows can be out of sight==\n\
         ▸ Why a third\n\
         Half would waste rows on what came before, and the top would hide the signature the span \
         sits in. A third keeps about five lines of context in a pane of sixteen.\n\
         ▸ Who calls it\n\
         Only `draw`, on every frame, so a resize needs no state of its own.\n\
         ```mermaid\n\
         graph LR\n\
           draw -->|height| window\n\
           window --> Span\n\
           window --> Row\n\
         ```",
    );
    screen.idle();
    keys(&mut screen, &[ctrl('o'), ctrl('o'), ctrl('x'), plain('f')]);
    screen
}

fn keys(screen: &mut Screen, keys: &[KeyEvent]) {
    for key in keys {
        screen.press(*key);
    }
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn plain(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn blank(width: u16, height: u16) -> Screen {
    let mut screen = Screen::new(&manifest(), width, height);
    screen.look(look());
    screen.model("claude-haiku-5-5");
    let lines: Vec<String> = SOURCE.lines().map(str::to_string).collect();
    screen.load(PATH, &lines);
    screen
}

fn view() -> View {
    View {
        status: "part 1/2 · file 2/5 · piece 3 · batch: 1 adopted, 1 open · the board · board.rs"
            .to_string(),
        gauges: vec![
            Gauge::Bar(Share {
                label: "files".into(),
                done: 1,
                all: 5,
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
                        count: 1,
                    },
                    Count {
                        tone: Tone::Pending,
                        count: 1,
                    },
                ],
            }),
        ],
        panes: vec![
            Pane {
                id: "code".to_string(),
                title: "the window".to_string(),
                body: Body::Code(Excerpt {
                    span: span("fn window"),
                    delta: Delta::Unchanged,
                    places: Vec::new(),
                    trail: Vec::new(),
                    bookmarks: Vec::new(),
                }),
            },
            pane("plan", counted(plan())),
            pane("batch", counted(batch())),
        ],
    }
}

/// The items under a count of the ones that head others or stand alone.
fn counted(items: Vec<Item>) -> Body {
    let top = items.iter().filter(|item| item.depth == 0).count();
    Body::Items(Outline {
        tally: top.to_string(),
        items,
    })
}

fn pane(id: &str, body: Body) -> Pane {
    Pane {
        id: id.to_string(),
        title: id.to_string(),
        body,
    }
}

fn item(id: &str, label: &str, tone: Tone, depth: u8, detail: &[&str], verbs: &[&str]) -> Item {
    Item {
        id: id.to_string(),
        label: label.to_string(),
        detail: detail.iter().map(|d| d.to_string()).collect(),
        tone,
        depth,
        enter: Enter::Choose,
        score: None,
        verbs: verbs.iter().map(|v| v.to_string()).collect(),
    }
}

fn plan() -> Vec<Item> {
    vec![
        item(
            "1",
            "1. the screen model",
            Tone::Plain,
            0,
            &["What the screen keeps.", "Files: 2 of 5 done"],
            &["delegate"],
        ),
        item("2", "screen.rs", Tone::Settled, 1, &[], &[]),
        item(
            "3",
            "board.rs",
            Tone::Pending,
            1,
            &["120 lines, 3 places planned"],
            &["delegate"],
        ),
        item("4", "focus.rs", Tone::Plain, 1, &[], &["delegate"]),
        item("5", "draft.rs", Tone::Plain, 1, &[], &["delegate"]),
        item("6", "2. drawing", Tone::Settled, 0, &[], &[]),
        item("7", "draw.rs", Tone::Settled, 1, &[], &[]),
        item(
            "8",
            "Left out",
            Tone::Muted,
            0,
            &["Generated: the snapshots"],
            &[],
        ),
    ]
}

fn batch() -> Vec<Item> {
    let verbs = ["adopt", "reject", "open"];
    vec![
        item(
            "F1",
            "F1 the window ignores a span below the file's end",
            Tone::Pending,
            0,
            &[
                "Where: board.rs:42",
                "A span past the last line puts the window past it as well, and the pane shows nothing.",
            ],
            &verbs,
        ),
        item(
            "F2",
            "F2 name the third",
            Tone::Settled,
            0,
            &["Status: adopted"],
            &verbs,
        ),
        item(
            "F3",
            "F3 step and page share a clamp",
            Tone::Plain,
            0,
            &[],
            &verbs,
        ),
        item(
            "F4",
            "F4 rename Top to Scroll",
            Tone::Muted,
            0,
            &["Rejected: Top reads fine."],
            &verbs,
        ),
    ]
}

/// A finding with a long detail and two questions under it, and one more finding.
fn questions() -> Vec<Item> {
    let verbs = ["adopt", "reject", "open"];
    vec![
        item(
            "F1",
            "F1 the window · 2 questions",
            Tone::Pending,
            0,
            &[
                "Where: board.rs:42",
                "A span past the last line puts the window past it as well, and the pane shows \
                 nothing at all.",
                "Rule: a window never starts past the last row it can show.",
            ],
            &verbs,
        ),
        item(
            "F1.1",
            "should the window clamp or refuse?",
            Tone::Pending,
            1,
            &["Asked while the finding was recorded."],
            &["answer"],
        ),
        item(
            "F1.2",
            "can a span be past the end at all?",
            Tone::Plain,
            1,
            &[],
            &["answer"],
        ),
        item("F2", "F2 name the third", Tone::Settled, 0, &[], &verbs),
    ]
}

/// The lines of the function whose signature contains `needle`, up to its closing brace.
fn span(needle: &str) -> Span {
    let lines: Vec<&str> = SOURCE.lines().collect();
    let first = lines.iter().position(|l| l.contains(needle)).unwrap_or(0);
    let indent = lines[first].len() - lines[first].trim_start().len();
    let close = format!("{}}}", " ".repeat(indent));
    let last = lines[first..]
        .iter()
        .position(|l| *l == close)
        .map_or(first, |n| first + n);
    Span {
        path: PATH.to_string(),
        first: u32::try_from(first + 1).unwrap_or(1),
        last: u32::try_from(last + 1).unwrap_or(1),
    }
}

fn manifest() -> Manifest {
    let command = |name: &str| Command {
        name: name.to_string(),
        description: String::new(),
    };
    Manifest {
        name: "gallery".to_string(),
        prompt: String::new(),
        tools: Vec::new(),
        commands: vec![command("next"), command("plan")],
        builtins: Vec::new(),
        aide: None,
    }
}

fn drawn(screen: &Screen, (width, height): (u16, u16)) -> Buffer {
    let Ok(mut terminal) = Terminal::new(TestBackend::new(width, height));
    let Ok(_) = terminal.draw(|frame| draw(frame, screen));
    terminal.backend().buffer().clone()
}

/// The buffer as text with ANSI escapes, a row per line.
fn ansi(buffer: &Buffer) -> String {
    let area = buffer.area;
    let mut out = String::new();
    for y in 0..area.height {
        let mut last = None;
        let mut skip = 0;
        for x in 0..area.width {
            let cell = &buffer[(x, y)];
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let look = (cell.fg, cell.bg, cell.modifier);
            if last != Some(look) {
                out.push_str(&sgr(look));
                last = Some(look);
            }
            out.push_str(cell.symbol());
            skip = unicode_width::UnicodeWidthStr::width(cell.symbol()).saturating_sub(1);
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

fn sgr((fg, bg, modifier): (Color, Color, Modifier)) -> String {
    let mut codes = vec!["0".to_string()];
    for (flag, code) in [
        (Modifier::BOLD, "1"),
        (Modifier::DIM, "2"),
        (Modifier::ITALIC, "3"),
        (Modifier::UNDERLINED, "4"),
        (Modifier::REVERSED, "7"),
        (Modifier::CROSSED_OUT, "9"),
    ] {
        if modifier.contains(flag) {
            codes.push(code.to_string());
        }
    }
    codes.extend(colour(fg, 30));
    codes.extend(colour(bg, 40));
    format!("\x1b[{}m", codes.join(";"))
}

/// The SGR code of a colour, counted from `base` (30 for the foreground, 40 for the background).
fn colour(c: Color, base: u16) -> Option<String> {
    let ansi = |n: u16| Some((base + n).to_string());
    let bright = |n: u16| Some((base + 60 + n).to_string());
    match c {
        Color::Reset => None,
        Color::Black => ansi(0),
        Color::Red => ansi(1),
        Color::Green => ansi(2),
        Color::Yellow => ansi(3),
        Color::Blue => ansi(4),
        Color::Magenta => ansi(5),
        Color::Cyan => ansi(6),
        Color::Gray => ansi(7),
        Color::DarkGray => bright(0),
        Color::LightRed => bright(1),
        Color::LightGreen => bright(2),
        Color::LightYellow => bright(3),
        Color::LightBlue => bright(4),
        Color::LightMagenta => bright(5),
        Color::LightCyan => bright(6),
        Color::White => bright(7),
        Color::Indexed(n) => Some(format!("{};5;{n}", base + 8)),
        Color::Rgb(r, g, b) => Some(format!("{};2;{r};{g};{b}", base + 8)),
    }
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
        ..Look::default()
    }
}
