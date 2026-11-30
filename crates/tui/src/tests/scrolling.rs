use ratatui::crossterm::event::KeyCode;

use super::fixture::{ctrl, key, meta, planned, press, render, screen, top, view, walk};
use crate::conversation::Scroll;
use crate::layout::Stop;

#[test]
fn a_span_taller_than_the_pane_starts_at_its_top() {
    let screen = screen(80, 24, walk().build());
    assert_eq!(top(&screen), 42);
}

#[test]
fn a_changed_span_scrolls_the_code() {
    let mut screen = screen(80, 24, view("walk").code(3, 5).build());
    assert_eq!(top(&screen), 0);
    screen.show(view("walk").code(68, 75).build());
    assert!((60..=67).contains(&top(&screen)), "top {}", top(&screen));
}

#[test]
fn an_unchanged_span_keeps_the_owners_scroll() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab), key(KeyCode::PageDown)]);
    let scrolled = top(&screen);
    assert_ne!(scrolled, 42);
    screen.show(walk().build());
    assert_eq!(top(&screen), scrolled);
}

#[test]
fn page_keys_in_the_input_line_scroll_the_code_by_its_page() {
    let mut screen = screen(80, 24, view("walk").code(3, 5).build());
    let height = usize::from(screen.body(Stop::Pane(0)).height);
    press(&mut screen, &[key(KeyCode::PageDown)]);
    assert_eq!(top(&screen), height - 2);
}

#[test]
fn ctrl_l_returns_to_the_span() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab), meta('<')]);
    assert_eq!(top(&screen), 0);
    press(&mut screen, &[ctrl('l')]);
    assert_eq!(top(&screen), 42);
}

#[test]
fn the_cursor_drags_the_code_when_it_leaves_the_pane() {
    let mut screen = screen(80, 24, view("walk").code(1, 1).build());
    press(&mut screen, &[key(KeyCode::Tab)]);
    let height = usize::from(screen.body(Stop::Pane(0)).height);
    for _ in 0..height {
        press(&mut screen, &[key(KeyCode::Down)]);
    }
    assert_eq!(top(&screen), 1);
}

/// The id of the selected item of pane `n`.
fn selected(screen: &crate::Screen, n: usize) -> String {
    match &screen.panes[n].board {
        crate::board::Board::Items(items) => items.current().unwrap().id.clone(),
        _ => panic!("pane {n} has no items"),
    }
}

#[test]
fn the_selection_starts_on_the_current_section() {
    let screen = screen(80, 24, planned(7));
    assert_eq!(selected(&screen, 1), "7");
}

#[test]
fn the_selection_follows_the_current_section_until_the_owner_moves_it() {
    let mut screen = screen(80, 24, planned(7));
    screen.show(planned(8));
    assert_eq!(selected(&screen, 1), "8");
    press(
        &mut screen,
        &[key(KeyCode::Tab), key(KeyCode::Tab), key(KeyCode::Up)],
    );
    assert_eq!(selected(&screen, 1), "7");
    screen.show(planned(9));
    assert_eq!(selected(&screen, 1), "7");
}

#[test]
fn the_current_section_stays_in_view_as_the_walk_moves_on() {
    let mut screen = screen(80, 24, planned(2));
    assert!(render(&screen).contains("? skill.wit"));
    screen.show(planned(11));
    let shown = render(&screen);
    assert!(shown.contains("? draw.rs"), "{shown}");
    assert!(shown.contains("│ [b] batch"), "{shown}");
}

/// A screen with a conversation longer than its pane.
fn chatty() -> crate::Screen {
    let mut screen = screen(80, 24, walk().build());
    for n in 0..30 {
        screen.notice(&format!("line {n}"));
    }
    screen
}

#[test]
fn streamed_text_follows_the_latest_row() {
    let mut screen = chatty();
    screen.stream("more");
    assert_eq!(screen.conversation.scroll, Scroll::Latest);
}

#[test]
fn streamed_text_does_not_move_a_conversation_scrolled_back() {
    let mut screen = chatty();
    press(
        &mut screen,
        &[key(KeyCode::BackTab), key(KeyCode::Up), key(KeyCode::Up)],
    );
    let window = |screen: &crate::Screen| {
        let (rows, width, height) = screen.talk();
        screen.conversation.shown(&rows, width, height).top
    };
    let held = window(&screen);
    screen.stream("a reply that keeps coming ");
    screen.stream("and coming, long enough to wrap onto a second row of the conversation pane.");
    assert_eq!(window(&screen), held);
}

#[test]
fn scrolling_down_to_the_end_follows_again() {
    let mut screen = chatty();
    press(
        &mut screen,
        &[key(KeyCode::BackTab), key(KeyCode::Up), key(KeyCode::Down)],
    );
    assert_eq!(screen.conversation.scroll, Scroll::Latest);
}

#[test]
fn a_reply_after_a_tool_line_starts_a_new_entry() {
    let mut screen = chatty();
    screen.stream("first");
    screen.tool("Read src/walk.rs");
    screen.stream("second");
    assert!(
        matches!(screen.conversation.entries().last(), Some(crate::conversation::Entry::Agent(t)) if t == "second")
    );
}
