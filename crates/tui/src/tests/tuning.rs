//! The settings box: its rows, its values, its palette, and what it asks of the caller.

use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::style::Color;

use super::fixture::{key, render, screen, view};
use super::looks::drawn;
use crate::{Dial, Intent, Look, Screen, Swatch, Takes, Tint, Turn};

fn dial(name: &str, value: &str, takes: Takes) -> Dial {
    Dial {
        name: name.into(),
        value: (!value.is_empty()).then(|| value.to_owned()),
        otherwise: "sky blue".into(),
        source: "the config file".into(),
        about: format!("What {name} does."),
        takes,
    }
}

/// A box of three settings: a word, a text and a colour of 36.
fn tuned(width: u16, height: u16) -> Screen {
    let words = |words: [&str; 2]| words.map(String::from).to_vec();
    let palette = (0..36u8).map(|n| Swatch {
        text: format!("#0000{n:02x}"),
        tint: Tint::Rgb(0, 0, n),
    });
    let mut screen = screen(width, height, view("walk").code(43, 58).build());
    let dials = vec![
        dial("theme", "dark", Takes::Word(words(["dark", "light"]))),
        dial("model", "opus", Takes::Text(words(["haiku", "opus"]))),
        dial(
            "accent",
            "",
            Takes::Colour {
                now: Tint::Indexed(39),
                palette: palette.collect(),
            },
        ),
    ];
    screen.tune("settings", dials, None);
    screen
}

fn tune(name: &str, turn: Turn) -> Option<Intent> {
    Some(Intent::Tune(name.into(), turn))
}

fn press(screen: &mut Screen, codes: &[KeyCode]) -> Option<Intent> {
    codes
        .iter()
        .map(|code| screen.press(key(*code)))
        .last()
        .flatten()
}

#[test]
fn a_word_goes_round_and_a_text_is_typed_over_the_value_it_has() {
    use KeyCode::{Backspace, Char, Delete, Down, Enter, Esc, Left, Right};
    let mut screen = tuned(80, 24);
    for code in [Left, Right, Enter] {
        assert_eq!(
            press(&mut screen, &[code]),
            tune("theme", Turn::Keep("light".into()))
        );
    }
    assert_eq!(press(&mut screen, &[Delete]), tune("theme", Turn::Default));
    assert_eq!(
        press(&mut screen, &[Down, Enter, Backspace, Char('x'), Enter]),
        tune("model", Turn::Keep("opux".into()))
    );
    screen.untuned("That is no model.");
    let shown = render(&screen);
    assert!(
        shown.contains("› opux") && shown.contains("That is no model."),
        "{shown}"
    );
    assert_eq!(press(&mut screen, &[Esc]), None);
    assert!(render(&screen).contains("What model does."));
    assert_eq!(press(&mut screen, &[Esc]), None);
    assert!(!render(&screen).contains("─ settings"));
}

#[test]
fn a_colour_is_tried_as_the_owner_goes_over_it_and_kept_or_left() {
    use KeyCode::{Char, Down, Enter, Esc, Left, Right, Up};
    let mut screen = tuned(80, 24);
    press(&mut screen, &[Down, Down, Enter]);
    let at = |n: u8| format!("#0000{n:02x}");
    assert_eq!(
        press(&mut screen, &[Right]),
        tune("accent", Turn::Try(at(1)))
    );
    assert_eq!(
        press(&mut screen, &[Down]),
        tune("accent", Turn::Try(at(13)))
    );
    assert_eq!(press(&mut screen, &[Up]), tune("accent", Turn::Try(at(1))));
    assert_eq!(press(&mut screen, &[Left, Left]), None);
    assert_eq!(
        press(&mut screen, &[Enter]),
        tune("accent", Turn::Keep(at(0)))
    );
    let typed: Vec<KeyCode> = "#ffd700".chars().map(Char).chain([Enter]).collect();
    assert_eq!(
        press(&mut screen, &typed),
        tune("accent", Turn::Keep("#ffd700".into()))
    );
    assert_eq!(press(&mut screen, &[Esc]), tune("accent", Turn::Leave));
    screen.press(key(Enter));
    screen.paste("#010203\n");
    assert_eq!(
        press(&mut screen, &[Enter]),
        tune("accent", Turn::Keep("#010203".into()))
    );
}

#[test]
fn the_swatches_keep_their_own_colours_whatever_the_accent_and_a_click_tries_one() {
    use KeyCode::{Down, Enter};
    let mut screen = tuned(80, 24);
    screen.look(Look {
        accent: Tint::Rgb(9, 9, 9),
        ..Look::default()
    });
    press(&mut screen, &[Down, Down, Enter]);
    let buffer = drawn(&screen);
    let found = |colour: Color| {
        let cell = buffer.content.iter().position(|cell| cell.bg == colour);
        buffer.pos_of(cell.unwrap_or_else(|| panic!("{colour:?} is not drawn")))
    };
    found(Color::Indexed(39));
    let (column, row) = found(Color::Rgb(0, 0, 14));
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        screen.mouse(click),
        tune("accent", Turn::Try("#00000e".into()))
    );
    assert_eq!(
        screen.mouse(click),
        tune("accent", Turn::Keep("#00000e".into()))
    );
}

#[test]
fn the_box_fits_the_smallest_screen() {
    let mut screen = tuned(60, 16);
    press(&mut screen, &[KeyCode::Down, KeyCode::Down]);
    let shown = render(&screen);
    assert!(
        shown.contains("▸ accent") && shown.contains("What accent does."),
        "{shown}"
    );
}
