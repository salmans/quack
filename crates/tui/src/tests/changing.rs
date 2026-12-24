//! What a change did to the file in the code pane: its marks, and the lines it removed.

use host::{Delta, Hunk};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;

use super::fixture::{PATH, batch, ctrl, key, meta, render, screen, typed, view};
use super::looks::drawn;
use crate::focus::Focus;
use crate::{Depth, Intent, Look, Old, Screen, Theme};

fn hunk(first: u32, added: u32, removed: &[&str]) -> Hunk {
    Hunk {
        first,
        added,
        removed: removed.iter().map(|line| line.to_string()).collect(),
    }
}

/// The piece at lines 43 to 58, modified at 45, with 12 lines gone at 50 and one gone at 62.
fn changed() -> Screen {
    let long: Vec<String> = (1..=12).map(|n| format!("gone {n};")).collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let delta = Delta::Edited(vec![
        hunk(42, 1, &[]),
        hunk(45, 1, &["\told();"]),
        hunk(50, 0, &long),
        hunk(62, 0, &["far();"]),
    ]);
    let view = view("walk").changed(43, 58, delta).items("batch", batch());
    screen(80, 50, view.build())
}

fn row<'a>(shown: &'a str, start: &str) -> &'a str {
    shown
        .lines()
        .find(|row| row.trim_start_matches(['▸', ' ']).starts_with(start))
        .unwrap_or_else(|| panic!("no row starts with {start:?}:\n{shown}"))
}

/// Moves focus to the code pane.
fn focus(screen: &mut Screen) {
    while !matches!(screen.focus, Focus::Code { .. }) {
        screen.press(key(KeyCode::Tab));
    }
}

#[test]
fn the_cursors_line_is_shaded_with_focus_and_keeps_a_faint_mark_without() {
    let look = Look::default();
    let shade = crate::style::code(look).cursor.bg;
    let mut screen = changed();
    let shaded = |screen: &Screen| -> Vec<u16> {
        let buf = drawn(screen);
        let rows = 0..buf.area.height;
        rows.filter(|y| Some(buf[(20, *y)].bg) == shade).collect()
    };
    assert!(shaded(&screen).is_empty());
    assert!(render(&screen).contains("▸ 43"), "{}", render(&screen));
    focus(&mut screen);
    let before = shaded(&screen);
    assert_eq!(before.len(), 1);
    screen.press(ctrl('n'));
    assert_eq!(shaded(&screen), [before[0] + 1]);
    assert!(render(&screen).contains("▸ 44"));
}

fn old(screen: &mut Screen) -> Option<Intent> {
    screen.press(ctrl('x'));
    screen.press(ctrl('d'))
}

#[test]
fn each_changed_line_has_its_mark_and_the_piece_shows_what_it_lost() {
    let shown = render(&changed());
    assert!(row(&shown, "42").starts_with("  42 ┃"), "{shown}");
    assert!(row(&shown, "45").starts_with("  45▌┇"), "{shown}");
    assert!(row(&shown, "62").starts_with("  62 ▔"), "{shown}");
    assert!(shown.contains("    ▌-    old();"), "{shown}");
    assert!(shown.contains("    ▌-gone 10;"), "{shown}");
    assert!(!shown.contains("gone 11;"), "{shown}");
    assert!(shown.contains("    ▌-… 2 more removed lines"), "{shown}");
    assert!(!shown.contains("far();"), "{shown}");
}

#[test]
fn a_key_shows_every_removed_line_and_hides_them_again() {
    let mut screen = changed();
    let before = render(&screen);
    assert_eq!(old(&mut screen), Some(Intent::Old));
    assert_eq!(screen.old(), Old::Whole);
    let shown = render(&screen);
    assert!(shown.contains("-gone 12;"), "{shown}");
    assert!(!shown.contains("more removed"), "{shown}");
    assert_eq!(old(&mut screen), Some(Intent::Old));
    assert_eq!(render(&screen), before);
}

#[test]
fn the_key_is_offered_only_where_the_change_removed_lines() {
    let hint = |screen: &mut Screen| {
        screen.press(ctrl('x'));
        render(screen).contains("old lines")
    };
    let wide = |delta| {
        let view = view("walk").changed(43, 58, delta).build();
        screen(200, 50, view)
    };
    assert!(hint(&mut wide(Delta::Edited(vec![hunk(45, 1, &["x"])]))));
    assert!(!hint(&mut wide(Delta::Edited(vec![hunk(45, 1, &[])]))));
    assert!(!hint(&mut wide(Delta::Unchanged)));
}

#[test]
fn the_cursor_passes_over_removed_lines_and_a_mark_takes_lines_of_the_file() {
    let mut screen = changed();
    focus(&mut screen);
    screen.press(ctrl(' '));
    for _ in 0..8 {
        screen.press(ctrl('n'));
    }
    screen.press(key(KeyCode::Enter));
    typed(&mut screen, "why?");
    let Some(Intent::Say(remark)) = screen.press(key(KeyCode::Enter)) else {
        panic!("nothing was said");
    };
    let about = remark.about.unwrap();
    assert_eq!(
        (about.path.as_str(), about.first, about.last),
        (PATH, 43, 51)
    );
}

#[test]
fn paging_goes_through_removed_lines_longer_than_the_pane_to_the_end_and_back() {
    let many = vec!["gone;"; 200];
    let delta = Delta::Edited(vec![hunk(45, 0, &many)]);
    let view = view("walk").changed(43, 58, delta).build();
    let mut screen = screen(80, 24, view);
    old(&mut screen);
    focus(&mut screen);
    screen.press(meta('<'));
    let first = render(&screen);
    for _ in 0..60 {
        screen.press(ctrl('v'));
    }
    let last = render(&screen);
    assert!(row(&last, "90").contains("▸ 90"), "{last}");
    for _ in 0..60 {
        screen.press(meta('v'));
    }
    assert_eq!(render(&screen), first);
}

#[test]
fn a_new_file_and_a_deleted_one_are_named_and_marked_throughout() {
    let whole = |delta| render(&screen(80, 24, view("walk").changed(43, 58, delta).build()));
    let made = whole(Delta::Created);
    assert!(made.contains("of 90 · new file"), "{made}");
    assert!(row(&made, "43").starts_with("▸ 43▌┃"), "{made}");
    let gone = whole(Delta::Deleted(Vec::new()));
    assert!(gone.contains("of 90 · deleted file"), "{gone}");
    assert!(row(&gone, "43").starts_with("▸ 43▌-"), "{gone}");
}

#[test]
fn a_deleted_file_is_not_opened_in_the_editor() {
    let delta = Delta::Deleted(Vec::new());
    let mut screen = screen(80, 24, view("walk").changed(43, 58, delta).build());
    focus(&mut screen);
    screen.press(ctrl('x'));
    assert_eq!(screen.press(ctrl('f')), None);
    assert!(render(&screen).contains("The change deletes this file"));
}

#[test]
fn the_pieces_shade_lies_over_the_changes() {
    let mut screen = changed();
    screen.look(Look {
        theme: Theme::Light,
        depth: Depth::Indexed,
        ..Look::default()
    });
    let shown = render(&screen);
    let buffer = drawn(&screen);
    let back = |start: &str| {
        let y = shown
            .lines()
            .position(|line| line.trim_start().starts_with(start))
            .unwrap();
        buffer[(7, u16::try_from(y).unwrap())].bg
    };
    assert_eq!(back("42"), Color::Indexed(194));
    assert_eq!(back("45"), Color::Indexed(254));
    assert_eq!(back("▌-gone 1;"), Color::Indexed(224));
    assert_eq!(back("61"), Color::Reset);
}

#[test]
fn a_reworded_line_shows_which_of_its_words_changed() {
    let delta = Delta::Edited(vec![hunk(45, 1, &["            return Some(Place {"])]);
    let screen = screen(80, 50, view("walk").changed(44, 46, delta).build());
    let (shown, buffer) = (render(&screen), drawn(&screen));
    let y = shown
        .lines()
        .position(|line| line.contains("45▌┇"))
        .unwrap();
    let line = shown.lines().nth(y).unwrap();
    let reworded = crate::style::code(Look::default()).reworded.bg;
    let marked: String = line
        .chars()
        .enumerate()
        .filter(|(x, _)| {
            Some(buffer[(u16::try_from(*x).unwrap(), u16::try_from(y).unwrap())].bg) == reworded
        })
        .map(|(_, c)| c)
        .collect();
    assert_eq!(marked, "Cursor");
}

#[test]
fn the_line_that_opens_the_block_is_pinned_once_it_scrolls_away() {
    let mut screen = changed();
    let top = |screen: &Screen| render(screen).lines().nth(2).unwrap().to_owned();
    assert!(
        top(&screen).starts_with("  33  impl Plan {"),
        "{}",
        top(&screen)
    );
    let pinned = crate::style::code(Look::default()).pinned.bg;
    assert_eq!(Some(drawn(&screen)[(8, 2)].bg), pinned);
    // The piece's first line is never under the pinned one.
    let fitted = super::fixture::screen(80, 24, view("walk").code(43, 58).build());
    assert!(
        top(&fitted).contains("43▌     pub fn advance"),
        "{}",
        top(&fitted)
    );
    focus(&mut screen);
    screen.press(meta('<'));
    assert!(top(&screen).contains("▸  1"), "{}", top(&screen));
}
