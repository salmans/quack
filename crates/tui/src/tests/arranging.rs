//! The owner arranges the screen: hiding, zooming, the pane list, moving and sizing panes, and
//! the layout's rules when a wish cannot be honoured.

use host::{Body, Pane, Tone, View};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

use super::fixture::{batch, ctrl, key, meta, planned, press, render, screen, snapshot};
use crate::arrangement::{Column, Visibility, Zoom};
use crate::focus::Focus;
use crate::layout::{self, Areas, Lead, Placement, State, Stop};
use crate::{Arrangement, Intent, Reading, Screen};

const NOTES: &str = "The change moves the walk's state into the walker component and leaves the \
                     skill a thin map from tools and verbs onto it.";

/// The long plan's walk with a note: four panes, the code, the plan, the batch and the notes.
fn view(items: Vec<host::Item>) -> View {
    let mut view = planned(7);
    view.panes[2].body = Body::Items(super::fixture::counted(items));
    view.panes.push(Pane {
        id: "notes".into(),
        title: "notes".into(),
        body: Body::Prose(NOTES.into()),
    });
    view
}

pub(super) fn four(width: u16, height: u16) -> Screen {
    screen(width, height, view(batch()))
}

fn chord(screen: &mut Screen, second: KeyEvent) -> Vec<Intent> {
    press(screen, &[ctrl('x'), second])
}

fn char(c: char) -> KeyEvent {
    key(KeyCode::Char(c))
}

/// The batch hidden, then changed by the skill while hidden: F3 settled.
pub(super) fn hidden(width: u16, height: u16) -> Screen {
    let mut screen = four(width, height);
    chord(&mut screen, char('b'));
    chord(&mut screen, char('0'));
    let mut items = batch();
    items[2].tone = Tone::Settled;
    screen.show(view(items));
    screen
}

/// The plan zoomed.
pub(super) fn zoomed(width: u16, height: u16) -> Screen {
    let mut screen = four(width, height);
    chord(&mut screen, char('l'));
    chord(&mut screen, char('1'));
    screen
}

/// The pane list open on the hidden batch's row.
pub(super) fn listed(width: u16, height: u16) -> Screen {
    let mut screen = hidden(width, height);
    chord(&mut screen, ctrl('b'));
    press(&mut screen, &[ctrl('n'), ctrl('n')]);
    screen
}

/// The plan moved to the main column under the code, and the side column widened twice.
pub(super) fn rearranged(width: u16, height: u16) -> Screen {
    let mut screen = four(width, height);
    chord(&mut screen, char('l'));
    chord(&mut screen, key(KeyCode::Left));
    chord(&mut screen, char('}'));
    chord(&mut screen, char('}'));
    press(&mut screen, &[ctrl('g')]);
    screen
}

fn areas(screen: &Screen) -> Areas {
    match layout::place(screen.area, screen) {
        Placement::Fits(areas) => areas,
        Placement::TooSmall => panic!("too small"),
    }
}

/// Where pane `n` is drawn, if it is.
fn at(areas: &Areas, n: usize) -> Option<Rect> {
    areas.panes.iter().find(|(p, _)| *p == n).map(|(_, r)| *r)
}

fn arrangement(text: &str) -> Arrangement {
    text.parse().unwrap()
}

/// The last intent's arrangement.
fn kept(intents: &[Intent]) -> Arrangement {
    match intents.last() {
        Some(Intent::Arranged(arrangement)) => arrangement.clone(),
        other => panic!("no arrangement: {other:?}"),
    }
}

// The pane indices of `four`.
const CODE: usize = 0;
const PLAN: usize = 1;
const BATCH: usize = 2;
const NOTE: usize = 3;

#[test]
fn the_arranged_screens_in_snapshots() {
    for (width, height) in [(80, 24), (200, 60)] {
        let scenes = [
            ("hidden", hidden(width, height)),
            ("zoomed", zoomed(width, height)),
            ("list", listed(width, height)),
            ("rearranged", rearranged(width, height)),
        ];
        for (name, screen) in scenes {
            snapshot(&format!("{name}-{width}x{height}"), &render(&screen));
        }
    }
}

#[test]
fn an_empty_arrangement_places_everything_as_before() {
    for (width, height) in [(80, 24), (100, 30), (200, 60)] {
        let plain = four(width, height);
        let mut arranged = four(width, height);
        arranged.arrange(Arrangement::default());
        assert_eq!(render(&arranged), render(&plain));
        let mut ghost = four(width, height);
        ghost.arrange(arrangement(
            "side 60%\npane \"elsewhere\" hidden column main rank 0 share 90%\n",
        ));
        let areas = areas(&ghost);
        assert_ne!(render(&ghost), render(&plain), "the side width applies");
        assert_eq!(areas.panes.len(), 4, "{width}x{height}");
        assert!(areas.strip.is_none());
    }
}

#[test]
fn every_wish_is_honoured_at_a_roomy_size() {
    let mut screen = four(200, 60);
    screen.arrange(arrangement(
        "side 40%\n\
         conversation hidden\n\
         pane \"plan\" column main rank 0 share 40%\n\
         pane \"piece\" column main rank 1\n\
         pane \"notes\" share 50%\n\
         pane \"batch\" hidden\n",
    ));
    let areas = areas(&screen);
    let (plan, code, notes) = (
        at(&areas, PLAN).unwrap(),
        at(&areas, CODE).unwrap(),
        at(&areas, NOTE).unwrap(),
    );
    assert!(
        plan.y < code.y && plan.x == code.x,
        "the plan ranks first in main"
    );
    assert_eq!(plan.height, areas.main.height * 40 / 100);
    assert_eq!(areas.side.width, 80);
    assert_eq!(notes.height, areas.side.height / 2, "a share unfolds prose");
    assert!(at(&areas, BATCH).is_none());
    assert!(areas.conversation.is_none());
    let strip = areas.strip.unwrap();
    assert_eq!((strip.lead, strip.panes), (Lead::Hidden, vec![BATCH]));
}

#[test]
fn panes_without_room_give_way_from_the_end_of_their_column_but_never_the_focused_one() {
    let mut view = view(batch());
    for n in 0..20 {
        view.panes.push(Pane {
            id: format!("extra {n}"),
            title: format!("extra {n}"),
            body: Body::Prose("More.".into()),
        });
    }
    let mut screen = screen(80, 24, view);
    let areas = areas(&screen);
    assert!(areas.panes.iter().all(|(_, r)| r.height >= 1));
    let strip = areas.strip.as_ref().unwrap();
    assert_eq!(strip.panes.last(), Some(&23));
    assert!(!strip.panes.contains(&PLAN));
    assert_eq!((areas.status.y, areas.hint.y), (0, 23));
    assert_eq!(areas.input.height, 2);
    let shown = render(&screen);
    assert!(
        shown.contains(" hidden  [") && shown.contains("extra 12"),
        "{shown}"
    );
    // Tab reaches a pane that gave way, which then is drawn.
    let last = layout::stops(&screen)
        .into_iter()
        .rposition(|s| s == Stop::Pane(23))
        .unwrap();
    for _ in 0..=last {
        press(&mut screen, &[key(KeyCode::Tab)]);
    }
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(23));
    assert!(at(&self::areas(&screen), 23).is_some());
}

#[test]
fn shares_that_add_up_to_more_than_the_column_leave_every_pane_its_frame() {
    let mut screen = four(80, 24);
    screen.arrange(arrangement(
        "pane \"plan\" share 90%\npane \"batch\" share 90%\npane \"notes\" share 90%\n",
    ));
    let areas = areas(&screen);
    for n in [PLAN, BATCH, NOTE] {
        assert!(at(&areas, n).unwrap().height >= 1, "{n}");
    }
    let total: u16 = [PLAN, BATCH, NOTE]
        .iter()
        .map(|n| at(&areas, *n).unwrap().height)
        .sum();
    assert!(total <= areas.side.height);
}

#[test]
fn a_hidden_conversation_comes_back_when_no_pane_is_shown() {
    let mut screen = four(80, 24);
    screen.arrange(arrangement(
        "conversation hidden\npane \"piece\" hidden\npane \"plan\" hidden\n\
         pane \"batch\" hidden\npane \"notes\" hidden\n",
    ));
    let areas = areas(&screen);
    assert!(areas.panes.is_empty());
    assert_eq!(areas.conversation.unwrap().height, 19);
}

#[test]
fn wishes_combine_with_the_editor_following_the_code() {
    let mut screen = four(80, 24);
    screen.arrange(arrangement("pane \"plan\" column main\n"));
    screen.read(Reading::Editor);
    let areas = areas(&screen);
    assert!(at(&areas, CODE).is_none());
    let plan = at(&areas, PLAN).unwrap();
    assert_eq!(plan.x, 0, "the plan keeps the main column");
    assert!(areas.conversation.unwrap().y > plan.y);
    assert!(
        areas.strip.is_none(),
        "the code pane is not named as hidden"
    );
    let rows = layout::rows(&screen);
    assert_eq!(rows[0].state, State::Editor);
}

#[test]
fn a_folded_prose_pane_stays_folded_and_unfolds_with_focus() {
    let mut screen = four(80, 24);
    assert_eq!(at(&areas(&screen), NOTE).unwrap().height, 1);
    assert_eq!(layout::rows(&screen)[3].state, State::Folded);
    chord(&mut screen, char('n'));
    assert!(at(&areas(&screen), NOTE).unwrap().height > 1);
}

#[test]
fn boxes_keep_their_threshold_and_a_box_is_never_less_than_its_frame() {
    let mut screen = four(140, 40);
    chord(&mut screen, char('b'));
    chord(&mut screen, char('0'));
    let areas = areas(&screen);
    assert_eq!(areas.chrome, layout::Chrome::Boxes);
    assert!(areas.panes.iter().all(|(_, r)| r.height >= 2));
    let mut narrow = four(139, 40);
    chord(&mut narrow, char('b'));
    chord(&mut narrow, char('0'));
    assert_eq!(self::areas(&narrow).chrome, layout::Chrome::Rules);
}

#[test]
fn ctrl_x_0_hides_the_focused_pane_and_sends_focus_home() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('b'));
    let intents = chord(&mut screen, char('0'));
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(
        kept(&intents).visibility(&screen.panes[BATCH].id),
        Visibility::Hidden
    );
    assert!(at(&areas(&screen), BATCH).is_none());
    assert!(
        chord(&mut screen, char('0')).is_empty(),
        "the input line is never hidden"
    );
}

#[test]
fn the_conversation_hides_and_its_rows_go_to_the_panes() {
    let mut screen = four(80, 24);
    let before = at(&areas(&screen), CODE).unwrap().height;
    chord(&mut screen, char('c'));
    let intents = chord(&mut screen, char('0'));
    assert_eq!(kept(&intents).conversation, Visibility::Hidden);
    assert!(at(&areas(&screen), CODE).unwrap().height > before);
    chord(&mut screen, char('c'));
    assert_eq!(screen.focus, Focus::Conversation, "its jump key shows it");
    assert!(areas(&screen).conversation.is_some());
}

#[test]
fn a_jump_to_a_hidden_pane_shows_it_and_clears_its_mark() {
    let mut screen = hidden(80, 24);
    assert!(render(&screen).contains("[b] batch +1"));
    let intents = chord(&mut screen, char('b'));
    assert_eq!(kept(&intents), Arrangement::default());
    assert!(matches!(screen.focus, Focus::Items { .. }));
    assert!(at(&areas(&screen), BATCH).is_some());
    chord(&mut screen, char('0'));
    let shown = render(&screen);
    assert!(
        shown.contains("[b] batch") && !shown.contains("+1"),
        "{shown}"
    );
}

#[test]
fn a_hidden_prose_pane_that_changed_is_marked() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('n'));
    chord(&mut screen, char('0'));
    let mut changed = view(batch());
    changed.panes[3].body = Body::Prose("A new note.".into());
    screen.show(changed);
    assert!(render(&screen).contains("[n] notes *"));
}

#[test]
fn a_zoom_shows_one_place_and_ends_with_its_key_without_changing_the_arrangement() {
    let mut screen = zoomed(80, 24);
    let areas = areas(&screen);
    assert_eq!(areas.panes.len(), 1);
    assert_eq!(at(&areas, PLAN).unwrap().width, 80);
    assert_eq!(areas.strip.unwrap().lead, Lead::Zoomed);
    assert_eq!(screen.zoom, Zoom::Pane(screen.panes[PLAN].id.clone()));
    assert!(
        chord(&mut screen, char('1')).is_empty(),
        "a zoom is not kept"
    );
    assert_eq!(screen.zoom, Zoom::Off);
    let mut plain = four(80, 24);
    chord(&mut plain, char('l'));
    assert_eq!(render(&screen), render(&plain));
}

#[test]
fn ctrl_x_0_ends_a_zoom_instead_of_hiding() {
    let mut screen = zoomed(80, 24);
    assert!(chord(&mut screen, char('0')).is_empty());
    assert_eq!(screen.zoom, Zoom::Off);
    assert_eq!(screen.arrangement, Arrangement::default());
    assert!(matches!(screen.focus, Focus::Items { .. }));
}

#[test]
fn a_zoom_on_the_conversation_fills_the_room() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('c'));
    chord(&mut screen, char('1'));
    let areas = areas(&screen);
    assert!(areas.panes.is_empty());
    assert_eq!(
        areas.conversation.unwrap().height,
        19,
        "all but the strip's row"
    );
}

#[test]
fn jumping_elsewhere_ends_a_zoom_and_zooming_away_sends_focus_home() {
    let mut screen = zoomed(80, 24);
    chord(&mut screen, char('b'));
    assert_eq!(screen.zoom, Zoom::Off);
    assert!(at(&areas(&screen), CODE).is_some());
    chord(&mut screen, ctrl('b'));
    press(&mut screen, &[ctrl('p')]);
    chord(&mut screen, char('1'));
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(screen.zoom, Zoom::Pane(screen.panes[PLAN].id.clone()));
    assert_eq!(
        screen.focus,
        Focus::Input,
        "the batch is not drawn, so focus went home"
    );
}

#[test]
fn the_pane_list_moves_toggles_moves_panes_and_jumps() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('b'));
    chord(&mut screen, ctrl('b'));
    let selected = |screen: &Screen| match &screen.focus {
        Focus::List { row, .. } => *row,
        other => panic!("{other:?}"),
    };
    assert_eq!(selected(&screen), 2, "it opens on the focused pane");
    press(&mut screen, &[ctrl('p'), ctrl('p'), ctrl('p')]);
    assert_eq!(selected(&screen), 0);
    press(&mut screen, &[ctrl('n'); 9]);
    assert_eq!(selected(&screen), 4, "the conversation is the last row");
    press(&mut screen, &[ctrl('p'), ctrl('p')]);
    let intents = press(&mut screen, &[ctrl('t')]);
    assert_eq!(
        kept(&intents).visibility(&screen.panes[BATCH].id),
        Visibility::Hidden
    );
    assert_eq!(layout::rows(&screen)[2].state, State::Hidden);
    let intents = press(&mut screen, &[meta('p')]);
    let order: Vec<_> = layout::order(&screen).side;
    assert_eq!(order, [BATCH, PLAN, NOTE]);
    assert_eq!(kept(&intents).to_string().lines().count(), 4);
    assert_eq!(selected(&screen), 1, "the selection follows the pane");
    let intents = press(&mut screen, &[key(KeyCode::Left)]);
    assert_eq!(layout::column(&screen, BATCH), Column::Main);
    assert!(!kept(&intents).panes.is_empty());
    press(&mut screen, &[ctrl('f')]);
    assert_eq!(layout::column(&screen, BATCH), Column::Side);
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(
        screen.focus,
        Focus::Input,
        "the batch had focus and is hidden"
    );
    chord(&mut screen, ctrl('b'));
    let row = layout::rows(&screen)
        .iter()
        .position(|r| r.stop == Stop::Pane(BATCH))
        .unwrap();
    while selected(&screen) < row {
        press(&mut screen, &[ctrl('n')]);
    }
    let intents = press(&mut screen, &[key(KeyCode::Enter)]);
    assert_eq!(
        kept(&intents).visibility(&screen.panes[BATCH].id),
        Visibility::Shown
    );
    assert!(matches!(screen.focus, Focus::Items { .. }));
}

#[test]
fn ctrl_g_closes_the_list_back_to_where_focus_was() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('l'));
    chord(&mut screen, ctrl('b'));
    assert_eq!(screen.focus.name(&screen.panes), "panes");
    assert!(press(&mut screen, &[ctrl('g')]).is_empty());
    assert_eq!(screen.focus.name(&screen.panes), "plan");
    chord(&mut screen, ctrl('b'));
    typed_letter_goes_home(&mut screen);
}

fn typed_letter_goes_home(screen: &mut Screen) {
    press(screen, &[char('x')]);
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(screen.draft.text, "x");
}

#[test]
fn the_list_shows_its_keys_inside_at_80x24() {
    let shown = render(&listed(80, 24));
    for keys in [
        "RET go",
        "C-t toggle",
        "M-p up",
        "M-n down",
        "C-b main",
        "C-f side",
        "C-g close",
    ] {
        assert!(shown.contains(keys), "{keys}: {shown}");
    }
}

#[test]
fn direct_keys_move_a_pane_in_and_across_columns() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('b'));
    chord(&mut screen, key(KeyCode::Up));
    assert_eq!(layout::order(&screen).side, [BATCH, PLAN, NOTE]);
    assert!(
        chord(&mut screen, key(KeyCode::Up)).is_empty(),
        "the batch is first"
    );
    chord(&mut screen, key(KeyCode::Down));
    assert_eq!(layout::order(&screen).side, [PLAN, BATCH, NOTE]);
    chord(&mut screen, key(KeyCode::Left));
    assert_eq!(layout::order(&screen).main, [CODE, BATCH]);
    assert!(chord(&mut screen, key(KeyCode::Left)).is_empty());
    chord(&mut screen, key(KeyCode::Right));
    assert_eq!(layout::order(&screen).side, [PLAN, NOTE, BATCH]);
}

#[test]
fn a_direct_move_skips_a_hidden_neighbour_so_that_it_shows() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('b'));
    chord(&mut screen, char('0'));
    chord(&mut screen, char('n'));
    chord(&mut screen, key(KeyCode::Up));
    assert_eq!(layout::order(&screen).side, [NOTE, PLAN, BATCH]);
}

#[test]
fn a_pane_grows_and_shrinks_in_steps_of_its_column() {
    let mut screen = four(80, 24);
    chord(&mut screen, char('l'));
    let before = at(&areas(&screen), PLAN).unwrap().height;
    chord(&mut screen, char('^'));
    let grown = at(&areas(&screen), PLAN).unwrap().height;
    assert!(grown > before, "{before} {grown}");
    for _ in 0..12 {
        chord(&mut screen, char('-'));
    }
    let side = areas(&screen).side.height;
    assert_eq!(at(&areas(&screen), PLAN).unwrap().height, side / 10);
    assert!(
        chord(&mut screen, char('-')).is_empty(),
        "no change, no intent"
    );
    chord(&mut screen, char('e'));
    assert!(
        chord(&mut screen, char('^')).is_empty(),
        "the code is alone in its column"
    );
}

#[test]
fn the_side_column_widens_and_narrows_within_bounds() {
    let mut screen = four(80, 24);
    let width = |screen: &Screen| areas(screen).side.width;
    assert_eq!(width(&screen), 28);
    chord(&mut screen, char('}'));
    assert_eq!(width(&screen), 32);
    for _ in 0..10 {
        chord(&mut screen, char('{'));
    }
    assert_eq!(width(&screen), 24);
    for _ in 0..20 {
        chord(&mut screen, char('}'));
    }
    assert_eq!(width(&screen), 80 - 33);
}

#[test]
fn reset_puts_the_screen_back_and_says_so_once() {
    let mut screen = rearranged(80, 24);
    chord(&mut screen, char('1'));
    let intents = chord(&mut screen, char('+'));
    assert_eq!(kept(&intents), Arrangement::default());
    assert_eq!(screen.zoom, Zoom::Off);
    assert_eq!(render(&screen), render(&four(80, 24)));
    assert!(chord(&mut screen, char('+')).is_empty());
}

#[test]
fn keys_that_change_nothing_give_no_intent() {
    let mut screen = four(80, 24);
    for second in [
        char('0'),
        char('^'),
        char('-'),
        key(KeyCode::Up),
        key(KeyCode::Left),
    ] {
        assert!(chord(&mut screen, second).is_empty(), "{second:?}");
    }
    assert!(chord(&mut screen, ctrl('b')).is_empty());
    assert!(press(&mut screen, &[ctrl('n'), ctrl('p'), ctrl('g')]).is_empty());
}

#[test]
fn the_arranging_keys_take_no_jump_letter() {
    let keys = screen_jumps();
    assert_eq!(keys, ['c', 'i', 'e', 'l', 'b', 'n']);
    let letters: Vec<String> = ('a'..='z').map(|c| c.to_string()).collect();
    let names = ["conversation", "input"]
        .into_iter()
        .chain(letters.iter().map(String::as_str));
    let given: Vec<Option<char>> = crate::keymap::jumps(crate::Keys::Emacs, names);
    let free: Vec<char> = given[2..].iter().flatten().copied().collect();
    // The conversation and the input line take c and i; `C-x a`, `C-x o` and `C-x p` the rest.
    let expected: Vec<char> = ('a'..='z').filter(|c| !"ciaop".contains(*c)).collect();
    let mut sorted = free.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, expected);
}

fn screen_jumps() -> Vec<char> {
    four(80, 24).jumps().into_iter().map(|(_, c)| c).collect()
}

#[test]
fn the_arrangement_reads_back_what_it_writes_and_keeps_unknown_panes() {
    let text = "side 40%\nconversation hidden\npane \"ghost \\\"one\\\"\" hidden column side rank 2 share 30%\n\
                pane \"batch\" hidden\n";
    let read = arrangement(text);
    let written = read.to_string();
    assert_eq!(arrangement(&written), read);
    assert!(written.contains("pane \"ghost \\\"one\\\"\" hidden column side rank 2 share 30%"));
    let mut screen = four(80, 24);
    screen.arrange(read);
    let intents = chord(&mut screen, char('b'));
    let after = kept(&intents).to_string();
    assert!(after.contains("ghost"), "{after}");
    assert!(!after.contains("\"batch\""), "{after}");
}

#[test]
fn damage_names_its_line() {
    let cases = [
        (
            "side 5%",
            "line 1: \"5%\" is not a percentage from 20% to 70%.",
        ),
        (
            "\npane batch",
            "line 2: A pane's id must be in double quotes.",
        ),
        (
            "pane \"a\" tall",
            "line 1: \"tall\" is not a wish for a pane; they are hidden, column, rank and share.",
        ),
        (
            "pane \"a\" rank x",
            "line 1: \"x\" is not a rank; a rank is a whole number.",
        ),
        (
            "pane \"a\" column up",
            "line 1: \"up\" is not a column; it is main or side.",
        ),
        (
            "pane \"a\"\npane \"a\"",
            "line 2: The pane \"a\" is named a second time.",
        ),
        ("pane \"a", "line 1: The pane's id has no closing quote."),
        (
            "wide",
            "line 1: \"wide\" is not a wish; a line starts with side, conversation or pane.",
        ),
    ];
    for (text, said) in cases {
        let damage = text.parse::<Arrangement>().unwrap_err();
        assert_eq!(damage.to_string(), said, "{text:?}");
    }
}

#[test]
fn a_pane_keeps_its_column_and_its_key_when_other_panes_go_and_titles_change() {
    let mut screen = four(80, 24);
    let places = |screen: &Screen| {
        ["plan", "batch", "notes"].map(|id| {
            let n = screen.panes.iter().position(|p| p.id.0 == id).unwrap();
            (layout::column(screen, n), screen.jump_key(Stop::Pane(n)))
        })
    };
    let before = places(&screen);
    let mut changed = view(batch());
    changed.panes.remove(CODE);
    changed.panes[0].title = "Batch of the plan".into();
    screen.show(changed);
    assert_eq!(places(&screen), before);
    assert!(
        areas(&screen).main.is_empty(),
        "no pane took the code's place"
    );
}

#[test]
fn a_zooming_pane_is_zoomed_on_while_it_has_focus_and_tab_still_reaches_the_others() {
    let mut screen = four(80, 24);
    screen.zooming(&["batch".into()]);
    assert_eq!(layout::zoomed(&screen), None);
    chord(&mut screen, char('b'));
    assert_eq!(layout::zoomed(&screen), Some(Stop::Pane(BATCH)));
    assert_eq!(areas(&screen).panes.len(), 1);
    assert_eq!(screen.arrangement, Arrangement::default());
    press(&mut screen, &[key(KeyCode::Tab)]);
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(NOTE));
    assert_eq!(layout::zoomed(&screen), None);
    press(&mut screen, &[key(KeyCode::BackTab)]);
    assert_eq!(layout::zoomed(&screen), Some(Stop::Pane(BATCH)));
    chord(&mut screen, char('l'));
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(PLAN));
    assert_eq!(layout::zoomed(&screen), None);
}

#[test]
fn a_zoom_that_follows_focus_stays_ended_until_focus_leaves_its_pane() {
    let mut screen = four(80, 24);
    screen.zooming(&["batch".into()]);
    chord(&mut screen, char('b'));
    assert!(chord(&mut screen, char('1')).is_empty());
    assert_eq!(layout::zoomed(&screen), None);
    assert_eq!(screen.focus.stop(&screen.panes), Stop::Pane(BATCH));
    press(&mut screen, &[ctrl('n')]);
    assert_eq!(layout::zoomed(&screen), None);
    chord(&mut screen, char('1'));
    assert_eq!(screen.zoom, Zoom::Pane(screen.panes[BATCH].id.clone()));
    chord(&mut screen, char('0'));
    assert_eq!(layout::zoomed(&screen), None, "C-x 0 ends the owner's zoom");
    assert_eq!(screen.arrangement, Arrangement::default());
    press(&mut screen, &[ctrl('g')]);
    assert_eq!(screen.zoom, Zoom::Off);
    chord(&mut screen, char('b'));
    assert_eq!(layout::zoomed(&screen), Some(Stop::Pane(BATCH)));
    chord(&mut screen, char('0'));
    assert_eq!(
        screen.arrangement.visibility(&screen.panes[BATCH].id),
        Visibility::Hidden,
        "C-x 0 hides a pane whose zoom follows focus"
    );
    assert_eq!(screen.focus, Focus::Input);
    assert_eq!(screen.zoom, Zoom::Off);
}
