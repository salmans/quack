use host::Tone;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Modifier;

use super::fixture::{ctrl, finding, key, press, render, screen, snapshot, typed, view, walk};
use super::looks::drawn;
use crate::board::Board;
use crate::conversation::Scroll;
use crate::focus::Focus;
use crate::layout::Stop;
use crate::screen::Screen;
use crate::style::Role;
use crate::{Intent, Reading};

fn board(screen: &Screen, n: usize) -> (usize, usize) {
    match &screen.panes[n].board {
        Board::Code(code) => (code.cursor, code.left),
        Board::Items(items) => (items.selected, items.paged),
        Board::Prose(prose) => (prose.top, 0),
    }
}

/// The text highlighted as the current match, leaving out the hint line and title bars.
fn gone_to(screen: &Screen) -> String {
    let buffer = drawn(screen);
    let body = screen.body(screen.focus.stop(&screen.panes));
    let focus = Role::Focus.style();
    body.positions()
        .filter(|at| {
            let style = buffer[*at].style();
            style.fg == focus.fg && style.add_modifier.contains(Modifier::REVERSED)
        })
        .map(|at| buffer[at].symbol().to_string())
        .collect()
}

fn hint(screen: &Screen) -> String {
    let shown = render(screen);
    let row = shown.lines().find(|row| row.contains("search: "));
    row.unwrap_or_default().to_string()
}

/// Forty rows of text, some of which contain the word the tests search for.
fn poem() -> String {
    let rows = (0..40).map(|n| match n {
        5 | 20 | 35 => format!("row {n} has a Heron in it"),
        _ => format!("row {n}"),
    });
    rows.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_search_of_code_puts_the_cursor_on_each_match_and_wraps() {
    let mut screen = screen(80, 24, view("s").code(4, 9).build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl('s')]);
    typed(&mut screen, "fn ");
    let first = board(&screen, 0).0;
    assert_eq!(gone_to(&screen), "fn ", "{}", render(&screen));
    let mut lines = vec![first];
    loop {
        press(&mut screen, &[ctrl('s')]);
        let line = board(&screen, 0).0;
        assert_eq!(gone_to(&screen), "fn ", "line {line}");
        if line == first {
            break;
        }
        lines.push(line);
    }
    assert!(lines.len() > 2, "{lines:?}");
    press(&mut screen, &[ctrl('r')]);
    assert_eq!(Some(&board(&screen, 0).0), lines.last());
    snapshot("search-80x24", &render(&screen));
    // RET ends the search at the hit, and keys go to the pane again.
    press(&mut screen, &[key(KeyCode::Enter)]);
    assert!(screen.search.is_none());
    assert_eq!(Some(&board(&screen, 0).0), lines.last());
    assert!(matches!(screen.focus, Focus::Code { .. }));
}

#[test]
fn cancelling_goes_back_to_where_the_search_began() {
    let mut screen = screen(80, 24, view("s").code(4, 9).build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl('n')]);
    let (before, picture) = (board(&screen, 0), render(&screen));
    press(&mut screen, &[ctrl('s')]);
    typed(&mut screen, "}");
    press(&mut screen, &[ctrl('s'), ctrl('s')]);
    assert_ne!(board(&screen, 0), before);
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(board(&screen, 0), before);
    assert_eq!(render(&screen), picture);
}

#[test]
fn a_search_of_text_scrolls_to_a_match_out_of_view() {
    let mut screen = screen(80, 24, walk().prose("notes", &poem()).build());
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('n'))]);
    press(&mut screen, &[ctrl('s')]);
    typed(&mut screen, "heron");
    assert!(hint(&screen).contains("1 of 3"), "{}", hint(&screen));
    for (row, count) in [
        ("row 20", "2 of 3"),
        ("row 35", "3 of 3"),
        ("row 5", "1 of 3"),
    ] {
        press(&mut screen, &[ctrl('s')]);
        assert!(hint(&screen).contains(count), "{}", hint(&screen));
        assert_eq!(gone_to(&screen), "Heron");
        assert!(render(&screen).contains(&format!("{row} has")));
    }
}

#[test]
fn the_help_is_searched_as_any_pane_is() {
    let mut screen = screen(80, 24, walk().build());
    press(
        &mut screen,
        &[ctrl('x'), key(KeyCode::Char('?')), ctrl('s')],
    );
    typed(&mut screen, "/place");
    assert_eq!(gone_to(&screen), "/place", "{}", render(&screen));
}

#[test]
fn a_search_of_items_selects_the_one_that_matches_and_pages_to_it_in_a_long_detail() {
    let long: Vec<String> = (0..40).map(|n| format!("Paragraph {n}.")).collect();
    let mut long: Vec<&str> = long.iter().map(String::as_str).collect();
    long[30] = "Here `sits` the pelican.";
    let items = vec![
        finding("1", "1. a heron", Tone::Pending, &["It stands."]),
        finding("2", "2. another bird", Tone::Plain, &long),
        finding("3", "3. a **grey** heron", Tone::Plain, &["It stands too."]),
    ];
    let mut screen = screen(80, 24, view("s").items("batch", items).build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl('s')]);
    typed(&mut screen, "sits the pelican");
    assert_eq!(board(&screen, 0).0, 1);
    assert_eq!(gone_to(&screen), "sits the pelican", "{}", render(&screen));
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(board(&screen, 0), (0, 0));
    press(&mut screen, &[ctrl('s')]);
    typed(&mut screen, "grey heron");
    assert_eq!(board(&screen, 0).0, 2);
}

#[test]
fn from_the_input_line_the_conversation_is_searched_folds_and_wrapped_words_included() {
    let mut screen = screen(80, 24, walk().build());
    let filler = "A line of talk.\n".repeat(40);
    screen.stream(&format!(
        "The first thing.\n▸ More of it\nInside is a pelican that nobody would have seen \
         without going on past the end of this one row.\n\n{filler}"
    ));
    screen.idle();
    let before = render(&screen);
    typed(&mut screen, "half a remark");
    press(&mut screen, &[ctrl('r')]);
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Conversation);
    typed(&mut screen, "pelican");
    assert_eq!(gone_to(&screen), "pelican", "{}", render(&screen));
    // C-g restores the draft, the focus, the scroll position and the closed fold.
    press(&mut screen, &[key(KeyCode::Esc)]);
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(screen.draft.text, "half a remark");
    assert_eq!(screen.conversation.scroll, Scroll::Latest);
    press(&mut screen, &[ctrl('u')]);
    assert_eq!(render(&screen), before);
    press(&mut screen, &[ctrl('r')]);
    typed(&mut screen, "seen without going");
    assert!(hint(&screen).contains("1 of 1"), "{}", render(&screen));
}

#[test]
fn what_is_typed_and_erased_and_pasted_changes_what_is_sought() {
    let mut screen = screen(80, 24, view("s").code(4, 9).build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl('s')]);
    typed(&mut screen, "Planzz");
    assert!(hint(&screen).contains("no match"), "{}", hint(&screen));
    press(
        &mut screen,
        &[key(KeyCode::Backspace), key(KeyCode::Backspace)],
    );
    assert_eq!(gone_to(&screen), "Plan");
    assert_eq!(press(&mut screen, &[ctrl('y')]), [Intent::Yank]);
    screen.paste("zz\nmore");
    assert!(
        hint(&screen).contains("search: Planzz"),
        "{}",
        hint(&screen)
    );
    assert_eq!(screen.draft.text, "");
}

#[test]
fn another_key_ends_the_search_and_does_what_it_does() {
    let mut screen = screen(80, 24, view("s").code(4, 9).build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl('s')]);
    typed(&mut screen, "Plan");
    let at = board(&screen, 0).0;
    press(&mut screen, &[ctrl('n')]);
    assert!(screen.search.is_none());
    assert_eq!(board(&screen, 0).0, at + 1);
    // Pressing C-s twice repeats the last search.
    press(&mut screen, &[ctrl('s'), ctrl('s')]);
    assert!(hint(&screen).contains("search: Plan"), "{}", hint(&screen));
    // C-x also ends the search, and starts a key chord as usual.
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('i'))]);
    assert!(screen.search.is_none());
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn a_search_outlives_a_new_view_and_ends_with_its_pane() {
    let mut screen = screen(80, 24, walk().prose("notes", &poem()).build());
    press(
        &mut screen,
        &[ctrl('x'), key(KeyCode::Char('n')), ctrl('s')],
    );
    typed(&mut screen, "heron");
    screen.show(walk().prose("notes", "No birds.").build());
    render(&screen);
    press(&mut screen, &[ctrl('s'), ctrl('r')]);
    screen.show(walk().build());
    assert!(screen.search.is_none());
    render(&screen);
}

#[test]
fn a_search_works_at_any_size_and_while_the_editor_has_the_code() {
    for (width, height) in [(20, 5), (40, 10), (80, 24), (200, 60)] {
        let mut screen = screen(width, height, walk().prose("notes", &poem()).build());
        screen.read(Reading::Editor);
        for toward in ['s', 'r'] {
            press(&mut screen, &[ctrl(toward)]);
            typed(&mut screen, "row 3é");
            render(&screen);
            press(
                &mut screen,
                &[key(KeyCode::Backspace), ctrl('s'), ctrl('r')],
            );
            screen.resize(height, width);
            render(&screen);
            screen.resize(width, height);
            press(&mut screen, &[ctrl('g')]);
        }
    }
}
