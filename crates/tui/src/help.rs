//! The help pane: every key, by where it works, from the keymap table, then the mouse and the
//! commands. `/help` and its key show and hide it, and it is zoomed while it has focus.

use host::{Body, Command, Manifest, Pane};

use crate::arrangement::Zoom;
use crate::board::Shown;
use crate::call;
use crate::focus::Focus;
use crate::keymap::{self, Context, Keys, Op};
use crate::layout::Stop;
use crate::screen::Screen;

pub(crate) const PANE: &str = "help";

/// The name of the command that shows the pane, which the screen runs itself.
pub(crate) const NAME: &str = "help";

/// How the style writes its keys.
fn written(style: Keys) -> &'static str {
    match style {
        Keys::Emacs => {
            "Keys are written as Emacs writes them: `C-n` is Control and n, `M-v` is Alt and v \
             (or Esc, then v), and `C-x o` is Control and x, then o."
        }
        Keys::Vim => {
            "Keys are written as Vim's are said: `Ctrl-d` is Control and d, `Space o` is Space, \
             then o, and `gg` is g twice. In a pane a character is a key, as in Vim's normal \
             mode. In the input line it is typed, so the keys that are a character or begin \
             with Space work once `Esc` has left the input line; `i` goes back to it, and `:` \
             starts a command there."
        }
    }
}

/// The most columns a section's keys are padded to, so that what they do lines up.
const COLUMN: usize = 22;

const MOUSE: [&str; 5] = [
    "A click goes to the pane, the conversation or the input line under it.",
    "A click on an item selects it; a click on the selected item opens its verbs, and a click on \
     a row of the Stack goes back to it.",
    "A click on a ▸ line of the conversation opens or closes the fold.",
    "The wheel scrolls what is under it.",
    "A drag selects text and copies it when you let go.",
];

/// How a search goes, with the keys of the style.
fn searching(style: Keys) -> [String; 3] {
    let key = |op| keymap::bound(style, Context::Searching, op);
    let (next, back) = (key(Op::Search), key(Op::SearchBack));
    let (starts, again) = match style {
        Keys::Emacs => (
            "`C-s` searches the pane that has focus, whichever it is, and from the input line \
             the pane you were last in, or the conversation; `C-r` searches back."
                .to_owned(),
            "`C-s` twice seeks the last text again.",
        ),
        Keys::Vim => (
            "`/` searches the pane that has focus, whichever it is, and `?` searches back."
                .to_owned(),
            "`n` and `N` then go to the next match of the last text sought and the one before.",
        ),
    };
    [
        format!(
            "{starts} Type, and it goes to the first match; `{next}` and `{back}` go on from \
             there, around the ends."
        ),
        format!(
            "`{}` ends the search where it is, and so does any other key, which then does what \
             it always does; `{}` goes back to where the search began. {again}",
            key(Op::Stay),
            key(Op::Cancel)
        ),
        "Capitals matter only when you type one. A search of the conversation opens its folds."
            .to_owned(),
    ]
}

/// How the keys and commands of digging and of bookmarks go together.
fn digging(style: Keys) -> [String; 9] {
    let key = |context, op| keymap::bound(style, context, op);
    let (dig, back) = (key(Context::Code, Op::Dig), key(Context::Dug, Op::Back));
    let bookmark = key(Context::Global, Op::Bookmark);
    let enter = key(Context::Pointing, Op::Dig);
    let jump = |letter: char| {
        keymap::label(
            style,
            keymap::Chord::After(keymap::Lead::Main, keymap::char(letter)),
        )
    };
    [
        format!(
            "`{dig}` in the code pane points at the first name on the cursor's line; `{}` and \
             `{}` move along the line's names, and `{enter}` digs into the one pointed at.",
            key(Context::Pointing, Op::Right),
            key(Context::Pointing, Op::Left)
        ),
        "A name defined in one place of the repository is shown at once, with no agent. When it is \
         defined in several places or in none that a search finds, the aide finds it: a second, \
         cheaper agent, whose lines open with ✧ and which the review agent is told of."
            .to_owned(),
        "`/dig` and a name does the same for a name you type, and `/dig` and a question, as \
         `/dig what calls apply`, has the aide answer by showing code. What you type without a \
         command goes to the review agent alone."
            .to_owned(),
        format!(
            "What is dug into is laid over the code: the row over the code and the Stack pane \
             (`{}`) show how deep you are. `{back}` goes back a step, `{enter}` or a click on a \
             row of the Stack goes straight back to it, and `/back all` returns to the walk's \
             piece.",
            jump('t')
        ),
        "The stack is dropped when the walk moves on to its next piece.".to_owned(),
        format!(
            "`{bookmark}` sets a bookmark on the cursor's line or the marked lines, and takes it \
             off a line that has one; `/bookmark` does so for the lines the code pane shows or \
             the lines you name."
        ),
        format!(
            "`{}` and `{}` go to the next bookmark and the one before, and the Bookmarks pane \
             (`{}`) lists them all. `{back}` comes back from a bookmark.",
            key(Context::Global, Op::NextMark),
            key(Context::Global, Op::PrevMark),
            jump('m')
        ),
        "`/help` and a question, as `/help how do I go back`, has the aide answer from this \
         help."
            .to_owned(),
        format!(
            "With the code in your editor, `{}` digs into the name under its cursor and \
             `{bookmark}` bookmarks its selection or its line.",
            key(Context::Global, Op::Dig)
        ),
    ]
}

pub(crate) const ABOUT: &str = "Shows every key and command, or puts the help away again, as \
                                {key help} does. With a question, as /help how do I go back, \
                                the aide answers it.";

/// The help's introduction to commands that do the same as a key.
const CALLED: &str = "A command written after a key above, as `/zoom`, does what the key does, in \
                      the pane you were last in. `/shortcut` and a command says its key.";

/// Every key and command as text, for whoever answers the owner's questions about them.
pub fn help(manifest: &Manifest, style: Keys) -> String {
    let commands = call::offered(style, &manifest.commands);
    match pane(style, &commands).body {
        Body::Prose(text) => text,
        Body::Code(_) | Body::Items(_) => String::new(),
    }
}

/// The help as a pane of text.
fn pane(style: Keys, commands: &[Command]) -> Pane {
    let mut lines = vec![written(style).to_owned()];
    for section in keymap::guide(style) {
        lines.extend([String::new(), format!("**{}**", section.title)]);
        let wide = |keys: &[String]| {
            keys.iter()
                .map(|key| key.chars().count() + 1)
                .sum::<usize>()
        };
        let widest = section.keys.iter().map(|told| wide(&told.keys)).max();
        let column = widest.unwrap_or(0).min(COLUMN);
        lines.extend(section.keys.iter().map(|told| {
            let pad = " ".repeat(column.saturating_sub(wide(&told.keys)));
            let command = told.command.map(|name| format!("  `/{name}`"));
            let command = command.unwrap_or_default();
            format!("{}{pad}  {}{command}", keyed(&told.keys), told.does)
        }));
    }
    lines.extend([String::new(), "**Searching**".to_owned()]);
    lines.extend(searching(style));
    lines.extend([
        String::new(),
        "**Digging into code, and bookmarks**".to_owned(),
    ]);
    lines.extend(digging(style));
    lines.extend([String::new(), "**The mouse**".to_owned()]);
    lines.extend(MOUSE.map(str::to_owned));
    lines.extend([
        String::new(),
        "**Commands, typed in the input line**".to_owned(),
    ]);
    lines.push(CALLED.to_owned());
    let commands = commands.iter().filter(|c| !call::beside_key(&c.name));
    lines.extend(commands.map(|c| {
        let key = call::key(style, &c.name).map(|key| format!(" Its key is {key}."));
        format!(
            "`/{}`  {}{}",
            c.name,
            c.description,
            key.unwrap_or_default()
        )
    }));
    Pane {
        id: PANE.into(),
        title: "Help".into(),
        body: Body::Prose(lines.join("\n")),
    }
}

fn keyed(keys: &[String]) -> String {
    let keys: Vec<String> = keys.iter().map(|key| format!("`{key}`")).collect();
    keys.join(" ")
}

impl Screen {
    /// Shows the help zoomed on, or puts it away when it is on screen.
    pub(crate) fn help(&mut self) {
        let at = self.panes.iter().position(|pane| pane.id.0 == PANE);
        match at {
            Some(n) if !self.hidden(Stop::Pane(n)) => {
                self.close();
                self.panes.remove(n);
                self.focus = std::mem::replace(&mut self.focus, Focus::Input).kept(&self.panes);
                self.settle();
            }
            found => {
                let n = found.unwrap_or(self.panes.len());
                if found.is_none() {
                    self.panes
                        .push(Shown::carry(pane(self.keys, &self.commands), None));
                }
                self.close();
                self.zoom = Zoom::Off;
                self.reach(Stop::Pane(n));
            }
        }
    }
}
