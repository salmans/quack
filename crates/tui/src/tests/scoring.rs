//! The scores of items: how a row shows one, the keys that change it, and how an item that lands
//! quacks.

use host::{Item, Pick, Score, Tone};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::KeyCode;

use super::fixture::{ctrl, finding, key, press, render, screen, snapshot, typed, view};
use crate::board::{Board, Items};
use crate::conversation::Entry;
use crate::style::{Duck, Look, Role, quack};
use crate::{Intent, Motion, Screen, draw};

const SCALE: [Score; 5] = [
    Score::Optional,
    Score::Minor,
    Score::ShouldFix,
    Score::Important,
    Score::MustFix,
];

fn scored(id: &str, label: &str, score: Score) -> Item {
    Item {
        score: Some(score),
        verbs: ["adopt", "louder", "softer"].map(String::from).to_vec(),
        ..finding(id, label, Tone::Plain, &["Score: a write is lost"])
    }
}

/// A batch of one finding at each score, the loudest first, and one without a score.
fn scale() -> Vec<Item> {
    let labels = [
        "5. rename the field",
        "4. a stray blank line",
        "3. the loop has no bound",
        "2. a failed fetch passes for a success and nobody hears of it",
        "1. the last write is lost",
    ];
    let mut items: Vec<Item> = labels
        .iter()
        .zip(SCALE)
        .map(|(label, score)| scored(&label[..1], label, score))
        .rev()
        .collect();
    items.push(finding("6", "6. unscored", Tone::Plain, &[]));
    items
}

fn batch(width: u16, height: u16, items: Vec<Item>) -> Screen {
    let shown = view("walk").code(43, 58).items("batch", items).measured();
    screen(width, height, shown.build())
}

fn drawn(screen: &Screen) -> Buffer {
    let backend = TestBackend::new(screen.area.width, screen.area.height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, screen)).unwrap();
    terminal.backend().buffer().clone()
}

/// The waves on the row that has this label.
fn waves(screen: &Screen, label: &str) -> usize {
    let shown = render(screen);
    let row = shown.lines().find(|line| line.contains(label));
    row.unwrap_or_else(|| panic!("{shown}"))
        .matches('⁽')
        .count()
}

fn selected(screen: &Screen) -> &str {
    let items = screen.panes.iter().find_map(|shown| match &shown.board {
        Board::Items(items) => Some(items),
        _ => None,
    });
    &items.and_then(Items::current).unwrap().id
}

fn focus(screen: &mut Screen) {
    press(screen, &[ctrl('x'), key(KeyCode::Char('b'))]);
}

#[test]
fn a_row_ends_in_a_duck_whose_quack_is_as_loud_as_its_score() {
    let screen = batch(160, 48, scale());
    for (label, count) in [
        ("1. the last", 5),
        ("2. a failed", 4),
        ("3. the loop", 3),
        ("4. a stray", 2),
        ("5. rename", 1),
        ("6. unscored", 0),
    ] {
        assert_eq!(waves(&screen, label), count, "{label}");
    }
    let shown = render(&screen);
    // The ducks stand in one column, so the louder ones stick out to the left.
    let ends: Vec<usize> = shown
        .lines()
        .filter_map(|line| line.find('🦆').map(|at| line[..at].chars().count()))
        .collect();
    assert_eq!(ends.len(), 5, "{shown}");
    assert!(ends.iter().all(|end| *end == ends[0]), "{ends:?}");
    snapshot("scores-160x48", &shown);
}

#[test]
fn a_quack_takes_a_column_a_wave_with_either_duck_and_goes_from_dim_to_red() {
    let roles = [
        Role::Quiet,
        Role::Text,
        Role::Literal,
        Role::Warning,
        Role::Bad,
    ];
    for (n, (score, role)) in SCALE.into_iter().zip(roles).enumerate() {
        let (emoji, ascii) = (quack(Duck::Emoji, score), quack(Duck::Ascii, score));
        assert_eq!((emoji.width(), ascii.width()), (n + 3, n + 5));
        assert_eq!(emoji.style, role.style());
        assert!(ascii.content.is_ascii());
    }
}

#[test]
fn where_no_emoji_shows_the_quack_is_in_ascii_and_a_narrow_row_has_none() {
    let mut plain = batch(160, 48, scale());
    plain.look(Look {
        duck: Duck::Ascii,
        ..Look::default()
    });
    let shown = render(&plain);
    assert!(shown.contains("(((((>(')"), "{shown}");
    assert!(!shown.contains('⁽') && !shown.contains('🦆'), "{shown}");
    // The duck stays as it is when the skill sends another view.
    plain.show(view("walk").items("batch", scale()).build());
    assert!(render(&plain).contains("(((((>(')"));
    let Some(Board::Items(items)) = plain.panes.first().map(|shown| &shown.board) else {
        panic!("no items");
    };
    assert!(items.quack(0, 24).is_some() && items.quack(0, 23).is_none());
    assert_eq!(items.beside(0, 23), 23);
    assert_eq!(items.beside(5, 40), 40);
}

#[test]
fn a_long_label_never_runs_into_its_score() {
    for width in [80, 100, 160] {
        let mut screen = batch(width, 48, scale());
        focus(&mut screen);
        for _ in 0..5 {
            let shown = render(&screen);
            let rows: Vec<&str> = shown.lines().filter(|line| line.contains('⁽')).collect();
            assert_eq!(rows.len(), 5, "{shown}");
            for row in rows {
                assert!(row[..row.find('⁽').unwrap()].ends_with(' '), "{shown}");
            }
            press(&mut screen, &[ctrl('n')]);
        }
    }
}

#[test]
fn plus_and_minus_pick_the_verbs_that_move_the_score() {
    let pick = |verb: &str| {
        [Intent::Pick(Pick {
            pane: "batch".into(),
            item: "1".into(),
            verb: verb.into(),
        })]
    };
    for (c, verb) in [('+', "louder"), ('=', "louder"), ('-', "softer")] {
        let mut screen = batch(120, 40, scale());
        focus(&mut screen);
        let picked = press(&mut screen, &[key(KeyCode::Char(c))]);
        assert_eq!(picked, pick(verb), "{c}");
    }
    let mut screen = batch(120, 40, scale());
    focus(&mut screen);
    press(&mut screen, &[key(KeyCode::Esc)]);
    typed(&mut screen, "/softer");
    assert_eq!(press(&mut screen, &[key(KeyCode::Enter)]), pick("softer"));
}

#[test]
fn the_selection_stays_on_the_finding_whose_new_score_moves_it() {
    let mut screen = batch(120, 40, scale());
    focus(&mut screen);
    assert_eq!(selected(&screen), "1");
    press(&mut screen, &[key(KeyCode::Char('-'))]);
    let mut moved = scale();
    let mut quieter = moved.remove(0);
    quieter.score = Some(Score::Optional);
    moved.insert(4, quieter);
    screen.show(view("walk").code(43, 58).items("batch", moved).build());
    assert_eq!(selected(&screen), "1");
}

#[test]
fn plus_is_text_for_the_input_line_where_there_is_no_score_to_change() {
    let mut screen = batch(120, 40, vec![finding("6", "6. unscored", Tone::Plain, &[])]);
    focus(&mut screen);
    assert!(press(&mut screen, &[key(KeyCode::Char('+'))]).is_empty());
    assert_eq!(screen.draft.text, "+");
}

#[test]
fn an_item_that_offers_no_change_of_score_says_so() {
    let mut screen = batch(120, 40, vec![finding("6", "6. unscored", Tone::Plain, &[])]);
    focus(&mut screen);
    let least = finding("6", "6. least", Tone::Plain, &[]);
    screen.show(
        view("walk")
            .items(
                "batch",
                vec![Item {
                    verbs: vec!["softer".into()],
                    ..least
                }],
            )
            .build(),
    );
    assert!(press(&mut screen, &[key(KeyCode::Char('+'))]).is_empty());
    let last = screen.conversation.entries().last();
    assert!(
        matches!(last, Some(Entry::Notice(text)) if text == "What is selected there cannot go louder.")
    );
}

#[test]
fn a_finding_that_lands_quacks_wave_by_wave_and_then_stands_at_its_score() {
    let mut screen = batch(160, 48, vec![scored("2", "2. small", Score::Minor)]);
    screen.look(Look {
        motion: Motion::On,
        ..Look::default()
    });
    let both = vec![
        scored("1", "1. loud", Score::MustFix),
        scored("2", "2. small", Score::Minor),
    ];
    screen.show(
        view("walk")
            .code(43, 58)
            .items("batch", both)
            .measured()
            .build(),
    );
    let mut heard = Vec::new();
    while screen.ticking() {
        heard.push(waves(&screen, "1. loud"));
        assert_eq!(waves(&screen, "2. small"), 2);
        screen.tick();
    }
    assert_eq!(heard[..10], [1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
    assert_eq!(heard.len(), 24);
    assert_eq!(waves(&screen, "1. loud"), 5);
}

#[test]
fn a_lit_or_a_muted_row_has_its_quack_in_the_rows_own_look() {
    let mut aside = scored("3", "3. aside", Score::MustFix);
    aside.tone = Tone::Muted;
    let items = vec![
        scored("1", "1. lit", Score::MustFix),
        scored("2", "2. loud", Score::MustFix),
        aside,
    ];
    let mut screen = batch(160, 48, items);
    focus(&mut screen);
    let (shown, buffer) = (render(&screen), drawn(&screen));
    let red = Role::Bad.style().fg.unwrap();
    let is_red = |label: &str| {
        let y = shown.lines().position(|line| line.contains(label)).unwrap();
        let y = u16::try_from(y).unwrap();
        let mut row = (0..buffer.area.width).map(|x| &buffer[(x, y)]);
        row.find(|cell| cell.symbol() == "⁽").unwrap().fg == red
    };
    assert_eq!(
        (is_red("1. lit"), is_red("2. loud"), is_red("3. aside")),
        (false, true, false)
    );
}
