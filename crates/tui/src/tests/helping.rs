use host::{Enter, Item, Pick, Tone};
use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::fixture::{batch, ctrl, key, press, render, screen, snapshot, typed, view, walk};
use crate::arrangement::Zoom;
use crate::focus::{Focus, Verbs};
use crate::layout::{self, Stop};
use crate::screen::Screen;
use crate::{Intent, keymap};

/// The stack of a walk dug two deep: the piece, a caller, and the definition on screen.
fn stack() -> Vec<Item> {
    let frame = |id: &str, label: &str, depth, verbs: &[&str]| Item {
        id: id.into(),
        label: label.into(),
        detail: Vec::new(),
        tone: match verbs {
            [] => Tone::Pending,
            _ => Tone::Settled,
        },
        depth,
        enter: Enter::First,
        score: None,
        verbs: verbs.iter().map(|verb| verb.to_string()).collect(),
    };
    vec![
        frame("1", "1. the fold", 0, &["go back"]),
        frame("2", "2. the caller", 1, &["go back"]),
        frame("3", "3. Plan::next", 2, &[]),
    ]
}

/// Presses and lets go of the left button on a row of the pane with this id.
fn click(screen: &mut Screen, id: &str, row: u16) -> Option<Intent> {
    let pane = screen
        .panes
        .iter()
        .position(|pane| pane.id.0 == id)
        .unwrap();
    let body = screen.body(Stop::Pane(pane));
    let at = Position::new(body.x + 4, body.y + row);
    let mut mouse = |kind| {
        screen.mouse(MouseEvent {
            kind,
            column: at.x,
            row: at.y,
            modifiers: KeyModifiers::NONE,
        })
    };
    mouse(MouseEventKind::Down(MouseButton::Left));
    mouse(MouseEventKind::Up(MouseButton::Left))
}

fn back(item: &str) -> Intent {
    Intent::Pick(Pick {
        pane: "trail".into(),
        item: item.into(),
        verb: "go back".into(),
    })
}

#[test]
fn return_on_a_row_of_the_stack_goes_back_to_it_at_once() {
    let mut screen = screen(120, 40, walk().items("trail", stack()).build());
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('t'))]);
    // The frame on screen has nothing to go back to.
    assert_eq!(press(&mut screen, &[key(KeyCode::Enter)]), []);
    assert_eq!(
        press(&mut screen, &[ctrl('p'), key(KeyCode::Enter)]),
        [back("2")]
    );
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Closed,
            ..
        }
    ));
}

#[test]
fn a_click_on_a_row_of_the_stack_goes_back_to_it() {
    let dug = || screen(120, 40, walk().items("trail", stack()).build());
    assert_eq!(click(&mut dug(), "trail", 0), Some(back("1")));
    assert_eq!(click(&mut dug(), "trail", 1), Some(back("2")));
    assert_eq!(click(&mut dug(), "trail", 2), None);
}

#[test]
fn a_click_selects_an_item_and_a_second_opens_its_verbs() {
    let mut screen = screen(120, 40, walk().items("batch", batch()).build());
    let selected = |screen: &Screen| match &screen.panes[1].board {
        crate::board::Board::Items(items) => items.selected,
        _ => panic!("the batch lists items"),
    };
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('b'))]);
    let rows = screen.body(Stop::Pane(1)).height;
    let moved = (0..rows).any(|row| {
        let before = selected(&screen);
        assert_eq!(click(&mut screen, "batch", row), None);
        selected(&screen) != before
    });
    assert!(moved, "no click selected another item");
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Closed,
            ..
        }
    ));
    // The item moved under the pointer when it opened, so the item now there is clicked twice.
    click(&mut screen, "batch", 0);
    assert_eq!(click(&mut screen, "batch", 0), None);
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Open(0),
            ..
        }
    ));
}

#[test]
fn help_is_a_pane_the_screen_shows_zoomed_and_puts_away_itself() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "/help");
    assert_eq!(press(&mut screen, &[key(KeyCode::Enter)]), []);
    let help = screen.panes.len() - 1;
    assert_eq!(screen.panes[help].id.0, "help");
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(help));
    assert_eq!(layout::zoomed(&screen), Some(Stop::Pane(help)));
    snapshot("help-80x24", &render(&screen));
    // A new view keeps it, and the command or the key puts it away.
    screen.show(walk().build());
    assert_eq!(screen.panes[help].id.0, "help");
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('?'))]);
    assert!(screen.panes.iter().all(|pane| pane.id.0 != "help"));
    assert_eq!(screen.zoom, Zoom::Off);
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('?'))]);
    assert!(screen.panes.iter().any(|pane| pane.id.0 == "help"));
}

#[test]
fn the_help_shows_on_the_opening_screen_too_and_gives_it_back() {
    for by_key in [true, false] {
        let mut screen = screen(80, 24, view("s").build());
        let before = render(&screen);
        let help = |screen: &mut Screen| match by_key {
            true => press(screen, &[ctrl('x'), key(KeyCode::Char('?'))]),
            false => {
                typed(screen, "/help");
                press(screen, &[key(KeyCode::Enter)])
            }
        };
        assert_eq!(help(&mut screen), []);
        assert!(render(&screen).contains("[h] Help"), "{}", render(&screen));
        assert_eq!(help(&mut screen), []);
        assert_eq!(render(&screen), before);
    }
}

#[test]
fn the_help_tells_of_every_command_and_every_section_of_keys() {
    let mut screen = screen(200, 400, walk().build());
    typed(&mut screen, "/help");
    press(&mut screen, &[key(KeyCode::Enter)]);
    let drawn = render(&screen);
    for section in keymap::guide(crate::Keys::Emacs) {
        assert!(drawn.contains(section.title), "{}", section.title);
        assert!(!section.keys.is_empty(), "{}", section.title);
    }
    for command in ["/next", "/plan", "/place", "/help"] {
        assert!(drawn.contains(command), "{command}");
    }
    assert!(drawn.contains("M-,"), "{drawn}");
    assert!(
        drawn.contains("goes back one step from the code dug into"),
        "{drawn}"
    );
}
