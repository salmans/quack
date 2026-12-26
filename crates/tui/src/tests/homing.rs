//! The input line is home: typing reaches it from any pane, `C-g` leads back to it, and `C-x`
//! jumps to any pane by the key its title bar shows.

use host::{Pick, Tone};
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use super::fixture::{
    alt, batch, ctrl, finding, key, meta, press, render, screen, snapshot, typed, view, walk,
};
use crate::focus::{Focus, Mark, Verbs};
use crate::layout::Stop;
use crate::{Intent, Screen};

const NOTES: &str = "The change moves the walk's state into the walker component and leaves the \
                     skill a thin map from tools and verbs onto it. Read the walker first, then \
                     how the skill renders its view.";

/// The walk with a prose pane in the side column below the batch.
fn noted(width: u16, height: u16) -> Screen {
    screen(width, height, walk().prose("notes", NOTES).build())
}

fn jump(screen: &mut Screen, c: char) {
    press(screen, &[ctrl('x'), key(KeyCode::Char(c))]);
}

/// Whether the focus is on some kind of box.
type Is = fn(&Focus) -> bool;

/// Each kind of box: code, items, prose, and the conversation, reached by their jump keys.
fn boxes() -> [(char, Is); 4] {
    [
        ('e', |f| matches!(f, Focus::Code { .. })),
        ('b', |f| matches!(f, Focus::Items { .. })),
        ('n', |f| matches!(f, Focus::Prose { .. })),
        ('c', |f| matches!(f, Focus::Conversation)),
    ]
}

#[test]
fn a_letter_typed_in_any_box_lands_in_the_input_line() {
    for (key_, is) in boxes() {
        let mut screen = noted(80, 24);
        jump(&mut screen, key_);
        assert!(is(&screen.focus), "C-x {key_}: {:?}", screen.focus);
        typed(&mut screen, "why");
        assert_eq!(screen.focus, Focus::Input, "after C-x {key_}");
        assert_eq!(screen.draft.text, "why", "after C-x {key_}");
    }
}

#[test]
fn ctrl_g_in_a_box_with_nothing_open_goes_home() {
    for (key_, _) in boxes() {
        let mut screen = noted(80, 24);
        jump(&mut screen, key_);
        press(&mut screen, &[ctrl('g')]);
        assert_eq!(screen.focus, Focus::Input, "after C-x {key_}");
    }
}

#[test]
fn esc_does_what_ctrl_g_does() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'n');
    press(&mut screen, &[key(KeyCode::Esc)]);
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn ctrl_g_first_closes_a_mark_then_goes_home() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'e');
    press(&mut screen, &[ctrl(' '), ctrl('g')]);
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: Mark::Off,
            ..
        }
    ));
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn ctrl_g_first_closes_the_verbs_then_goes_home() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'b');
    press(&mut screen, &[key(KeyCode::Enter), ctrl('g')]);
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Closed,
            ..
        }
    ));
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn ctrl_g_in_the_input_line_detaches_the_lines() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'e');
    press(&mut screen, &[ctrl(' '), key(KeyCode::Enter)]);
    assert!(screen.draft.about.is_some());
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(screen.draft.about, None);
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn an_applied_verb_closes_the_verbs_and_leaves_focus_on_its_pane() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'b');
    let intents = press(&mut screen, &[key(KeyCode::Enter), key(KeyCode::Enter)]);
    let pick = Pick {
        pane: "batch".to_string(),
        item: "F1".to_string(),
        verb: "adopt".to_string(),
    };
    assert_eq!(intents, [Intent::Pick(pick)]);
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Closed,
            ..
        }
    ));
    // The pane takes the next keys: down an item, and its verbs open again.
    press(&mut screen, &[key(KeyCode::Down), key(KeyCode::Enter)]);
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Open(0),
            ..
        }
    ));
    typed(&mut screen, "x");
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(screen.draft.text, "x");
}

#[test]
fn every_jump_key_reaches_its_place() {
    let mut screen = noted(80, 24);
    let keys: Vec<(Stop, char)> = screen.jumps();
    assert_eq!(
        keys,
        [
            (Stop::Conversation, 'c'),
            (Stop::Input, 'i'),
            (Stop::Pane(0), 'e'),
            (Stop::Pane(1), 'b'),
            (Stop::Pane(2), 'n'),
        ]
    );
    for (stop, c) in keys {
        jump(&mut screen, c);
        assert_eq!(screen.focus.stop(&screen.panes), stop, "C-x {c}");
    }
}

#[test]
fn two_titles_with_one_first_letter_get_different_keys() {
    let both = view("two")
        .items("batch", batch())
        .items("backlog", batch())
        .build();
    let mut screen = screen(80, 24, both);
    let keys: Vec<char> = screen.jumps().into_iter().map(|(_, c)| c).collect();
    assert_eq!(keys, ['c', 'i', 'b', 'k']);
    jump(&mut screen, 'k');
    assert_eq!(screen.focus.name(&screen.panes), "backlog");
    let shown = render(&screen);
    assert!(shown.contains("[b] batch"), "{shown}");
    assert!(shown.contains("[k] backlog"), "{shown}");
}

#[test]
fn ctrl_x_o_moves_on_as_tab_does() {
    let mut screen = noted(80, 24);
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('o'))]);
    assert!(matches!(screen.focus, Focus::Code { .. }));
}

#[test]
fn the_existing_ctrl_x_bindings_keep_their_keys() {
    let mut screen = noted(80, 24);
    assert_eq!(press(&mut screen, &[ctrl('x'), ctrl('c')]), [Intent::Quit]);
    screen.read(crate::Reading::Editor);
    assert_eq!(
        press(&mut screen, &[ctrl('x'), key(KeyCode::Char('p'))]),
        [Intent::Toggle]
    );
    assert_eq!(
        press(&mut screen, &[ctrl('x'), key(KeyCode::Char('a'))]),
        [Intent::Selection]
    );
}

#[test]
fn the_hint_line_starts_with_the_focused_pane() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'b');
    let shown = render(&screen);
    let hint = shown.lines().last().unwrap();
    assert!(hint.starts_with(" batch  RET verbs"), "{hint}");
}

#[test]
fn a_prose_pane_in_the_side_column_opens_while_focused() {
    let mut screen = noted(80, 24);
    let folded = render(&screen);
    assert!(folded.contains("[n] notes"), "{folded}");
    assert!(folded.contains("folded"), "{folded}");
    assert!(!folded.contains("walker component"), "{folded}");
    jump(&mut screen, 'n');
    let open = render(&screen);
    assert!(open.contains("walker component"), "{open}");
    snapshot("notes-open-80x24", &open);
}

#[test]
fn a_prose_pane_opened_at_200x60() {
    let mut screen = noted(200, 60);
    jump(&mut screen, 'n');
    snapshot("notes-open-200x60", &render(&screen));
}

const LONG: &[&str] = &[
    "The batch keeps every finding the walk records, each with the rule it applies and the design \
     it proposes.",
    "A finding cannot be adopted while one of its questions is unanswered, and the refusal names \
     the question.",
    "An adopted finding returns to open when a premise it rests on fails, so the batch never holds \
     an adoption the code no longer supports.",
    "The last paragraph of a long detail says where the finding is kept.",
];

/// A batch whose selected finding has a detail longer than its pane.
fn long(width: u16, height: u16) -> Screen {
    let mut items = batch();
    items[0] = finding("F1", "F1 a finding with a long detail", Tone::Pending, LONG);
    screen(
        width,
        height,
        view("long").code(43, 58).items("batch", items).build(),
    )
}

#[test]
fn a_long_detail_pages_with_a_sign_of_more() {
    let mut screen = long(80, 24);
    jump(&mut screen, 'b');
    let before = render(&screen);
    assert!(before.contains("↓") && !before.contains("↑"), "{before}");
    assert!(!before.contains("the finding is kept."), "{before}");
    snapshot("detail-80x24", &before);
    press(&mut screen, &[ctrl('v'), ctrl('v'), ctrl('v')]);
    let after = render(&screen);
    assert!(after.contains("the finding is kept."), "{after}");
    assert!(after.contains("↑"), "{after}");
    press(&mut screen, &[meta('v'), meta('v'), meta('v')]);
    assert_eq!(render(&screen), before);
}

#[test]
fn a_long_detail_at_200x60() {
    let mut items = batch();
    let longer: Vec<&str> = LONG.iter().cycle().take(5 * LONG.len()).copied().collect();
    items[0] = finding(
        "F1",
        "F1 a finding with a long detail",
        Tone::Pending,
        &longer,
    );
    let mut screen = screen(
        200,
        60,
        view("long").code(43, 58).items("batch", items).build(),
    );
    jump(&mut screen, 'b');
    snapshot("detail-200x60", &render(&screen));
}

#[test]
fn moving_the_selection_starts_its_detail_at_the_top() {
    let mut screen = long(80, 24);
    jump(&mut screen, 'b');
    let before = render(&screen);
    press(&mut screen, &[ctrl('v'), ctrl('n'), ctrl('p')]);
    assert_eq!(render(&screen), before);
}

const TYPED: &str = "Why does advance return None once the last section is done, rather than \
                     wrapping around to the first section of the plan as the old walker did?";

#[test]
fn a_long_line_wraps_into_a_taller_input() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'e');
    press(&mut screen, &[ctrl(' '), key(KeyCode::Enter)]);
    typed(&mut screen, TYPED);
    let shown = render(&screen);
    let rows: Vec<&str> = shown.lines().collect();
    assert!(
        rows[20].starts_with("› [src/walk.rs:43] Why does"),
        "{shown}"
    );
    assert_eq!(rows[22], "did?", "{shown}");
    assert!(rows[15].contains("[c] conversation"), "{shown}");
    snapshot("typing-80x24", &shown);
}

#[test]
fn three_lines_at_200x60() {
    let mut screen = noted(200, 60);
    typed(&mut screen, TYPED);
    press(&mut screen, &[alt(KeyCode::Enter)]);
    typed(&mut screen, "And if the plan is empty?");
    press(&mut screen, &[ctrl('j')]);
    typed(&mut screen, "日本語 wide characters wrap too.");
    let shown = render(&screen);
    let rows: Vec<&str> = shown.lines().collect();
    assert!(
        rows[57].starts_with("│ 日 本 語  wide characters wrap too. "),
        "{shown}"
    );
    snapshot("typing-200x60", &shown);
}

#[test]
fn the_input_grows_only_to_its_limit_and_then_scrolls() {
    let mut screen = noted(80, 24);
    for _ in 0..8 {
        typed(&mut screen, "line");
        press(&mut screen, &[ctrl('j')]);
    }
    typed(&mut screen, "last");
    let input = screen.body(Stop::Input);
    assert_eq!(input.height, 4);
    let shown = render(&screen);
    let rows: Vec<&str> = shown.lines().collect();
    assert_eq!(rows[22], "last", "{shown}");
    assert_eq!(rows[19], "line", "{shown}");
}

/// The cursor drawn in the frame, which only the input line shows.
fn cursor(screen: &Screen) -> Option<(u16, u16)> {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    terminal.draw(|frame| crate::draw(frame, screen)).unwrap();
    let shown = terminal.backend().cursor_position();
    let visible = terminal.backend().cursor_visible();
    visible.then_some((shown.x, shown.y))
}

#[test]
fn the_cursor_shows_only_while_the_input_line_has_focus() {
    let mut screen = noted(80, 24);
    typed(&mut screen, "ab");
    assert_eq!(cursor(&screen), Some((4, 22)));
    jump(&mut screen, 'b');
    assert_eq!(cursor(&screen), None);
}

#[test]
fn word_keys_in_every_form_move_and_delete_by_word() {
    let mut screen = noted(80, 24);
    typed(&mut screen, "one two three");
    let forms = [
        meta('b'),
        alt(KeyCode::Left),
        ratatui::crossterm::event::KeyEvent::new(KeyCode::Left, KeyModifiers::SUPER),
        ratatui::crossterm::event::KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL),
    ];
    for form in forms {
        let mut s = noted(80, 24);
        typed(&mut s, "one two three");
        press(&mut s, &[form]);
        typed(&mut s, "X");
        assert_eq!(s.draft.text, "one two Xthree", "{form:?}");
    }
    press(&mut screen, &[alt(KeyCode::Backspace)]);
    assert_eq!(screen.draft.text, "one two ");
    press(&mut screen, &[meta('b'), meta('d')]);
    assert_eq!(screen.draft.text, "one  ");
    press(&mut screen, &[ctrl('a'), alt(KeyCode::Right)]);
    typed(&mut screen, "!");
    assert_eq!(screen.draft.text, "one!  ");
}

#[test]
fn a_paste_with_newlines_is_inserted_not_sent() {
    let mut screen = noted(80, 24);
    jump(&mut screen, 'b');
    screen.paste("first line\nsecond line");
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(screen.draft.text, "first line\nsecond line");
    let shown = render(&screen);
    assert!(shown.contains("› first line\nsecond line"), "{shown}");
}

#[test]
fn up_moves_between_rows_before_it_recalls_history() {
    let mut screen = noted(80, 24);
    typed(&mut screen, "sent");
    press(&mut screen, &[key(KeyCode::Enter)]);
    typed(&mut screen, "one");
    press(&mut screen, &[ctrl('j')]);
    typed(&mut screen, "two");
    press(&mut screen, &[key(KeyCode::Up)]);
    assert_eq!(screen.draft.text, "one\ntwo");
    press(&mut screen, &[key(KeyCode::Up)]);
    assert_eq!(screen.draft.text, "sent");
    press(&mut screen, &[meta('n')]);
    assert_eq!(screen.draft.text, "one\ntwo");
}
