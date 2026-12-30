//! The question whether an agent may have something the owner has not let it have, in a box over
//! the input line for as long as the agent waits. It takes no key that types, so that nothing is
//! allowed by a remark the owner was writing.

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Widget};

use crate::input::Intent;
use crate::keymap::{self, Op};
use crate::layout::{self, Placement};
use crate::screen::Screen;
use crate::style::Role;
use crate::wrap::{shorten, wrap};

/// The widest the box is.
const WIDTH: u16 = 100;

const CRAMPED: &str = "Make the window larger to read all of it; until then it can only be denied.";

/// What an agent asks the owner's leave for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// Who asks to do what, such as `The agent asks to read`.
    pub wants: String,
    pub what: Subject,
    /// The directory that leave for longer than this once covers, when there is one.
    pub folder: Option<String>,
    /// How many more wait behind it.
    pub more: usize,
}

/// What the question is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A path, of which the end is enough where it is too long for a line.
    Path(String),
    /// Text that leaves the owner's machine as it stands. It can be agreed to only where all of
    /// it is in sight.
    Whole(String),
}

/// The owner's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// This once.
    Once,
    /// All of the directory, while the session runs.
    Session,
    /// All of the directory, from now on.
    Always,
    No,
}

/// The answers in the order the box gives them, with the op of each.
const ANSWERS: [(Op, Answer); 4] = [
    (Op::AllowOnce, Answer::Once),
    (Op::AllowSession, Answer::Session),
    (Op::AllowAlways, Answer::Always),
    (Op::Deny, Answer::No),
];

impl Answer {
    /// What the answer means for this question, or none when the question does not offer it.
    fn meaning(self, question: &Question) -> Option<String> {
        let folder = question.folder.as_ref();
        Some(match self {
            Answer::Once => "allow this once".into(),
            Answer::Session => format!("allow {} while this session runs", folder?),
            Answer::Always => format!("allow {} from now on", folder?),
            Answer::No => "do not allow it".into(),
        })
    }
}

/// The box as it lies on the screen.
struct Laid {
    outer: Rect,
    inner: Rect,
    /// What is asked about, in rows.
    what: Vec<String>,
    answers: Vec<(Op, String)>,
    /// Whether there is no room for all that the owner must read.
    cramped: bool,
}

impl Screen {
    /// Asks the owner this, in place of what was asked before, or nothing any more.
    pub fn question(&mut self, question: Option<Question>) {
        self.question = question;
    }

    /// The answer an op gives to the question asked.
    pub(crate) fn answer(&mut self, op: Op) -> Option<Intent> {
        let Some(question) = &self.question else {
            self.notice("No agent waits for your leave.");
            return None;
        };
        let (_, leave) = ANSWERS.into_iter().find(|(own, _)| *own == op)?;
        let hidden = match question.what {
            Subject::Path(_) => false,
            Subject::Whole(_) => lay(self).is_none_or(|laid| laid.cramped),
        };
        if hidden && leave != Answer::No {
            self.notice(CRAMPED);
            return None;
        }
        if leave.meaning(question).is_none() {
            self.notice("Leave for this is given once only.");
            return None;
        }
        Some(Intent::Answer(leave))
    }

    /// What a click on the box answers, or none when it is outside it.
    pub(crate) fn asked(&mut self, at: Position) -> Option<Option<Intent>> {
        let laid = lay(self)?;
        if !laid.outer.contains(at) {
            return None;
        }
        let row = usize::from(at.y.saturating_sub(laid.inner.y));
        let op = laid.answers.get(row.checked_sub(laid.what.len())?)?.0;
        Some(self.answer(op))
    }
}

/// The box over the input line, while something is asked.
fn lay(screen: &Screen) -> Option<Laid> {
    let question = screen.question.as_ref()?;
    let Placement::Fits(areas) = layout::place(screen.area, screen) else {
        return None;
    };
    let width = areas.input.width.min(WIDTH);
    let within = usize::from(width.saturating_sub(4));
    let mut what = match &question.what {
        Subject::Path(path) => vec![tail(path, within)],
        Subject::Whole(text) => wrap(text, within),
    };
    let offered = |(op, leave): (Op, Answer)| Some((op, leave.meaning(question)?));
    let mut answers: Vec<_> = ANSWERS.into_iter().filter_map(offered).collect();
    let room = usize::from(areas.input.y.saturating_sub(screen.area.y)).saturating_sub(2);
    let whole = matches!(question.what, Subject::Whole(_));
    let cramped = whole && what.len() + answers.len() > room;
    if cramped {
        answers.retain(|(op, _)| *op == Op::Deny);
        what.truncate(room.saturating_sub(2));
        what.push(shorten(CRAMPED, within));
    }
    let height = u16::try_from((what.len() + answers.len()).min(room) + 2).ok()?;
    let outer = Rect {
        x: areas.input.x,
        y: areas.input.y - height,
        width,
        height,
    };
    let inner = Rect {
        x: outer.x + 2,
        y: outer.y + 1,
        width: outer.width.saturating_sub(4),
        height: outer.height.saturating_sub(2),
    };
    Some(Laid {
        outer,
        inner,
        what,
        answers,
        cramped,
    })
}

pub(crate) fn draw(buf: &mut Buffer, screen: &Screen) {
    let (Some(question), Some(laid)) = (&screen.question, lay(screen)) else {
        return;
    };
    let more = match question.more {
        0 => String::new(),
        n => format!(" {n} more after this ─"),
    };
    Clear.render(laid.outer, buf);
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Role::Accent.style())
        .title(Span::styled(
            format!("─ {} ", question.wants),
            Role::Accent.style(),
        ))
        .title(Line::from(Span::styled(more, Role::Quiet.style())).right_aligned())
        .render(laid.outer, buf);
    let width = usize::from(laid.inner.width);
    let what = laid.what.into_iter();
    let what = what.map(|row| Line::from(Span::styled(row, Role::Strong.style())));
    let answer = |(op, meaning): (Op, String)| {
        let key = keymap::keys(screen.keys, op)
            .into_iter()
            .next()
            .unwrap_or_default();
        let room = width.saturating_sub(key.chars().count() + 2);
        Line::from(vec![
            Span::styled(key, Role::Strong.style()),
            Span::raw("  "),
            Span::styled(shorten(&meaning, room), Role::Text.style()),
        ])
    };
    let lines = what.chain(laid.answers.into_iter().map(answer));
    for (line, y) in lines.zip(laid.inner.top()..laid.inner.bottom()) {
        let row = Rect {
            y,
            height: 1,
            ..laid.inner
        };
        line.render(row, buf);
    }
}

/// The end of a path that is too long, which says more of it than its start.
fn tail(path: &str, width: usize) -> String {
    let count = path.chars().count();
    match count > width {
        true => {
            let end = path.chars().skip(count + 1 - width.max(1));
            format!("…{}", end.collect::<String>())
        }
        false => path.to_owned(),
    }
}
