//! The look of the key screens: snapshots of each cell's style as well as its character, and the
//! legibility rules of `style.rs` checked cell by cell.

use host::Remark;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::{Buffer, Cell};
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use super::arranging::{hidden, listed, rearranged, zoomed};
use super::capping::capped;
use super::drawing::{followed, talked, turns};
use super::fixture::{ctrl, key, press, render, screen, snapshot, view, walk};
use crate::board::Board;
use crate::layout::{self, Chrome, Placement, Stop};
use crate::style::{Colour, Look, Role};
use crate::{Screen, draw};

/// The screen before the agent has proposed anything: a prose pane and the greeting.
fn opening(width: u16, height: u16) -> Screen {
    let view = view("planning · nothing proposed yet")
        .prose("plan", "Nothing is proposed yet.")
        .build();
    let mut screen = screen(width, height, view);
    screen.model("claude-haiku-5-5");
    screen.notice("Session 5534565d has started. Tell the agent below what to look at.");
    screen
}

/// The batch focused with its first item's verbs open and the second verb chosen.
fn choosing(width: u16, height: u16) -> Screen {
    let mut screen = screen(width, height, walk().prose("plan", "One part.").build());
    screen.model("claude-haiku-5-5");
    press(
        &mut screen,
        &[
            ctrl('x'),
            key(KeyCode::Char('b')),
            key(KeyCode::Enter),
            ctrl('f'),
        ],
    );
    screen
}

/// A turn under way while the editor follows: a burst of tool lines, a reply being streamed, an
/// error, and a remark that waits for the turn to end.
fn busy(width: u16, height: u16) -> Screen {
    let mut screen = screen(width, height, walk().prose("plan", "One part.").build());
    screen.model("claude-haiku-5-5");
    screen.said(Remark {
        text: "what does advance do at the end?".to_string(),
        about: None,
    });
    screen.busy();
    for n in 0..7 {
        screen.tool(&format!("Read src/walk.rs:{}-{}", 10 * n + 1, 10 * n + 9));
    }
    screen.stream("It returns `None` once the **last** section has no next piece. ");
    screen.error("The skill refused the call: there is no finding F9.");
    screen.stream("The caller ends the walk ");
    screen.wait(Remark {
        text: "and if a section is empty?".to_string(),
        about: None,
    });
    screen.tick();
    screen.tick();
    screen.read(crate::Reading::Editor);
    screen
}

/// A reply in cues with its first fold open, under a synopsis in cues.
fn marked(width: u16, height: u16) -> Screen {
    let view = walk()
        .prose(
            "synopsis",
            "◆ An **embedding** wraps a member and answers its links.\n\
             1. the member calls `open`\n\
             2. the embedding opens the link below",
        )
        .build();
    let mut screen = screen(width, height, view);
    screen.said(Remark {
        text: "next".into(),
        about: None,
    });
    screen.stream(
        "◆ `open` builds one machine per link, so two links never share state.\n\
         ∵ one table for all links needed a lock\n\
         ▲ `drive` owns the link from here: ==an early return drops it==\n\
         ▸ Why a machine per link\n\
         The old table was read on every frame.\n\
         ▸ How `drive` ends\n\
         It stops once both ends are closed.",
    );
    screen.idle();
    press(&mut screen, &[ctrl('o')]);
    screen
}

/// The key screens by name.
fn scenes(width: u16, height: u16) -> Vec<(&'static str, Screen)> {
    vec![
        ("opening", opening(width, height)),
        ("walk", talked(width, height)),
        ("following", followed(width, height)),
        ("choosing", choosing(width, height)),
        ("busy", busy(width, height)),
        ("turns", turns(width, height)),
        ("capped", capped(width, height)),
        ("hidden", hidden(width, height)),
        ("marked", marked(width, height)),
        ("zoomed", zoomed(width, height)),
        ("list", listed(width, height)),
        ("rearranged", rearranged(width, height)),
    ]
}

pub(super) fn drawn(screen: &Screen) -> Buffer {
    let (width, height) = (screen.area.width, screen.area.height);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| draw(frame, screen)).unwrap();
    terminal.backend().buffer().clone()
}

/// The letter a role's cells show in a style snapshot.
fn letter(role: Role) -> char {
    match role {
        Role::Text => '.',
        Role::Strong => 'S',
        Role::Quiet => 'q',
        Role::Hushed => 'h',
        Role::Accent => 'A',
        Role::Literal => 'l',
        Role::Key => 'K',
        Role::Good => 'g',
        Role::Warning => 'w',
        Role::Bad => 'b',
        Role::Chip => 'C',
        Role::Focus => 'F',
    }
}

/// A cell's colours and attributes as one style, with unset colours as the default.
fn look(cell: &Cell) -> (Color, Color, Modifier) {
    (cell.fg, cell.bg, cell.modifier)
}

fn role_look(role: Role) -> (Color, Color, Modifier) {
    let style = role.style();
    (
        style.fg.unwrap_or(Color::Reset),
        style.bg.unwrap_or(Color::Reset),
        style.add_modifier,
    )
}

/// A style that is no role, readably: the code pane's colours by kind, then the attributes.
fn describe((fg, bg, modifier): (Color, Color, Modifier)) -> String {
    let colour = |c: Color| match c {
        Color::Indexed(n) if n >= 16 => format!("256:{n}"),
        Color::Rgb(..) => "rgb".to_string(),
        other => format!("{other:?}"),
    };
    let mut parts = Vec::new();
    match fg {
        Color::Reset => {}
        crate::style::SKY => parts.push("fg=Sky".to_string()),
        Color::Indexed(_) | Color::Rgb(..) => parts.push("fg=syntax".to_string()),
        other => parts.push(format!("fg={}", colour(other))),
    }
    if bg != Color::Reset {
        parts.push(format!("bg={}", colour(bg)));
    }
    if !modifier.is_empty() {
        parts.push(format!("{modifier:?}"));
    }
    parts.join(" ")
}

/// The screen's characters, then one letter per cell for its style, then what each letter is.
fn styled(screen: &Screen) -> String {
    const SPARE: &str = "0123456789acdefijkmnoprstuvxyzBDEGHIJKLMNOPQRTUVWXYZ";
    let buffer = drawn(screen);
    let area = buffer.area;
    let mut legend: Vec<(char, String)> = Vec::new();
    let mut grid = Vec::new();
    for y in 0..area.height {
        let mut row = String::new();
        for x in 0..area.width {
            let seen = look(&buffer[(x, y)]);
            let role = Role::ALL.into_iter().find(|r| role_look(*r) == seen);
            let (mark, text) = match role {
                Some(role) => (letter(role), format!("{role:?}: {}", describe(seen))),
                None => {
                    let text = describe(seen);
                    let known = legend.iter().find(|(_, t)| *t == text).map(|(c, _)| *c);
                    let used = legend.iter().filter(|(c, _)| SPARE.contains(*c)).count();
                    let next = SPARE.chars().nth(used).unwrap_or('?');
                    (known.unwrap_or(next), text)
                }
            };
            if !legend.iter().any(|(c, _)| *c == mark) {
                legend.push((mark, text));
            }
            row.push(mark);
        }
        grid.push(row.trim_end_matches('.').to_string());
    }
    legend.sort();
    let legend: Vec<String> = legend
        .into_iter()
        .map(|(c, text)| format!("{c}  {text}"))
        .collect();
    format!(
        "{}\n\n{}\n\n{}",
        render(screen),
        grid.join("\n"),
        legend.join("\n")
    )
}

#[test]
fn the_key_screens_in_style_at_80x24() {
    for (name, screen) in scenes(80, 24) {
        snapshot(&format!("style-{name}-80x24"), &styled(&screen));
    }
}

#[test]
fn the_key_screens_in_style_at_200x60() {
    for (name, screen) in scenes(200, 60) {
        snapshot(&format!("style-{name}-200x60"), &styled(&screen));
    }
}

/// Where the code pane's code is drawn, the one place colours outside the ANSI palette may be.
fn code(screen: &Screen) -> Vec<Rect> {
    let Placement::Fits(areas) = layout::place(screen.area, screen) else {
        return Vec::new();
    };
    areas
        .panes
        .iter()
        .filter(|(n, _)| matches!(screen.panes[*n].board, Board::Code(_)))
        .map(|(_, area)| layout::body(*area, areas.chrome))
        .collect()
}

/// Colours known to vanish or blur on a dark or a light background, which no role may use.
const FADING: [Color; 11] = [
    Color::Black,
    Color::White,
    Color::Gray,
    Color::DarkGray,
    Color::Blue,
    Color::Cyan,
    Color::LightBlue,
    Color::LightCyan,
    Color::LightGreen,
    Color::LightYellow,
    Color::LightMagenta,
];

/// Colours that read on dark backgrounds only, which may mark a single glyph but never text.
const GLYPH_ONLY: [Color; 2] = [Color::Green, Color::Yellow];

fn legible(name: &str, screen: &Screen) {
    let buffer = drawn(screen);
    let code = code(screen);
    let area = buffer.area;
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = &buffer[(x, y)];
            let at = format!("{name} at {x},{y} ({:?})", cell.symbol());
            assert!(
                cell.fg == Color::Reset || cell.fg != cell.bg,
                "{at}: text in its background's colour"
            );
            assert!(!FADING.contains(&cell.fg), "{at}: fading foreground");
            assert!(!FADING.contains(&cell.bg), "{at}: fading background");
            let in_code = code.iter().any(|r| r.contains((x, y).into()));
            let fixed = |c: Color| {
                c != crate::style::SKY && matches!(c, Color::Indexed(_) | Color::Rgb(..))
            };
            assert!(
                in_code || !(fixed(cell.fg) || fixed(cell.bg)),
                "{at}: a colour outside the terminal's palette"
            );
            if GLYPH_ONLY.contains(&cell.fg) && cell.symbol() != " " {
                let next = (x + 1 < area.width).then(|| &buffer[(x + 1, y)]);
                let joined = next.is_some_and(|n| n.fg == cell.fg && n.symbol() != " ");
                assert!(!joined, "{at}: running text in a glyph-only colour");
            }
        }
    }
}

#[test]
fn every_key_screen_is_legible_on_dark_and_light() {
    for size in [(80, 24), (200, 60)] {
        for (name, screen) in scenes(size.0, size.1) {
            legible(name, &screen);
        }
    }
}

/// The row of a stop's title bar and whether the bar is drawn in the focus role there.
fn bar(buffer: &Buffer, area: Rect, chrome: Chrome) -> bool {
    let x = match chrome {
        Chrome::Rules => area.x,
        Chrome::Boxes => area.x + 2,
    };
    let style = buffer[(x, area.y)].style();
    let focus = Role::Focus.style();
    style.fg == focus.fg && style.add_modifier.contains(focus.add_modifier)
}

#[test]
fn the_focused_title_bar_and_only_it_is_in_the_focus_role() {
    for size in [(80, 24), (200, 60)] {
        for (name, screen) in scenes(size.0, size.1) {
            let Placement::Fits(areas) = layout::place(screen.area, &screen) else {
                panic!("{name} does not fit");
            };
            let buffer = drawn(&screen);
            let focused = screen.focus.stop(&screen.panes);
            let bars = areas
                .panes
                .iter()
                .map(|(n, area)| (Stop::Pane(*n), *area))
                .chain(areas.conversation.map(|area| (Stop::Conversation, area)));
            for (stop, area) in bars {
                let lit = bar(&buffer, area, areas.chrome);
                assert_eq!(lit, stop == focused, "{name} {size:?}: {stop:?}");
            }
        }
    }
}

#[test]
fn without_colour_only_attributes_are_drawn() {
    for size in [(80, 24), (200, 60)] {
        for (name, mut screen) in scenes(size.0, size.1) {
            screen.look(Look {
                colour: Colour::Off,
                ..Look::default()
            });
            let buffer = drawn(&screen);
            for cell in &buffer.content {
                assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset), "{name}");
            }
            let reversed = buffer
                .content
                .iter()
                .any(|c| c.modifier.contains(Modifier::REVERSED));
            assert!(reversed, "{name}: no strip shows focus or selection");
        }
    }
}

#[test]
fn the_opening_shows_the_mark_and_goes_once_the_conversation_begins() {
    let mut screen = opening(80, 24);
    let shown = render(&screen);
    assert!(shown.contains("<(o )___"), "{shown}");
    assert!(
        shown.contains("Tell the agent below what to look at"),
        "{shown}"
    );
    assert!(shown.contains("RET send"), "{shown}");
    assert!(!shown.contains("Nothing is proposed yet."), "{shown}");
    screen.said(Remark {
        text: "Look at the walker.".to_string(),
        about: None,
    });
    let shown = render(&screen);
    assert!(!shown.contains("<(o )___"), "{shown}");
    assert!(shown.contains("Nothing is proposed yet."), "{shown}");
}

#[test]
fn the_spinner_turns_only_while_the_agent_works() {
    let mut screen = opening(80, 24);
    let still = render(&screen);
    screen.tick();
    assert_eq!(render(&screen), still);
    screen.busy();
    let first = render(&screen);
    screen.tick();
    screen.tick();
    let second = render(&screen);
    let top = |shown: &str| shown.lines().next().unwrap().to_string();
    assert_ne!(top(&first), top(&second));
    assert_eq!(
        first.lines().skip(1).collect::<Vec<_>>(),
        second.lines().skip(1).collect::<Vec<_>>()
    );
    screen.idle();
    assert!(!screen.spinning());
}

#[test]
fn a_working_agent_shows_the_last_thing_it_did_and_how_long_the_turn_has_taken() {
    let mut screen = opening(80, 24);
    let top = |screen: &Screen| {
        render(screen)
            .lines()
            .next()
            .unwrap()
            .trim_end()
            .to_string()
    };
    screen.busy();
    assert!(
        top(&screen).ends_with("⠋ thinking · 0s"),
        "{}",
        top(&screen)
    );
    screen.tool("Read src/walk.rs");
    for _ in 0..725 {
        screen.tick();
    }
    assert!(
        top(&screen).ends_with(" Read src/walk.rs · 1m12s"),
        "{}",
        top(&screen)
    );
    // What it writes takes the tool's place, and the next turn starts the time again.
    screen.stream("It");
    assert!(
        top(&screen).ends_with(" replying · 1m12s"),
        "{}",
        top(&screen)
    );
    screen.idle();
    assert!(top(&screen).ends_with(" ready"), "{}", top(&screen));
    screen.busy();
    assert!(
        top(&screen).ends_with("⠋ thinking · 0s"),
        "{}",
        top(&screen)
    );
}

#[test]
fn the_status_line_names_the_model_and_the_following_editor() {
    let shown = render(&followed(200, 60));
    let top = shown.lines().next().unwrap();
    assert!(top.contains("following"), "{top}");
    let shown = render(&busy(200, 60));
    assert!(shown.lines().next().unwrap().contains("claude-haiku-5-5"));
}

#[test]
fn a_header_meters_what_it_heads() {
    let mut screen = screen(
        80,
        24,
        view("plan").items("plan", super::fixture::plan(7)).build(),
    );
    screen.arrange("pane \"plan\" column main".parse().unwrap());
    let shown = render(&screen);
    assert!(shown.contains("━━━━ 4/4"), "{shown}");
    assert!(shown.contains("━━━── 2/5"), "{shown}");
}

#[test]
fn the_owners_tint_shades_the_span_in_place_of_the_themes() {
    let cell = |tint: crate::Tint| {
        let mut screen = screen(80, 24, walk().build());
        screen.look(Look {
            tint,
            ..Look::default()
        });
        let buffer = drawn(&screen);
        // Row 2 is line 43, the span's first.
        buffer[(7, 2)].bg
    };
    assert_eq!(cell(crate::Tint::Theme), Color::Indexed(236));
    assert_eq!(cell(crate::Tint::Rgb(1, 2, 3)), Color::Rgb(1, 2, 3));
    assert_eq!(cell(crate::Tint::Indexed(24)), Color::Indexed(24));
}

#[test]
fn a_piece_newly_shown_glows_and_a_changed_panes_title_is_lit_until_the_ticks_run_out() {
    let mut screen = screen(80, 24, walk().build());
    screen.look(Look {
        motion: crate::Motion::On,
        ..Look::default()
    });
    assert!(!screen.ticking());
    screen.show(walk().build());
    assert!(!screen.ticking());
    let other = super::fixture::view("walk")
        .code(60, 64)
        .items("batch", Vec::new())
        .build();
    screen.show(other);
    assert!(screen.ticking());
    let span = |screen: &Screen| {
        let (shown, buffer) = (render(screen), drawn(screen));
        let y = shown.lines().position(|line| line.contains("60▌")).unwrap();
        buffer[(7, u16::try_from(y).unwrap())].bg
    };
    let title = |screen: &Screen| {
        let (shown, buffer) = (render(screen), drawn(screen));
        let x = shown.lines().nth(1).unwrap().find("batch").unwrap();
        let x = shown.lines().nth(1).unwrap()[..x].chars().count();
        buffer[(u16::try_from(x).unwrap(), 1)].fg
    };
    assert_eq!(span(&screen), Color::Indexed(240));
    assert_eq!(
        title(&screen),
        crate::style::Role::Accent.style().fg.unwrap()
    );
    for _ in 0..6 {
        screen.tick();
    }
    assert!(!screen.ticking());
    assert_eq!(span(&screen), Color::Indexed(236));
    assert_eq!(title(&screen), Color::Reset);
}

#[test]
fn an_item_that_lands_in_the_pane_the_status_counts_is_celebrated() {
    let batch = |ids: &[&str]| {
        let items = ids.iter().map(|id| host::Item {
            id: id.to_string(),
            label: format!("finding {id}"),
            detail: Vec::new(),
            tone: host::Tone::Settled,
            depth: 0,
            verbs: Vec::new(),
            enter: host::Enter::Choose,
            score: None,
        });
        let view = super::fixture::view("walk").code(43, 58);
        view.items("batch", items.collect()).measured().build()
    };
    for (motion, celebrated) in [(crate::Motion::Off, false), (crate::Motion::On, true)] {
        for (width, height) in [(80, 24), (160, 48)] {
            let mut screen = screen(width, height, batch(&["1"]));
            screen.look(Look {
                motion,
                ..Look::default()
            });
            screen.show(batch(&["1", "2"]));
            for _ in 0..4 {
                screen.tick();
            }
            let shown = render(&screen);
            assert_eq!(shown.contains("?1  ✦ +1 "), celebrated, "{shown}");
            let sparked = shown.contains("✦•") || shown.contains("•✦");
            assert_eq!(sparked, celebrated, "{shown}");
            let buffer = drawn(&screen);
            let lit = |label: &str| {
                let y = shown.lines().position(|line| line.contains(label)).unwrap();
                let line = shown.lines().nth(y).unwrap();
                let x = line[..line.find(label).unwrap()].chars().count();
                let cell = &buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())];
                cell.style().add_modifier.contains(Modifier::REVERSED)
            };
            assert!(!lit("finding 1"), "{shown}");
            assert_eq!(lit("finding 2"), celebrated, "{shown}");
            for _ in 0..10 {
                screen.tick();
            }
            assert!(!screen.ticking() && !render(&screen).contains("✦"));
            // One that goes, or only changes, is no landing.
            screen.show(batch(&["2"]));
            assert!(!render(&screen).contains("✦"));
        }
    }
}

#[test]
fn the_owners_accent_takes_the_place_of_the_sky_blue_everywhere() {
    let screen = screen(80, 24, walk().build());
    let sky = crate::style::Role::Accent.style().fg.unwrap();
    let mut buffer = drawn(&screen);
    let count = |buffer: &ratatui::buffer::Buffer, colour: Color| {
        let cells = buffer.content.iter();
        cells
            .filter(|cell| cell.fg == colour || cell.bg == colour)
            .count()
    };
    let before = count(&buffer, sky);
    assert!(before > 0);
    crate::style::accent(&mut buffer, crate::Tint::Rgb(255, 215, 0));
    assert_eq!(count(&buffer, sky), 0);
    assert_eq!(count(&buffer, Color::Rgb(255, 215, 0)), before);
}
