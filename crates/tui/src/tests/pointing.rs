//! The mouse: a click focuses the place under the pointer, and the wheel scrolls it too.

use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use super::fixture::{ctrl, key, press, screen, top, walk};
use crate::focus::{Focus, Mark, Verbs};
use crate::layout::{self, Placement, Stop};
use crate::{Intent, Screen};

const NOTES: &str = "Read the walker first, then how the skill renders its view.";

fn noted() -> Screen {
    screen(120, 40, walk().prose("notes", NOTES).build())
}

fn mouse(screen: &mut Screen, kind: MouseEventKind, column: u16, row: u16) -> Option<Intent> {
    screen.mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn click(screen: &mut Screen, column: u16, row: u16) {
    mouse(screen, MouseEventKind::Down(MouseButton::Left), column, row);
}

/// Presses the left button at one cell, drags to another and lets go there.
fn drag(screen: &mut Screen, from: (u16, u16), to: (u16, u16)) -> Option<Intent> {
    click(screen, from.0, from.1);
    mouse(screen, MouseEventKind::Drag(MouseButton::Left), to.0, to.1);
    mouse(screen, MouseEventKind::Up(MouseButton::Left), to.0, to.1)
}

/// The index of the notes pane, whose text is known, focused so that it is drawn unfolded.
fn notes(screen: &mut Screen) -> usize {
    let n = screen
        .panes
        .iter()
        .position(|pane| pane.id.0 == "notes")
        .expect("the notes pane");
    screen.reach(Stop::Pane(n));
    n
}

/// A cell inside a place's body.
fn inside(screen: &Screen, stop: Stop) -> (u16, u16) {
    let Rect { x, y, .. } = screen.body(stop);
    (x + 1, y)
}

/// A cell on a place's first row, which is the title bar of a pane or of the conversation.
fn head(screen: &Screen, stop: Stop) -> (u16, u16) {
    let Placement::Fits(areas) = layout::place(screen.area, screen) else {
        panic!("the screen is too small");
    };
    let area = match stop {
        Stop::Pane(n) => areas.panes.iter().find(|(i, _)| *i == n).map(|(_, a)| *a),
        Stop::Conversation => areas.conversation,
        Stop::Input => Some(areas.input),
    };
    let Rect { x, y, .. } = area.expect("the place is drawn");
    (x + 1, y)
}

#[test]
fn a_click_focuses_the_place_under_it() {
    let stops = [
        Stop::Pane(0),
        Stop::Pane(1),
        Stop::Pane(2),
        Stop::Conversation,
        Stop::Input,
    ];
    for stop in stops {
        let mut screen = noted();
        // Start away from the place, so that the click is what brings focus there.
        let away = if stop == Stop::Input {
            Stop::Conversation
        } else {
            Stop::Input
        };
        screen.reach(away);
        let (column, row) = head(&screen, stop);
        click(&mut screen, column, row);
        assert_eq!(screen.focus.stop(&screen.panes), stop);
    }
}

#[test]
fn a_click_in_the_body_of_a_pane_focuses_it() {
    let mut screen = noted();
    let (column, row) = inside(&screen, Stop::Pane(1));
    click(&mut screen, column, row);
    assert!(matches!(screen.focus, Focus::Items { .. }));
}

#[test]
fn a_click_on_the_status_or_the_hint_line_changes_nothing() {
    let mut screen = noted();
    screen.reach(Stop::Pane(1));
    click(&mut screen, 4, 0);
    click(&mut screen, 4, 39);
    assert!(matches!(screen.focus, Focus::Items { .. }));
}

#[test]
fn a_click_on_the_focused_pane_keeps_what_is_open_there() {
    let mut screen = noted();
    screen.reach(Stop::Pane(0));
    press(&mut screen, &[ctrl(' ')]);
    let (column, row) = inside(&screen, Stop::Pane(0));
    click(&mut screen, column, row);
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: Mark::From(_),
            ..
        }
    ));

    screen.reach(Stop::Pane(1));
    press(&mut screen, &[key(KeyCode::Enter)]);
    let (column, row) = inside(&screen, Stop::Pane(1));
    click(&mut screen, column, row);
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Open(_),
            ..
        }
    ));
}

#[test]
fn a_click_beside_the_pane_list_closes_it_and_one_on_it_does_not() {
    let mut screen = noted();
    press(&mut screen, &[ctrl('x'), ctrl('b')]);
    click(&mut screen, 60, 18);
    assert!(matches!(screen.focus, Focus::List { .. }));
    let (column, row) = inside(&screen, Stop::Input);
    click(&mut screen, column, row);
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn other_buttons_and_a_release_change_nothing() {
    let mut screen = noted();
    let (column, row) = inside(&screen, Stop::Pane(0));
    for kind in [
        MouseEventKind::Down(MouseButton::Right),
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::Moved,
    ] {
        mouse(&mut screen, kind, column, row);
        assert_eq!(screen.focus, Focus::Input);
    }
}

#[test]
fn the_wheel_focuses_the_code_under_it_and_scrolls_it() {
    let mut screen = noted();
    let before = top(&screen);
    let (column, row) = inside(&screen, Stop::Pane(0));
    mouse(&mut screen, MouseEventKind::ScrollDown, column, row);
    assert!(matches!(screen.focus, Focus::Code { .. }));
    assert_eq!(top(&screen), before + 3);
    mouse(&mut screen, MouseEventKind::ScrollUp, column, row);
    assert_eq!(top(&screen), before);
}

#[test]
fn a_drag_in_a_pane_copies_its_text_and_nothing_beside_it() {
    let mut screen = noted();
    let n = notes(&mut screen);
    let body = screen.body(Stop::Pane(n));
    // Drag from the first cell of the notes to far right of the screen, past the pane's frame.
    let right = screen.area.width - 1;
    let copied = drag(&mut screen, (body.x, body.y), (right, body.y));
    let Some(Intent::Copy(text)) = copied else {
        panic!("a copy expected, got {copied:?}");
    };
    assert!(!text.is_empty() && NOTES.starts_with(&text), "{text:?}");
}

#[test]
fn a_selection_stays_marked_until_a_key_and_a_click_copies_nothing() {
    let mut screen = noted();
    let n = notes(&mut screen);
    let body = screen.body(Stop::Pane(n));
    drag(&mut screen, (body.x, body.y), (body.x + 3, body.y));
    assert!(screen.selection.is_some());
    press(&mut screen, &[key(KeyCode::Down)]);
    assert_eq!(screen.selection, None);
    assert_eq!(drag(&mut screen, (body.x, body.y), (body.x, body.y)), None);
    assert_eq!(screen.selection, None);
}

#[test]
fn a_drag_in_a_code_pane_leaves_out_the_line_numbers() {
    let mut screen = noted();
    let code = screen
        .panes
        .iter()
        .position(|pane| matches!(pane.board, crate::board::Board::Code(_)))
        .expect("a code pane");
    let body = screen.body(Stop::Pane(code));
    let copied = drag(
        &mut screen,
        (body.x, body.y),
        (body.right() - 1, body.y + 1),
    );
    let Some(Intent::Copy(text)) = copied else {
        panic!("a copy expected, got {copied:?}");
    };
    let first = text.lines().next().unwrap_or_default();
    assert!(
        !first.trim_start().starts_with(|c: char| c.is_ascii_digit()),
        "{text:?}"
    );
}

#[test]
fn a_click_on_a_zooming_pane_zooms_on_it_and_one_elsewhere_ends_the_zoom() {
    let mut screen = noted();
    let notes = notes(&mut screen);
    let id = screen.panes[notes].id.0.clone();
    press(&mut screen, &[key(KeyCode::Esc)]);
    screen.zooming(&[id]);
    let (column, row) = head(&screen, Stop::Pane(notes));
    click(&mut screen, column, row);
    assert_eq!(layout::zoomed(&screen), Some(Stop::Pane(notes)));
    assert!(screen.selection.is_none());
    let (column, row) = head(&screen, Stop::Conversation);
    click(&mut screen, column, row);
    assert_eq!(screen.focus, Focus::Conversation);
    assert_eq!(layout::zoomed(&screen), None);
}
