use host::Remark;
use ratatui::crossterm::event::KeyCode;

use super::fixture::{PATH, ctrl, key, planned, press, render, screen, snapshot, view, walk};
use super::looks::drawn;
use crate::Screen;

/// The walk with a short exchange: a remark about two lines, a tool line, and a streamed reply.
pub(super) fn talked(width: u16, height: u16) -> Screen {
    let mut screen = screen(width, height, walk().prose("plan", PLAN).build());
    screen.said(Remark {
        text: "why does advance return None here?".to_string(),
        about: Some(host::Span {
            path: PATH.to_string(),
            first: 52,
            last: 57,
        }),
    });
    screen.busy();
    screen.tool("Read src/walk.rs:43-58");
    screen.stream("Because the plan is exhausted: ");
    screen.stream("the last section has no next piece, so the caller ends the walk.");
    screen
}

/// Three turns: a remark about lines with a short reply, `/begin` with a burst of tools, and a
/// question whose long reply is still streaming, followed with its remark pinned.
pub(super) fn turns(width: u16, height: u16) -> Screen {
    let mut screen = screen(width, height, walk().prose("plan", PLAN).build());
    screen.model("claude-haiku-5-5");
    screen.notice("Session 5534565d has started. Tell the agent below what to look at.");
    screen.said(Remark {
        text: "what is advance for?".to_string(),
        about: Some(host::Span {
            path: PATH.to_string(),
            first: 43,
            last: 58,
        }),
    });
    screen.busy();
    screen.stream("It moves the cursor to the next piece of the walk.");
    screen.idle();
    screen
        .conversation
        .open(crate::conversation::Opener::Command("begin".into()));
    screen.busy();
    for n in 0..6 {
        screen.tool(&format!("Read src/walk.rs:{}-{}", 10 * n + 1, 10 * n + 9));
    }
    screen.stream("The walk begins with the plan's first part.");
    screen.idle();
    screen.said(Remark {
        text: "and what happens when the last section has no pieces left?".to_string(),
        about: None,
    });
    screen.busy();
    let reply = [
        "It returns `None`, and the caller ends the walk there.",
        "Each section is checked in turn: a section with a next piece gives that piece, and one without moves on to the next section's first piece.",
        "So an empty section in the middle is skipped, but an empty **last** section ends the walk at once, which is the case F1 records.",
        "A test with an empty last section would have caught it, and one with two empty sections in a row would show that the skip goes on.",
        "Both belong beside the existing tests of advance, which cover only sections with pieces.",
        "The fix is to look past empty sections until one has a piece or none are left. ",
    ];
    for (n, paragraph) in reply.iter().enumerate() {
        if n > 0 {
            screen.streamed();
        }
        screen.stream(paragraph);
    }
    screen
}

#[test]
fn three_turns_at_80x24() {
    snapshot("turns-80x24", &render(&turns(80, 24)));
}

#[test]
fn three_turns_at_200x60() {
    snapshot("turns-200x60", &render(&turns(200, 60)));
}

#[test]
fn the_long_reply_scrolls_beneath_its_pinned_remark() {
    let shown = render(&turns(80, 24));
    let rows: Vec<&str> = shown.lines().collect();
    assert!(rows[16].starts_with("▌ and what happens when"), "{shown}");
    assert!(!shown.contains("what is advance for?"), "{shown}");
}

const PLAN: &str = "1. Plan and Cursor (done)\n2. Plan::advance (here)\n3. Coverage";

#[test]
fn the_walk_at_80x24() {
    snapshot("walk-80x24", &render(&talked(80, 24)));
}

#[test]
fn the_walk_at_200x60() {
    snapshot("walk-200x60", &render(&talked(200, 60)));
}

/// A turn with built-in tool lines, two blocks of text with inline code and bold, and a remark
/// waiting behind the turn; at 24 rows the conversation's five rows start below the tool lines.
#[test]
fn the_conversation_at_80x24() {
    let mut screen = screen(80, 24, walk().prose("plan", PLAN).build());
    screen.said(Remark {
        text: "what does advance do at the end?".to_string(),
        about: None,
    });
    screen.busy();
    screen.tool("Grep \"fn advance\" in src");
    screen.tool("Read src/walk.rs:43-58");
    screen.stream("It returns `None` once the **last** section ");
    screen.stream("has no next piece.");
    screen.streamed();
    screen.stream("The caller ends the walk on `None`.");
    screen.wait(Remark {
        text: "and if a section is empty?".to_string(),
        about: None,
    });
    snapshot("talk-80x24", &render(&screen));
    let (rows, _, _) = screen.talk();
    let rows: Vec<String> = rows.lines.iter().map(ToString::to_string).collect();
    assert_eq!(rows[1], r#"  · Grep "fn advance" in src"#);
}

#[test]
fn a_long_plan_at_80x24() {
    snapshot("plan-80x24", &render(&screen(80, 24, planned(7))));
}

#[test]
fn a_long_plan_at_200x60() {
    snapshot("plan-200x60", &render(&screen(200, 60, planned(7))));
}

#[test]
fn a_long_plan_leaves_the_batch_on_screen_at_80x24() {
    let shown = render(&screen(80, 24, planned(7)));
    assert!(shown.contains("│ [b] batch"), "{shown}");
    assert!(shown.contains("? F1 advance"), "{shown}");
}

#[test]
fn the_part_of_the_current_file_stays_above_it_when_the_pane_is_short() {
    let shown = render(&screen(80, 24, planned(7)));
    let rows: Vec<&str> = shown.lines().collect();
    assert!(rows[2].contains("│ • 2. the review skill"), "{shown}");
    assert!(rows[3].ends_with("│▸  ? tools.rs"), "{shown}");
}

#[test]
fn files_sit_indented_under_their_part() {
    let shown = render(&screen(200, 60, planned(7)));
    assert!(shown.contains("│ • 2. the review skill"), "{shown}");
    assert!(shown.contains("│   ✓ view.rs"), "{shown}");
    assert!(shown.contains("│▸  ? tools.rs"), "{shown}");
    // A part the walk is not in, and what is left out, keep their files folded under them.
    assert!(!shown.contains("walker.wit"), "{shown}");
    assert!(shown.contains("│ – Left out"), "{shown}");
    assert!(!shown.contains("Cargo.lock and the bindings"), "{shown}");
}

#[test]
fn too_small_says_so() {
    let shown = render(&screen(50, 12, walk().build()));
    assert!(shown.contains("The terminal must be at least 60x16 for quack."));
}

#[test]
fn the_status_line_is_the_top_row() {
    let shown = render(&screen(80, 24, walk().build()));
    assert!(
        shown
            .lines()
            .next()
            .unwrap()
            .contains("walk · piece 3 of 9")
    );
}

#[test]
fn a_status_line_too_long_for_the_terminal_ends_at_a_word_with_an_ellipsis() {
    let long =
        "part 2/3 · file 7/12 · piece 2 · batch: 2 adopted, 1 open, 1 aside · the review skill";
    let shown = render(&screen(80, 24, view(long).code(43, 58).build()));
    let top = shown.lines().next().unwrap();
    assert_eq!(
        top.trim_end(),
        " part 2/3 · file 7/12 · piece 2 · batch: 2 adopted, 1 open, 1 aside…      ready"
    );
}

#[test]
fn gauges_take_the_place_of_the_status_sentence_which_the_pane_list_still_says() {
    let mut screen = screen(80, 24, planned(7));
    let shown = render(&screen);
    let top = shown.lines().next().unwrap();
    assert_eq!(
        top.trim_end(),
        " ▰▰▰▰▰▰▱▱▱▱▱▱ 6/12   ◆◆◇ standard   ✓2 ?1                                 ready"
    );
    press(&mut screen, &[ctrl('x'), ctrl('b')]);
    let shown = render(&screen);
    assert!(
        shown.contains("│ part 2/3 · file 7/12 · piece 2"),
        "{shown}"
    );
}

#[test]
fn the_selected_item_shows_its_detail() {
    let mut screen = screen(80, 24, walk().build());
    let before = render(&screen);
    assert!(before.contains("advance moves to the"));
    press(
        &mut screen,
        &[key(KeyCode::Tab), key(KeyCode::Tab), ctrl('n')],
    );
    let after = render(&screen);
    assert!(!after.contains("advance moves to the"));
    assert!(after.contains("last - first + 1 on"), "{after}");
}

#[test]
fn the_hint_line_shows_the_focused_panes_keys() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab)]);
    let shown = render(&screen);
    let hint = shown.lines().last().unwrap();
    assert!(hint.starts_with(" piece  C-SPC mark  RET ask"), "{hint}");
    assert!(hint.ends_with("Tab pane  C-x more"), "{hint}");
}

#[test]
fn a_file_not_yet_loaded_says_so() {
    let mut screen = Screen::new(&super::fixture::manifest(), 80, 24);
    screen.show(view("opening").code(1, 3).build());
    assert!(render(&screen).contains("src/walk.rs is loading."));
}

#[test]
fn an_empty_items_pane_says_so_in_a_sentence() {
    let screen = screen(80, 24, view("opening").items("batch", Vec::new()).build());
    assert!(render(&screen).contains("There is nothing here yet."));
}

#[test]
fn the_empty_input_line_invites_a_question_in_a_sentence() {
    let screen = screen(80, 24, walk().build());
    assert!(render(&screen).contains("› Ask about the code, or type / for a command."));
}

#[test]
fn prose_alone_takes_the_main_column() {
    let mut screen = screen(80, 24, view("opening").prose("plan", PLAN).build());
    screen.said(Remark {
        text: "Plan the walk.".to_string(),
        about: None,
    });
    let shown = render(&screen);
    assert!(
        shown
            .lines()
            .nth(2)
            .unwrap()
            .contains("1. Plan and Cursor (done)")
    );
}

#[test]
fn after_ctrl_x_the_hint_line_offers_its_chords() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[ctrl('x')]);
    let shown = render(&screen);
    let hint = shown.lines().last().unwrap();
    assert!(hint.starts_with(" input  C-x-"), "{hint}");
    assert!(hint.contains("C-x C-c quit"), "{hint}");
    assert!(!hint.contains("send"), "{hint}");
}

#[test]
fn the_input_has_a_border_that_is_lit_while_it_has_focus() {
    for ((width, height), up, border) in [((80, 24), 3, "─"), ((200, 60), 4, "╭")] {
        let mut screen = screen(width, height, walk().build());
        let corner = |screen: &Screen| drawn(screen)[(0, height - up)].clone();
        let lit = corner(&screen);
        assert_eq!(lit.symbol(), border);
        press(&mut screen, &[key(KeyCode::Tab)]);
        let quiet = corner(&screen);
        assert_eq!(quiet.symbol(), border);
        assert_ne!(lit.style(), quiet.style());
    }
}

#[test]
fn a_long_title_leaves_room_for_its_note() {
    let shown = render(&screen(80, 24, walk().build()));
    assert!(shown.lines().nth(1).unwrap().contains("43-55 of 90"));
}

/// The walk read in the owner's editor: the code pane hidden, its place on the status line.
pub(super) fn followed(width: u16, height: u16) -> Screen {
    let mut screen = talked(width, height);
    screen.read(crate::Reading::Editor);
    screen
}

#[test]
fn the_walk_read_in_the_editor_at_80x24() {
    snapshot("followed-80x24", &render(&followed(80, 24)));
}

#[test]
fn the_walk_read_in_the_editor_at_200x60() {
    snapshot("followed-200x60", &render(&followed(200, 60)));
}

#[test]
fn a_hidden_code_pane_leaves_its_place_on_the_status_line() {
    let shown = render(&followed(80, 24));
    let top = shown.lines().next().unwrap();
    assert!(top.ends_with("src/walk.rs:43-58  ⠋ replying · 0s"), "{top}");
    assert!(!shown.contains("pub fn advance"), "{shown}");
}

#[test]
fn the_code_pane_shown_beside_the_editor_is_drawn_as_usual() {
    let mut screen = talked(80, 24);
    screen.read(crate::Reading::Both);
    assert!(render(&screen).contains("pub fn advance"));
    press(&mut screen, &[ctrl('x')]);
    let shown = render(&screen);
    let hint = shown.lines().last().unwrap();
    assert!(hint.contains("C-x p code"), "{hint}");
}

#[test]
fn a_view_without_code_is_placed_as_usual_while_the_editor_follows() {
    let plan = view("opening")
        .items("plan", super::fixture::plan(1))
        .build();
    let mut plain = screen(80, 24, plan);
    let before = render(&plain);
    plain.read(crate::Reading::Editor);
    let after = render(&plain);
    let panes = |shown: &str| {
        let rows = shown.lines().skip(1).take(17);
        rows.collect::<Vec<_>>().join("\n")
    };
    assert_eq!(panes(&after), panes(&before));
}

#[test]
fn a_part_shows_its_files_only_while_the_walk_or_the_selection_is_in_it() {
    let mut screen = screen(200, 60, planned(7));
    let shown = render(&screen);
    assert!(shown.contains("? tools.rs"), "{shown}");
    assert!(!shown.contains("board.rs"), "{shown}");
    // Selecting a file of another part by its number opens that part beside the walk's.
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('l'))]);
    for digit in ['1', '0'] {
        press(&mut screen, &[key(KeyCode::Char(digit))]);
    }
    let shown = render(&screen);
    assert!(shown.contains("board.rs"), "{shown}");
    assert!(shown.contains("? tools.rs"), "{shown}");
    assert!(!shown.contains("walker.wit"), "{shown}");
}

#[test]
fn a_part_whose_last_file_is_walked_is_said_done_once() {
    let mut screen = screen(200, 60, planned(9));
    assert!(!render(&screen).contains("Done:"));
    screen.show(planned(10));
    let shown = render(&screen);
    assert!(shown.contains("Done: 2. the review skill."), "{shown}");
    screen.show(planned(11));
    assert_eq!(render(&screen).matches("Done:").count(), 1);
}

#[test]
fn a_file_longer_than_its_pane_has_a_map_of_its_places_beside_it() {
    let shown = render(&screen(80, 24, planned(7)));
    let rows: Vec<&str> = shown.lines().collect();
    // Lines 43 to 58 of 90 are the place in hand, in a pane of 14 rows.
    assert!(rows[8].contains("◆│"), "{shown}");
    assert!(rows[2].contains("  │"), "{shown}");
    // A file that fits its pane has none.
    let short = view("walk").code(1, 3).build();
    let mut fits = Screen::new(&super::fixture::manifest(), 80, 24);
    fits.load(PATH, &["a".to_string(), "b".to_string(), "c".to_string()]);
    fits.show(short);
    assert!(!render(&fits).contains('◆'));
}
