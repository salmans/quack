//! The Vim style of keys on a whole screen: a character is a key in a pane and typed in the input
//! line, and every key the screen names is the style's.

use ratatui::crossterm::event::KeyCode;

use super::fixture::{batch, ctrl, key, press, render, screen, snapshot, typed, view};
use crate::board::Board;
use crate::focus::{Focus, Mark};
use crate::screen::Screen;
use crate::{Intent, Keys};

fn plain(c: char) -> ratatui::crossterm::event::KeyEvent {
    key(KeyCode::Char(c))
}

/// A screen with the keys in Vim's style and the code pane in focus.
fn reading() -> Screen {
    let mut screen = screen(120, 40, view("s").code(4, 9).build());
    screen.keys(Keys::Vim);
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert!(
        matches!(screen.focus, Focus::Code { .. }),
        "{:?}",
        screen.focus
    );
    screen
}

fn cursor(screen: &Screen) -> usize {
    match &screen.panes[0].board {
        Board::Code(code) => code.cursor,
        Board::Items(_) | Board::Prose(_) => panic!("the first pane is the code"),
    }
}

fn hints(screen: &Screen) -> String {
    render(screen).lines().last().unwrap_or_default().to_owned()
}

#[test]
fn a_character_is_typed_in_the_input_line_and_a_key_in_a_pane() {
    let mut screen = screen(120, 40, view("s").code(4, 9).build());
    screen.keys(Keys::Vim);
    typed(&mut screen, "jk gg :/ G");
    assert_eq!(screen.draft.text, "jk gg :/ G");
    assert_eq!(screen.focus, Focus::Input);

    // Esc leaves for the pane last in, which before any is the conversation.
    press(&mut screen, &[key(KeyCode::Esc)]);
    assert_eq!(screen.focus, Focus::Conversation);
    press(&mut screen, &[plain('i'), key(KeyCode::Tab)]);
    let start = cursor(&screen);
    press(&mut screen, &[plain('j'), plain('j'), plain('k')]);
    assert_eq!(cursor(&screen), start + 1);
    // A character that is no key of the pane does nothing, and nothing reaches the input line.
    press(&mut screen, &[plain('x'), plain('Z')]);
    assert!(matches!(screen.focus, Focus::Code { .. }));
    assert_eq!(screen.draft.text, "jk gg :/ G");

    press(&mut screen, &[plain('i')]);
    assert_eq!(screen.focus, Focus::Input);
    typed(&mut screen, "!");
    assert_eq!(screen.draft.text, "jk gg :/ G!");
    press(&mut screen, &[key(KeyCode::Esc)]);
    assert!(
        matches!(screen.focus, Focus::Code { .. }),
        "{:?}",
        screen.focus
    );
}

#[test]
fn gg_and_g_go_to_the_ends_and_a_colon_starts_a_command() {
    let mut screen = reading();
    press(&mut screen, &[plain('G')]);
    let end = cursor(&screen);
    press(&mut screen, &[plain('g'), plain('g')]);
    assert!(cursor(&screen) < end);
    // A lead followed by a key that ends none of its chords is dropped.
    press(&mut screen, &[plain('g'), plain('x'), plain('G')]);
    assert_eq!(cursor(&screen), end);

    press(&mut screen, &[plain(':')]);
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(screen.draft.text, "/");
    typed(&mut screen, "zoom");
    assert_eq!(press(&mut screen, &[key(KeyCode::Enter)]), []);
    assert_eq!(screen.draft.text, "");
}

#[test]
fn a_slash_searches_and_n_goes_through_the_matches_once_the_search_has_ended() {
    let mut screen = reading();
    press(&mut screen, &[plain('/')]);
    typed(&mut screen, "fn ");
    assert!(screen.search.is_some());
    press(&mut screen, &[key(KeyCode::Enter)]);
    assert!(screen.search.is_none());
    let first = cursor(&screen);

    press(&mut screen, &[plain('n')]);
    let second = cursor(&screen);
    assert_ne!(second, first, "{}", render(&screen));
    assert!(screen.search.is_none(), "the search ends at each match");
    press(&mut screen, &[plain('N')]);
    assert_eq!(cursor(&screen), first);
    // While the text sought is typed, n is a character of it.
    press(&mut screen, &[plain('/')]);
    typed(&mut screen, "n");
    assert_eq!(screen.search.as_ref().map(|s| s.query.as_str()), Some("n"));
    press(&mut screen, &[key(KeyCode::Esc)]);
    assert_eq!(cursor(&screen), first);
}

#[test]
fn n_before_any_search_says_so() {
    let mut screen = reading();
    press(&mut screen, &[plain('n')]);
    assert!(render(&screen).contains("Nothing was sought yet."));
}

#[test]
fn v_marks_lines_and_y_copies_them() {
    let mut screen = reading();
    press(&mut screen, &[plain('v'), plain('j')]);
    assert!(matches!(
        screen.focus,
        Focus::Code {
            mark: Mark::From(_),
            ..
        }
    ));
    let copied = press(&mut screen, &[plain('y')]);
    assert!(
        matches!(&copied[..], [Intent::Copy(text)] if text.lines().count() == 2),
        "{copied:?}"
    );
}

#[test]
fn space_and_ctrl_w_lead_the_keys_that_arrange() {
    let mut screen = screen(
        200,
        40,
        view("s").code(4, 9).items("batch", batch()).build(),
    );
    screen.keys(Keys::Vim);
    press(&mut screen, &[key(KeyCode::Esc), plain(' ')]);
    let led = hints(&screen);
    assert!(led.contains("Space- "), "{led}");
    assert!(led.contains("Space B panes and keys"), "{led}");
    assert!(led.contains("Space key jump"), "{led}");
    press(&mut screen, &[plain('b')]);
    assert!(
        matches!(screen.focus, Focus::Items { .. }),
        "{:?}",
        screen.focus
    );
    let batch = screen.focus.clone();
    press(&mut screen, &[ctrl('w'), plain('w')]);
    assert_ne!(screen.focus, batch);
    press(&mut screen, &[ctrl('w'), plain('p')]);
    assert_eq!(screen.focus, batch);
    assert_eq!(
        press(&mut screen, &[plain(' '), plain('Q')]),
        [Intent::Quit]
    );
    // From the input line, where Space is typed, Ctrl-q quits.
    press(&mut screen, &[plain('i')]);
    assert_eq!(press(&mut screen, &[ctrl('q')]), [Intent::Quit]);
}

#[test]
fn the_screen_names_vims_keys_everywhere() {
    let mut screen = reading();
    let shown = render(&screen);
    assert!(!shown.contains("C-x"), "{shown}");
    assert!(!shown.contains("M-"), "{shown}");
    snapshot("vim-code-120x40", &shown);

    assert_eq!(press(&mut screen, &[plain(' '), plain('?')]), []);
    let help = render(&screen);
    assert!(
        help.contains("Keys are written as Vim's are said"),
        "{help}"
    );
    assert!(!help.contains("C-x"), "{help}");
    snapshot("vim-help-120x40", &help);

    screen.notice("{key next-bookmark} goes to the next bookmark.");
    screen.keys(Keys::Emacs);
    screen.notice("{key next-bookmark} goes to the next bookmark.");
    let notices = screen
        .conversation
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            crate::conversation::Entry::Notice(text) => Some(text.as_str()),
            _ => None,
        });
    let said = notices.collect::<Vec<_>>().join("\n");
    assert!(
        said.contains("Space ] goes to the next bookmark."),
        "{said}"
    );
    assert!(said.contains("C-x ] goes to the next bookmark."), "{said}");
}

#[test]
fn the_whole_help_names_no_emacs_key_in_vims_style() {
    let text = crate::help(&super::fixture::manifest(), Keys::Vim);
    for emacs in ["C-x", "C-g", "C-s", "M-.", "M-,", "RET", "M-w"] {
        assert!(!text.contains(emacs), "{emacs} in:\n{text}");
    }
    for vim in [
        "`Space 1`",
        "`gg`",
        "`Ctrl-w o`",
        "`Ctrl-o`",
        "`Esc`",
        "`n` and `N`",
    ] {
        assert!(text.contains(vim), "{vim} not in:\n{text}");
    }
    let emacs = crate::help(&super::fixture::manifest(), Keys::Emacs);
    assert!(
        emacs.contains("`C-x 1`") && !emacs.contains("Space 1"),
        "{emacs}"
    );
}

#[test]
fn changing_the_style_drops_half_a_chord_and_gives_the_commands_their_new_keys() {
    let mut screen = screen(120, 40, view("s").code(4, 9).build());
    press(&mut screen, &[ctrl('x')]);
    screen.keys(Keys::Vim);
    assert_eq!(press(&mut screen, &[ctrl('c')]), []);
    let zoom = screen.commands.iter().find(|c| c.name == "zoom").unwrap();
    assert!(zoom.description.contains("Space 1"), "{}", zoom.description);
}
