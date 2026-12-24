//! Tab reaches every pane, whatever is open on the screen.

use ratatui::crossterm::event::KeyCode;

use super::fixture::{batch, ctrl, key, meta, plan, press, screen, typed, view};
use crate::layout::{self, Stop};
use crate::screen::Screen;

/// A screen with every pane a review shows, two of them set to zoom on focus as by default.
fn full(width: u16, height: u16) -> Screen {
    let view = view("s")
        .code(4, 9)
        .dug(&["the fold", "Plan::next"])
        .items("plan", plan(2))
        .items("feedback", batch())
        .items("batch", batch())
        .items("marks", batch())
        .items("trail", batch())
        .prose("summary", "All of it is read.");
    let mut screen = screen(width, height, view.build());
    screen.zooming(&["feedback".into(), "batch".into()]);
    screen
}

/// Presses the key once for each pane and returns where focus went each time.
fn round(screen: &mut Screen, code: KeyCode) -> Vec<Stop> {
    let count = screen.panes.len() + 2;
    (0..count)
        .map(|_| {
            press(screen, &[key(code)]);
            screen.focus.stop(&screen.panes)
        })
        .collect()
}

fn every(screen: &Screen) -> Vec<Stop> {
    let panes = (0..screen.panes.len()).map(Stop::Pane);
    panes.chain([Stop::Conversation, Stop::Input]).collect()
}

fn reaches_all(screen: &mut Screen, code: KeyCode, state: &str) {
    let gone = round(screen, code);
    for stop in every(screen) {
        let times = gone.iter().filter(|gone| **gone == stop).count();
        assert_eq!(times, 1, "{state}: {stop:?} in {gone:?}");
    }
}

#[test]
fn tab_goes_through_every_place_and_back_tab_too() {
    for (width, height) in [(80, 24), (120, 40), (200, 60)] {
        for code in [KeyCode::Tab, KeyCode::BackTab] {
            reaches_all(&mut full(width, height), code, "plain");
        }
    }
}

#[test]
fn tab_goes_through_every_place_with_something_open() {
    type Open = fn(&mut Screen);
    let states: [(&str, Open); 6] = [
        ("the help", |screen| {
            typed(screen, "/help");
            press(screen, &[key(KeyCode::Enter)]);
        }),
        ("the help by its key", |screen| {
            press(screen, &[ctrl('x'), key(KeyCode::Char('?'))]);
        }),
        ("a zooming pane", |screen| {
            press(screen, &[ctrl('x'), key(KeyCode::Char('b'))]);
        }),
        ("the verbs of an item", |screen| {
            press(
                screen,
                &[ctrl('x'), key(KeyCode::Char('b')), key(KeyCode::Enter)],
            );
        }),
        ("a search", |screen| {
            press(screen, &[ctrl('s')]);
            typed(screen, "the");
        }),
        ("a mark", |screen| {
            press(screen, &[key(KeyCode::Tab), ctrl(' ')]);
        }),
    ];
    for (width, height) in [(80, 24), (120, 40), (200, 60)] {
        for (state, open) in states {
            let mut screen = full(width, height);
            open(&mut screen);
            reaches_all(&mut screen, KeyCode::Tab, state);
        }
    }
}

#[test]
fn tab_is_the_names_while_pointing_and_the_command_while_one_is_typed() {
    let mut screen = full(120, 40);
    press(&mut screen, &[key(KeyCode::Tab), meta('.')]);
    let code = screen.focus.stop(&screen.panes);
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert_eq!(screen.focus.stop(&screen.panes), code);
    press(&mut screen, &[ctrl('g')]);
    reaches_all(&mut screen, KeyCode::Tab, "after pointing");
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('i'))]);
    typed(&mut screen, "/pla");
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Input);
}

#[test]
fn leaving_the_help_ends_its_zoom_and_coming_back_zooms_again() {
    let mut screen = full(120, 40);
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('?'))]);
    let help = screen.focus.stop(&screen.panes);
    assert_eq!(layout::zoomed(&screen), Some(help));
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert_eq!(layout::zoomed(&screen), None);
    press(&mut screen, &[key(KeyCode::BackTab)]);
    assert_eq!(layout::zoomed(&screen), Some(help));
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('?'))]);
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Input);
    reaches_all(&mut screen, KeyCode::Tab, "after the help");
}
