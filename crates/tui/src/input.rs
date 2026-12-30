use std::ops::Range;

use host::{Delta, Enter, Pick, Pointer, Remark, Span};
use ratatui::crossterm::event::{KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::arrangement::{Arrangement, Change};
use crate::asking::Answer;
use crate::board::{Board, Code, Items, row};
use crate::conversation::{Opener, Way};
use crate::draft::Direction;
use crate::draw;
use crate::focus::{Focus, Mark, Verbs};
use crate::help;
use crate::keymap::{self, Found, Keys, Op, Pending};
use crate::layout::{self, Placement, Stop};
use crate::message;
use crate::name::{self, Name};
use crate::rearrange::Toward;
use crate::screen::{Reading, Screen};
use crate::search::Toward as Seek;
use crate::select::Selection;
use crate::sheet::Sheet;
use crate::tuning::Turn;

/// The verbs of an item whose score can be raised or lowered, as the contract names them.
pub(crate) const LOUDER: &str = "louder";
pub(crate) const SOFTER: &str = "softer";

/// What the owner asked for that the caller must carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    /// A remark for the skill, about the attached code lines if any. The caller shows it with
    /// [`Screen::said`] once it goes to the agent, or [`Screen::wait`] while it waits.
    Say(Remark),
    /// A verb applied to an item of an items pane.
    Pick(Pick),
    /// A command line: a command from the manifest by name, then its arguments if any.
    Command(String),
    /// Open these lines in the owner's editor.
    Edit(Span),
    /// Attach what is selected in the owner's editor to the next remark, with [`Screen::attach`].
    Selection,
    /// Show the code pane if it is hidden while the code is read in the editor, or hide it.
    Toggle,
    /// Start following the code in Emacs, or stop following it while an editor does.
    Follow,
    /// The owner chose which removed lines are shown, as [`Screen::old`] says, for the caller to
    /// show the same in the owner's editor.
    Old,
    /// The owner changed the arrangement of the screen; this is the arrangement now, for the
    /// caller to keep and give back with [`Screen::arrange`] next time.
    Arranged(Arrangement),
    /// Dig into this name of the code, which the owner pointed at.
    Dig(Pointer),
    /// Dig into the name at the point of the owner's editor, with [`Screen::notice`] when it has
    /// none.
    Point,
    /// The owner asks how to use the interface, which the keys and commands of [`crate::help`]
    /// answer.
    Wonder(String),
    /// Go back from the code that was dug into.
    Back,
    /// Bookmark these lines, or take the bookmarks on them off; with none, the lines selected in
    /// the owner's editor.
    Bookmark(Option<Span>),
    /// Go to the bookmark this way from the one on screen.
    Hop(host::Way),
    /// Put this text, which the owner chose or killed, on the owner's clipboard.
    Copy(String),
    /// Paste the clipboard's text with [`Screen::paste`].
    Yank,
    /// Show the settings, with [`Screen::tune`].
    Settings,
    /// Show what the agent may reach, with [`Screen::tune`].
    Permissions,
    /// The owner's answer to the question of [`Screen::question`].
    Answer(Answer),
    /// Turn the setting of this name, and show what came of it with [`Screen::tune`] or
    /// [`Screen::untuned`].
    Tune(String, Turn),
    Interrupt,
    Quit,
}

impl Screen {
    /// Applies a key to the screen and returns what, if anything, the caller must do.
    pub fn press(&mut self, key: KeyEvent) -> Option<Intent> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        self.selection = None;
        let pending = std::mem::replace(&mut self.pending, Pending::Nothing);
        let number = std::mem::take(&mut self.number);
        let before = self.arrangement.clone();
        let mut found = keymap::find(self.keys, &self.contexts(), pending, key);
        if let (Found::Unbound, true) = (&found, self.tuning.is_some()) {
            if let Some(c) = keymap::typed(key) {
                self.dictate(c.encode_utf8(&mut [0; 4]));
            }
            return None;
        }
        if let (Found::Unbound, true) = (&found, self.search.is_some()) {
            if let Some(c) = keymap::typed(key) {
                self.narrow(c.encode_utf8(&mut [0; 4]));
                return None;
            }
            self.stay();
            found = keymap::find(self.keys, &self.contexts(), pending, key);
        }
        let intent = match found {
            Found::Op(Op::Jump) => {
                self.jump(keymap::typed(key));
                None
            }
            Found::Op(Op::Number) => {
                self.number(number, keymap::typed(key));
                None
            }
            Found::Op(op) => self.apply(op),
            Found::Prefix(lead) => {
                self.pending = Pending::Lead(lead);
                None
            }
            Found::Unbound => {
                // In Vim's style a character that is no key of the pane does nothing there.
                let types = self.keys == Keys::Emacs || self.focus == Focus::Input;
                if let (Pending::Nothing, Some(c), true) = (pending, keymap::typed(key), types) {
                    self.home();
                    self.draft.insert(c);
                }
                None
            }
        };
        self.settle();
        self.reveal();
        match intent {
            None if self.arrangement != before => Some(Intent::Arranged(self.arrangement.clone())),
            intent => intent,
        }
    }

    /// Applies the mouse to the screen: a left press focuses the place under it and begins a
    /// selection in its text, a drag extends the selection, and letting go copies it; the wheel
    /// focuses the place under it and scrolls it.
    pub fn mouse(&mut self, mouse: MouseEvent) -> Option<Intent> {
        let at = Position::new(mouse.column, mouse.row);
        if self.tuning.is_some() {
            return match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => self.tap(at),
                _ => None,
            };
        }
        if let MouseEventKind::Down(MouseButton::Left) = mouse.kind
            && let Some(intent) = self.asked(at)
        {
            return intent;
        }
        let scroll = match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => None,
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(selection) = &mut self.selection {
                    selection.extend(at);
                }
                return None;
            }
            MouseEventKind::Up(MouseButton::Left) => return self.release(),
            MouseEventKind::ScrollUp => Some(Op::Up),
            MouseEventKind::ScrollDown => Some(Op::Down),
            _ => return None,
        };
        self.selection = None;
        self.stay();
        let Placement::Fits(areas) = layout::place(self.area, self) else {
            return None;
        };
        let stop = areas.stop(at)?;
        if scroll.is_none() {
            self.selection =
                draw::text_area(&areas, stop, self).and_then(|area| Selection::begin(area, at));
        }
        // Focusing the place that has focus would close its mark or its verbs.
        if self.focus.stop(&self.panes) != stop || matches!(self.focus, Focus::List { .. }) {
            let zoom = layout::zoomed(self);
            self.close();
            self.reach(stop);
            // A press that zooms moves the text from under the pointer, so it selects nothing.
            if layout::zoomed(self) != zoom {
                self.selection = None;
            }
        }
        if let Some(op) = scroll {
            self.wheel(op);
        }
        self.reveal();
        None
    }

    /// The text of the selection a drag made, once the button is let go; a click selects nothing,
    /// and on the heading of a fold opens or closes it.
    fn release(&mut self) -> Option<Intent> {
        if let Some(click) = self.selection.take_if(|selection| selection.is_click()) {
            let area = self.body(Stop::Conversation);
            if area.contains(click.start()) {
                let row = usize::from(click.start().y - area.y);
                let (width, height) = (usize::from(area.width), usize::from(area.height));
                self.conversation.toggle(row, width, height);
            }
            return self.click(click.start());
        }
        let text = self.selection.as_ref()?.text(&draw::picture(self));
        (!text.trim().is_empty()).then_some(Intent::Copy(text))
    }

    /// One notch of the wheel in the focused place: code and text scroll by [`WHEEL`] rows, the
    /// cursor going with the code, and the selection of an items pane moves by one item.
    fn wheel(&mut self, op: Op) {
        let rows = distance(op, 0) * WHEEL;
        match self.focus {
            Focus::Code { .. } => self.with_code(self.focused(), |code, pane| {
                code.page(rows, &pane.sheet, pane.height);
            }),
            Focus::Items { .. } => self.scroll(op),
            Focus::Prose { .. } | Focus::Conversation => {
                for _ in 0..WHEEL {
                    self.scroll(op);
                }
            }
            Focus::Input | Focus::List { .. } => {}
        }
    }

    pub(crate) fn apply(&mut self, op: Op) -> Option<Intent> {
        if self.tuning.is_some() {
            return self.turn(op);
        }
        if self.search.is_some() {
            return self.hunt(op);
        }
        match op {
            Op::Quit => return Some(Intent::Quit),
            Op::Interrupt => return Some(Intent::Interrupt),
            Op::Send => return self.send(),
            Op::Edit => return self.edit(),
            Op::Selection => return Some(Intent::Selection),
            Op::Toggle => return Some(Intent::Toggle),
            Op::Follow => return Some(Intent::Follow),
            Op::Apply => return self.pick(),
            Op::NextPane => self.cycle(1),
            Op::PrevPane => self.cycle(-1),
            Op::Panes => self.list(),
            Op::Help => self.help(),
            Op::Settings => return Some(Intent::Settings),
            Op::Permissions => return Some(Intent::Permissions),
            Op::AllowOnce | Op::AllowSession | Op::AllowAlways | Op::Deny => {
                return self.answer(op);
            }
            Op::Search => self.seek(Seek::Next),
            Op::SearchBack => self.seek(Seek::Previous),
            Op::Again => self.again(Seek::Next),
            Op::AgainBack => self.again(Seek::Previous),
            Op::Leave => self.leave(),
            Op::Command => {
                self.home();
                if self.draft.command().is_none() {
                    self.draft.insert('/');
                }
            }
            Op::Visit => self.visit(),
            Op::Flip => self.toggle(),
            Op::Hide => self.hide(),
            Op::Zoom => self.zoom(),
            Op::Raise => self.slide(Toward::Up),
            Op::Lower => self.slide(Toward::Down),
            Op::Move(column) => self.carry(column),
            Op::Grow => self.grow(Change::More),
            Op::Shrink => self.grow(Change::Less),
            Op::Widen => self.widen(Change::More),
            Op::Narrow => self.widen(Change::Less),
            Op::Reset => self.reset(),
            Op::Cancel => self.cancel(),
            Op::Mark => self.mark(),
            Op::Attach => self.take_mark(),
            Op::Ask => self.home(),
            Op::Choose => return self.choose(),
            Op::Louder => return self.rate(LOUDER),
            Op::Softer => return self.rate(SOFTER),
            Op::Piece => self.with_code(self.focused(), |code, _| code.recenter()),
            Op::Complete => {
                let lines = self.completable();
                self.draft.complete(lines.iter().map(String::as_str));
            }
            Op::Newline => self.draft.insert('\n'),
            Op::Erase => self.draft.erase(),
            Op::EraseNext => self.draft.erase_next(),
            Op::KillEnd => return killed(self.draft.kill_end()),
            Op::KillStart => return killed(self.draft.kill_start()),
            // With a region marked the key kills it, as in Emacs; else the word before.
            Op::KillWord => {
                let region = self.draft.kill_region();
                return killed(region.unwrap_or_else(|| self.draft.kill_word(Direction::Back)));
            }
            Op::KillNextWord => return killed(self.draft.kill_word(Direction::Forward)),
            Op::Copy => return self.copy(),
            Op::Yank => return Some(Intent::Yank),
            Op::WordLeft => self.draft.word(Direction::Back),
            Op::WordRight => self.draft.word(Direction::Forward),
            Op::Older => self.draft.recall(Direction::Back),
            Op::Newer => self.draft.recall(Direction::Forward),
            Op::Down | Op::Up | Op::PageDown | Op::PageUp | Op::Top | Op::Bottom => {
                self.scroll(op);
                // On another line the pointing starts from its first name.
                if let Focus::Code {
                    mark: Mark::Name(n),
                    ..
                } = &mut self.focus
                {
                    *n = 0;
                    self.show_name();
                }
            }
            Op::Left | Op::Right | Op::Start | Op::End => self.sideways(op),
            Op::PrevTurn | Op::NextTurn | Op::LastTurn => {
                let (rows, width, height) = self.talk();
                let talk = &mut self.conversation;
                match op {
                    Op::PrevTurn => talk.turn(Way::Back, &rows, width, height),
                    Op::NextTurn => talk.turn(Way::On, &rows, width, height),
                    _ => talk.latest(&rows, width, height),
                }
            }
            Op::Dig => return self.dig(),
            Op::Back => return Some(Intent::Back),
            Op::Bookmark => return self.bookmark(),
            Op::NextMark => return Some(Intent::Hop(host::Way::Next)),
            Op::PrevMark => return Some(Intent::Hop(host::Way::Previous)),
            Op::Unfold => {
                let area = self.body(Stop::Conversation);
                let (width, height) = (usize::from(area.width), usize::from(area.height));
                self.conversation.dig(width, height);
            }
            Op::Old => {
                self.reveal_old();
                return Some(Intent::Old);
            }
            Op::Jump | Op::Number | Op::Prefix(_) | Op::Stay => {}
        }
        None
    }

    /// Focuses the place whose jump key was typed after `C-x`, showing it if it is hidden.
    fn jump(&mut self, typed: Option<char>) {
        let stop = self
            .jumps()
            .into_iter()
            .find_map(|(stop, key)| (Some(key) == typed).then_some(stop));
        if let Some(stop) = stop {
            self.close();
            self.reach(stop);
        }
    }

    /// Selects, in the focused items pane, the item whose number is the digits typed so far with
    /// this one after them, or else the item this digit alone numbers.
    fn number(&mut self, typed: String, digit: Option<char>) {
        let Some(digit) = digit else { return };
        let Some(Board::Items(items)) = self.focused().map(|n| &mut self.panes[n].board) else {
            return;
        };
        let longer = format!("{typed}{digit}");
        let alone = digit.to_string();
        let found = [longer, alone]
            .into_iter()
            .find(|number| items.seek(number));
        if let (Some(_), Focus::Items { verbs, .. }) = (&found, &mut self.focus) {
            *verbs = Verbs::Closed;
        }
        self.number = found.unwrap_or_default();
    }

    fn cycle(&mut self, delta: isize) {
        self.close();
        let stops = layout::stops(self);
        let here = self.focus.stop(&self.panes);
        let at = stops.iter().position(|s| *s == here).unwrap_or(0);
        let next = (at + stops.len()).saturating_add_signed(delta) % stops.len();
        self.focus = Focus::on(stops[next], &self.panes);
        self.settle();
    }

    /// Closes what is open in the focused pane: a mark, a verb list, or the input's attached
    /// lines; a pane with nothing open gives focus back to the input line.
    fn cancel(&mut self) {
        match &mut self.focus {
            Focus::Code {
                mark: mark @ (Mark::From(_) | Mark::Name(_)),
                ..
            } => *mark = Mark::Off,
            Focus::Items {
                verbs: verbs @ Verbs::Open(_),
                ..
            } => *verbs = Verbs::Closed,
            Focus::Input => {
                if !self.draft.unmark() {
                    self.draft.about = None;
                }
            }
            Focus::List { .. } => self.close(),
            Focus::Code { .. }
            | Focus::Items { .. }
            | Focus::Prose { .. }
            | Focus::Conversation => {
                self.home();
            }
        }
    }

    /// What is marked or selected where the focus is, for the clipboard: the input line's region,
    /// the marked lines of code, the selected item with its detail, or a prose pane's text.
    fn copy(&mut self) -> Option<Intent> {
        let text = match &self.focus {
            Focus::Input => self.draft.copy(),
            Focus::Code {
                mark: Mark::From(from),
                ..
            } => {
                let span = self.code().map(|code| code.range(*from))?;
                let source = self.sources.get(&span.path)?;
                let lines = (row(span.first)..=row(span.last)).filter_map(|r| source.lines.get(r));
                let lines: Vec<String> = lines.map(ToString::to_string).collect();
                if let Focus::Code { mark, .. } = &mut self.focus {
                    *mark = Mark::Off;
                }
                Some(lines.join("\n"))
            }
            Focus::Items { .. } => self.items().and_then(Items::current).map(|item| {
                let rows = std::iter::once(&item.label).chain(&item.detail);
                rows.cloned().collect::<Vec<_>>().join("\n")
            }),
            Focus::Prose { .. } => match self.board() {
                Some(Board::Prose(prose)) => Some(prose.text.clone()),
                _ => None,
            },
            Focus::Code { .. } | Focus::Conversation | Focus::List { .. } => None,
        };
        text.filter(|text| !text.is_empty()).map(Intent::Copy)
    }

    fn mark(&mut self) {
        if self.focus == Focus::Input {
            self.draft.mark();
            return;
        }
        let cursor = self.code().map(|code| code.cursor);
        if let (Focus::Code { mark, .. }, Some(cursor)) = (&mut self.focus, cursor) {
            *mark = Mark::From(cursor);
        }
    }

    /// Ends marking and attaches the marked lines to the next remark.
    fn take_mark(&mut self) {
        if let Focus::Code {
            mark: Mark::From(from),
            ..
        } = self.focus
            && let Some(span) = self.code().map(|code| code.range(from))
        {
            self.attach(span);
            if let Focus::Code { mark, .. } = &mut self.visited {
                *mark = Mark::Off;
            }
        }
    }

    /// Opens the marked lines, or the cursor's line, in the editor, unless the file is deleted.
    fn edit(&mut self) -> Option<Intent> {
        let Focus::Code { mark, .. } = &self.focus else {
            return None;
        };
        let code = self.code()?;
        let span = match mark {
            Mark::From(from) => code.range(*from),
            Mark::Off | Mark::Name(_) => code.range(code.cursor),
        };
        if let Delta::Deleted(_) = code.excerpt.delta {
            self.notice("The change deletes this file, so there is nothing to open in the editor.");
            return None;
        }
        Some(Intent::Edit(span))
    }

    /// The names on the cursor's line of the focused code pane.
    pub(crate) fn names(&self) -> Vec<Name> {
        let line = self.code().and_then(|code| {
            let source = self.sources.get(&code.excerpt.span.path)?;
            source.lines.get(code.cursor)
        });
        line.map_or_else(Vec::new, |line| name::names(&line.to_string()))
    }

    /// The name pointed at in the focused code pane, if one is.
    pub(crate) fn pointed(&self) -> Option<Name> {
        let Focus::Code {
            mark: Mark::Name(n),
            ..
        } = self.focus
        else {
            return None;
        };
        let mut names = self.names();
        let last = names.len().checked_sub(1)?;
        Some(names.swap_remove(n.min(last)))
    }

    /// Scrolls the focused code pane sideways as far as it takes to show the name pointed at.
    fn show_name(&mut self) {
        if let Some(name) = self.pointed() {
            self.show_columns(name.column..name.column + name.text.chars().count());
        }
    }

    /// Scrolls the focused code pane sideways just enough to show these columns.
    pub(crate) fn show_columns(&mut self, columns: Range<usize>) {
        let Some(n) = self.focused() else { return };
        let lines = self.code().map_or(0, |code| {
            self.lines(&code.excerpt.span.path, row(code.excerpt.span.last) + 1)
        });
        let width = usize::from(self.body(Stop::Pane(n)).width);
        let room = width.saturating_sub(draw::gutter(lines) + 2).max(1);
        self.with_code(Some(n), |code, _| {
            if columns.start < code.left {
                code.left = columns.start;
            } else if columns.end > code.left + room {
                code.left = columns.end - room;
            }
        });
    }

    /// In a code pane, points at the first name of the cursor's line, or digs into the name
    /// pointed at. Elsewhere, asks for the name at the editor's point while the code is read
    /// there, and else goes to the code pane to point.
    fn dig(&mut self) -> Option<Intent> {
        if let Focus::Code { .. } = self.focus {
            let at = self.code().map(|code| code.range(code.cursor));
            let (pointed, none) = (self.pointed(), self.names().is_empty());
            let Focus::Code { mark, .. } = &mut self.focus else {
                return None;
            };
            match (pointed, none) {
                (Some(name), _) => {
                    *mark = Mark::Off;
                    let name = name.text;
                    return Some(Intent::Dig(Pointer { name, at }));
                }
                (None, true) => {
                    self.notice(
                        "There is no name on this line to dig into: move to a line with one.",
                    );
                }
                (None, false) => {
                    *mark = Mark::Name(0);
                    self.show_name();
                }
            }
            return None;
        }
        if self.reading != Reading::Pane {
            return Some(Intent::Point);
        }
        let mut panes = self.panes.iter();
        let code = panes.position(|pane| matches!(pane.board, Board::Code(_)));
        match code {
            Some(n) => {
                self.close();
                self.reach(Stop::Pane(n));
                match self.focus {
                    Focus::Code { .. } => return self.dig(),
                    _ => self.notice("The code pane has no room on the screen to point in."),
                }
            }
            None => self.notice("No code is on screen to dig into."),
        }
        None
    }

    /// The lines to bookmark: those marked or the cursor's in the focused code pane; elsewhere
    /// the editor's while the code is read only there, and else the cursor's line of the code
    /// pane.
    fn bookmark(&mut self) -> Option<Intent> {
        if let Focus::Code { mark, .. } = &mut self.focus {
            let from = match std::mem::replace(mark, Mark::Off) {
                Mark::From(from) => Some(from),
                Mark::Off | Mark::Name(_) => None,
            };
            let code = self.code()?;
            let span = code.range(from.unwrap_or(code.cursor));
            return Some(Intent::Bookmark(Some(span)));
        }
        if self.reading == Reading::Editor {
            return Some(Intent::Bookmark(None));
        }
        let code = self.panes.iter().find_map(|pane| match &pane.board {
            Board::Code(code) => Some(code.range(code.cursor)),
            Board::Items(_) | Board::Prose(_) => None,
        });
        if code.is_none() {
            self.notice("No code is on screen to bookmark.");
        }
        code.map(|span| Intent::Bookmark(Some(span)))
    }

    /// Opens the selected item's verbs, or applies its first at once when the item says so.
    fn choose(&mut self) -> Option<Intent> {
        let item = self.items().and_then(Items::current)?;
        let (verbs, enter) = (item.verbs.len(), item.enter);
        if let (Focus::Items { verbs: open, .. }, 1..) = (&mut self.focus, verbs) {
            *open = Verbs::Open(0);
        }
        match enter {
            Enter::First => self.pick(),
            Enter::Choose => None,
        }
    }

    /// A click on an item selects it, and does what RET does when the item acts at once or was
    /// selected already.
    fn click(&mut self, at: Position) -> Option<Intent> {
        let Focus::Items { verbs, .. } = &mut self.focus else {
            return None;
        };
        *verbs = Verbs::Closed;
        let area = self.body(self.focus.stop(&self.panes));
        let Some(Board::Items(items)) = self.board_mut() else {
            return None;
        };
        let hit = draw::item_at(area, items, at)?;
        let again = hit == items.selected;
        items.choose(hit);
        let direct = items
            .current()
            .is_some_and(|item| item.enter == Enter::First);
        match again || direct {
            true => self.choose(),
            false => None,
        }
    }

    fn pick(&mut self) -> Option<Intent> {
        let Focus::Items {
            pane,
            verbs: Verbs::Open(n),
        } = &self.focus
        else {
            return None;
        };
        let item = self.items()?.current()?;
        let pick = Pick {
            pane: pane.0.clone(),
            item: item.id.clone(),
            verb: item.verbs.get(*n)?.clone(),
        };
        // The verbs close and the pane keeps focus, for the owner to go on to its next item.
        if let Focus::Items { verbs, .. } = &mut self.focus {
            *verbs = Verbs::Closed;
        }
        Some(Intent::Pick(pick))
    }

    /// Applies the verb that moves the selected item's score, which stays selected wherever the
    /// new score puts it.
    fn rate(&mut self, verb: &str) -> Option<Intent> {
        let pane = self.panes.get(self.focused()?)?.id.0.clone();
        let offers = |item: &&host::Item| item.verbs.iter().any(|offered| offered == verb);
        let current = self.items().and_then(Items::current).filter(offers);
        let Some(item) = current.map(|item| item.id.clone()) else {
            self.notice(&format!("What is selected there cannot go {verb}."));
            return None;
        };
        if let Some(Board::Items(items)) = self.board_mut() {
            items.hold();
        }
        Some(Intent::Pick(Pick {
            pane,
            item,
            verb: verb.into(),
        }))
    }

    fn send(&mut self) -> Option<Intent> {
        if let Some(line) = self.draft.command() {
            let line = line.trim().to_string();
            let name = line.split_whitespace().next().unwrap_or_default();
            if name == help::NAME {
                self.draft.take();
                let question = line[name.len()..].trim();
                if question.is_empty() {
                    self.help();
                    return None;
                }
                self.conversation.open(Opener::Command(line.clone()));
                return Some(Intent::Wonder(question.to_owned()));
            }
            if let Some(done) = self.call(name, line[name.len()..].trim()) {
                return done;
            }
            if !self.skilled.iter().any(|skilled| skilled == name) {
                let unknown = match name {
                    "" => "Type a command after the slash".to_string(),
                    name => format!("There is no command /{name}"),
                };
                self.error(&format!("{unknown}; /help shows them all."));
                return None;
            }
            self.draft.take();
            self.conversation.open(Opener::Command(line.clone()));
            return Some(Intent::Command(line));
        }
        if self.draft.text.trim().is_empty() {
            return None;
        }
        let (text, about) = self.draft.take();
        self.visited = Focus::Input;
        Some(Intent::Say(Remark { text, about }))
    }

    pub(crate) fn scroll(&mut self, op: Op) {
        let area = self.body(self.focus.stop(&self.panes));
        let height = usize::from(area.height).max(1);
        let delta = distance(op, height);
        match self.focus {
            Focus::Code { .. } => self.with_code(self.focused(), |code, pane| match op {
                Op::PageDown | Op::PageUp => {
                    code.page(distance(op, pane.height), &pane.sheet, pane.height);
                }
                _ => code.step(delta, pane.lines, &pane.sheet, pane.height),
            }),
            Focus::Items { ref mut verbs, .. } => {
                *verbs = Verbs::Closed;
                let width = layout::text(area.width);
                if let Some(Board::Items(items)) = self.board_mut() {
                    match (op, items.capped(width, height)) {
                        (Op::PageDown | Op::PageUp, Some((rows, room))) => {
                            items.page(distance(op, room + 1), rows, room);
                        }
                        (Op::PageDown | Op::PageUp, None) => {
                            let room = height.saturating_sub(usize::from(items.headed())).max(1);
                            items.page(distance(op, room), items.block(width), room);
                        }
                        _ => items.step(delta),
                    }
                }
            }
            Focus::Prose { .. } => {
                let width = layout::text(area.width).saturating_sub(1);
                if let Some(Board::Prose(prose)) = self.board_mut() {
                    let rows = message::whole(&prose.text, width).len();
                    prose.scroll(delta, rows, height);
                }
            }
            Focus::Conversation => {
                let (rows, width, height) = self.talk();
                self.conversation.scroll(delta, &rows, width, height.max(1));
            }
            Focus::List { .. } => self.select(delta),
            Focus::Input => match op {
                Op::Up => self.draft.row(Direction::Back, layout::field(area)),
                Op::Down => self.draft.row(Direction::Forward, layout::field(area)),
                Op::Top => self.draft.edge(Direction::Back),
                Op::Bottom => self.draft.edge(Direction::Forward),
                _ => {
                    let first = self
                        .panes
                        .iter()
                        .position(|p| matches!(p.board, Board::Code(_)));
                    self.with_code(first, |code, pane| {
                        code.page(distance(op, pane.height), &pane.sheet, pane.height);
                    });
                }
            },
        }
    }

    fn sideways(&mut self, op: Op) {
        let delta: isize = if matches!(op, Op::Left | Op::Start) {
            -1
        } else {
            1
        };
        let verbs = self
            .items()
            .and_then(Items::current)
            .map_or(0, |i| i.verbs.len());
        let names = self.names().len();
        match self.focus {
            Focus::Code {
                mark: Mark::Name(ref mut n),
                ..
            } => {
                *n = n.saturating_add_signed(delta).min(names.saturating_sub(1));
                self.show_name();
            }
            Focus::Code { .. } => self.with_code(self.focused(), |code, _| code.shift(delta * 8)),
            Focus::Items {
                verbs: Verbs::Open(ref mut n),
                ..
            } => *n = n.saturating_add_signed(delta).min(verbs.saturating_sub(1)),
            Focus::Input => {
                let width = layout::field(self.body(Stop::Input));
                match op {
                    Op::Start => self.draft.home(width),
                    Op::End => self.draft.end(width),
                    Op::Left => self.draft.step(Direction::Back),
                    _ => self.draft.step(Direction::Forward),
                }
            }
            Focus::Items { .. }
            | Focus::Prose { .. }
            | Focus::Conversation
            | Focus::List { .. } => {}
        }
    }

    /// The index of the focused pane.
    fn focused(&self) -> Option<usize> {
        match self.focus.stop(&self.panes) {
            Stop::Pane(n) => Some(n),
            Stop::Conversation | Stop::Input => None,
        }
    }

    fn board(&self) -> Option<&Board> {
        self.focused()
            .and_then(|n| self.panes.get(n))
            .map(|p| &p.board)
    }

    fn board_mut(&mut self) -> Option<&mut Board> {
        let n = self.focused()?;
        self.panes.get_mut(n).map(|p| &mut p.board)
    }

    fn code(&self) -> Option<&Code> {
        match self.board()? {
            Board::Code(code) => Some(code),
            Board::Items(_) | Board::Prose(_) => None,
        }
    }

    fn items(&self) -> Option<&Items> {
        match self.board()? {
            Board::Items(items) => Some(items),
            Board::Code(_) | Board::Prose(_) => None,
        }
    }

    /// Runs `change` on code pane `n` with what it is drawn from.
    pub(crate) fn with_code(&mut self, n: Option<usize>, change: impl FnOnce(&mut Code, &Drawn)) {
        let Some(n) = n else { return };
        let height = usize::from(self.body(Stop::Pane(n)).height).max(1);
        let Some(Board::Code(code)) = self.panes.get(n).map(|p| &p.board) else {
            return;
        };
        let span = &code.excerpt.span;
        let lines = self.lines(&span.path, row(span.last) + 1);
        let drawn = Drawn {
            lines,
            sheet: code.sheet(self.old, lines),
            height,
        };
        if let Some(Board::Code(code)) = self.panes.get_mut(n).map(|p| &mut p.board) {
            change(code, &drawn);
        }
    }

    /// Shows every removed line of the file, or only the piece's again, each code pane staying
    /// at the line it is scrolled to.
    fn reveal_old(&mut self) {
        let old = self.old.toggled();
        for n in 0..self.panes.len() {
            self.with_code(Some(n), |code, pane| {
                let after = code.sheet(old, pane.lines);
                code.refit(&pane.sheet, &after, pane.height);
            });
        }
        self.old = old;
    }
}

/// What a code pane is drawn from: its file's line count, its rows and its height.
pub(crate) struct Drawn {
    pub(crate) lines: usize,
    pub(crate) sheet: Sheet,
    pub(crate) height: usize,
}

/// The rows one notch of the wheel scrolls.
const WHEEL: isize = 3;

/// How far a vertical op moves in a pane `height` rows tall: a page keeps two rows in view.
fn distance(op: Op, height: usize) -> isize {
    let page = isize::try_from(height.saturating_sub(2).max(1)).unwrap_or(1);
    match op {
        Op::Down => 1,
        Op::Up => -1,
        Op::PageDown => page,
        Op::PageUp => -page,
        Op::Top => isize::MIN / 2,
        Op::Bottom => isize::MAX / 2,
        _ => 0,
    }
}

/// What a key deleted from the input line goes to the clipboard, unless it deleted nothing.
fn killed(text: String) -> Option<Intent> {
    (!text.is_empty()).then_some(Intent::Copy(text))
}
