use host::{Pointer, Span, Way};
use ratatui::crossterm::event::KeyCode;

use super::fixture::{PATH, ctrl, key, meta, press, render, screen, snapshot, view, walk};
use crate::focus::{Focus, Mark};
use crate::{Intent, Reading};

/// The pointer the keys should make: this name on this line of the sample.
fn pointer(name: &str, line: u32) -> Intent {
    Intent::Dig(Pointer {
        name: name.into(),
        at: Some(Span {
            path: PATH.into(),
            first: line,
            last: line,
        }),
    })
}

#[test]
fn meta_dot_points_at_the_first_name_of_the_line_and_again_digs_into_it() {
    let mut screen = screen(80, 24, view("s").code(4, 6).build());
    assert_eq!(press(&mut screen, &[meta('.')]), []);
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: Mark::Name(0),
            ..
        }
    ));
    assert_eq!(screen.pointed().map(|name| name.text), Some("Plan".into()));
    assert_eq!(press(&mut screen, &[meta('.')]), [pointer("Plan", 4)]);
    assert_eq!(screen.pointed(), None);
}

#[test]
fn the_pointing_moves_along_the_names_of_the_line_and_starts_over_on_another() {
    let mut screen = screen(80, 24, view("s").code(5, 6).build());
    press(&mut screen, &[key(KeyCode::Tab), meta('.'), ctrl('f')]);
    assert_eq!(screen.pointed().map(|name| name.text), Some("Vec".into()));
    press(&mut screen, &[ctrl('f'), ctrl('f'), ctrl('f')]);
    assert_eq!(
        screen.pointed().map(|name| name.text),
        Some("Section".into())
    );
    press(&mut screen, &[ctrl('b'), ctrl('b'), ctrl('b'), ctrl('b')]);
    assert_eq!(
        screen.pointed().map(|name| name.text),
        Some("sections".into())
    );
    press(&mut screen, &[ctrl('f'), ctrl('p')]);
    assert_eq!(screen.pointed().map(|name| name.text), Some("Plan".into()));
    assert_eq!(
        press(&mut screen, &[key(KeyCode::Enter)]),
        [pointer("Plan", 4)]
    );
}

#[test]
fn control_g_drops_the_pointing_and_a_line_without_a_name_says_so() {
    let mut screen = screen(80, 24, view("s").code(6, 6).build());
    press(&mut screen, &[key(KeyCode::Tab), meta('.')]);
    assert_eq!(screen.pointed(), None);
    assert!(render(&screen).contains("There is no name on this line to dig into"));
    press(&mut screen, &[ctrl('p'), meta('.'), ctrl('g')]);
    assert_eq!(screen.pointed(), None);
    assert!(matches!(screen.focus, Focus::Code { .. }));
}

#[test]
fn away_from_the_code_meta_dot_asks_the_editor_while_the_code_is_read_there() {
    let mut screen = screen(80, 24, walk().build());
    screen.read(Reading::Editor);
    assert_eq!(press(&mut screen, &[meta('.')]), [Intent::Point]);
}

#[test]
fn meta_comma_goes_back_only_from_code_that_was_dug_into() {
    let mut plain = screen(80, 24, walk().build());
    assert_eq!(press(&mut plain, &[meta(',')]), []);
    let mut dug = screen(80, 24, walk().dug(&["the fold", "Plan"]).build());
    assert_eq!(press(&mut dug, &[meta(',')]), [Intent::Back]);
}

#[test]
fn the_trail_is_a_row_over_the_code_with_the_title_shown_last() {
    let mut screen = screen(
        80,
        24,
        walk()
            .dug(&["the fold", "the caller", "Plan::next"])
            .build(),
    );
    press(&mut screen, &[meta('.'), ctrl('f')]);
    let drawn = render(&screen);
    assert!(
        drawn.contains("the fold › the caller › ▸ Plan::next"),
        "{drawn}"
    );
    assert!(drawn.contains("M-, back"), "{drawn}");
    snapshot("dug-80x24", &drawn);
}

#[test]
fn a_trail_too_long_for_its_row_leaves_out_the_earliest_titles() {
    let screen = screen(
        100,
        24,
        walk()
            .dug(&[
                "the fold over every section of the plan in its walking order",
                "the caller in the session",
                "Plan::next",
            ])
            .build(),
    );
    let drawn = render(&screen);
    assert!(
        drawn.contains("… › the caller in the session › ▸ Plan::next"),
        "{drawn}"
    );
}

fn ctrl_x(c: char) -> [ratatui::crossterm::event::KeyEvent; 2] {
    [ctrl('x'), key(KeyCode::Char(c))]
}

#[test]
fn a_bookmark_is_asked_for_on_the_cursors_line_or_the_marked_lines() {
    let line = |first, last| {
        Intent::Bookmark(Some(Span {
            path: PATH.into(),
            first,
            last,
        }))
    };
    let mut screen = screen(80, 24, walk().build());
    assert_eq!(press(&mut screen, &ctrl_x('\'')), [line(43, 43)]);
    press(
        &mut screen,
        &[key(KeyCode::Tab), ctrl('n'), ctrl(' '), ctrl('n')],
    );
    assert_eq!(press(&mut screen, &ctrl_x('\'')), [line(44, 45)]);
    screen.read(Reading::Editor);
    assert_eq!(press(&mut screen, &ctrl_x('\'')), [Intent::Bookmark(None)]);
}

#[test]
fn the_bookmarks_are_gone_through_either_way() {
    let mut screen = screen(80, 24, walk().build());
    assert_eq!(press(&mut screen, &ctrl_x(']')), [Intent::Hop(Way::Next)]);
    assert_eq!(
        press(&mut screen, &ctrl_x('[')),
        [Intent::Hop(Way::Previous)]
    );
}

#[test]
fn a_bookmarked_line_is_flagged_beside_its_number() {
    let screen = screen(80, 24, walk().bookmarked(&[45]).build());
    let drawn = render(&screen);
    assert!(drawn.contains("⚑ 45▌"), "{drawn}");
}
