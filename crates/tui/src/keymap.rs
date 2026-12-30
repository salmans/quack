use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::arrangement::Column;
use crate::call::Call;

/// Whose habits the keys follow. Each style has a table of its own, and everything that names a
/// key takes it from the table of the style in use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keys {
    /// Chords on Control and Meta, and `C-x` before the rarer ones. A character typed in a pane
    /// goes to the input line.
    #[default]
    Emacs,
    /// Single characters in a pane, as in Vim's normal mode, with Space before the rarer ones;
    /// the input line types as Vim's insert mode does, and Esc leaves it.
    Vim,
}

/// A key that starts a chord of two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lead {
    /// `C-x`, or Space in Vim's style: the rarer keys, and the jump to a pane.
    Main,
    /// `Ctrl-w` in Vim's style: the keys that arrange the panes.
    Window,
    /// `g` in Vim's style.
    Go,
}

/// A set of bindings that applies in some state of the screen; the screen names the ones in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Context {
    Global,
    Busy,
    /// The code is read in the owner's editor.
    Following,
    /// The code shown is from a file the change removed lines of.
    Changed,
    /// The agent has folded some of what it said.
    Folded,
    /// A pane or the conversation has focus: the keys that lead back to the input line.
    Pane,
    Code,
    Marking,
    /// A name of a line of code is pointed at.
    Pointing,
    /// The code shown was dug into, so there is something to go back to.
    Dug,
    Items,
    /// The selected item's score can be raised or lowered.
    Scored,
    Choosing,
    Prose,
    Conversation,
    Input,
    CommandLine,
    /// The pane list is open.
    List,
    /// A search is under way. Typed characters go into the query, and a key not bound here ends the
    /// search and then does its usual work.
    Searching,
    /// The settings box is open. Typed characters go into the value being typed.
    Tuning,
    /// The keys that arrange the screen, wherever the focus is.
    Arrange,
    /// An agent waits for the owner's leave.
    Asked,
}

impl Context {
    /// Whether its keys work whatever pane has focus.
    pub(crate) fn everywhere(self) -> bool {
        matches!(
            self,
            Context::Global
                | Context::Busy
                | Context::Following
                | Context::Changed
                | Context::Folded
                | Context::Dug
                | Context::Asked
        )
    }

    /// Whether a character typed there goes into text, so that no key that is a character alone
    /// is looked up while it is in force.
    fn types(self) -> bool {
        matches!(
            self,
            Context::Input | Context::CommandLine | Context::Searching | Context::Tuning
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    NextPane,
    PrevPane,
    /// Wait for the key that completes a chord this lead starts.
    Prefix(Lead),
    /// Focus the pane whose jump key followed the main lead.
    Jump,
    /// Leave the input line for the pane that last had focus.
    Leave,
    /// Go to the input line and start a command there.
    Command,
    /// Go to the next match of the last search, or the one before, and end the search there.
    Again,
    AgainBack,
    /// Select the item whose number the digits typed make.
    Number,
    /// Raise the selected item's score by one, or lower it.
    Louder,
    Softer,
    Cancel,
    Interrupt,
    Quit,
    Down,
    Up,
    PageDown,
    PageUp,
    Top,
    Bottom,
    Left,
    Right,
    WordLeft,
    WordRight,
    Piece,
    Mark,
    Attach,
    /// Put what is marked or selected in the focused place on the clipboard.
    Copy,
    /// Put the clipboard's text in the input line.
    Yank,
    Ask,
    Edit,
    Selection,
    Toggle,
    /// Start following the code in the owner's editor, or stop following it while one does.
    Follow,
    Choose,
    Apply,
    Send,
    Newline,
    Erase,
    EraseNext,
    Start,
    End,
    KillEnd,
    KillStart,
    KillWord,
    KillNextWord,
    Older,
    Newer,
    Complete,
    /// Scroll the conversation to the start of the turn before the first row shown.
    PrevTurn,
    /// Scroll the conversation to the start of the turn after the first row shown.
    NextTurn,
    /// Scroll the conversation to the start of the latest turn.
    LastTurn,
    /// Open the next fold of the turn being read, or close them all.
    Unfold,
    /// Point at a name of the code, or dig into the one pointed at.
    Dig,
    /// Go back from the code that was dug into.
    Back,
    /// Bookmark the lines of code in hand, or take the bookmarks on them off.
    Bookmark,
    /// Go to the bookmark after the one on screen, or the one before it.
    NextMark,
    PrevMark,
    /// Show every line the change removed from the file, or only those in the piece.
    Old,
    /// Open the pane list.
    Panes,
    /// Hide the focused place, or end the zoom.
    Hide,
    /// Zoom on the focused place, or end the zoom.
    Zoom,
    /// Show the selected row of the pane list if it is hidden, else hide it.
    Flip,
    /// Close the pane list and focus its selected row.
    Visit,
    /// Move the focused pane up or down its column.
    Raise,
    Lower,
    /// Move the focused pane to this column.
    Move(Column),
    /// Give the focused pane more or less of its column's height.
    Grow,
    Shrink,
    /// Make the side column wider or narrower.
    Widen,
    Narrow,
    /// Put the screen back as it is when the owner has said nothing.
    Reset,
    /// Show the help, or put it away.
    Help,
    /// Open the settings box.
    Settings,
    /// Open the permissions box.
    Permissions,
    /// Let the agent have what it asks for: this once, its directory while the session runs, or
    /// its directory from now on; or do not.
    AllowOnce,
    AllowSession,
    AllowAlways,
    Deny,
    /// Start a search of the focused pane, or go to the next hit if one is under way. `SearchBack`
    /// does the same backwards.
    Search,
    SearchBack,
    Stay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    code: KeyCode,
    modifiers: KeyModifiers,
}

/// A key on its own, a key after a lead, or a pane's jump key after the main lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Chord {
    Now(Key),
    After(Lead, Key),
    /// A lowercase letter after the main lead that no other binding in force takes.
    Jump,
    /// Any digit, pressed alone.
    Digit,
}

/// Whether a lead has been pressed and waits for its second key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pending {
    Nothing,
    Lead(Lead),
}

/// Whether the hint line names a binding, and with what word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Listing {
    As(&'static str),
    Unlisted,
}

struct Binding {
    context: Context,
    chord: Chord,
    op: Op,
    listing: Listing,
}

/// A binding the hint line shows.
pub(crate) struct Hint {
    pub(crate) context: Context,
    pub(crate) keys: String,
    pub(crate) word: &'static str,
}

/// What a key does in the contexts in force.
pub(crate) enum Found {
    Op(Op),
    /// A lead was pressed and starts a two-key chord.
    Prefix(Lead),
    Unbound,
}

const fn with(code: KeyCode, modifiers: KeyModifiers) -> Key {
    Key { code, modifiers }
}

const fn key(code: KeyCode) -> Key {
    with(code, KeyModifiers::NONE)
}

pub(crate) const fn char(c: char) -> Key {
    key(KeyCode::Char(c))
}

const fn ctrl(c: char) -> Key {
    with(KeyCode::Char(c), KeyModifiers::CONTROL)
}

/// A character with Meta, which terminals send as `ESC` and the character.
const fn meta(c: char) -> Key {
    with(KeyCode::Char(c), KeyModifiers::ALT)
}

/// A key with Alt, which terminals send as `ESC` and the key, or as `CSI 1;3` and its final byte.
const fn alt(code: KeyCode) -> Key {
    with(code, KeyModifiers::ALT)
}

/// A key with the modifier `CSI 1;9` reports, which crossterm names Super and older iTerm2 sends
/// for Option.
const fn option(code: KeyCode) -> Key {
    with(code, KeyModifiers::SUPER)
}

/// A binding the hint line names.
const fn bind(context: Context, key: Key, op: Op, word: &'static str) -> Binding {
    Binding {
        context,
        chord: Chord::Now(key),
        op,
        listing: Listing::As(word),
    }
}

/// A binding after `C-x` that the hint line names.
const fn after_ctrl_x(context: Context, key: Key, op: Op, word: &'static str) -> Binding {
    Binding {
        context,
        chord: Chord::After(Lead::Main, key),
        op,
        listing: Listing::As(word),
    }
}

/// Another key for an op, which the hint line leaves out.
const fn also(context: Context, key: Key, op: Op) -> Binding {
    Binding {
        context,
        chord: Chord::Now(key),
        op,
        listing: Listing::Unlisted,
    }
}

/// Another key after `C-x` for an op, which the hint line leaves out.
const fn also_after_ctrl_x(context: Context, key: Key, op: Op) -> Binding {
    Binding {
        context,
        chord: Chord::After(Lead::Main, key),
        op,
        listing: Listing::Unlisted,
    }
}

/// A binding after a lead that the hint line names once the lead is pressed.
const fn led(lead: Lead, context: Context, key: Key, op: Op, word: &'static str) -> Binding {
    Binding {
        context,
        chord: Chord::After(lead, key),
        op,
        listing: Listing::As(word),
    }
}

/// Another key after a lead for an op, which the hint line leaves out.
const fn also_led(lead: Lead, context: Context, key: Key, op: Op) -> Binding {
    Binding {
        context,
        chord: Chord::After(lead, key),
        op,
        listing: Listing::Unlisted,
    }
}

use Context as C;
use KeyCode as K;
use KeyModifiers as M;

/// Every binding of the Emacs style, in the order the hint line lists them. No pane binds a plain
/// character: one typed while a pane has focus goes to the input line.
const EMACS: &[Binding] = &[
    bind(C::List, key(K::Enter), Op::Visit, "go"),
    bind(C::List, ctrl('t'), Op::Flip, "toggle"),
    bind(C::List, ctrl('n'), Op::Down, "next"),
    also(C::List, key(K::Down), Op::Down),
    bind(C::List, ctrl('p'), Op::Up, "previous"),
    also(C::List, key(K::Up), Op::Up),
    // Moving a pane in its column: M-p and M-n as ESC p and ESC n; Alt-Up and Alt-Down as ESC and
    // the arrow, CSI 1;3A or CSI 1;9A; and C-x ↑ and C-x ↓, which work outside the list as well.
    bind(C::List, meta('p'), Op::Raise, "up"),
    also(C::List, alt(K::Up), Op::Raise),
    also(C::List, option(K::Up), Op::Raise),
    bind(C::List, meta('n'), Op::Lower, "down"),
    also(C::List, alt(K::Down), Op::Lower),
    also(C::List, option(K::Down), Op::Lower),
    bind(C::List, ctrl('b'), Op::Move(Column::Main), "main"),
    also(C::List, key(K::Left), Op::Move(Column::Main)),
    bind(C::List, ctrl('f'), Op::Move(Column::Side), "side"),
    also(C::List, key(K::Right), Op::Move(Column::Side)),
    bind(C::List, ctrl('g'), Op::Cancel, "close"),
    also(C::List, key(K::Esc), Op::Cancel),
    bind(C::Tuning, key(K::Enter), Op::Choose, "change"),
    bind(C::Tuning, key(K::Right), Op::Right, "next value"),
    also(C::Tuning, ctrl('f'), Op::Right),
    also(C::Tuning, key(K::Left), Op::Left),
    also(C::Tuning, ctrl('b'), Op::Left),
    bind(C::Tuning, ctrl('d'), Op::EraseNext, "default"),
    also(C::Tuning, key(K::Delete), Op::EraseNext),
    bind(C::Tuning, ctrl('g'), Op::Cancel, "close"),
    also(C::Tuning, key(K::Esc), Op::Cancel),
    bind(C::Tuning, ctrl('n'), Op::Down, "down"),
    also(C::Tuning, key(K::Down), Op::Down),
    bind(C::Tuning, ctrl('p'), Op::Up, "up"),
    also(C::Tuning, key(K::Up), Op::Up),
    also(C::Tuning, key(K::Backspace), Op::Erase),
    also(C::Tuning, ctrl('h'), Op::Erase),
    also(C::Tuning, ctrl('y'), Op::Yank),
    bind(C::Searching, ctrl('s'), Op::Search, "next"),
    bind(C::Searching, ctrl('r'), Op::SearchBack, "previous"),
    bind(C::Searching, key(K::Enter), Op::Stay, "stay"),
    bind(C::Searching, ctrl('g'), Op::Cancel, "back"),
    also(C::Searching, key(K::Esc), Op::Cancel),
    also(C::Searching, key(K::Backspace), Op::Erase),
    also(C::Searching, ctrl('h'), Op::Erase),
    also(C::Searching, ctrl('y'), Op::Yank),
    bind(C::Marking, key(K::Enter), Op::Attach, "attach"),
    also(C::Marking, ctrl(' '), Op::Attach),
    bind(C::Marking, meta('w'), Op::Copy, "copy"),
    also_after_ctrl_x(C::Marking, char(' '), Op::Attach),
    bind(C::Marking, ctrl('g'), Op::Cancel, "drop"),
    also(C::Marking, key(K::Esc), Op::Cancel),
    bind(C::Pointing, key(K::Enter), Op::Dig, "dig"),
    also(C::Pointing, meta('.'), Op::Dig),
    bind(C::Pointing, ctrl('f'), Op::Right, "next name"),
    also(C::Pointing, key(K::Right), Op::Right),
    also(C::Pointing, key(K::Tab), Op::Right),
    bind(C::Pointing, ctrl('b'), Op::Left, "previous"),
    also(C::Pointing, key(K::Left), Op::Left),
    also(C::Pointing, key(K::BackTab), Op::Left),
    bind(C::Pointing, ctrl('g'), Op::Cancel, "drop"),
    also(C::Pointing, key(K::Esc), Op::Cancel),
    bind(C::Code, ctrl(' '), Op::Mark, "mark"),
    also_after_ctrl_x(C::Code, char(' '), Op::Mark),
    bind(C::Code, key(K::Enter), Op::Ask, "ask"),
    bind(C::Code, meta('.'), Op::Dig, "dig"),
    after_ctrl_x(C::Code, ctrl('f'), Op::Edit, "editor"),
    after_ctrl_x(C::Code, char('\''), Op::Bookmark, "bookmark"),
    bind(C::Code, ctrl('l'), Op::Piece, "piece"),
    bind(C::Code, ctrl('n'), Op::Down, "down"),
    also(C::Code, key(K::Down), Op::Down),
    bind(C::Code, ctrl('p'), Op::Up, "up"),
    also(C::Code, key(K::Up), Op::Up),
    bind(C::Code, ctrl('v'), Op::PageDown, "page"),
    also(C::Code, key(K::PageDown), Op::PageDown),
    bind(C::Code, meta('v'), Op::PageUp, "back"),
    also(C::Code, key(K::PageUp), Op::PageUp),
    bind(C::Code, meta('<'), Op::Top, "top"),
    also(C::Code, key(K::Home), Op::Top),
    bind(C::Code, meta('>'), Op::Bottom, "end"),
    also(C::Code, key(K::End), Op::Bottom),
    bind(C::Code, ctrl('b'), Op::Left, "left"),
    also(C::Code, key(K::Left), Op::Left),
    bind(C::Code, ctrl('f'), Op::Right, "right"),
    also(C::Code, key(K::Right), Op::Right),
    bind(C::Choosing, key(K::Enter), Op::Apply, "apply"),
    bind(C::Choosing, ctrl('f'), Op::Right, "next verb"),
    also(C::Choosing, key(K::Right), Op::Right),
    bind(C::Choosing, ctrl('b'), Op::Left, "previous"),
    also(C::Choosing, key(K::Left), Op::Left),
    bind(C::Choosing, ctrl('g'), Op::Cancel, "close"),
    also(C::Choosing, key(K::Esc), Op::Cancel),
    bind(C::Items, key(K::Enter), Op::Choose, "verbs"),
    Binding {
        context: C::Items,
        chord: Chord::Digit,
        op: Op::Number,
        listing: Listing::As("item"),
    },
    bind(C::Items, ctrl('n'), Op::Down, "next"),
    also(C::Items, key(K::Down), Op::Down),
    bind(C::Items, ctrl('p'), Op::Up, "previous"),
    also(C::Items, key(K::Up), Op::Up),
    bind(C::Items, ctrl('v'), Op::PageDown, "more"),
    also(C::Items, key(K::PageDown), Op::PageDown),
    bind(C::Items, meta('v'), Op::PageUp, "back"),
    also(C::Items, key(K::PageUp), Op::PageUp),
    bind(C::Items, meta('<'), Op::Top, "first"),
    also(C::Items, key(K::Home), Op::Top),
    bind(C::Items, meta('>'), Op::Bottom, "last"),
    also(C::Items, key(K::End), Op::Bottom),
    bind(C::Items, meta('w'), Op::Copy, "copy"),
    bind(C::Scored, char('+'), Op::Louder, "louder"),
    // The key of +, without Shift.
    also(C::Scored, char('='), Op::Louder),
    bind(C::Scored, char('-'), Op::Softer, "softer"),
    bind(C::Prose, ctrl('n'), Op::Down, "down"),
    also(C::Prose, key(K::Down), Op::Down),
    bind(C::Prose, ctrl('p'), Op::Up, "up"),
    also(C::Prose, key(K::Up), Op::Up),
    bind(C::Prose, ctrl('v'), Op::PageDown, "page"),
    also(C::Prose, key(K::PageDown), Op::PageDown),
    bind(C::Prose, meta('v'), Op::PageUp, "back"),
    also(C::Prose, key(K::PageUp), Op::PageUp),
    bind(C::Prose, meta('<'), Op::Top, "top"),
    also(C::Prose, key(K::Home), Op::Top),
    bind(C::Prose, meta('>'), Op::Bottom, "end"),
    also(C::Prose, key(K::End), Op::Bottom),
    bind(C::Prose, meta('w'), Op::Copy, "copy"),
    // Paragraph motion: M-{ and M-} as ESC { and ESC }; Alt-Up and Alt-Down as ESC and the arrow,
    // CSI 1;3A or CSI 1;9A; and C-Up and C-Down as CSI 1;5A.
    bind(C::Conversation, meta('{'), Op::PrevTurn, "prev turn"),
    also(C::Conversation, alt(K::Up), Op::PrevTurn),
    also(C::Conversation, option(K::Up), Op::PrevTurn),
    also(C::Conversation, with(K::Up, M::CONTROL), Op::PrevTurn),
    bind(C::Conversation, meta('}'), Op::NextTurn, "next turn"),
    also(C::Conversation, alt(K::Down), Op::NextTurn),
    also(C::Conversation, option(K::Down), Op::NextTurn),
    also(C::Conversation, with(K::Down, M::CONTROL), Op::NextTurn),
    bind(C::Conversation, ctrl('p'), Op::Up, "up"),
    also(C::Conversation, key(K::Up), Op::Up),
    bind(C::Conversation, ctrl('n'), Op::Down, "down"),
    also(C::Conversation, key(K::Down), Op::Down),
    bind(C::Conversation, meta('v'), Op::PageUp, "back"),
    also(C::Conversation, key(K::PageUp), Op::PageUp),
    bind(C::Conversation, ctrl('v'), Op::PageDown, "page"),
    also(C::Conversation, key(K::PageDown), Op::PageDown),
    bind(C::Conversation, meta('>'), Op::Bottom, "follow"),
    also(C::Conversation, key(K::End), Op::Bottom),
    bind(C::Conversation, meta('<'), Op::Top, "top"),
    also(C::Conversation, key(K::Home), Op::Top),
    bind(C::Pane, ctrl('g'), Op::Cancel, "input"),
    also(C::Pane, key(K::Esc), Op::Cancel),
    after_ctrl_x(C::Pane, key(K::Up), Op::Raise, "up"),
    after_ctrl_x(C::Pane, key(K::Down), Op::Lower, "down"),
    after_ctrl_x(C::Pane, key(K::Left), Op::Move(Column::Main), "to main"),
    after_ctrl_x(C::Pane, key(K::Right), Op::Move(Column::Side), "to side"),
    after_ctrl_x(C::Pane, char('^'), Op::Grow, "taller"),
    after_ctrl_x(C::Pane, char('-'), Op::Shrink, "shorter"),
    bind(C::CommandLine, key(K::Enter), Op::Send, "run"),
    bind(C::CommandLine, key(K::Tab), Op::Complete, "complete"),
    bind(C::Input, key(K::Enter), Op::Send, "send"),
    // A newline: M-RET as ESC RET, and C-j.
    bind(C::Input, alt(K::Enter), Op::Newline, "newline"),
    also(C::Input, ctrl('j'), Op::Newline),
    also(C::Input, key(K::Up), Op::Up),
    also(C::Input, ctrl('p'), Op::Up),
    also(C::Input, key(K::Down), Op::Down),
    also(C::Input, ctrl('n'), Op::Down),
    bind(C::Input, meta('p'), Op::Older, "history"),
    also(C::Input, meta('n'), Op::Newer),
    bind(C::Input, key(K::PageDown), Op::PageDown, "code"),
    also(C::Input, ctrl('v'), Op::PageDown),
    also(C::Input, key(K::PageUp), Op::PageUp),
    also(C::Input, meta('v'), Op::PageUp),
    bind(C::Input, meta('{'), Op::LastTurn, "last turn"),
    also(C::Input, alt(K::Up), Op::LastTurn),
    also(C::Input, option(K::Up), Op::LastTurn),
    bind(C::Input, ctrl('g'), Op::Cancel, "detach"),
    also(C::Input, ctrl('a'), Op::Start),
    also(C::Input, key(K::Home), Op::Start),
    also(C::Input, ctrl('e'), Op::End),
    also(C::Input, key(K::End), Op::End),
    also(C::Input, meta('<'), Op::Top),
    also(C::Input, meta('>'), Op::Bottom),
    also(C::Input, ctrl('b'), Op::Left),
    also(C::Input, key(K::Left), Op::Left),
    also(C::Input, ctrl('f'), Op::Right),
    also(C::Input, key(K::Right), Op::Right),
    // A word back: M-b as ESC b; Alt-Left as ESC b, CSI 1;3D or CSI 1;9D; and C-Left as CSI 1;5D.
    also(C::Input, meta('b'), Op::WordLeft),
    also(C::Input, alt(K::Left), Op::WordLeft),
    also(C::Input, option(K::Left), Op::WordLeft),
    also(C::Input, with(K::Left, M::CONTROL), Op::WordLeft),
    also(C::Input, meta('f'), Op::WordRight),
    also(C::Input, alt(K::Right), Op::WordRight),
    also(C::Input, option(K::Right), Op::WordRight),
    also(C::Input, with(K::Right, M::CONTROL), Op::WordRight),
    also(C::Input, key(K::Backspace), Op::Erase),
    also(C::Input, ctrl('h'), Op::Erase),
    also(C::Input, ctrl('d'), Op::EraseNext),
    also(C::Input, key(K::Delete), Op::EraseNext),
    bind(C::Input, ctrl('y'), Op::Yank, "yank"),
    bind(C::Input, ctrl(' '), Op::Mark, "mark"),
    bind(C::Input, meta('w'), Op::Copy, "copy"),
    also(C::Input, ctrl('k'), Op::KillEnd),
    also(C::Input, ctrl('u'), Op::KillStart),
    // The previous word: C-w, and M-DEL as ESC DEL or ESC C-h.
    also(C::Input, ctrl('w'), Op::KillWord),
    also(C::Input, alt(K::Backspace), Op::KillWord),
    also(
        C::Input,
        with(K::Char('h'), M::CONTROL.union(M::ALT)),
        Op::KillWord,
    ),
    // The next word: M-d as ESC d, and Alt-Delete as CSI 3;3~.
    also(C::Input, meta('d'), Op::KillNextWord),
    also(C::Input, alt(K::Delete), Op::KillNextWord),
    after_ctrl_x(C::Arrange, ctrl('b'), Op::Panes, "panes and keys"),
    after_ctrl_x(C::Arrange, char('0'), Op::Hide, "hide"),
    after_ctrl_x(C::Arrange, char('1'), Op::Zoom, "zoom"),
    after_ctrl_x(C::Arrange, char('}'), Op::Widen, "wider"),
    after_ctrl_x(C::Arrange, char('{'), Op::Narrow, "narrower"),
    after_ctrl_x(C::Arrange, char('+'), Op::Reset, "reset"),
    bind(C::Asked, meta('1'), Op::AllowOnce, "allow"),
    also(C::Asked, meta('2'), Op::AllowSession),
    also(C::Asked, meta('3'), Op::AllowAlways),
    bind(C::Asked, meta('0'), Op::Deny, "deny"),
    bind(C::Busy, ctrl('c'), Op::Interrupt, "interrupt"),
    bind(C::Folded, ctrl('o'), Op::Unfold, "deeper"),
    bind(C::Dug, meta(','), Op::Back, "back"),
    after_ctrl_x(C::Changed, ctrl('d'), Op::Old, "old lines"),
    after_ctrl_x(C::Following, char('a'), Op::Selection, "region"),
    after_ctrl_x(C::Following, char('p'), Op::Toggle, "code"),
    after_ctrl_x(C::Following, ctrl('e'), Op::Follow, "unfollow"),
    bind(C::Global, key(K::Tab), Op::NextPane, "pane"),
    also(C::Global, key(K::BackTab), Op::PrevPane),
    bind(C::Global, ctrl('x'), Op::Prefix(Lead::Main), "more"),
    after_ctrl_x(C::Global, char('o'), Op::NextPane, "other"),
    also(C::Global, meta('.'), Op::Dig),
    after_ctrl_x(C::Global, ctrl('e'), Op::Follow, "follow"),
    Binding {
        context: C::Global,
        chord: Chord::Jump,
        op: Op::Jump,
        listing: Listing::As("jump"),
    },
    // The hint line has no room for the help either: the opening names its command.
    also_after_ctrl_x(C::Global, char('?'), Op::Help),
    also_after_ctrl_x(C::Global, char(','), Op::Settings),
    also_after_ctrl_x(C::Global, char('.'), Op::Permissions),
    after_ctrl_x(C::Global, ctrl('c'), Op::Quit, "quit"),
    // The hint line has no room for these everywhere: the code pane names the first, and the
    // notice of a bookmark set names the two that go through them.
    also(C::Global, ctrl('s'), Op::Search),
    also(C::Global, ctrl('r'), Op::SearchBack),
    also_after_ctrl_x(C::Global, char('\''), Op::Bookmark),
    also_after_ctrl_x(C::Global, char(']'), Op::NextMark),
    also_after_ctrl_x(C::Global, char('['), Op::PrevMark),
];

/// The bindings of the Vim style that are its own. In a pane a character alone is a key, as in
/// Vim's normal mode. Where text is typed, and where a key is the same in both styles, the Vim
/// style has the rows of [`EMACS`] that [`shared`] names.
const VIM: &[Binding] = &[
    bind(C::List, key(K::Enter), Op::Visit, "go"),
    bind(C::List, char('t'), Op::Flip, "toggle"),
    bind(C::List, char('j'), Op::Down, "next"),
    also(C::List, key(K::Down), Op::Down),
    bind(C::List, char('k'), Op::Up, "previous"),
    also(C::List, key(K::Up), Op::Up),
    bind(C::List, char('K'), Op::Raise, "up"),
    bind(C::List, char('J'), Op::Lower, "down"),
    bind(C::List, char('H'), Op::Move(Column::Main), "main"),
    also(C::List, key(K::Left), Op::Move(Column::Main)),
    bind(C::List, char('L'), Op::Move(Column::Side), "side"),
    also(C::List, key(K::Right), Op::Move(Column::Side)),
    bind(C::List, key(K::Esc), Op::Cancel, "close"),
    also(C::List, char('q'), Op::Cancel),
    bind(C::Tuning, key(K::Enter), Op::Choose, "change"),
    bind(C::Tuning, key(K::Right), Op::Right, "next value"),
    also(C::Tuning, key(K::Left), Op::Left),
    bind(C::Tuning, ctrl('d'), Op::EraseNext, "default"),
    also(C::Tuning, key(K::Delete), Op::EraseNext),
    bind(C::Tuning, key(K::Esc), Op::Cancel, "close"),
    bind(C::Tuning, key(K::Down), Op::Down, "down"),
    also(C::Tuning, ctrl('n'), Op::Down),
    bind(C::Tuning, key(K::Up), Op::Up, "up"),
    also(C::Tuning, ctrl('p'), Op::Up),
    also(C::Tuning, key(K::Backspace), Op::Erase),
    also(C::Tuning, ctrl('h'), Op::Erase),
    also(C::Tuning, ctrl('r'), Op::Yank),
    // The next match and the one before while the text sought is typed, as Vim has them.
    bind(C::Searching, ctrl('g'), Op::Search, "next"),
    bind(C::Searching, ctrl('t'), Op::SearchBack, "previous"),
    bind(C::Searching, key(K::Enter), Op::Stay, "stay"),
    bind(C::Searching, key(K::Esc), Op::Cancel, "back"),
    also(C::Searching, key(K::Backspace), Op::Erase),
    also(C::Searching, ctrl('h'), Op::Erase),
    also(C::Searching, ctrl('r'), Op::Yank),
    bind(C::Marking, key(K::Enter), Op::Attach, "attach"),
    bind(C::Marking, char('y'), Op::Copy, "copy"),
    bind(C::Marking, key(K::Esc), Op::Cancel, "drop"),
    also(C::Marking, char('v'), Op::Cancel),
    bind(C::Pointing, key(K::Enter), Op::Dig, "dig"),
    also_led(Lead::Go, C::Pointing, char('d'), Op::Dig),
    bind(C::Pointing, char('l'), Op::Right, "next name"),
    also(C::Pointing, char('w'), Op::Right),
    also(C::Pointing, key(K::Right), Op::Right),
    also(C::Pointing, key(K::Tab), Op::Right),
    bind(C::Pointing, char('h'), Op::Left, "previous"),
    also(C::Pointing, char('b'), Op::Left),
    also(C::Pointing, key(K::Left), Op::Left),
    also(C::Pointing, key(K::BackTab), Op::Left),
    bind(C::Pointing, key(K::Esc), Op::Cancel, "drop"),
    bind(C::Code, char('v'), Op::Mark, "mark"),
    also(C::Code, char('V'), Op::Mark),
    bind(C::Code, key(K::Enter), Op::Ask, "ask"),
    led(Lead::Go, C::Code, char('d'), Op::Dig, "dig"),
    led(Lead::Main, C::Code, char('F'), Op::Edit, "editor"),
    bind(C::Code, char('m'), Op::Bookmark, "bookmark"),
    led(Lead::Go, C::Code, char('p'), Op::Piece, "piece"),
    bind(C::Code, char('j'), Op::Down, "down"),
    also(C::Code, key(K::Down), Op::Down),
    bind(C::Code, char('k'), Op::Up, "up"),
    also(C::Code, key(K::Up), Op::Up),
    bind(C::Code, ctrl('d'), Op::PageDown, "page"),
    also(C::Code, ctrl('f'), Op::PageDown),
    also(C::Code, key(K::PageDown), Op::PageDown),
    bind(C::Code, ctrl('u'), Op::PageUp, "back"),
    also(C::Code, ctrl('b'), Op::PageUp),
    also(C::Code, key(K::PageUp), Op::PageUp),
    led(Lead::Go, C::Code, char('g'), Op::Top, "top"),
    also(C::Code, key(K::Home), Op::Top),
    bind(C::Code, char('G'), Op::Bottom, "end"),
    also(C::Code, key(K::End), Op::Bottom),
    bind(C::Code, char('h'), Op::Left, "left"),
    also(C::Code, key(K::Left), Op::Left),
    bind(C::Code, char('l'), Op::Right, "right"),
    also(C::Code, key(K::Right), Op::Right),
    bind(C::Choosing, key(K::Enter), Op::Apply, "apply"),
    bind(C::Choosing, char('l'), Op::Right, "next verb"),
    also(C::Choosing, key(K::Right), Op::Right),
    also(C::Choosing, key(K::Tab), Op::Right),
    bind(C::Choosing, char('h'), Op::Left, "previous"),
    also(C::Choosing, key(K::Left), Op::Left),
    also(C::Choosing, key(K::BackTab), Op::Left),
    bind(C::Choosing, key(K::Esc), Op::Cancel, "close"),
    also(C::Choosing, char('q'), Op::Cancel),
    bind(C::Items, key(K::Enter), Op::Choose, "verbs"),
    Binding {
        context: C::Items,
        chord: Chord::Digit,
        op: Op::Number,
        listing: Listing::As("item"),
    },
    bind(C::Items, char('j'), Op::Down, "next"),
    also(C::Items, key(K::Down), Op::Down),
    bind(C::Items, char('k'), Op::Up, "previous"),
    also(C::Items, key(K::Up), Op::Up),
    bind(C::Items, ctrl('d'), Op::PageDown, "more"),
    also(C::Items, ctrl('f'), Op::PageDown),
    also(C::Items, key(K::PageDown), Op::PageDown),
    bind(C::Items, ctrl('u'), Op::PageUp, "back"),
    also(C::Items, ctrl('b'), Op::PageUp),
    also(C::Items, key(K::PageUp), Op::PageUp),
    led(Lead::Go, C::Items, char('g'), Op::Top, "first"),
    also(C::Items, key(K::Home), Op::Top),
    bind(C::Items, char('G'), Op::Bottom, "last"),
    also(C::Items, key(K::End), Op::Bottom),
    bind(C::Items, char('y'), Op::Copy, "copy"),
    bind(C::Prose, char('j'), Op::Down, "down"),
    also(C::Prose, key(K::Down), Op::Down),
    bind(C::Prose, char('k'), Op::Up, "up"),
    also(C::Prose, key(K::Up), Op::Up),
    bind(C::Prose, ctrl('d'), Op::PageDown, "page"),
    also(C::Prose, ctrl('f'), Op::PageDown),
    also(C::Prose, key(K::PageDown), Op::PageDown),
    bind(C::Prose, ctrl('u'), Op::PageUp, "back"),
    also(C::Prose, ctrl('b'), Op::PageUp),
    also(C::Prose, key(K::PageUp), Op::PageUp),
    led(Lead::Go, C::Prose, char('g'), Op::Top, "top"),
    also(C::Prose, key(K::Home), Op::Top),
    bind(C::Prose, char('G'), Op::Bottom, "end"),
    also(C::Prose, key(K::End), Op::Bottom),
    bind(C::Prose, char('y'), Op::Copy, "copy"),
    // A turn back and a turn on, with the keys Vim moves by paragraph with.
    bind(C::Conversation, char('{'), Op::PrevTurn, "prev turn"),
    also(C::Conversation, alt(K::Up), Op::PrevTurn),
    also(C::Conversation, option(K::Up), Op::PrevTurn),
    also(C::Conversation, with(K::Up, M::CONTROL), Op::PrevTurn),
    bind(C::Conversation, char('}'), Op::NextTurn, "next turn"),
    also(C::Conversation, alt(K::Down), Op::NextTurn),
    also(C::Conversation, option(K::Down), Op::NextTurn),
    also(C::Conversation, with(K::Down, M::CONTROL), Op::NextTurn),
    bind(C::Conversation, char('k'), Op::Up, "up"),
    also(C::Conversation, key(K::Up), Op::Up),
    bind(C::Conversation, char('j'), Op::Down, "down"),
    also(C::Conversation, key(K::Down), Op::Down),
    bind(C::Conversation, ctrl('u'), Op::PageUp, "back"),
    also(C::Conversation, ctrl('b'), Op::PageUp),
    also(C::Conversation, key(K::PageUp), Op::PageUp),
    bind(C::Conversation, ctrl('d'), Op::PageDown, "page"),
    also(C::Conversation, ctrl('f'), Op::PageDown),
    also(C::Conversation, key(K::PageDown), Op::PageDown),
    bind(C::Conversation, char('G'), Op::Bottom, "follow"),
    also(C::Conversation, key(K::End), Op::Bottom),
    led(Lead::Go, C::Conversation, char('g'), Op::Top, "top"),
    also(C::Conversation, key(K::Home), Op::Top),
    bind(C::Pane, char('i'), Op::Cancel, "input"),
    also(C::Pane, char('a'), Op::Cancel),
    bind(C::Pane, char(':'), Op::Command, "command"),
    bind(C::Pane, char('/'), Op::Search, "search"),
    also(C::Pane, char('?'), Op::SearchBack),
    also(C::Pane, char('n'), Op::Again),
    also(C::Pane, char('N'), Op::AgainBack),
    also(C::Pane, char('g'), Op::Prefix(Lead::Go)),
    also_led(Lead::Go, C::Pane, char('d'), Op::Dig),
    led(Lead::Main, C::Pane, key(K::Up), Op::Raise, "up"),
    led(Lead::Main, C::Pane, key(K::Down), Op::Lower, "down"),
    led(
        Lead::Main,
        C::Pane,
        key(K::Left),
        Op::Move(Column::Main),
        "to main",
    ),
    led(
        Lead::Main,
        C::Pane,
        key(K::Right),
        Op::Move(Column::Side),
        "to side",
    ),
    led(Lead::Main, C::Pane, char('^'), Op::Grow, "taller"),
    led(Lead::Main, C::Pane, char('-'), Op::Shrink, "shorter"),
    led(Lead::Window, C::Pane, char('K'), Op::Raise, "up"),
    led(Lead::Window, C::Pane, char('J'), Op::Lower, "down"),
    led(
        Lead::Window,
        C::Pane,
        char('H'),
        Op::Move(Column::Main),
        "to main",
    ),
    led(
        Lead::Window,
        C::Pane,
        char('L'),
        Op::Move(Column::Side),
        "to side",
    ),
    led(Lead::Window, C::Pane, char('+'), Op::Grow, "taller"),
    led(Lead::Window, C::Pane, char('-'), Op::Shrink, "shorter"),
    bind(C::Input, key(K::Esc), Op::Leave, "panes"),
    also(C::Input, ctrl('r'), Op::Yank),
    led(
        Lead::Main,
        C::Arrange,
        char('B'),
        Op::Panes,
        "panes and keys",
    ),
    led(Lead::Main, C::Arrange, char('0'), Op::Hide, "hide"),
    led(Lead::Main, C::Arrange, char('1'), Op::Zoom, "zoom"),
    led(Lead::Main, C::Arrange, char('}'), Op::Widen, "wider"),
    led(Lead::Main, C::Arrange, char('{'), Op::Narrow, "narrower"),
    led(Lead::Main, C::Arrange, char('+'), Op::Reset, "reset"),
    led(Lead::Window, C::Arrange, char('c'), Op::Hide, "hide"),
    also_led(Lead::Window, C::Arrange, char('q'), Op::Hide),
    led(Lead::Window, C::Arrange, char('o'), Op::Zoom, "zoom"),
    led(Lead::Window, C::Arrange, char('>'), Op::Widen, "wider"),
    led(Lead::Window, C::Arrange, char('<'), Op::Narrow, "narrower"),
    led(Lead::Window, C::Arrange, char('='), Op::Reset, "reset"),
    led(Lead::Main, C::Folded, char('z'), Op::Unfold, "deeper"),
    // Back from what was dug into, with the keys Vim goes back a jump and a tag with.
    bind(C::Dug, ctrl('o'), Op::Back, "back"),
    also(C::Dug, ctrl('t'), Op::Back),
    led(Lead::Main, C::Changed, char('D'), Op::Old, "old lines"),
    led(Lead::Main, C::Following, char('a'), Op::Selection, "region"),
    led(Lead::Main, C::Following, char('p'), Op::Toggle, "code"),
    led(Lead::Main, C::Following, char('E'), Op::Follow, "unfollow"),
    bind(C::Global, key(K::Tab), Op::NextPane, "pane"),
    also(C::Global, key(K::BackTab), Op::PrevPane),
    bind(C::Global, char(' '), Op::Prefix(Lead::Main), "more"),
    also(C::Global, ctrl('w'), Op::Prefix(Lead::Window)),
    led(Lead::Window, C::Global, char('w'), Op::NextPane, "other"),
    also_led(Lead::Window, C::Global, ctrl('w'), Op::NextPane),
    led(Lead::Window, C::Global, char('p'), Op::PrevPane, "previous"),
    also_led(Lead::Window, C::Global, char('W'), Op::PrevPane),
    led(Lead::Main, C::Global, char('o'), Op::NextPane, "other"),
    // From the input line too, where a character alone is typed.
    also(C::Global, meta('.'), Op::Dig),
    led(Lead::Main, C::Global, char('E'), Op::Follow, "follow"),
    Binding {
        context: C::Global,
        chord: Chord::Jump,
        op: Op::Jump,
        listing: Listing::As("jump"),
    },
    also_led(Lead::Main, C::Global, char('?'), Op::Help),
    also_led(Lead::Main, C::Global, char(','), Op::Settings),
    also_led(Lead::Main, C::Global, char('.'), Op::Permissions),
    // Quitting has a key that works from the input line as well.
    bind(C::Global, ctrl('q'), Op::Quit, "quit"),
    led(Lead::Main, C::Global, char('Q'), Op::Quit, "quit"),
    also_led(Lead::Main, C::Global, char('\''), Op::Bookmark),
    also_led(Lead::Main, C::Global, char(']'), Op::NextMark),
    also_led(Lead::Main, C::Global, char('['), Op::PrevMark),
];

/// Whether the Vim style takes the context's rows from [`EMACS`]: the input line, where text is
/// typed with the keys a shell has, and the states whose keys no style has a habit for.
fn shared(context: Context) -> bool {
    matches!(
        context,
        C::Input | C::CommandLine | C::Asked | C::Busy | C::Scored
    )
}

/// Every binding of a style, a context's in the order the hint line lists them.
fn table(keys: Keys) -> impl Iterator<Item = &'static Binding> + Clone {
    let (own, lent): (&[Binding], &[Binding]) = match keys {
        Keys::Emacs => (EMACS, &[]),
        Keys::Vim => (VIM, EMACS),
    };
    own.iter()
        .chain(lent.iter().filter(|binding| shared(binding.context)))
}

/// The keys of one state of the screen, for the help: each thing a key does there, under every
/// key that does it.
pub(crate) struct Section {
    pub(crate) title: &'static str,
    pub(crate) keys: Vec<Told>,
}

/// A row of the help: the keys, what they do, and the command that does the same, if any.
pub(crate) struct Told {
    pub(crate) keys: Vec<String>,
    pub(crate) does: &'static str,
    pub(crate) command: Option<&'static str>,
}

/// The states the help tells of, in its order, each with the contexts whose keys it lists.
const GUIDE: [(&str, &[Context]); 15] = [
    (
        "Everywhere",
        &[
            C::Global,
            C::Arrange,
            C::Busy,
            C::Folded,
            C::Dug,
            C::Changed,
        ],
    ),
    ("While your editor follows the code", &[C::Following]),
    ("While an agent asks for your leave", &[C::Asked]),
    ("A search", &[C::Searching]),
    ("The input line", &[C::Input]),
    ("A command in the input line", &[C::CommandLine]),
    ("The code pane", &[C::Code]),
    ("Lines marked in the code pane", &[C::Marking]),
    ("A name pointed at in the code pane", &[C::Pointing]),
    ("A pane of items", &[C::Items, C::Scored]),
    ("An item's verbs", &[C::Choosing]),
    ("A pane of text", &[C::Prose]),
    ("The conversation", &[C::Conversation]),
    ("Any pane, and the pane list", &[C::Pane, C::List]),
    ("The settings and permissions boxes", &[C::Tuning]),
];

/// Every binding of the style's table as the help lists it.
pub(crate) fn guide(keys: Keys) -> Vec<Section> {
    let section = |(title, contexts): &(&'static str, &'static [Context])| {
        let mut told: Vec<Told> = Vec::new();
        let of = |context: &'static Context| table(keys).filter(move |b| b.context == *context);
        for binding in contexts.iter().flat_map(of) {
            let does = about(binding.context, binding.op);
            let key = label(keys, binding.chord);
            match told.iter_mut().find(|told| told.does == does) {
                Some(same) if !same.keys.contains(&key) => same.keys.push(key),
                Some(_) => {}
                None => told.push(Told {
                    keys: vec![key],
                    does,
                    command: command(binding.context, binding.op),
                }),
            }
        }
        Section { title, keys: told }
    };
    GUIDE.iter().map(section).collect()
}

/// Returns the command that does the same as `op` in `context`. There is none in a search, the
/// pane list, the settings box or the input line, because typing a command would leave them.
fn command(context: Context, op: Op) -> Option<&'static str> {
    if matches!(context, C::Searching | C::List | C::Tuning | C::Input) {
        return None;
    }
    match op.call() {
        Call::Own(name, _) | Call::Skill(name) => Some(name),
        Call::Keys => None,
    }
}

/// Every op a key of either style has, those of the Emacs style first.
pub(crate) fn ops() -> Vec<Op> {
    let mut ops: Vec<Op> = Vec::new();
    for binding in EMACS.iter().chain(VIM) {
        if !ops.contains(&binding.op) {
            ops.push(binding.op);
        }
    }
    ops
}

/// The keys bound to an op, leaving out those that work only in the pane list or the settings box.
pub(crate) fn keys(keys: Keys, op: Op) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    let bound = table(keys).filter(|b| b.op == op && !matches!(b.context, C::List | C::Tuning));
    for binding in bound {
        let key = label(keys, binding.chord);
        if !labels.contains(&key) {
            labels.push(key);
        }
    }
    labels
}

/// The first key the style's table has for an op in a context, for a sentence that names it.
pub(crate) fn bound(keys: Keys, context: Context, op: Op) -> String {
    let bound = table(keys).find(|b| b.context == context && b.op == op);
    bound.map_or_else(|| "no key".to_owned(), |b| label(keys, b.chord))
}

/// `text` with each `{key name}` in it replaced by the key the style has for the command of that
/// name, the one that works where the command acts if there is one, or by the command where no
/// key does what it does. Whatever names a key from outside this crate, the skill and the agent
/// included, writes it so.
pub(crate) fn spell(keys: Keys, text: &str) -> String {
    const OPENS: &str = "{key ";
    let mut spelled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(OPENS) {
        let after = &rest[at + OPENS.len()..];
        let named = after
            .find('}')
            .map(|end| (&after[..end], &after[end + 1..]));
        let op = named.and_then(|(name, _)| crate::call::keyed(name));
        match (named, op) {
            (Some((name, following)), Some(op)) => {
                spelled.push_str(&rest[..at]);
                let there = table(keys).find(|b| b.context == op.place() && b.op == op);
                let key = there.map(|b| label(keys, b.chord));
                match key.or_else(|| self::keys(keys, op).into_iter().next()) {
                    Some(key) => spelled.push_str(&key),
                    None => spelled.push_str(&format!("/{name}")),
                }
                rest = following;
            }
            (Some(_) | None, _) => {
                spelled.push_str(&rest[..at + OPENS.len()]);
                rest = after;
            }
        }
    }
    spelled.push_str(rest);
    spelled
}

/// What an op does in a context, as the help says it.
pub(crate) fn about(context: Context, op: Op) -> &'static str {
    match (op, context) {
        (Op::Choose, C::Tuning) => {
            "goes to the setting's next value, or opens its text or its colours, and then keeps \
             the one chosen"
        }
        (Op::Right, C::Tuning) => "goes to the next value or colour, or opens the colours",
        (Op::Left, C::Tuning) => "goes to the value or colour before",
        (Op::Down, C::Tuning) => "goes to the next setting, or down the colours",
        (Op::Up, C::Tuning) => "goes to the setting before, or up the colours",
        (Op::EraseNext, C::Tuning) => "puts the setting back to its default",
        (Op::Erase, C::Tuning) => "erases the last character of the value typed",
        (Op::Yank, C::Tuning) => "adds the clipboard's text to the value typed",
        (Op::Cancel, C::Tuning) => "leaves the text or the colours, or closes the box",
        (Op::Settings, _) => "opens the settings box, to see and change every setting",
        (Op::Permissions, _) => {
            "opens the permissions box, to see and change what the agent may reach"
        }
        (Op::AllowOnce, _) => "lets the agent have what it asks for, this once",
        (Op::AllowSession, _) => {
            "lets the agent have the whole directory the box names, while the session runs"
        }
        (Op::AllowAlways, _) => "lets the agent have that directory from now on",
        (Op::Deny, _) => "does not let the agent have what it asks for",
        (Op::NextPane, _) => "goes to the next pane, the conversation or the input line",
        (Op::PrevPane, _) => "goes to the one before",
        (Op::Prefix(_), _) => "begins a chord; the hint line then shows the keys that end it",
        (Op::Leave, _) => "leaves the input line for the pane you were last in",
        (Op::Command, _) => "goes to the input line and starts a command",
        (Op::Again, _) => "goes to the next match of the last search",
        (Op::AgainBack, _) => "goes to the match before of the last search",
        (Op::Jump, _) => {
            "goes to the pane whose title bar shows that letter, and shows it if hidden"
        }
        (Op::Number, _) => "selects the item of that number",
        (Op::Search, C::Searching) => "goes to the next match",
        (Op::Search, _) => "searches the focused pane",
        (Op::SearchBack, C::Searching) => "goes to the match before",
        (Op::SearchBack, _) => "searches the focused pane backwards",
        (Op::Stay, _) => "ends the search where it is",
        (Op::Cancel, C::Searching) => "goes back to where the search began",
        (Op::Yank, C::Searching) => "seeks the clipboard's text",
        (Op::Erase, C::Searching) => "takes a character off what is sought",
        (Op::Cancel, C::List) => "closes the pane list",
        (Op::Cancel, C::Marking) => "drops the mark",
        (Op::Cancel, C::Pointing) => "stops pointing",
        (Op::Cancel, C::Choosing) => "closes the verbs",
        (Op::Cancel, C::Input) => "detaches the lines attached to your remark, or drops the mark",
        (Op::Cancel, _) => "goes back to the input line",
        (Op::Interrupt, _) => "interrupts the agent's turn",
        (Op::Quit, _) => "quits; the session can be resumed",
        (Op::Down, C::List | C::Items) => "selects the next one",
        (Op::Down, C::Input) => "goes down a row, and past the last to the newer remark",
        (Op::Down, _) => "goes down a line",
        (Op::Up, C::List | C::Items) => "selects the one before",
        (Op::Up, C::Input) => "goes up a row, and past the first to the older remark",
        (Op::Up, _) => "goes up a line",
        (Op::PageDown, C::Input) => "pages the code down",
        (Op::PageDown, C::Items) => "pages down through a long detail",
        (Op::PageDown, _) => "goes a page down",
        (Op::PageUp, C::Input) => "pages the code up",
        (Op::PageUp, C::Items) => "pages up through a long detail",
        (Op::PageUp, _) => "goes a page up",
        (Op::Top, C::Items) => "selects the first item",
        (Op::Top, C::Input) => "goes to the start of the text",
        (Op::Top, _) => "goes to the top",
        (Op::Bottom, C::Items) => "selects the last item",
        (Op::Bottom, C::Input) => "goes to the end of the text",
        (Op::Bottom, C::Conversation) => "goes to the end, and follows what is said again",
        (Op::Bottom, _) => "goes to the bottom",
        (Op::Left, C::Pointing) => "points at the name before",
        (Op::Left, C::Choosing) => "goes to the verb before",
        (Op::Left, C::Code) => "scrolls to the left",
        (Op::Left, _) => "goes a character back",
        (Op::Right, C::Pointing) => "points at the next name of the line",
        (Op::Right, C::Choosing) => "goes to the next verb",
        (Op::Right, C::Code) => "scrolls to the right",
        (Op::Right, _) => "goes a character forward",
        (Op::WordLeft, _) => "goes a word back",
        (Op::WordRight, _) => "goes a word forward",
        (Op::Piece, _) => "goes back to the piece",
        (Op::Mark, C::Input) => "sets the mark, to copy or kill from there to the cursor",
        (Op::Mark, _) => "starts marking lines at the cursor",
        (Op::Attach, _) => "attaches the marked lines to your next remark",
        (Op::Copy, C::Marking) => "copies the marked lines",
        (Op::Louder, _) => "raises the selected finding's score by one",
        (Op::Softer, _) => "lowers the selected finding's score by one",
        (Op::Copy, C::Items) => "copies the selected item with its detail",
        (Op::Copy, C::Input) => "copies from the mark to the cursor",
        (Op::Copy, _) => "copies the text",
        (Op::Yank, _) => "yanks the clipboard's text",
        (Op::Ask, _) => "attaches the cursor's line to your next remark",
        (Op::Edit, _) => "opens the cursor's line in your editor",
        (Op::Selection, _) => "attaches the editor's region, or its line, to your next remark",
        (Op::Toggle, _) => "shows or hides the code pane",
        (Op::Follow, C::Following) => "stops the editor following the code",
        (Op::Follow, _) => "has your editor follow the code",
        (Op::Choose, _) => "opens the item's verbs, or acts at once where the item says so",
        (Op::Apply, _) => "applies the verb",
        (Op::Send, C::CommandLine) => "runs the command",
        (Op::Send, _) => "sends your remark to the agent",
        (Op::Newline, _) => "starts a new line",
        (Op::Erase, _) => "erases the character before",
        (Op::EraseNext, _) => "erases the character after",
        (Op::Start, _) => "goes to the start of the row, again for the start of the line",
        (Op::End, _) => "goes to the end of the row, again for the end of the line",
        (Op::KillEnd, _) => "kills to the end of the line",
        (Op::KillStart, _) => "kills to the start of the line",
        (Op::KillWord, _) => "kills the word before",
        (Op::KillNextWord, _) => "kills the word after",
        (Op::Older, _) => "brings the remark before from the history",
        (Op::Newer, _) => "brings the remark after from the history",
        (Op::Complete, _) => "completes the command's name",
        (Op::PrevTurn, _) => "goes to the start of the turn before",
        (Op::NextTurn, _) => "goes to the start of the turn after",
        (Op::LastTurn, _) => "scrolls the conversation to the start of the latest turn",
        (Op::Unfold, _) => "opens the next fold of the turn being read, or closes them all",
        (Op::Dig, C::Pointing) => "digs into the name pointed at: shows where it is defined",
        (Op::Dig, _) => {
            "points at a name on the cursor's line of the code, to dig into; with the code in \
             your editor, digs into the symbol at its point"
        }
        (Op::Back, _) => "goes back one step from the code dug into",
        (Op::Bookmark, _) => {
            "bookmarks the cursor's line or the marked lines, or takes their bookmark off"
        }
        (Op::NextMark, _) => "goes to the next bookmark",
        (Op::PrevMark, _) => "goes to the bookmark before",
        (Op::Old, _) => "shows every line the change removed from the file, or only the piece's",
        (Op::Panes, _) => "opens the pane list, to show, hide, move or go to any pane",
        (Op::Hide, _) => "hides the focused pane, or ends a zoom",
        (Op::Zoom, _) => "zooms on the focused pane, and again ends the zoom",
        (Op::Flip, _) => "shows the pane if it is hidden, and hides it if not",
        (Op::Visit, _) => "goes to the pane",
        (Op::Raise, _) => "moves the pane up its column",
        (Op::Lower, _) => "moves the pane down its column",
        (Op::Move(Column::Main), _) => "moves the pane to the main column",
        (Op::Move(Column::Side), _) => "moves the pane to the side column",
        (Op::Grow, _) => "makes the pane taller",
        (Op::Shrink, _) => "makes the pane shorter",
        (Op::Widen, _) => "makes the side column wider",
        (Op::Narrow, _) => "makes the side column narrower",
        (Op::Reset, _) => "puts the screen back as it is by default",
        (Op::Help, _) => "shows this help, or puts it away",
    }
}

/// Whether a chord can be pressed with these contexts in force: where text is typed, a
/// character alone is typed and is no key.
fn reachable(contexts: &[Context], chord: Chord) -> bool {
    let plain = match chord {
        Chord::Now(key) => key.modifiers.is_empty() && matches!(key.code, KeyCode::Char(_)),
        Chord::Digit => true,
        Chord::After(..) | Chord::Jump => false,
    };
    !(plain && contexts.iter().any(|context| context.types()))
}

/// The op a key has in the first of the contexts in force that binds it.
pub(crate) fn find(keys: Keys, contexts: &[Context], pending: Pending, event: KeyEvent) -> Found {
    let key = normalize(event);
    let chord = match pending {
        Pending::Nothing => Chord::Now(key),
        Pending::Lead(lead) => Chord::After(lead, key),
    };
    if !reachable(contexts, chord) {
        return Found::Unbound;
    }
    let op = contexts.iter().find_map(|context| {
        table(keys)
            .find(|b| b.context == *context && b.chord.takes(chord))
            .map(|b| b.op)
    });
    match op {
        Some(Op::Prefix(lead)) => Found::Prefix(lead),
        Some(op) => Found::Op(op),
        None => Found::Unbound,
    }
}

/// The character a key types, if it types one.
pub(crate) fn typed(event: KeyEvent) -> Option<char> {
    let key = normalize(event);
    match key.code {
        KeyCode::Char(c) if key.modifiers.is_empty() => Some(c),
        _ => None,
    }
}

/// Jump keys after the main lead, one for each name in turn. Each name takes the first letter in
/// it, read left to right and lowercased, that no name before it took and no binding after the
/// lead has in any context; a name with none of its letters free takes the first free letter of
/// the alphabet.
pub(crate) fn jumps<'a>(keys: Keys, names: impl IntoIterator<Item = &'a str>) -> Vec<Option<char>> {
    let mut taken: Vec<char> = table(keys)
        .filter_map(|binding| match binding.chord {
            Chord::After(
                Lead::Main,
                Key {
                    code: KeyCode::Char(c),
                    modifiers: KeyModifiers::NONE,
                },
            ) if c.is_ascii_lowercase() => Some(c),
            Chord::Now(_) | Chord::After(..) | Chord::Jump | Chord::Digit => None,
        })
        .collect();
    names
        .into_iter()
        .map(|name| {
            let own = name
                .chars()
                .filter(char::is_ascii_alphabetic)
                .map(|c| c.to_ascii_lowercase());
            let key = own.chain('a'..='z').find(|c| !taken.contains(c));
            taken.extend(key);
            key
        })
        .collect()
}

/// The listed bindings of the contexts in force that no earlier context shadows and that can be
/// pressed there: before a lead, the single keys; after one, only the chords it starts.
pub(crate) fn hints(keys: Keys, contexts: &[Context], pending: Pending) -> Vec<Hint> {
    let mut hints = Vec::new();
    for (n, context) in contexts.iter().enumerate() {
        for binding in table(keys).filter(|b| b.context == *context) {
            let Listing::As(word) = binding.listing else {
                continue;
            };
            let after = match binding.chord {
                Chord::After(lead, _) => Pending::Lead(lead),
                Chord::Jump => Pending::Lead(Lead::Main),
                Chord::Now(_) | Chord::Digit => Pending::Nothing,
            };
            let shadowed =
                table(keys).any(|b| contexts[..n].contains(&b.context) && b.chord == binding.chord);
            if after == pending && !shadowed && reachable(contexts, binding.chord) {
                hints.push(Hint {
                    context: *context,
                    keys: label(keys, binding.chord),
                    word,
                });
            }
        }
    }
    hints
}

/// The keys the opening names, as the table lists them: send, a new line, the next pane, quit.
pub(crate) fn opening(keys: Keys) -> Vec<Hint> {
    const NAMED: [(Context, Op); 4] = [
        (C::Input, Op::Send),
        (C::Input, Op::Newline),
        (C::Global, Op::NextPane),
        (C::Global, Op::Quit),
    ];
    NAMED
        .iter()
        .filter_map(|(context, op)| {
            table(keys).find_map(|b| match b.listing {
                Listing::As(word) if b.context == *context && b.op == *op => Some(Hint {
                    context: *context,
                    keys: label(keys, b.chord),
                    word,
                }),
                Listing::As(_) | Listing::Unlisted => None,
            })
        })
        .collect()
}

impl Chord {
    /// Whether a binding on this chord takes the chord pressed.
    fn takes(self, pressed: Chord) -> bool {
        match (self, pressed) {
            (Chord::Digit, Chord::Now(key)) => {
                key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char(c) if c.is_ascii_digit())
            }
            (Chord::Jump, Chord::After(Lead::Main, key)) => {
                key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char(c) if c.is_ascii_lowercase())
            }
            (bound, pressed) => bound == pressed,
        }
    }
}

/// Shift is part of the character a terminal reports, so it is dropped from character keys.
fn normalize(event: KeyEvent) -> Key {
    let modifiers = match event.code {
        KeyCode::Char(_) | KeyCode::BackTab => event.modifiers - KeyModifiers::SHIFT,
        _ => event.modifiers,
    };
    Key {
        code: event.code,
        modifiers,
    }
}

/// The key that starts a lead's chords, as the style writes it.
pub(crate) fn lead(keys: Keys, lead: Lead) -> String {
    let starts = table(keys).find_map(|b| match (b.op, b.chord) {
        (Op::Prefix(opened), Chord::Now(key)) if opened == lead => Some(name(keys, key)),
        _ => None,
    });
    starts.unwrap_or_default()
}

/// A chord as the style writes it. Vim's style writes the two keys of `g g` as one word, as Vim
/// does.
pub(crate) fn label(keys: Keys, chord: Chord) -> String {
    match chord {
        Chord::Now(key) => name(keys, key),
        Chord::After(Lead::Go, key) => format!("{}{}", lead(keys, Lead::Go), name(keys, key)),
        Chord::After(by, key) => format!("{} {}", lead(keys, by), name(keys, key)),
        Chord::Jump => format!("{} key", lead(keys, Lead::Main)),
        Chord::Digit => "0-9".to_string(),
    }
}

/// A key as the style writes it: `C-n`, `M-v` and `RET` as Emacs does, or `Ctrl-n`, `Alt-v` and
/// `Enter`.
fn name(keys: Keys, key: Key) -> String {
    let emacs = keys == Keys::Emacs;
    let word = |emacs_word: &str, vim_word: &str| match keys {
        Keys::Emacs => emacs_word.to_string(),
        Keys::Vim => vim_word.to_string(),
    };
    let base = match key.code {
        KeyCode::Char(' ') => word("SPC", "Space"),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Enter => word("RET", "Enter"),
        KeyCode::Tab => "Tab".to_string(),
        KeyCode::BackTab => word("S-Tab", "Shift-Tab"),
        KeyCode::Esc => "Esc".to_string(),
        KeyCode::Up => "↑".to_string(),
        KeyCode::Down => "↓".to_string(),
        KeyCode::Left => "←".to_string(),
        KeyCode::Right => "→".to_string(),
        KeyCode::PageUp => "PgUp".to_string(),
        KeyCode::PageDown => "PgDn".to_string(),
        KeyCode::Home => "Home".to_string(),
        KeyCode::End => "End".to_string(),
        KeyCode::Backspace => word("DEL", "Backspace"),
        KeyCode::Delete => "Del".to_string(),
        other => format!("{other:?}"),
    };
    let (control, alt) = match emacs {
        true => ("C-", "M-"),
        false => ("Ctrl-", "Alt-"),
    };
    match (
        key.modifiers.contains(KeyModifiers::CONTROL),
        key.modifiers.contains(KeyModifiers::ALT),
    ) {
        (true, true) => format!("{control}{alt}{base}"),
        (true, false) => format!("{control}{base}"),
        (false, true) => format!("{alt}{base}"),
        (false, false) => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    const STYLES: [Keys; 2] = [Keys::Emacs, Keys::Vim];

    fn op(contexts: &[Context], event: KeyEvent) -> Option<Op> {
        match find(Keys::Emacs, contexts, Pending::Nothing, event) {
            Found::Op(op) => Some(op),
            Found::Prefix(_) | Found::Unbound => None,
        }
    }

    /// The contexts in force with the code pane in focus and nothing else going on.
    const IN_CODE: [Context; 4] = [C::Code, C::Pane, C::Arrange, C::Global];
    const IN_INPUT: [Context; 3] = [C::Input, C::Arrange, C::Global];

    fn plain(c: char) -> KeyEvent {
        press(KeyCode::Char(c), KeyModifiers::NONE)
    }

    /// What the keys pressed one after another come to in Vim's style.
    fn vim(contexts: &[Context], keys: &[KeyEvent]) -> Found {
        let mut pending = Pending::Nothing;
        let mut found = Found::Unbound;
        for key in keys {
            found = find(Keys::Vim, contexts, pending, *key);
            pending = match found {
                Found::Prefix(lead) => Pending::Lead(lead),
                Found::Op(_) | Found::Unbound => Pending::Nothing,
            };
        }
        found
    }

    #[test]
    fn the_guide_lists_every_key_of_the_table() {
        for style in STYLES {
            let guide = guide(style);
            for binding in table(style) {
                let at = GUIDE
                    .iter()
                    .position(|(_, contexts)| contexts.contains(&binding.context));
                let section = at.map(|at| &guide[at]);
                let key = label(style, binding.chord);
                let told =
                    section.is_some_and(|s| s.keys.iter().any(|told| told.keys.contains(&key)));
                assert!(told, "{style:?} {:?} {key}", binding.context);
            }
        }
    }

    #[test]
    fn the_first_context_in_force_wins() {
        let found = find(
            Keys::Emacs,
            &[Context::CommandLine, Context::Input, Context::Global],
            Pending::Nothing,
            press(KeyCode::Tab, KeyModifiers::NONE),
        );
        assert!(matches!(found, Found::Op(Op::Complete)));
    }

    #[test]
    fn ctrl_x_waits_for_its_second_key() {
        let contexts = [Context::Input, Context::Global];
        let ctrl_x = press(KeyCode::Char('x'), KeyModifiers::CONTROL);
        let ctrl_c = press(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(matches!(
            find(Keys::Emacs, &contexts, Pending::Nothing, ctrl_x),
            Found::Prefix(Lead::Main)
        ));
        assert!(matches!(
            find(Keys::Emacs, &contexts, Pending::Lead(Lead::Main), ctrl_c),
            Found::Op(Op::Quit)
        ));
    }

    #[test]
    fn a_letter_after_ctrl_x_jumps_unless_a_binding_takes_it() {
        let contexts = [Context::Following, Context::Global];
        let letter = |c| press(KeyCode::Char(c), KeyModifiers::NONE);
        let after = |c| find(Keys::Emacs, &contexts, Pending::Lead(Lead::Main), letter(c));
        assert!(matches!(after('b'), Found::Op(Op::Jump)));
        assert!(matches!(after('o'), Found::Op(Op::NextPane)));
        assert!(matches!(after('p'), Found::Op(Op::Toggle)));
        assert!(matches!(after('1'), Found::Unbound));
    }

    #[test]
    fn shifted_characters_match_their_character() {
        let found = find(
            Keys::Emacs,
            &[Context::Conversation],
            Pending::Nothing,
            press(KeyCode::Char('>'), KeyModifiers::ALT | KeyModifiers::SHIFT),
        );
        assert!(matches!(found, Found::Op(Op::Bottom)));
    }

    /// Every form the terminals send for the word keys, as crossterm reports it.
    #[test]
    fn every_terminal_form_of_a_word_key_is_bound() {
        let input = [Context::Input, Context::Global];
        let alt = KeyModifiers::ALT;
        let forms = [
            // ESC b, from M-b or from Alt-Left in Terminal.app and iTerm2's natural editing.
            (press(KeyCode::Char('b'), alt), Op::WordLeft),
            // CSI 1;3D from Alt-Left in iTerm2, kitty, WezTerm and through tmux.
            (press(KeyCode::Left, alt), Op::WordLeft),
            // CSI 1;9D from Option-Left in older iTerm2.
            (press(KeyCode::Left, KeyModifiers::SUPER), Op::WordLeft),
            // CSI 1;5D from C-Left.
            (press(KeyCode::Left, KeyModifiers::CONTROL), Op::WordLeft),
            (press(KeyCode::Char('f'), alt), Op::WordRight),
            (press(KeyCode::Right, alt), Op::WordRight),
            (press(KeyCode::Right, KeyModifiers::SUPER), Op::WordRight),
            (press(KeyCode::Right, KeyModifiers::CONTROL), Op::WordRight),
            // ESC DEL from Alt-Backspace; ESC C-h where Backspace sends C-h.
            (press(KeyCode::Backspace, alt), Op::KillWord),
            (
                press(KeyCode::Char('h'), KeyModifiers::CONTROL | alt),
                Op::KillWord,
            ),
            // C-w, which iTerm2's natural editing sends for Option-Backspace.
            (
                press(KeyCode::Char('w'), KeyModifiers::CONTROL),
                Op::KillWord,
            ),
            // ESC d from M-d; CSI 3;3~ from Alt-Delete.
            (press(KeyCode::Char('d'), alt), Op::KillNextWord),
            (press(KeyCode::Delete, alt), Op::KillNextWord),
            // ESC RET from M-RET; C-j as LF.
            (press(KeyCode::Enter, alt), Op::Newline),
            (
                press(KeyCode::Char('j'), KeyModifiers::CONTROL),
                Op::Newline,
            ),
        ];
        for (event, expected) in forms {
            assert_eq!(op(&input, event), Some(expected), "{event:?}");
        }
    }

    #[test]
    fn in_the_emacs_style_no_pane_binds_a_plain_character_but_those_of_a_score() {
        for binding in EMACS.iter().filter(|b| b.context != C::Scored) {
            let Chord::Now(key) = binding.chord else {
                continue;
            };
            assert!(
                !(matches!(key.code, KeyCode::Char(_)) && key.modifiers.is_empty()),
                "{:?} binds {:?}",
                binding.context,
                key
            );
        }
    }

    #[test]
    fn jump_keys_prefer_a_letter_of_the_title() {
        for style in STYLES {
            let keys = jumps(
                style,
                [
                    "conversation",
                    "input",
                    "Plan",
                    "Synopsis",
                    "Batch",
                    "Backlog",
                ],
            );
            assert_eq!(
                keys,
                [
                    Some('c'),
                    Some('i'),
                    Some('l'),
                    Some('s'),
                    Some('b'),
                    Some('k')
                ],
                "{style:?}"
            );
        }
    }

    #[test]
    fn a_title_with_no_free_letter_takes_the_first_free_one() {
        let keys = jumps(Keys::Emacs, ["conversation", "input", "C", "?"]);
        assert_eq!(keys, [Some('c'), Some('i'), Some('b'), Some('d')]);
    }

    #[test]
    fn hints_leave_out_shadowed_keys() {
        let hints = hints(
            Keys::Emacs,
            &[Context::Marking, Context::Code],
            Pending::Nothing,
        );
        assert_eq!((hints[0].keys.as_str(), hints[0].word), ("RET", "attach"));
        assert!(!hints.iter().any(|h| h.word == "mark" || h.word == "ask"));
    }

    #[test]
    fn after_ctrl_x_only_its_chords_are_hinted() {
        let hints = hints(
            Keys::Emacs,
            &[Context::Input, Context::Global],
            Pending::Lead(Lead::Main),
        );
        let words: Vec<&str> = hints.iter().map(|h| h.word).collect();
        assert_eq!(words, ["other", "follow", "jump", "quit"]);
    }

    #[test]
    fn the_opening_names_four_keys_from_the_table() {
        let named = |style| -> Vec<(String, &str)> {
            let hints = opening(style).into_iter();
            hints.map(|h| (h.keys, h.word)).collect()
        };
        let keys = named(Keys::Emacs);
        assert_eq!(
            keys,
            [
                ("RET".to_string(), "send"),
                ("M-RET".to_string(), "newline"),
                ("Tab".to_string(), "pane"),
                ("C-x C-c".to_string(), "quit")
            ]
        );
        // Every one of Vim's four works from the input line, where the opening is read.
        assert_eq!(
            named(Keys::Vim),
            [
                ("Enter".to_string(), "send"),
                ("Alt-Enter".to_string(), "newline"),
                ("Tab".to_string(), "pane"),
                ("Ctrl-q".to_string(), "quit")
            ]
        );
    }

    #[test]
    fn every_key_is_bound_once_per_context() {
        for style in STYLES {
            let rows: Vec<&Binding> = table(style).collect();
            for (n, a) in rows.iter().enumerate() {
                for b in &rows[n + 1..] {
                    assert!(
                        !(a.context == b.context && a.chord == b.chord),
                        "{style:?} {:?} {:?} bound twice",
                        a.context,
                        a.chord
                    );
                }
            }
        }
    }

    #[test]
    fn each_op_is_listed_at_most_once_per_context_and_lead() {
        let led = |chord| match chord {
            Chord::After(lead, _) => Some(lead),
            Chord::Jump => Some(Lead::Main),
            Chord::Now(_) | Chord::Digit => None,
        };
        for style in STYLES {
            let rows: Vec<&Binding> = table(style).collect();
            for (n, a) in rows.iter().enumerate() {
                for b in &rows[n + 1..] {
                    let both = a.listing != Listing::Unlisted && b.listing != Listing::Unlisted;
                    let same = a.context == b.context && led(a.chord) == led(b.chord);
                    assert!(
                        !(both && same && a.op == b.op),
                        "{style:?} {:?} {:?}",
                        a.context,
                        a.op
                    );
                }
            }
        }
    }

    /// What the Emacs style does in a place, the Vim style does there too: the search alone
    /// starts from a pane, since in the input line its key is typed.
    #[test]
    fn vim_has_a_key_wherever_emacs_has_one() {
        let from_a_pane = [(C::Global, Op::Search), (C::Global, Op::SearchBack)];
        for binding in EMACS {
            let place = match from_a_pane.contains(&(binding.context, binding.op)) {
                true => C::Pane,
                false => binding.context,
            };
            let lead = |op| matches!(op, Op::Prefix(_));
            let bound = table(Keys::Vim).any(|b| {
                b.context == place && (b.op == binding.op || lead(b.op) && lead(binding.op))
            });
            assert!(bound, "{:?} {:?}", binding.context, binding.op);
        }
    }

    #[test]
    fn every_lead_a_chord_follows_has_a_key_that_starts_it() {
        for style in STYLES {
            for binding in table(style) {
                if let Chord::After(by, _) = binding.chord {
                    assert!(!lead(style, by).is_empty(), "{style:?} {by:?}");
                }
            }
        }
    }

    #[test]
    fn in_vim_a_character_is_a_key_in_a_pane_and_typed_in_the_input_line() {
        assert!(matches!(vim(&IN_CODE, &[plain('j')]), Found::Op(Op::Down)));
        assert!(matches!(
            vim(&IN_CODE, &[plain('G')]),
            Found::Op(Op::Bottom)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[plain('i')]),
            Found::Op(Op::Cancel)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[plain(':')]),
            Found::Op(Op::Command)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[plain('/')]),
            Found::Op(Op::Search)
        ));
        assert!(matches!(vim(&IN_CODE, &[plain('n')]), Found::Op(Op::Again)));
        for typed in ['j', 'G', 'i', ':', '/', ' ', 'g', '5'] {
            assert!(
                matches!(vim(&IN_INPUT, &[plain(typed)]), Found::Unbound),
                "{typed:?}"
            );
        }
        let escape = press(KeyCode::Esc, KeyModifiers::NONE);
        assert!(matches!(vim(&IN_INPUT, &[escape]), Found::Op(Op::Leave)));
        let searching = [C::Searching];
        assert!(matches!(vim(&searching, &[plain('n')]), Found::Unbound));
        assert!(matches!(vim(&[C::Tuning], &[plain('q')]), Found::Unbound));
    }

    #[test]
    fn vims_leads_start_their_chords() {
        let space = plain(' ');
        let ctrl_w = press(KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert!(matches!(vim(&IN_CODE, &[space]), Found::Prefix(Lead::Main)));
        assert!(matches!(
            vim(&IN_CODE, &[space, plain('Q')]),
            Found::Op(Op::Quit)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[space, plain('b')]),
            Found::Op(Op::Jump)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[space, plain('1')]),
            Found::Op(Op::Zoom)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[plain('g'), plain('g')]),
            Found::Op(Op::Top)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[plain('g'), plain('d')]),
            Found::Op(Op::Dig)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[plain('g'), plain('x')]),
            Found::Unbound
        ));
        assert!(matches!(
            vim(&IN_CODE, &[ctrl_w, plain('w')]),
            Found::Op(Op::NextPane)
        ));
        assert!(matches!(
            vim(&IN_CODE, &[ctrl_w, plain('o')]),
            Found::Op(Op::Zoom)
        ));
        // In the input line Ctrl-w is the key that kills a word, as in Vim's insert mode.
        assert!(matches!(vim(&IN_INPUT, &[ctrl_w]), Found::Op(Op::KillWord)));
        let ctrl_q = press(KeyCode::Char('q'), KeyModifiers::CONTROL);
        assert!(matches!(vim(&IN_INPUT, &[ctrl_q]), Found::Op(Op::Quit)));
    }

    #[test]
    fn the_hint_line_names_no_key_that_cannot_be_pressed_there() {
        let named = |contexts: &[Context], pending| -> Vec<String> {
            let hints = hints(Keys::Vim, contexts, pending).into_iter();
            hints.map(|hint| hint.keys).collect()
        };
        let input = named(&IN_INPUT, Pending::Nothing);
        assert!(input.contains(&"Esc".to_string()), "{input:?}");
        assert!(input.contains(&"Ctrl-q".to_string()), "{input:?}");
        assert!(!input.contains(&"Space".to_string()), "{input:?}");
        let code = named(&IN_CODE, Pending::Nothing);
        for key in ["v", "j", "i", "Space"] {
            assert!(code.contains(&key.to_string()), "{key} in {code:?}");
        }
        assert!(
            !code.iter().any(|key| key.starts_with("Space ")),
            "{code:?}"
        );
        let led = named(&IN_CODE, Pending::Lead(Lead::Go));
        assert_eq!(led, ["gd", "gp", "gg"]);
        let window = named(&IN_CODE, Pending::Lead(Lead::Window));
        assert!(
            window.iter().all(|key| key.starts_with("Ctrl-w ")),
            "{window:?}"
        );
        assert!(window.contains(&"Ctrl-w o".to_string()), "{window:?}");
    }

    #[test]
    fn each_style_writes_its_keys_its_own_way() {
        let zoom = |style| keys(style, Op::Zoom);
        assert_eq!(zoom(Keys::Emacs), ["C-x 1"]);
        assert_eq!(zoom(Keys::Vim), ["Space 1", "Ctrl-w o"]);
        assert_eq!(bound(Keys::Emacs, C::Input, Op::Send), "RET");
        assert_eq!(bound(Keys::Vim, C::Input, Op::Send), "Enter");
        assert_eq!(bound(Keys::Emacs, C::Code, Op::Top), "M-<");
        assert_eq!(bound(Keys::Vim, C::Code, Op::Top), "gg");
        assert_eq!(bound(Keys::Vim, C::Code, Op::PageDown), "Ctrl-d");
        assert_eq!(label(Keys::Emacs, Chord::Jump), "C-x key");
        assert_eq!(label(Keys::Vim, Chord::Jump), "Space key");
    }

    #[test]
    fn a_key_named_by_its_command_is_spelled_in_the_style() {
        let told = "{key next-bookmark} goes on and {key zoom} zooms; {key nothing} and {key";
        assert_eq!(
            spell(Keys::Emacs, told),
            "C-x ] goes on and C-x 1 zooms; {key nothing} and {key"
        );
        assert_eq!(
            spell(Keys::Vim, told),
            "Space ] goes on and Space 1 zooms; {key nothing} and {key"
        );
        // A command only the Vim style has a key for is named as a command in the other.
        assert_eq!(spell(Keys::Emacs, "{key search-again}"), "/search-again");
        assert_eq!(spell(Keys::Vim, "{key search-again}"), "n");
        assert_eq!(spell(Keys::Vim, "plain é text"), "plain é text");
    }
}
