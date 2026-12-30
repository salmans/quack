use host::Way;
use ratatui::crossterm::event::KeyCode;

use super::fixture::{batch, ctrl, key, press, render, screen, typed, view, walk};
use crate::board::Board;
use crate::call::Call;
use crate::conversation::Entry;
use crate::focus::{Focus, Mark, Verbs};
use crate::layout::{self, Stop};
use crate::screen::Screen;
use crate::{Intent, Keys, Reading, keymap};

fn run(screen: &mut Screen, line: &str) -> Vec<Intent> {
    typed(screen, line);
    assert_eq!(screen.draft.text, line);
    press(screen, &[key(KeyCode::Enter)])
}

fn noticed(screen: &Screen) -> String {
    match screen.conversation.entries().last() {
        Some(Entry::Notice(text) | Entry::Error(text)) => text.clone(),
        _ => String::new(),
    }
}

fn asked(line: &str) -> String {
    let mut screen = screen(120, 40, walk().build());
    assert_eq!(run(&mut screen, line), []);
    noticed(&screen)
}

fn chord(screen: &mut Screen, c: char) -> Vec<Intent> {
    press(screen, &[ctrl('x'), key(KeyCode::Char(c))])
}

#[test]
fn every_command_of_a_key_runs_and_none_goes_to_the_skill() {
    let each = keymap::ops().into_iter();
    for (op, style) in each.flat_map(|op| [(op, Keys::Emacs), (op, Keys::Vim)]) {
        let Call::Own(name, _) = op.call() else {
            continue;
        };
        let mut screen = screen(120, 40, walk().prose("notes", "Some notes.").build());
        screen.keys(style);
        screen.read(Reading::Both);
        let intents = run(&mut screen, &format!("/{name}"));
        let skill = intents.iter().any(|i| matches!(i, Intent::Command(_)));
        assert!(!skill, "/{name}: {intents:?}");
        assert!(!noticed(&screen).contains("There is no command"), "/{name}");
        assert_eq!(screen.draft.text, "", "/{name}");
        render(&screen);
        // Completion offers the command, and /shortcut knows its key.
        assert!(screen.commands.iter().any(|c| c.name == name), "/{name}");
        screen.home();
        assert_eq!(run(&mut screen, &format!("/shortcut {name}")), []);
        let said = noticed(&screen);
        match keymap::keys(style, op).first() {
            Some(key) => assert!(said.contains(&format!("/{name} is {key}")), "{said}"),
            None => assert!(
                said.contains(&format!("/{name} has no shortcut.")),
                "{said}"
            ),
        }
    }
}

#[test]
fn no_two_keys_have_the_same_command() {
    let mut names: Vec<&str> = keymap::ops()
        .into_iter()
        .filter_map(|op| match op.call() {
            Call::Own(name, _) | Call::Skill(name) => Some(name),
            Call::Keys => None,
        })
        .collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count);
}

#[test]
fn a_command_acts_on_the_pane_the_owner_was_last_in_as_its_key_does() {
    for (line, c) in [
        ("/zoom", '1'),
        ("/hide", '0'),
        ("/taller", '^'),
        ("/shorter", '-'),
    ] {
        let new = || {
            let mut screen = screen(120, 40, walk().prose("notes", "Some notes.").build());
            chord(&mut screen, 'b');
            screen
        };
        let (mut by_key, mut by_command) = (new(), new());
        let keyed = chord(&mut by_key, c);
        assert_eq!(run(&mut by_command, line), keyed, "{line}");
        assert_eq!(by_command.arrangement, by_key.arrangement, "{line}");
        assert_eq!(
            layout::zoomed(&by_command),
            layout::zoomed(&by_key),
            "{line}"
        );
    }
}

#[test]
fn zoom_zooms_on_a_pane_that_zooms_by_itself_and_again_ends_it() {
    let mut screen = screen(120, 40, walk().build());
    screen.zooming(&["batch".into()]);
    chord(&mut screen, 'b');
    run(&mut screen, "/zoom");
    assert_eq!(layout::zoomed(&screen), Some(Stop::Pane(1)));
    chord(&mut screen, '1');
    assert_eq!(layout::zoomed(&screen), None);
}

#[test]
fn a_remark_sent_forgets_the_pane_and_the_conversation_is_searched() {
    let mut screen = screen(120, 40, walk().build());
    chord(&mut screen, 'b');
    run(&mut screen, "/search the");
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(1));
    assert_eq!(screen.search.as_ref().unwrap().query, "the");
    press(&mut screen, &[key(KeyCode::Enter)]);
    typed(&mut screen, "And now?");
    press(&mut screen, &[key(KeyCode::Enter)]);
    run(&mut screen, "/search");
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Conversation);
}

#[test]
fn marking_attaching_and_copying_work_by_command() {
    let mut screen = screen(120, 40, view("s").code(4, 9).build());
    assert_eq!(run(&mut screen, "/attach"), []);
    assert!(noticed(&screen).contains("No lines are marked"));
    run(&mut screen, "/mark");
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: Mark::From(_),
            ..
        }
    ));
    press(&mut screen, &[ctrl('n')]);
    // Moving to the input line to type the command keeps the mark in the code pane.
    let copied = run(&mut screen, "/copy");
    assert!(matches!(&copied[..], [Intent::Copy(text)] if text.lines().count() == 2));
    run(&mut screen, "/mark");
    press(&mut screen, &[ctrl('n')]);
    run(&mut screen, "/attach");
    assert!(screen.draft.about.is_some());
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(run(&mut screen, "/copy"), []);
    assert!(noticed(&screen).contains("Nothing is marked"));
}

#[test]
fn pane_goes_to_a_pane_by_name_and_shows_a_hidden_one() {
    let mut screen = screen(120, 40, walk().items("marks", batch()).build());
    chord(&mut screen, 'b');
    chord(&mut screen, '0');
    run(&mut screen, "/pane bat");
    assert!(matches!(
        screen.focus,
        Focus::Items {
            verbs: Verbs::Closed,
            ..
        }
    ));
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(1));
    run(&mut screen, "/pane conv");
    assert_eq!(screen.focus, Focus::Conversation);
    assert_eq!(run(&mut screen, "/pane nowhere"), []);
    assert!(
        noticed(&screen).contains("batch, marks, conversation"),
        "{}",
        noticed(&screen)
    );
}

#[test]
fn bookmarks_are_gone_through_and_quack_is_quit_by_command() {
    let mut screen = screen(120, 40, walk().build());
    assert_eq!(run(&mut screen, "/next-bookmark"), [Intent::Hop(Way::Next)]);
    assert_eq!(
        run(&mut screen, "/previous-bookmark"),
        [Intent::Hop(Way::Previous)]
    );
    assert_eq!(run(&mut screen, "/quit"), [Intent::Quit]);
    assert_eq!(run(&mut screen, "/quit now"), []);
    assert!(noticed(&screen).contains("takes nothing after it"));
    // When the skill has a command of the same name, the skill's command runs.
    assert_eq!(run(&mut screen, "/next"), [Intent::Command("next".into())]);
}

#[test]
fn the_editors_commands_say_when_no_editor_follows() {
    for line in ["/region", "/code"] {
        assert!(asked(line).contains("No editor follows"), "{line}");
    }
    assert!(asked("/old-lines").contains("removed no lines"));
}

#[test]
fn shortcut_says_the_key_of_a_command_or_of_what_is_wanted_or_what_a_key_does() {
    assert_eq!(
        asked("/shortcut zoom"),
        "/zoom is C-x 1: it zooms on the focused pane, and again ends the zoom."
    );
    assert_eq!(asked("/shortcut /zoom"), asked("/shortcut zoom"));
    assert_eq!(asked("/shortcut plan"), "/plan has no shortcut.");
    assert_eq!(
        asked("/shortcut next bookmark"),
        "C-x ] goes to the next bookmark (/next-bookmark)."
    );
    assert!(asked("/shortcut C-x 0").starts_with("C-x 0 hides the focused pane"));
    assert!(asked("/shortcut fly away").starts_with("No shortcut is known"));
    assert!(asked("/shortcut").starts_with("Name a command"));
    // A command of the skill can have a key too.
    let mut back = screen(120, 40, walk().build());
    back.commands.push(host::Command {
        name: "back".into(),
        description: String::new(),
    });
    run(&mut back, "/shortcut back");
    assert!(
        noticed(&back).starts_with("/back is M-,:"),
        "{}",
        noticed(&back)
    );
}

#[test]
fn tab_completes_the_command_after_shortcut_and_the_pane_after_pane() {
    let mut screen = screen(120, 40, walk().build());
    for (typing, whole) in [
        ("/shortcut zo", "/shortcut zoom"),
        ("/pane ba", "/pane batch"),
        ("/zo", "/zoom"),
        ("/n", "/next"),
        ("/next-b", "/next-bookmark"),
    ] {
        typed(&mut screen, typing);
        press(&mut screen, &[key(KeyCode::Tab)]);
        assert_eq!(screen.draft.text, whole);
        press(&mut screen, &[ctrl('u')]);
    }
    assert!(matches!(screen.panes[1].board, Board::Items(_)));
}
