use host::{Item, Pick, Remark, Span};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::fixture::{PATH, batch, ctrl, key, meta, press, screen, typed, view, walk};
use crate::board::Board;
use crate::focus::Focus;
use crate::{Intent, Screen};

fn span(first: u32, last: u32) -> Span {
    Span {
        path: PATH.to_string(),
        first,
        last,
    }
}

#[test]
fn enter_says_the_typed_line() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "why None?");
    let intents = press(&mut screen, &[key(KeyCode::Enter)]);
    let remark = Remark {
        text: "why None?".to_string(),
        about: None,
    };
    assert_eq!(intents, [Intent::Say(remark)]);
    assert!(screen.draft.text.is_empty());
}

#[test]
fn an_empty_line_says_nothing() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "  ");
    assert!(press(&mut screen, &[key(KeyCode::Enter)]).is_empty());
}

#[test]
fn marked_lines_attach_to_the_next_remark() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl(' ')]);
    press(&mut screen, &[ctrl('n'), ctrl('n'), key(KeyCode::Enter)]);
    assert_eq!(screen.focus, Focus::Input);
    typed(&mut screen, "and these?");
    let intents = press(&mut screen, &[key(KeyCode::Enter)]);
    let remark = Remark {
        text: "and these?".to_string(),
        about: Some(span(43, 45)),
    };
    assert_eq!(intents, [Intent::Say(remark)]);
    assert_eq!(screen.draft.about, None);
}

#[test]
fn marking_upwards_orders_the_span() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl(' '), ctrl('p')]);
    press(&mut screen, &[key(KeyCode::Enter)]);
    assert_eq!(screen.draft.about, Some(span(42, 43)));
}

#[test]
fn cancel_drops_a_mark_in_progress() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab), ctrl(' '), ctrl('g')]);
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: crate::focus::Mark::Off,
            ..
        }
    ));
    press(&mut screen, &[key(KeyCode::Enter)]);
    assert_eq!(screen.draft.about, None);
}

#[test]
fn ctrl_x_ctrl_f_opens_the_cursor_line_in_the_editor() {
    let mut screen = screen(80, 24, walk().build());
    let intents = press(
        &mut screen,
        &[key(KeyCode::Tab), ctrl('n'), ctrl('x'), ctrl('f')],
    );
    assert_eq!(intents, [Intent::Edit(span(44, 44))]);
}

#[test]
fn a_verb_applies_to_the_selected_item() {
    let mut screen = screen(80, 24, walk().build());
    press(
        &mut screen,
        &[key(KeyCode::Tab), key(KeyCode::Tab), ctrl('n')],
    );
    let intents = press(
        &mut screen,
        &[key(KeyCode::Enter), ctrl('f'), key(KeyCode::Enter)],
    );
    let pick = Pick {
        pane: "batch".to_string(),
        item: "F2".to_string(),
        verb: "reject".to_string(),
    };
    assert_eq!(intents, [Intent::Pick(pick)]);
}

#[test]
fn the_verb_choice_stops_at_the_last_verb() {
    let mut screen = screen(80, 24, walk().build());
    press(
        &mut screen,
        &[key(KeyCode::Tab), key(KeyCode::Tab), key(KeyCode::Enter)],
    );
    let intents = press(
        &mut screen,
        &[ctrl('f'), ctrl('f'), ctrl('f'), key(KeyCode::Enter)],
    );
    assert!(matches!(&intents[..], [Intent::Pick(p)] if p.verb == "reject"));
}

#[test]
fn the_selection_follows_its_item_when_the_view_changes() {
    let mut screen = screen(80, 24, walk().build());
    press(
        &mut screen,
        &[key(KeyCode::Tab), key(KeyCode::Tab), ctrl('n'), ctrl('n')],
    );
    let mut reordered = batch();
    reordered.reverse();
    screen.show(view("walk").code(43, 58).items("batch", reordered).build());
    let intents = press(&mut screen, &[key(KeyCode::Enter), key(KeyCode::Enter)]);
    assert!(matches!(&intents[..], [Intent::Pick(p)] if p.item == "F3"));
}

#[test]
fn focus_returns_to_the_input_when_its_pane_goes() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab), key(KeyCode::Tab)]);
    assert!(matches!(screen.focus, Focus::Items { .. }));
    screen.show(view("walk").code(43, 58).build());
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn tab_visits_code_items_conversation_and_input() {
    let mut screen = screen(80, 24, walk().build());
    let mut seen = Vec::new();
    for _ in 0..4 {
        press(&mut screen, &[key(KeyCode::Tab)]);
        seen.push(std::mem::discriminant(&screen.focus));
    }
    let expected = [
        Focus::Code {
            pane: crate::board::PaneId("piece".to_string()),
            mark: crate::focus::Mark::Off,
        },
        Focus::Items {
            pane: crate::board::PaneId("batch".to_string()),
            verbs: crate::focus::Verbs::Closed,
        },
        Focus::Conversation,
        Focus::Input,
    ]
    .map(|f| std::mem::discriminant(&f));
    assert_eq!(seen, expected);
}

#[test]
fn a_known_command_runs() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "/next");
    let intents = press(&mut screen, &[key(KeyCode::Enter)]);
    assert_eq!(intents, [Intent::Command("next".to_string())]);
}

#[test]
fn a_command_carries_its_arguments() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "/place 2 \"the cursor\" ");
    let intents = press(&mut screen, &[key(KeyCode::Enter)]);
    assert_eq!(
        intents,
        [Intent::Command("place 2 \"the cursor\"".to_string())]
    );
}

#[test]
fn an_unknown_command_is_an_error_not_an_intent() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "/nope");
    assert!(press(&mut screen, &[key(KeyCode::Enter)]).is_empty());
    assert_eq!(screen.draft.text, "/nope");
    assert!(matches!(
        screen.conversation.entries().last(),
        Some(crate::conversation::Entry::Error(e))
            if e == "There is no command /nope. The commands are /next, /plan, /place, /help."
    ));
}

#[test]
fn a_bare_slash_asks_for_a_command() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "/");
    assert!(press(&mut screen, &[key(KeyCode::Enter)]).is_empty());
    assert!(matches!(
        screen.conversation.entries().last(),
        Some(crate::conversation::Entry::Error(e))
            if e == "Type a command after the slash. The commands are /next, /plan, /place, /help."
    ));
}

#[test]
fn tab_completes_a_command_name() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "/n");
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert_eq!(screen.draft.text, "/next");
    assert_eq!(screen.focus, Focus::Input);
}

#[test]
fn up_recalls_the_last_line() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "first");
    press(&mut screen, &[key(KeyCode::Enter), key(KeyCode::Up)]);
    assert_eq!(screen.draft.text, "first");
}

#[test]
fn ctrl_x_ctrl_c_quits() {
    let mut screen = screen(80, 24, walk().build());
    assert_eq!(press(&mut screen, &[ctrl('x'), ctrl('c')]), [Intent::Quit]);
}

#[test]
fn ctrl_x_then_another_key_does_nothing() {
    let mut screen = screen(80, 24, walk().build());
    assert!(press(&mut screen, &[ctrl('x'), key(KeyCode::Char('a'))]).is_empty());
    assert!(screen.draft.text.is_empty());
}

#[test]
fn ctrl_c_interrupts_only_while_busy() {
    let mut screen = screen(80, 24, walk().build());
    assert!(press(&mut screen, &[ctrl('c')]).is_empty());
    screen.busy();
    assert_eq!(press(&mut screen, &[ctrl('c')]), [Intent::Interrupt]);
}

#[test]
fn key_releases_are_ignored() {
    let mut screen = screen(80, 24, walk().build());
    let release = KeyEvent::new_with_kind(
        KeyCode::Char('a'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    );
    screen.press(release);
    assert!(screen.draft.text.is_empty());
}

#[test]
fn the_editor_keys_work_only_while_the_code_is_read_in_the_editor() {
    let mut screen = screen(80, 24, walk().build());
    let pane = [ctrl('x'), key(KeyCode::Char('p'))];
    let selection = [ctrl('x'), key(KeyCode::Char('a'))];
    assert!(press(&mut screen, &pane).is_empty());
    assert!(press(&mut screen, &selection).is_empty());
    assert!(screen.draft.text.is_empty(), "{:?}", screen.draft.text);
    screen.read(crate::Reading::Editor);
    assert_eq!(press(&mut screen, &pane), [Intent::Toggle]);
    assert_eq!(press(&mut screen, &selection), [Intent::Selection]);
}

#[test]
fn tab_skips_a_hidden_code_pane_and_focus_leaves_it() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert!(matches!(screen.focus, Focus::Code { .. }));
    screen.read(crate::Reading::Editor);
    assert_eq!(screen.focus, Focus::Input);
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert!(
        matches!(screen.focus, Focus::Items { .. }),
        "{:?}",
        screen.focus
    );
}

#[test]
fn lines_selected_in_the_editor_attach_like_marked_ones() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab)]);
    screen.attach(span(50, 52));
    assert_eq!(screen.focus, Focus::Input);
    typed(&mut screen, "why?");
    let intents = press(&mut screen, &[key(KeyCode::Enter)]);
    let remark = Remark {
        text: "why?".to_string(),
        about: Some(span(50, 52)),
    };
    assert_eq!(intents, [Intent::Say(remark)]);
}

/// A screen focused on a batch of findings numbered 1 to `count`.
fn numbered(count: usize) -> Screen {
    let items: Vec<Item> = (1..=count)
        .map(|n| Item {
            id: n.to_string(),
            label: format!("{n}. finding"),
            ..batch().remove(0)
        })
        .collect();
    let mut screen = screen(80, 24, view("walk").items("batch", items).build());
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert!(matches!(screen.focus, Focus::Items { .. }));
    screen
}

fn chosen(screen: &Screen) -> String {
    let Board::Items(items) = &screen.panes[0].board else {
        panic!("the pane is a list");
    };
    items.current().unwrap().id.clone()
}

#[test]
fn digits_typed_in_an_items_pane_select_the_item_of_that_number() {
    let mut screen = numbered(14);
    typed(&mut screen, "3");
    assert_eq!(chosen(&screen), "3");
    // A second digit makes a longer number when an item has it.
    typed(&mut screen, "12");
    assert_eq!(chosen(&screen), "12");
    // When none has it, the digit starts a new number.
    typed(&mut screen, "9");
    assert_eq!(chosen(&screen), "9");
    // The verbs of the item left close.
    press(&mut screen, &[key(KeyCode::Enter)]);
    typed(&mut screen, "2");
    assert_eq!(chosen(&screen), "2");
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: crate::focus::Verbs::Closed,
            ..
        }
    ));
    typed(&mut screen, "9");
    // A digit no item answers to leaves the selection, and nothing reaches the input line.
    typed(&mut screen, "0");
    assert_eq!(chosen(&screen), "9");
    assert!(screen.draft.text.is_empty());
    assert!(matches!(screen.focus, Focus::Items { .. }));
}

#[test]
fn another_key_between_two_digits_starts_the_number_again() {
    let mut screen = numbered(14);
    typed(&mut screen, "1");
    press(&mut screen, &[ctrl('n')]);
    assert_eq!(chosen(&screen), "2");
    typed(&mut screen, "4");
    assert_eq!(chosen(&screen), "4");
}

#[test]
fn a_digit_typed_outside_an_items_pane_goes_to_the_input_line() {
    let mut screen = screen(80, 24, walk().build());
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert!(matches!(screen.focus, Focus::Code { .. }));
    typed(&mut screen, "3");
    assert_eq!(screen.draft.text, "3");
}

#[test]
fn a_region_of_the_input_line_is_copied_or_killed_and_the_clipboard_is_yanked() {
    let mut screen = screen(80, 24, walk().build());
    typed(&mut screen, "one two three");
    // Mark at the end, back two words: the region is "two three".
    press(&mut screen, &[ctrl(' '), meta('b'), meta('b')]);
    assert_eq!(
        press(&mut screen, &[meta('w')]),
        [Intent::Copy("two three".into())]
    );
    assert_eq!(screen.draft.text, "one two three");
    // Copying drops the mark, so C-w is again the word before the cursor.
    assert_eq!(
        press(&mut screen, &[ctrl('w')]),
        [Intent::Copy("one ".into())]
    );
    assert_eq!(screen.draft.text, "two three");
    press(&mut screen, &[ctrl(' '), ctrl('e')]);
    assert_eq!(
        press(&mut screen, &[ctrl('w')]),
        [Intent::Copy("two three".into())]
    );
    assert!(screen.draft.text.is_empty());
    assert_eq!(press(&mut screen, &[ctrl('y')]), [Intent::Yank]);
    screen.paste("two three");
    assert_eq!(screen.draft.text, "two three");
    // What a kill deletes goes to the clipboard; a kill of nothing does not.
    press(&mut screen, &[ctrl('a')]);
    assert_eq!(
        press(&mut screen, &[ctrl('k')]),
        [Intent::Copy("two three".into())]
    );
    assert_eq!(press(&mut screen, &[ctrl('k')]), []);
}

#[test]
fn marked_lines_of_code_an_item_and_a_prose_pane_are_copied_with_the_same_key() {
    let mut screen = screen(
        80,
        24,
        walk().prose("notes", "Keep the walk short.").build(),
    );
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert!(matches!(screen.focus, Focus::Code { .. }));
    assert_eq!(press(&mut screen, &[meta('w')]), []);
    let copied = press(&mut screen, &[ctrl(' '), ctrl('n'), meta('w')]);
    let [Intent::Copy(lines)] = &copied[..] else {
        panic!("{copied:?}");
    };
    assert_eq!(lines.lines().count(), 2, "{lines}");
    assert!(lines.starts_with("    pub fn advance("), "{lines}");
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: crate::focus::Mark::Off,
            ..
        }
    ));
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('b'))]);
    assert_eq!(
        press(&mut screen, &[meta('w')]),
        [Intent::Copy(
            "F1 advance skips empty sections\nadvance moves to the next section even when it has \
             no pieces."
                .into()
        )]
    );
    press(&mut screen, &[ctrl('x'), key(KeyCode::Char('n'))]);
    assert_eq!(
        press(&mut screen, &[meta('w')]),
        [Intent::Copy("Keep the walk short.".into())]
    );
}
