//! The help pane: every key, by where it works, from the keymap table, then the mouse and the
//! commands. `/help` and `C-x ?` show it zoomed on, and put it away again.

use host::{Body, Command, Pane};

use crate::arrangement::Zoom;
use crate::board::Shown;
use crate::focus::Focus;
use crate::keymap;
use crate::layout::Stop;
use crate::screen::Screen;

pub(crate) const PANE: &str = "help";

/// The name of the command that shows the pane, which the screen runs itself.
pub(crate) const NAME: &str = "help";

const WRITTEN: &str = "Keys are written as Emacs writes them: ==C-n== is Control and n, ==M-v== is \
                       Alt and v (or Esc, then v), and ==C-x o== is Control and x, then o.";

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

pub(crate) fn command() -> Command {
    Command {
        name: NAME.into(),
        description: "Shows every key and command, or puts the help away again, as C-x ? does."
            .into(),
    }
}

/// The help as a pane of text.
fn pane(commands: &[Command]) -> Pane {
    let mut lines = vec![WRITTEN.to_owned()];
    for section in keymap::guide() {
        lines.extend([String::new(), format!("**{}**", section.title)]);
        let wide = |keys: &[String]| {
            keys.iter()
                .map(|key| key.chars().count() + 1)
                .sum::<usize>()
        };
        let widest = section.keys.iter().map(|(keys, _)| wide(keys)).max();
        let column = widest.unwrap_or(0).min(COLUMN);
        lines.extend(section.keys.iter().map(|(keys, does)| {
            let pad = " ".repeat(column.saturating_sub(wide(keys)));
            format!("{}{pad}  {does}", chips(keys))
        }));
    }
    lines.extend([String::new(), "**The mouse**".to_owned()]);
    lines.extend(MOUSE.map(str::to_owned));
    lines.extend([
        String::new(),
        "**Commands, typed in the input line**".to_owned(),
    ]);
    let commands = commands.iter();
    lines.extend(commands.map(|c| format!("==/{}==  {}", c.name, c.description)));
    Pane {
        id: PANE.into(),
        title: "Help".into(),
        body: Body::Prose(lines.join("\n")),
    }
}

/// Keys drawn as the hint line draws them, one chip a key.
fn chips(keys: &[String]) -> String {
    let chips: Vec<String> = keys.iter().map(|key| format!("=={key}==")).collect();
    chips.join(" ")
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
                    self.panes.push(Shown::carry(pane(&self.commands), None));
                }
                self.close();
                self.reach(Stop::Pane(n));
                self.zoom = Zoom::Pane(self.panes[n].id.clone());
                self.settle();
            }
        }
    }
}
