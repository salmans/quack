//! The question of an agent that waits for the owner's leave: how it is shown, and that only a
//! key, a command or a click meant for it answers it.

use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::fixture::{key, meta, render, screen, view};
use crate::{Answer, Intent, Question, Screen, Subject};

fn asked(folder: Option<&str>) -> Screen {
    let mut screen = screen(100, 30, view("walk").code(43, 58).build());
    screen.question(Some(Question {
        wants: "The agent asks to read".into(),
        what: Subject::Path("~/.cargo/registry/src/index/serde-1.0.0/src/lib.rs".into()),
        folder: folder.map(str::to_owned),
        more: 2,
    }));
    screen
}

fn typed(screen: &mut Screen, text: &str) -> Option<Intent> {
    for c in text.chars() {
        assert_eq!(screen.press(key(KeyCode::Char(c))), None);
    }
    screen.press(key(KeyCode::Enter))
}

fn click(screen: &mut Screen, what: &str) -> Option<Intent> {
    let shown = render(screen);
    let (row, line) = shown
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(what))
        .unwrap_or_else(|| panic!("{what} is not shown:\n{shown}"));
    let at = line.find(what).unwrap();
    screen.mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: u16::try_from(line[..at].chars().count()).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: KeyModifiers::NONE,
    })
}

#[test]
fn the_question_says_who_asks_for_what_and_every_answer_with_its_key() {
    let shown = render(&asked(Some("~/.cargo/registry/src/index/serde-1.0.0")));
    for said in [
        "The agent asks to read",
        "2 more after this",
        "serde-1.0.0/src/lib.rs",
        "M-1  allow this once",
        "M-2  allow ~/.cargo/registry/src/index/serde-1.0.0 while this session runs",
        "M-3  allow ~/.cargo/registry/src/index/serde-1.0.0 from now on",
        "M-0  do not allow it",
    ] {
        assert!(shown.contains(said), "{said} is not in\n{shown}");
    }
}

#[test]
fn a_key_a_command_and_a_click_each_answer() {
    for (c, command, shown, leave) in [
        ('1', "/allow", "allow this once", Answer::Once),
        (
            '2',
            "/allow-session",
            "while this session runs",
            Answer::Session,
        ),
        ('3', "/allow-always", "from now on", Answer::Always),
        ('0', "/deny", "do not allow it", Answer::No),
    ] {
        let mut screen = asked(Some("/dep"));
        let answer = Some(Intent::Answer(leave));
        assert_eq!(screen.press(meta(c)), answer);
        assert_eq!(typed(&mut screen, command), answer);
        assert_eq!(click(&mut screen, shown), answer);
    }
}

#[test]
fn typing_goes_to_the_input_line_and_answers_nothing() {
    let mut screen = asked(Some("/dep"));
    let said = typed(&mut screen, "y 1 2 3");
    assert!(matches!(said, Some(Intent::Say(remark)) if remark.text == "y 1 2 3"));
    assert_eq!(click(&mut screen, "serde-1.0.0/src/lib.rs"), None);
}

#[test]
fn a_directory_too_wide_is_not_offered_and_the_box_goes_with_the_question() {
    let mut screen = asked(None);
    let shown = render(&screen);
    assert!(!shown.contains("M-2") && !shown.contains("M-3"), "{shown}");
    assert_eq!(screen.press(meta('2')), None);
    assert!(render(&screen).contains("given once only"));
    assert_eq!(
        click(&mut screen, "do not allow it"),
        Some(Intent::Answer(Answer::No))
    );
    screen.question(None);
    assert!(!render(&screen).contains("asks to read"));
    assert_eq!(typed(&mut screen, "/allow"), None);
    assert!(render(&screen).contains("No agent waits for your leave."));
}

#[test]
fn a_long_path_keeps_its_end_on_a_narrow_screen() {
    let mut screen = asked(Some("/dep"));
    screen.question(Some(Question {
        wants: "The agent asks to read".into(),
        what: Subject::Path(format!("/{}src/lib.rs", "deep/".repeat(20))),
        folder: None,
        more: 0,
    }));
    screen.resize(60, 24);
    let shown = render(&screen);
    let kept = shown.contains("│ …") && shown.contains("/src/lib.rs │");
    assert!(kept, "{shown}");
}

#[test]
fn an_address_is_shown_to_its_last_character_or_cannot_be_agreed_to() {
    let mut screen = screen(80, 24, view("walk").code(43, 58).build());
    let address = format!("https://a.org/{}END", "0123456789".repeat(40));
    screen.question(Some(Question {
        wants: "The agent asks to open a page".into(),
        what: Subject::Whole(address.clone()),
        folder: None,
        more: 0,
    }));
    let shown = render(&screen);
    let rows = shown.lines().filter_map(|row| row.strip_prefix("│ "));
    let joined: String = rows
        .map(|row| row.trim_end_matches('│').trim_end())
        .collect();
    assert!(joined.contains(&address), "{shown}");
    assert!(
        shown.contains("M-1  allow this once") && !shown.contains("M-2"),
        "{shown}"
    );
    assert_eq!(
        click(&mut screen, "allow this once"),
        Some(Intent::Answer(Answer::Once))
    );
    assert_eq!(screen.press(meta('1')), Some(Intent::Answer(Answer::Once)));

    screen.question(Some(Question {
        wants: "The agent asks to search the web for".into(),
        what: Subject::Whole("型".repeat(300)),
        folder: None,
        more: 0,
    }));
    screen.resize(60, 16);
    let shown = render(&screen);
    assert!(
        shown.contains("larger") && !shown.contains("M-1  allow"),
        "{shown}"
    );
    assert_eq!(screen.press(meta('1')), None);
    assert_eq!(typed(&mut screen, "/allow"), None);
    assert_eq!(screen.press(meta('0')), Some(Intent::Answer(Answer::No)));
}
