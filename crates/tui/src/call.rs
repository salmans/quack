//! The commands that do the same as a key, and `/shortcut`, which tells the key of a command.
//! A command is typed in the input line, so it acts on the pane that had focus before that.

use host::Command;

use crate::board::Board;
use crate::focus::Focus;
use crate::help;
use crate::input::Intent;
use crate::keymap::{self, Context, Op};
use crate::layout::{self, Stop};
use crate::screen::{Reading, Screen};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Own(&'static str, Target),
    Skill(&'static str),
    /// No command. The op moves the cursor, edits the input line or answers an open prompt, and
    /// typing a command would interrupt that.
    Keys,
}

/// What a command acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Screen,
    /// The pane or conversation that last had focus.
    Place,
    /// The code pane.
    Code,
}

pub(crate) const SHORTCUT: &str = "shortcut";

/// How many matching keys `/shortcut` lists when it is given a description, not a command.
const MOST: usize = 6;

impl Op {
    pub(crate) fn call(self) -> Call {
        use Call::{Keys, Own, Skill};
        use Target::{Code, Place, Screen};
        match self {
            Op::NextPane => Own("next-pane", Place),
            Op::PrevPane => Own("previous-pane", Place),
            Op::Jump => Own("pane", Screen),
            Op::Interrupt => Own("interrupt", Screen),
            Op::Quit => Own("quit", Screen),
            Op::PageDown => Own("page-down", Place),
            Op::PageUp => Own("page-up", Place),
            Op::Top => Own("top", Place),
            Op::Bottom => Own("bottom", Place),
            Op::Piece => Own("piece", Code),
            Op::Mark => Own("mark", Code),
            Op::Attach => Own("attach", Code),
            Op::Copy => Own("copy", Place),
            Op::Louder => Own("louder", Place),
            Op::Softer => Own("softer", Place),
            Op::Edit => Own("edit", Code),
            Op::Selection => Own("region", Screen),
            Op::Toggle => Own("code", Screen),
            Op::Follow => Own("emacs", Screen),
            Op::PrevTurn => Own("previous-turn", Screen),
            Op::NextTurn => Own("next-turn", Screen),
            Op::LastTurn => Own("last-turn", Screen),
            Op::Unfold => Own("unfold", Screen),
            Op::Dig => Skill("dig"),
            Op::Back => Skill("back"),
            Op::Bookmark => Skill("bookmark"),
            Op::NextMark => Own("next-bookmark", Screen),
            Op::PrevMark => Own("previous-bookmark", Screen),
            Op::Old => Own("old-lines", Screen),
            Op::Panes => Own("panes", Place),
            Op::Hide => Own("hide", Place),
            Op::Zoom => Own("zoom", Place),
            Op::Raise => Own("raise", Place),
            Op::Lower => Own("lower", Place),
            Op::Move(crate::arrangement::Column::Main) => Own("to-main", Place),
            Op::Move(crate::arrangement::Column::Side) => Own("to-side", Place),
            Op::Grow => Own("taller", Place),
            Op::Shrink => Own("shorter", Place),
            Op::Widen => Own("wider", Screen),
            Op::Narrow => Own("narrower", Screen),
            Op::Reset => Own("reset", Screen),
            Op::Help => Own(help::NAME, Screen),
            Op::Settings => Own("settings", Screen),
            Op::Permissions => Own("permissions", Screen),
            Op::AllowOnce => Own("allow", Screen),
            Op::AllowSession => Own("allow-session", Screen),
            Op::AllowAlways => Own("allow-always", Screen),
            Op::Deny => Own("deny", Screen),
            Op::Search => Own("search", Place),
            Op::SearchBack => Own("search-back", Place),
            Op::Prefix
            | Op::Number
            | Op::Cancel
            | Op::Down
            | Op::Up
            | Op::Left
            | Op::Right
            | Op::WordLeft
            | Op::WordRight
            | Op::Yank
            | Op::Ask
            | Op::Choose
            | Op::Apply
            | Op::Send
            | Op::Newline
            | Op::Erase
            | Op::EraseNext
            | Op::Start
            | Op::End
            | Op::KillEnd
            | Op::KillStart
            | Op::KillWord
            | Op::KillNextWord
            | Op::Older
            | Op::Newer
            | Op::Complete
            | Op::Flip
            | Op::Visit
            | Op::Stay => Keys,
        }
    }

    /// The help's description of the op, for the place where its command acts.
    fn does(self) -> &'static str {
        let context = match self.call() {
            Call::Own(_, Target::Place) => Context::Prose,
            Call::Own(_, Target::Code) => Context::Code,
            Call::Own(_, Target::Screen) | Call::Skill(_) | Call::Keys => Context::Global,
        };
        keymap::about(context, self)
    }
}

/// Finds the interface's command with this name, and returns its op and what it acts on.
fn own(name: &str) -> Option<(Op, Target)> {
    keymap::ops().into_iter().find_map(|op| match op.call() {
        Call::Own(own, target) if own == name => Some((op, target)),
        Call::Own(..) | Call::Skill(_) | Call::Keys => None,
    })
}

fn keyed(name: &str) -> Option<Op> {
    keymap::ops().into_iter().find(|op| match op.call() {
        Call::Own(called, _) | Call::Skill(called) => called == name,
        Call::Keys => false,
    })
}

/// Lists the keys of an op for a sentence: "C-s, M-s or /".
fn keys(op: Op) -> String {
    let keys = keymap::keys(op);
    match keys.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// Lists the skill's commands, then the interface's. When both have a name, the skill's is kept.
pub(crate) fn offered(skill: &[Command]) -> Vec<Command> {
    let mut commands = skill.to_vec();
    let own = keymap::ops().into_iter().filter_map(|op| match op.call() {
        Call::Own(name, _) => Some(Command {
            name: name.into(),
            description: described(op, name),
        }),
        Call::Skill(_) | Call::Keys => None,
    });
    let shortcut = Command {
        name: SHORTCUT.into(),
        description: "Says the key of a command, as /shortcut zoom, or the keys that do what \
                      your words say, as /shortcut next bookmark, or what a key does, as \
                      /shortcut C-x 1."
            .into(),
    };
    for command in own.chain([shortcut]) {
        if commands.iter().all(|taken| taken.name != command.name) {
            commands.push(command);
        }
    }
    commands
}

fn described(op: Op, name: &str) -> String {
    match op {
        Op::Help => help::ABOUT.into(),
        Op::Jump => "Goes to the pane named, as /pane batch, and shows it if it is hidden.".into(),
        Op::Search => "Searches the pane you were last in for the text after it, as /search \
                       Plan; C-s and C-r then go through the matches."
            .into(),
        _ => format!("It {}, as {} does (/{name}).", op.does(), keys(op)),
    }
}

/// Whether the help lists the command next to its key, and not among the other commands.
pub(crate) fn beside_key(name: &str) -> bool {
    own(name).is_some_and(|(op, _)| !matches!(op, Op::Help | Op::Jump | Op::Search))
}

pub(crate) fn key(name: &str) -> Option<String> {
    keyed(name).map(keys)
}

fn answer(asked: &str, commands: &[Command]) -> String {
    let asked = asked.trim();
    let name = asked.trim_start_matches('/');
    if name.is_empty() {
        return "Name a command, as /shortcut zoom, or say what the key should do, as /shortcut \
                next bookmark."
            .into();
    }
    if commands.iter().any(|command| command.name == name) {
        return match keyed(name) {
            Some(op) => format!("/{name} is {}: it {}.", keys(op), op.does()),
            None => format!("/{name} has no shortcut."),
        };
    }
    let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
    let rows: Vec<keymap::Told> = keymap::guide().into_iter().flat_map(|s| s.keys).collect();
    let by_key = rows
        .iter()
        .filter(|row| row.keys.iter().any(|key| key == asked));
    let mut found: Vec<&keymap::Told> = by_key.collect();
    if found.is_empty() {
        let told = |row: &&keymap::Told| {
            let does = row.does.to_lowercase();
            words.iter().all(|word| does.contains(word.as_str()))
        };
        found = rows.iter().filter(told).collect();
    }
    if found.is_empty() {
        return format!("No shortcut is known for \"{asked}\"; /help shows them all.");
    }
    let lines = found.iter().take(MOST).map(|row| {
        let command = row
            .command
            .map(|name| format!(" (/{name})"))
            .unwrap_or_default();
        format!("{} {}{command}", row.keys.join(" or "), row.does)
    });
    let more = match found.len() > MOST {
        true => "; there are more, and /help shows them all",
        false => "",
    };
    format!("{}{more}.", lines.collect::<Vec<_>>().join("; "))
}

impl Screen {
    /// Every completion for a line that starts with `/`: command names, or for `/shortcut` and
    /// `/pane` the line with each possible argument.
    pub(crate) fn completing(&self) -> Vec<String> {
        let typed = self.draft.command().unwrap_or_default();
        let names = self.commands.iter().map(|command| command.name.clone());
        if typed.starts_with(&format!("{SHORTCUT} ")) {
            return names.map(|name| format!("{SHORTCUT} {name}")).collect();
        }
        if typed.starts_with("pane ") {
            let names = self.places().into_iter().map(|(_, name)| name);
            return names.map(|name| format!("pane {name}")).collect();
        }
        names.collect()
    }

    /// The completions Tab chooses from. If any of the skill's commands match, only those count, so
    /// that `/n` still completes to `/next`.
    pub(crate) fn completable(&self) -> Vec<String> {
        let typed = self.draft.command().unwrap_or_default();
        let further = |name: &&String| name.starts_with(typed) && *name != typed;
        let skilled: Vec<String> = self.skilled.iter().filter(further).cloned().collect();
        match skilled.is_empty() {
            true => self.completing(),
            false => skilled,
        }
    }

    /// Every pane and the conversation, each with the name that `/pane` accepts.
    fn places(&self) -> Vec<(Stop, String)> {
        let panes = self.panes.iter().enumerate();
        let title = |board: &Board, id: &str, title: &str| match board {
            // Use the id: the code pane's title changes with each piece.
            Board::Code(_) => id.to_string(),
            Board::Items(_) | Board::Prose(_) => title.to_lowercase(),
        };
        panes
            .map(|(n, pane)| (Stop::Pane(n), title(&pane.board, &pane.id.0, &pane.title)))
            .chain([(Stop::Conversation, "conversation".to_string())])
            .collect()
    }

    /// Runs `name` if it is a command of the interface; `rest` is the text after the name.
    pub(crate) fn call(&mut self, name: &str, rest: &str) -> Option<Option<Intent>> {
        if self.skilled.iter().any(|skilled| skilled == name) {
            return None;
        }
        if name == SHORTCUT {
            self.draft.take();
            let answer = answer(rest, &self.commands);
            self.notice(&answer);
            return Some(None);
        }
        let (op, target) = own(name)?;
        self.draft.take();
        if op == Op::Jump {
            self.visit_named(rest);
            return Some(None);
        }
        let searching = matches!(op, Op::Search | Op::SearchBack);
        if !rest.is_empty() && !searching {
            self.notice(&format!("/{name} takes nothing after it."));
            return Some(None);
        }
        let zoomed = layout::zoomed(self);
        if let Err(refused) = self.stand(op, target) {
            self.notice(refused);
            return Some(None);
        }
        // Returning focus to the pane may have zoomed it already, and zooming again would undo that.
        if op == Op::Zoom && zoomed.is_none() && layout::zoomed(self).is_some() {
            return Some(None);
        }
        let intent = self.apply(op);
        if searching && !rest.is_empty() {
            self.narrow(rest);
        }
        if op == Op::Copy && intent.is_none() {
            self.notice("Nothing is marked or selected there to copy.");
        }
        Some(intent)
    }

    /// Moves focus to what the command acts on, or returns the reason it cannot act.
    fn stand(&mut self, op: Op, target: Target) -> Result<(), &'static str> {
        match (op, self.reading) {
            (Op::Selection | Op::Toggle, Reading::Pane) => {
                return Err("No editor follows the code; /emacs has Emacs follow it.");
            }
            (Op::Old, _) if !self.changed() => {
                return Err("The change removed no lines of the file on screen.");
            }
            _ => {}
        }
        let focus = match target {
            Target::Screen => return Ok(()),
            Target::Place => match self.standing() {
                Some(focus) => focus,
                None => return Err("There is no pane on screen to do that to."),
            },
            Target::Code => {
                let was = self.visited.clone().kept(&self.panes);
                let first = layout::stops(self).into_iter().find(|stop| match stop {
                    Stop::Pane(n) => matches!(self.panes[*n].board, Board::Code(_)),
                    Stop::Conversation | Stop::Input => false,
                });
                match (was, first) {
                    (was @ Focus::Code { .. }, Some(_)) => was,
                    (_, Some(stop)) => Focus::on(stop, &self.panes),
                    (_, None) => return Err("No code pane is on screen."),
                }
            }
        };
        let marking = matches!(
            focus,
            Focus::Code {
                mark: crate::focus::Mark::From(_),
                ..
            }
        );
        if op == Op::Attach && !marking {
            return Err("No lines are marked: /mark starts marking at the cursor.");
        }
        self.focus = focus;
        self.settle();
        Ok(())
    }

    /// The pane that last had focus, if it is still on screen. Otherwise the zoomed pane, the
    /// conversation or the first pane.
    pub(crate) fn standing(&self) -> Option<Focus> {
        let stops = layout::stops(self);
        let was = self.visited.clone().kept(&self.panes);
        if was != Focus::Input && stops.contains(&was.stop(&self.panes)) {
            return Some(was);
        }
        layout::zoomed(self)
            .or_else(|| {
                stops
                    .contains(&Stop::Conversation)
                    .then_some(Stop::Conversation)
            })
            .or_else(|| stops.into_iter().find(|stop| *stop != Stop::Input))
            .map(|stop| Focus::on(stop, &self.panes))
    }

    /// Moves focus to the pane whose name starts with the typed text.
    fn visit_named(&mut self, typed: &str) {
        let typed = typed.to_lowercase();
        let places = self.places();
        let named = |(_, name): &&(Stop, String)| !typed.is_empty() && name.starts_with(&typed);
        if let Some((stop, _)) = places.iter().find(named) {
            self.reach(*stop);
            return;
        }
        let names: Vec<String> = places.into_iter().map(|(_, name)| name).collect();
        self.notice(&format!(
            "Name a pane after /pane, one of {}.",
            names.join(", ")
        ));
    }
}
