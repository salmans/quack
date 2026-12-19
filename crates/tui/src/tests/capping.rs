//! A selected row that heads others shows its detail capped, so the rows it heads stay in view,
//! and a header's label comes before its meter: one too long for its row wraps and has none.

use ratatui::crossterm::event::KeyCode;

use super::fixture::{ctrl, key, meta, press, questioned, render, screen, view};
use crate::Screen;

/// The batch of questioned findings beside the code, at a size whose side column is as wide as
/// that size makes it.
pub(super) fn capped(width: u16, height: u16) -> Screen {
    screen(
        width,
        height,
        view("walk · piece 3 of 9")
            .code(43, 58)
            .items("batch", questioned())
            .build(),
    )
}

const SIZES: [(u16, u16); 3] = [(80, 24), (100, 30), (200, 60)];

#[test]
fn a_selected_header_keeps_the_rows_it_heads_in_view() {
    for (width, height) in SIZES {
        let shown = render(&capped(width, height));
        assert!(shown.contains("? should advance skip"), "{shown}");
        assert!(shown.contains("• is an empty last"), "{shown}");
        assert!(shown.contains("more rows"), "{shown}");
    }
}

#[test]
fn a_selected_row_heading_nothing_shows_its_whole_detail() {
    let mut screen = capped(80, 24);
    press(
        &mut screen,
        &[ctrl('x'), key(KeyCode::Char('b')), ctrl('n')],
    );
    let shown = render(&screen);
    assert!(shown.contains("Asked while the"), "{shown}");
    assert!(!shown.contains("more rows"), "{shown}");
}

#[test]
fn paging_moves_the_capped_detail_and_keeps_the_questions() {
    let mut screen = capped(80, 24);
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('b'))]);
    let before = render(&screen);
    assert!(!before.contains("none are left"), "{before}");
    press(&mut screen, &[ctrl('v')]);
    let paged = render(&screen);
    assert!(paged.contains("2 rows above"), "{paged}");
    assert!(paged.contains("? should advance skip"), "{paged}");
    for _ in 0..6 {
        press(&mut screen, &[ctrl('v')]);
    }
    let end = render(&screen);
    assert!(end.contains("are left."), "{end}");
    assert!(end.contains("rows above"), "{end}");
    assert!(!end.contains("above, "), "{end}");
    for _ in 0..7 {
        press(&mut screen, &[meta('v')]);
    }
    assert_eq!(render(&screen), before);
}

/// The row of the first finding, as drawn in the side column.
fn header(width: u16, height: u16) -> String {
    let shown = render(&capped(width, height));
    let row = shown
        .lines()
        .find(|row| row.contains("F1 skips"))
        .unwrap_or_default();
    let side = row
        .rsplit(['│'])
        .nth(usize::from(width >= 140))
        .unwrap_or(row);
    side.trim_end().to_string()
}

#[test]
fn a_label_keeps_its_tail_before_the_meter_does() {
    assert_eq!(header(80, 24), "▸? F1 skips · 2 questions");
    assert_eq!(header(100, 30), "▸? F1 skips · 2 questions 0/2");
    assert!(
        header(200, 60).starts_with("▸? F1 skips · 2 questions"),
        "{}",
        header(200, 60)
    );
    assert!(header(200, 60).ends_with(" ━─ 0/2"), "{}", header(200, 60));
}

#[test]
fn a_label_too_long_for_its_row_takes_one_row_until_it_is_selected() {
    let mut screen = capped(80, 24);
    let shown = render(&screen);
    let rows: Vec<&str> = shown.lines().collect();
    let at = rows.iter().position(|r| r.contains("• F2")).unwrap();
    assert!(rows[at].contains("│ • F2 Coverage::record… "), "{shown}");
    assert!(!shown.contains("overflows"), "{shown}");
    // Selected, it wraps under itself and has no meter.
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('b'))]);
    press(&mut screen, &[ctrl('n'), ctrl('n'), ctrl('n')]);
    let shown = render(&screen);
    let rows: Vec<&str> = shown.lines().collect();
    let at = rows.iter().position(|r| r.contains("F2")).unwrap();
    assert!(rows[at].ends_with("F2 Coverage::record"), "{shown}");
    assert!(
        rows[at + 1].ends_with("│   overflows on the last"),
        "{shown}"
    );
    assert!(rows[at + 2].ends_with("│   line · 1 question"), "{shown}");
    assert!(!shown.contains("1/1"), "{shown}");
}

#[test]
fn a_short_pane_shortens_the_cap_to_keep_two_rows_it_heads_in_view() {
    let short = view("walk · piece 3 of 9")
        .code(43, 58)
        .items("plan", super::fixture::plan(7))
        .items("batch", questioned())
        .build();
    let shown = render(&screen(80, 24, short));
    let rows: Vec<&str> = shown.lines().collect();
    let at = rows.iter().position(|r| r.contains("F1 skips")).unwrap();
    assert!(rows[at + 1].ends_with("advance moves to the"), "{shown}");
    assert!(rows[at + 2].contains("more rows"), "{shown}");
    assert!(rows[at + 3].contains("adopt   reject"), "{shown}");
    assert!(rows[at + 4].contains("? should advance skip"), "{shown}");
}
