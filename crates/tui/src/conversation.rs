use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::ops::Range;

use host::Remark;
use ratatui::text::{Line, Span};
use serde::{Deserialize, Serialize};

use crate::layout::{self, Spacing};
use crate::message;
use crate::style::{AIDE, CLOSED, Duck, ERROR, MORE, REMARK, RULE, Role, TOOL};
use crate::wrap::{Cell, clip, hanging, wrap_styled};

/// What the agent did or quack said: a block of the agent's text, a tool line, a notice, an error.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum Entry {
    Agent(String),
    /// What the aide said, whole.
    Aide(String),
    Tool(String),
    Notice(String),
    Error(String),
}

/// What the owner said to open a turn: a remark, or a command line.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum Opener {
    Remark(Remark),
    Command(String),
}

/// The owner's remark and everything that followed it until the owner's next one.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Turn {
    pub(crate) opener: Opener,
    pub(crate) entries: Vec<Entry>,
}

/// What the agent is doing. While it replies, the last entry is the reply it is streaming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Agent {
    Idle,
    Thinking,
    Replying,
}

/// Where the conversation is scrolled: following the latest row, or held at a row by the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scroll {
    Latest,
    At(usize),
}

/// Which way a turn key moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Back,
    On,
}

/// A fold of the agent's text: the turn it is in, none for what came before the first, and its
/// place among that turn's folds. Entries only ever join the end of a turn, so it stays the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Fold {
    turn: Option<usize>,
    at: usize,
}

/// What came before the owner's first remark, the turns since, and below them the owner's
/// remarks that wait for the agent's turn to end.
pub(crate) struct Conversation {
    /// The opening notice and whatever else arrived before the owner first spoke.
    pub(crate) preface: Vec<Entry>,
    pub(crate) turns: Vec<Turn>,
    pub(crate) waiting: VecDeque<Remark>,
    pub(crate) agent: Agent,
    pub(crate) scroll: Scroll,
    /// The folds the owner has open; every other one is closed.
    open: BTreeSet<Fold>,
    /// How a notice opens.
    pub(crate) duck: Duck,
}

/// A conversation as the caller keeps it between runs: what came before the first turn and the
/// turns, without the remarks that waited. Its text is what [`Transcript::parse`] reads back.
#[derive(Clone, Serialize, Deserialize)]
pub struct Transcript {
    preface: Vec<Entry>,
    turns: Vec<Turn>,
}

impl Transcript {
    /// The transcript its text spells, or none when the text is not one.
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

impl fmt::Display for Transcript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = serde_json::to_string(self).map_err(|_| fmt::Error)?;
        f.write_str(&text)
    }
}

/// The conversation as rows, with the rows each turn and its opener take.
pub(crate) struct Rows {
    pub(crate) lines: Vec<Line<'static>>,
    turns: Vec<Placed>,
    /// Each row that heads a fold, with the fold.
    folds: Vec<(usize, Fold)>,
}

/// Where a turn lies among the rows: from its first row, the rule above it, and its opener's rows.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Placed {
    start: usize,
    opener: Range<usize>,
}

/// What the pane shows: the opener of the turn being read pinned as its first rows while that
/// opener is scrolled above them, then the rows from `top`.
pub(crate) struct Shown {
    pub(crate) pinned: Vec<Line<'static>>,
    pub(crate) top: usize,
    /// Whether `top` is as far down as the rows go.
    end: bool,
}

impl Conversation {
    pub(crate) fn new() -> Self {
        Self {
            preface: Vec::new(),
            turns: Vec::new(),
            waiting: VecDeque::new(),
            agent: Agent::Idle,
            scroll: Scroll::Latest,
            open: BTreeSet::new(),
            duck: Duck::default(),
        }
    }

    pub(crate) fn transcript(&self) -> Transcript {
        Transcript {
            preface: self.preface.clone(),
            turns: self.turns.clone(),
        }
    }

    /// Takes up a conversation kept earlier in place of this one, at its latest row.
    pub(crate) fn recall(&mut self, transcript: Transcript) {
        *self = Self {
            preface: transcript.preface,
            turns: transcript.turns,
            ..Self::new()
        };
    }

    #[cfg(test)]
    /// The entries new ones join: the latest turn's, or the preface before the first turn.
    pub(crate) fn entries(&self) -> &[Entry] {
        self.turns
            .last()
            .map_or(&self.preface, |turn| &turn.entries)
    }

    fn entries_mut(&mut self) -> &mut Vec<Entry> {
        match self.turns.last_mut() {
            Some(turn) => &mut turn.entries,
            None => &mut self.preface,
        }
    }

    pub(crate) fn stream(&mut self, chunk: &str) {
        let replying = self.agent == Agent::Replying;
        match (replying, self.entries_mut().last_mut()) {
            (true, Some(Entry::Agent(text))) => text.push_str(chunk),
            _ => {
                self.entries_mut().push(Entry::Agent(chunk.to_string()));
                self.agent = Agent::Replying;
            }
        }
    }

    /// Adds an entry other than streamed text; a reply under way ends, and the next chunk starts a new one.
    pub(crate) fn push(&mut self, entry: Entry) {
        self.pause();
        self.entries_mut().push(entry);
    }

    /// The owner spoke: a new turn starts, and the conversation follows it.
    pub(crate) fn open(&mut self, opener: Opener) {
        self.pause();
        self.turns.push(Turn {
            opener,
            entries: Vec::new(),
        });
        self.scroll = Scroll::Latest;
    }

    /// The earliest waiting remark has gone to the agent, so it opens a turn.
    pub(crate) fn sent(&mut self) {
        if let Some(remark) = self.waiting.pop_front() {
            self.open(Opener::Remark(remark));
        }
    }

    /// Ends the reply under way; the next chunk starts a new one.
    pub(crate) fn pause(&mut self) {
        if self.agent == Agent::Replying {
            self.agent = Agent::Thinking;
        }
    }

    pub(crate) fn unfolded(&self) -> BTreeSet<Fold> {
        self.open.clone()
    }

    /// Opens every fold in `rows` and keeps the same row at the top of the pane.
    pub(crate) fn open_all(&mut self, rows: &Rows, width: usize, height: usize) {
        let closed: Vec<(usize, Fold)> = rows
            .folds
            .iter()
            .filter(|(_, fold)| !self.open.contains(fold))
            .copied()
            .collect();
        if closed.is_empty() {
            return;
        }
        let top = self.shown(rows, width, height).top;
        let above = closed.iter().filter(|(row, _)| *row < top);
        self.open.extend(above.map(|(_, fold)| *fold));
        let grown = self.rows(width, layout::spacing(height)).lines.len();
        self.scroll = Scroll::At(top + grown.saturating_sub(rows.lines.len()));
        self.open.extend(closed.iter().map(|(_, fold)| *fold));
    }

    pub(crate) fn refold(&mut self, scroll: Scroll, open: BTreeSet<Fold>) {
        (self.scroll, self.open) = (scroll, open);
    }

    /// The conversation as rows `width` columns wide, its turns set apart as `spacing` allows.
    pub(crate) fn rows(&self, width: usize, spacing: Spacing) -> Rows {
        let mut rows = Rows {
            lines: Vec::new(),
            turns: Vec::new(),
            folds: Vec::new(),
        };
        let live = self.agent == Agent::Replying;
        self.entries_into(&mut rows, None, width, live && self.turns.is_empty());
        let airy = spacing == Spacing::Airy;
        let count = self.turns.len();
        for (n, turn) in self.turns.iter().enumerate() {
            let start = rows.lines.len();
            if start > 0 {
                rows.lines.push(rule(width));
                if airy {
                    rows.lines.push(Line::default());
                }
            }
            let first = rows.lines.len();
            rows.lines.extend(opener(&turn.opener, width));
            rows.turns.push(Placed {
                start,
                opener: first..rows.lines.len(),
            });
            if airy && !turn.entries.is_empty() {
                rows.lines.push(Line::default());
            }
            self.entries_into(&mut rows, Some(n), width, live && n + 1 == count);
        }
        for remark in &self.waiting {
            if airy && !rows.lines.is_empty() {
                rows.lines.push(Line::default());
            }
            let text = format!("{} (waiting for the agent's turn to end)", remark.text);
            let cells = said(&text, remark, Role::Hushed);
            rows.lines.extend(block(&cells, width, Role::Quiet));
        }
        rows
    }

    /// Adds the rows of a turn's entries, or of those before the first turn; `live` when the last
    /// of them is the reply being streamed.
    fn entries_into(&self, rows: &mut Rows, turn: Option<usize>, width: usize, live: bool) {
        let entries = turn.map_or(&self.preface, |n| &self.turns[n].entries);
        let mut folds = 0;
        let mut n = 0;
        while n < entries.len() {
            match &entries[n] {
                Entry::Agent(text) => {
                    // Two replies in a row are two paragraphs.
                    if n > 0 && matches!(entries[n - 1], Entry::Agent(_)) {
                        rows.lines.push(Line::default());
                    }
                    let text = match live && n + 1 == entries.len() {
                        true => settled(text),
                        false => text,
                    };
                    let fold = |at: usize| Fold {
                        turn,
                        at: folds + at,
                    };
                    let drawn = message::rows(text, width, |at| self.open.contains(&fold(at)));
                    let mut last = None;
                    for row in drawn {
                        if let Some(at) = row.fold {
                            rows.folds.push((rows.lines.len(), fold(at)));
                            last = Some(at);
                        }
                        rows.lines.push(row.line);
                    }
                    folds += last.map_or(0, |at| at + 1);
                }
                Entry::Tool(_) => {
                    let run: Vec<&str> = entries[n..]
                        .iter()
                        .map_while(|entry| match entry {
                            Entry::Tool(line) => Some(line.as_str()),
                            _ => None,
                        })
                        .collect();
                    n += run.len();
                    rows.lines.extend(burst(&run, width));
                    continue;
                }
                Entry::Aide(text) => {
                    let said = message::whole(text, width.saturating_sub(2));
                    for (at, line) in said.into_iter().enumerate() {
                        let lead = match at {
                            0 => Span::styled(AIDE, Role::Accent.style()),
                            _ => Span::raw("  "),
                        };
                        let spans: Vec<Span<'static>> =
                            std::iter::once(lead).chain(line.spans).collect();
                        rows.lines.push(Line::from(spans));
                    }
                }
                Entry::Notice(text) => {
                    let marker = (self.duck.mark(), Role::Warning);
                    rows.lines.extend(prefixed(marker, text, Role::Text, width));
                }
                Entry::Error(text) => {
                    let marker = (ERROR, Role::Bad);
                    rows.lines.extend(prefixed(marker, text, Role::Bad, width));
                }
            }
            n += 1;
        }
    }

    /// Whether the agent has folded anything yet.
    pub(crate) fn folded(&self) -> bool {
        let turns = self.turns.iter().rev().flat_map(|turn| &turn.entries);
        turns.chain(&self.preface).any(|entry| match entry {
            Entry::Agent(text) => text
                .lines()
                .any(|line| line.trim_start().starts_with(CLOSED)),
            Entry::Aide(_) | Entry::Tool(_) | Entry::Notice(_) | Entry::Error(_) => false,
        })
    }

    /// Goes one fold deeper in the turn being read, or in the nearest one before it that has
    /// folds: opens the first that is closed and brings it into view, or closes them all when none
    /// is.
    pub(crate) fn dig(&mut self, width: usize, height: usize) {
        let rows = self.rows(width, layout::spacing(height));
        let reading = match self.scroll {
            Scroll::Latest => self.turns.len().checked_sub(1),
            Scroll::At(_) => {
                let shown = self.shown(&rows, width, height);
                rows.owner(shown.top)
            }
        };
        let near = rows.folds.iter().map(|(_, fold)| fold.turn);
        let Some(turn) = near.filter(|turn| *turn <= reading).max() else {
            return;
        };
        let here = |fold: &Fold| fold.turn == turn;
        let mut folds = rows.folds.iter().map(|(_, fold)| *fold).filter(here);
        match folds.find(|fold| !self.open.contains(fold)) {
            Some(fold) => self.unfold(fold, width, height),
            None => self.open.retain(|fold| !here(fold)),
        }
    }

    /// Opens or closes the fold headed at `row` of the pane, counted from its first row drawn.
    pub(crate) fn toggle(&mut self, row: usize, width: usize, height: usize) {
        let rows = self.rows(width, layout::spacing(height));
        let shown = self.shown(&rows, width, height);
        let Some(row) = row.checked_sub(shown.pinned.len()) else {
            return;
        };
        let headed = rows.folds.iter().find(|(at, _)| *at == shown.top + row);
        let Some((_, fold)) = headed else {
            return;
        };
        if !self.open.remove(fold) {
            self.unfold(*fold, width, height);
        }
    }

    /// Opens a fold and, when its text would run out of the pane, scrolls its heading to the top.
    fn unfold(&mut self, fold: Fold, width: usize, height: usize) {
        self.open.insert(fold);
        let rows = self.rows(width, layout::spacing(height));
        let Some(n) = rows.folds.iter().position(|(_, seen)| *seen == fold) else {
            return;
        };
        let from = rows.folds[n].0;
        let until = rows
            .folds
            .get(n + 1)
            .map_or(rows.lines.len(), |next| next.0);
        let shown = self.shown(&rows, width, height);
        let room = height.saturating_sub(shown.pinned.len());
        if from < shown.top || until > shown.top + room {
            self.hold(from, &rows, width, height);
        }
    }

    /// Whether the conversation has had a turn: anything but notices and errors.
    pub(crate) fn begun(&self) -> bool {
        !self.turns.is_empty()
            || !self.waiting.is_empty()
            || self
                .preface
                .iter()
                .any(|e| !matches!(e, Entry::Notice(_) | Entry::Error(_)))
    }

    /// What the pane shows of `rows` when it is `height` rows tall. The turn being read is the one
    /// the first row under the pin belongs to; its opener is pinned when it starts above that row.
    pub(crate) fn shown(&self, rows: &Rows, width: usize, height: usize) -> Shown {
        let count = rows.lines.len();
        let last = |room: usize| count.saturating_sub(room);
        let top = |room: usize| match self.scroll {
            Scroll::Latest => last(room),
            Scroll::At(top) => top.min(last(room)),
        };
        let whole = top(height);
        let plain = Shown {
            pinned: Vec::new(),
            top: whole,
            end: whole == last(height),
        };
        let Some(turn) = rows.owner(whole) else {
            return plain;
        };
        let pinned = rows.pin(turn, layout::pinned(height), width);
        if pinned.is_empty() || rows.turns[turn].opener.start >= whole {
            return plain;
        }
        let room = height - pinned.len();
        let under = top(room);
        match rows.owner(under) == Some(turn) {
            true => Shown {
                pinned,
                top: under,
                end: under == last(room),
            },
            false => plain,
        }
    }

    /// Scrolls by `delta` rows from what the pane now shows.
    pub(crate) fn scroll(&mut self, delta: isize, rows: &Rows, width: usize, height: usize) {
        let top = self.shown(rows, width, height).top;
        self.hold(top.saturating_add_signed(delta), rows, width, height);
    }

    /// Scrolls to the start of the turn before the first row shown, or of the turn after it; with
    /// no turn after it, the conversation follows the latest row.
    pub(crate) fn turn(&mut self, way: Way, rows: &Rows, width: usize, height: usize) {
        let top = self.shown(rows, width, height).top;
        let mut starts = rows.turns.iter().map(|placed| placed.opener.start);
        let target = match way {
            Way::Back => starts.rfind(|start| *start < top).or(Some(0)),
            Way::On => starts.find(|start| *start > top),
        };
        match target {
            Some(row) => self.hold(row, rows, width, height),
            None => self.scroll = Scroll::Latest,
        }
    }

    /// Scrolls to the start of the latest turn.
    pub(crate) fn latest(&mut self, rows: &Rows, width: usize, height: usize) {
        if let Some(placed) = rows.turns.last() {
            self.hold(placed.opener.start, rows, width, height);
        }
    }

    /// Holds the conversation with row `top` first, or follows the latest row when that is as
    /// far down as the rows go.
    fn hold(&mut self, top: usize, rows: &Rows, width: usize, height: usize) {
        self.scroll = Scroll::At(top);
        if self.shown(rows, width, height).end {
            self.scroll = Scroll::Latest;
        }
    }
}

impl Rows {
    /// The turn row `row` belongs to, if it is past the preface.
    fn owner(&self, row: usize) -> Option<usize> {
        self.turns.iter().rposition(|placed| placed.start <= row)
    }

    /// The rows of turn `n`'s opener, at most `most` of them; one clipped short ends in an ellipsis.
    fn pin(&self, n: usize, most: usize, width: usize) -> Vec<Line<'static>> {
        let opener = self.turns[n].opener.clone();
        let long = opener.len() > most;
        let mut pinned: Vec<Line<'static>> =
            self.lines[opener].iter().take(most).cloned().collect();
        if long && let Some(last) = pinned.last_mut() {
            let mut cut = clip(last, 0, width.saturating_sub(1));
            cut.spans.push(Span::styled(MORE, Role::Strong.style()));
            *last = cut;
        }
        pinned
    }
}

/// `path:first-last`, the way the owner reads a span.
pub(crate) fn place(span: &host::Span) -> String {
    if span.first == span.last {
        format!("{}:{}", span.path, span.first)
    } else {
        format!("{}:{}-{}", span.path, span.first, span.last)
    }
}

/// A run of tool lines longer than this shows how many came before its last `BURST - 1`.
const BURST: usize = 4;

/// A run of tool lines, quiet and tight: up to [`BURST`] whole, a longer one as a count of the
/// earlier ones and the last few, so it never takes more than [`BURST`] rows.
fn burst(lines: &[&str], width: usize) -> Vec<Line<'static>> {
    let hidden = match lines.len() > BURST {
        true => lines.len() - (BURST - 1),
        false => 0,
    };
    let count = (hidden > 0).then(|| {
        Line::from(vec![
            Span::styled(format!("  {TOOL} "), Role::Quiet.style()),
            Span::styled(format!("{hidden} earlier tool calls"), Role::Hushed.style()),
        ])
    });
    let shown = lines[hidden..].iter().map(|line| {
        Line::from(Span::styled(
            format!("  {TOOL} {line}"),
            Role::Quiet.style(),
        ))
    });
    count
        .into_iter()
        .chain(shown)
        .map(|line| clip(&line, 0, width))
        .collect()
}

/// The text of a reply being streamed up to its last space, so that a word arriving in pieces
/// never moves from one row to the next.
fn settled(text: &str) -> &str {
    text.rfind([' ', '\n']).map_or("", |end| &text[..=end])
}

/// The quiet rule that sets a turn apart from what is above it.
fn rule(width: usize) -> Line<'static> {
    Line::from(Span::styled(RULE.repeat(width), Role::Quiet.style()))
}

/// What opened a turn, as a block with the accent's bar down its left edge.
fn opener(opener: &Opener, width: usize) -> Vec<Line<'static>> {
    let cells = match opener {
        Opener::Remark(remark) => said(&remark.text, remark, Role::Strong),
        Opener::Command(line) => plain(&format!("/{line}"), Role::Strong),
    };
    block(&cells, width, Role::Accent)
}

/// A remark's `text` in `role`, then the lines it is about, quiet.
fn said(text: &str, remark: &Remark, role: Role) -> Vec<Cell> {
    let mut cells = plain(text, role);
    if let Some(span) = &remark.about {
        cells.extend(plain(&format!(" [{}]", place(span)), Role::Quiet));
    }
    cells
}

fn plain(text: &str, role: Role) -> Vec<Cell> {
    text.chars().map(|c| (c, role.style())).collect()
}

/// Styled text wrapped beside a bar in `bar` that runs down every row.
fn block(cells: &[Cell], width: usize, bar: Role) -> Vec<Line<'static>> {
    wrap_styled(cells, width.saturating_sub(2))
        .into_iter()
        .map(|row| {
            let mut spans = vec![Span::styled(format!("{REMARK} "), bar.style())];
            spans.extend(row.spans);
            Line::from(spans)
        })
        .collect()
}

/// Text in `role` after a marker in `look` and a space, its later rows indented under it.
fn prefixed(
    (marker, look): (&str, Role),
    text: &str,
    role: Role,
    width: usize,
) -> Vec<Line<'static>> {
    let marker = Span::styled(format!("{marker} "), look.style());
    hanging(marker, &plain(text, role), width)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remark(text: &str) -> Remark {
        Remark {
            text: text.into(),
            about: None,
        }
    }

    fn shown(conversation: &Conversation) -> Vec<String> {
        laid(conversation, Spacing::Airy)
    }

    #[test]
    fn a_transcript_read_back_from_its_text_shows_the_same_rows() {
        let mut conversation = Conversation::new();
        conversation.push(Entry::Notice("The session has started.".into()));
        conversation.open(Opener::Remark(Remark {
            text: "Why a newtype?".into(),
            about: Some(host::Span {
                path: "src/walk.rs".into(),
                first: 3,
                last: 5,
            }),
        }));
        conversation.stream("Because the range ");
        conversation.stream("is narrower.");
        conversation.push(Entry::Tool("Read src/walk.rs".into()));
        conversation.open(Opener::Command("next".into()));
        conversation.push(Entry::Error("There is no next piece.".into()));
        conversation.agent = Agent::Idle;
        conversation.waiting.push_back(remark("And then?"));

        let text = conversation.transcript().to_string();
        let mut recalled = Conversation::new();
        recalled.recall(Transcript::parse(&text).unwrap());
        // A remark that waited was never sent, so it is not kept.
        conversation.waiting.clear();
        assert_eq!(shown(&recalled), shown(&conversation));
        assert!(Transcript::parse("not one").is_none());
    }

    fn laid(conversation: &Conversation, spacing: Spacing) -> Vec<String> {
        let rows = conversation.rows(40, spacing);
        rows.lines.iter().map(ToString::to_string).collect()
    }

    /// The pinned rows and the rows beneath them in a pane 40 wide and `height` tall.
    fn pane(conversation: &Conversation, height: usize) -> (Vec<String>, Vec<String>) {
        let rows = conversation.rows(40, layout::spacing(height));
        let shown = conversation.shown(&rows, 40, height);
        let room = height - shown.pinned.len();
        let text = |lines: &[Line]| lines.iter().map(ToString::to_string).collect::<Vec<_>>();
        let end = (shown.top + room).min(rows.lines.len());
        (text(&shown.pinned), text(&rows.lines[shown.top..end]))
    }

    /// Three turns: a short one, one with a burst of tools, and one with a reply of 12 rows.
    fn three() -> Conversation {
        let mut talk = Conversation::new();
        talk.push(Entry::Notice("Session 1 has started.".into()));
        talk.open(Opener::Remark(remark("Where does it start?")));
        talk.stream("In main.");
        talk.pause();
        talk.open(Opener::Command("begin".into()));
        for n in 1..=6 {
            talk.push(Entry::Tool(format!("Read {n}")));
        }
        talk.stream("The plan is set.");
        talk.pause();
        talk.open(Opener::Remark(remark("And the end?")));
        for n in 1..=12 {
            talk.stream(&format!("Line {n} of the reply.\n"));
        }
        talk.pause();
        talk
    }

    /// A conversation whose one reply has two folds, then a turn without any.
    fn folded() -> Conversation {
        let mut talk = Conversation::new();
        talk.open(Opener::Remark(remark("next")));
        talk.stream("◆ One machine.\n▸ Why\nNo lock.\n▸ Who\nThe driver.");
        talk.pause();
        talk.open(Opener::Command("batch".into()));
        talk.push(Entry::Notice("Kept.".into()));
        talk
    }

    #[test]
    fn digging_opens_one_fold_after_another_and_then_closes_them() {
        let mut talk = folded();
        let reply = |talk: &Conversation| laid(talk, Spacing::Tight)[1..].to_vec();
        assert!(talk.folded());
        assert_eq!(reply(&talk)[1..3], ["▸ Why · 2 words", "▸ Who · 2 words"]);
        talk.dig(40, 30);
        assert_eq!(
            reply(&talk)[1..4],
            ["▾ Why", "│ No lock.", "▸ Who · 2 words"]
        );
        talk.dig(40, 30);
        assert_eq!(reply(&talk)[3..5], ["▾ Who", "│ The driver."]);
        talk.dig(40, 30);
        assert_eq!(reply(&talk)[1..3], ["▸ Why · 2 words", "▸ Who · 2 words"]);
    }

    #[test]
    fn a_click_on_a_folds_heading_turns_it_and_on_another_row_does_nothing() {
        let mut talk = folded();
        let before = laid(&talk, Spacing::Airy);
        let row = before
            .iter()
            .position(|row| row.starts_with("▸ Who"))
            .unwrap();
        talk.toggle(row, 40, 30);
        assert!(laid(&talk, Spacing::Airy).contains(&"▾ Who".to_owned()));
        talk.toggle(0, 40, 30);
        talk.toggle(row, 40, 30);
        assert_eq!(laid(&talk, Spacing::Airy), before);
    }

    #[test]
    fn a_fold_too_long_for_the_pane_is_read_from_its_heading() {
        let mut talk = Conversation::new();
        talk.open(Opener::Remark(remark("next")));
        talk.stream(&format!("◆ Point.\n▸ Long\n{}", "row\n".repeat(30)));
        talk.pause();
        talk.dig(40, 8);
        let (pinned, shown) = pane(&talk, 8);
        assert_eq!((pinned.len(), shown[0].as_str()), (1, "▾ Long"));
    }

    #[test]
    fn chunks_of_one_block_run_on() {
        let mut conversation = Conversation::new();
        conversation.stream("One ");
        conversation.stream("line.");
        conversation.pause();
        assert_eq!(shown(&conversation), ["One line."]);
    }

    #[test]
    fn a_word_being_streamed_shows_once_it_is_whole() {
        let mut conversation = Conversation::new();
        conversation.stream("One li");
        assert_eq!(shown(&conversation), ["One "]);
        conversation.stream("ne. Two");
        assert_eq!(shown(&conversation), ["One line. "]);
        conversation.pause();
        assert_eq!(shown(&conversation), ["One line. Two"]);
    }

    #[test]
    fn a_long_run_of_tool_lines_keeps_its_last_three_and_a_count() {
        let mut conversation = Conversation::new();
        for n in 1..=4 {
            conversation.push(Entry::Tool(format!("Read {n}")));
        }
        assert_eq!(shown(&conversation).len(), 4);
        for n in 5..=10 {
            conversation.push(Entry::Tool(format!("Read {n}")));
        }
        assert_eq!(
            shown(&conversation),
            [
                "  · 7 earlier tool calls",
                "  · Read 8",
                "  · Read 9",
                "  · Read 10"
            ]
        );
    }

    #[test]
    fn a_waiting_remark_stays_below_the_reply_until_it_opens_a_turn() {
        let mut conversation = Conversation::new();
        conversation.open(Opener::Remark(remark("one")));
        conversation.stream("Half");
        conversation.waiting.push_back(remark("two"));
        conversation.stream(" done.");
        conversation.pause();
        assert_eq!(
            shown(&conversation),
            [
                "▌ one",
                "",
                "Half done.",
                "",
                "▌ two (waiting for the agent's turn to",
                "▌ end)"
            ]
        );
        conversation.sent();
        assert_eq!(
            shown(&conversation),
            ["▌ one", "", "Half done.", &"─".repeat(40), "", "▌ two"]
        );
        assert!(conversation.waiting.is_empty());
    }

    #[test]
    fn a_block_after_a_block_is_a_new_paragraph() {
        let mut conversation = Conversation::new();
        conversation.stream("One.");
        conversation.pause();
        conversation.stream("Two.");
        conversation.pause();
        assert_eq!(shown(&conversation), ["One.", "", "Two."]);
        assert_eq!(conversation.agent, Agent::Thinking);
    }

    #[test]
    fn turns_are_set_apart_by_a_rule_and_blank_rows_and_the_preface_stays_above() {
        let rule = "─".repeat(40);
        assert_eq!(
            shown(&three())[..17],
            [
                "🦆 Session 1 has started.",
                &rule,
                "",
                "▌ Where does it start?",
                "",
                "In main.",
                &rule,
                "",
                "▌ /begin",
                "",
                "  · 3 earlier tool calls",
                "  · Read 4",
                "  · Read 5",
                "  · Read 6",
                "The plan is set.",
                &rule,
                "",
            ]
        );
    }

    #[test]
    fn a_tight_pane_keeps_the_rule_and_drops_the_blank_rows() {
        let rule = "─".repeat(40);
        assert_eq!(
            laid(&three(), Spacing::Tight)[..8],
            [
                "🦆 Session 1 has started.",
                &rule,
                "▌ Where does it start?",
                "In main.",
                &rule,
                "▌ /begin",
                "  · 3 earlier tool calls",
                "  · Read 4",
            ]
        );
    }

    #[test]
    fn the_bar_runs_down_every_row_of_a_long_remark_and_its_span() {
        let mut talk = Conversation::new();
        talk.open(Opener::Remark(Remark {
            text: "why does the window keep the span a third of the way down?".into(),
            about: Some(host::Span {
                path: "src/walk.rs".into(),
                first: 3,
                last: 9,
            }),
        }));
        assert_eq!(
            shown(&talk),
            [
                "▌ why does the window keep the span a",
                "▌ third of the way down?",
                "▌ [src/walk.rs:3-9]"
            ]
        );
    }

    #[test]
    fn a_notice_opens_with_the_duck_drawn_in_ascii_where_no_emoji_shows() {
        let mut talk = Conversation::new();
        talk.duck = Duck::Ascii;
        talk.push(Entry::Notice(
            "batch.md is kept in the session's directory.".into(),
        ));
        assert_eq!(
            shown(&talk),
            [">(') batch.md is kept in the session's", "     directory."]
        );
        talk.duck = Duck::Emoji;
        assert_eq!(
            shown(&talk),
            ["🦆 batch.md is kept in the session's", "   directory."]
        );
    }

    #[test]
    fn a_notice_between_turns_ends_the_turn_it_follows() {
        let mut talk = three();
        talk.push(Entry::Notice("batch.md is kept.".into()));
        let rows = shown(&talk);
        assert_eq!(
            rows.last().map(String::as_str),
            Some("🦆 batch.md is kept.")
        );
        talk.open(Opener::Remark(remark("next")));
        let rows = shown(&talk);
        let n = rows.len();
        assert_eq!(
            rows[n - 4..n - 2],
            ["🦆 batch.md is kept.", &"─".repeat(40)]
        );
    }

    #[test]
    fn a_long_reply_pins_its_remark_while_following_the_latest() {
        let (pinned, under) = pane(&three(), 8);
        assert_eq!(pinned, ["▌ And the end?"]);
        assert_eq!(
            under.first().map(String::as_str),
            Some("Line 7 of the reply.")
        );
        assert_eq!(under.last().map(String::as_str), Some(""));
    }

    #[test]
    fn a_long_remark_is_pinned_clipped_to_its_most_rows_with_an_ellipsis() {
        let mut talk = Conversation::new();
        let long = "one two three four five six seven eight nine ten eleven twelve thirteen \
                    fourteen fifteen sixteen seventeen eighteen nineteen twenty";
        talk.open(Opener::Remark(remark(long)));
        for n in 1..=20 {
            talk.stream(&format!("Line {n}.\n"));
        }
        talk.pause();
        let (pinned, under) = pane(&talk, 12);
        assert_eq!(
            pinned,
            [
                "▌ one two three four five six seven",
                "▌ eight nine ten eleven twelve thirteen",
                "▌ fourteen fifteen sixteen seventeen…"
            ]
        );
        assert_eq!(under.len(), 9);
        assert_eq!(under.last().map(String::as_str), Some(""));
    }

    #[test]
    fn scrolling_back_across_turns_pins_the_remark_of_the_turn_at_the_top() {
        let mut talk = three();
        let height = 8;
        let rows = talk.rows(40, layout::spacing(height));
        talk.turn(Way::Back, &rows, 40, height);
        let (pinned, under) = pane(&talk, height);
        assert!(pinned.is_empty(), "{pinned:?}");
        assert_eq!(under[0], "▌ And the end?");
        // The rule and the blank row above a remark belong to its turn: nothing is pinned.
        talk.scroll(-2, &rows, 40, height);
        let (pinned, under) = pane(&talk, height);
        assert!(pinned.is_empty(), "{pinned:?}");
        assert_eq!(under[0], "─".repeat(40));
        // One row more and the first row is the end of the turn before, whose remark is pinned.
        talk.scroll(-1, &rows, 40, height);
        let (pinned, under) = pane(&talk, height);
        assert_eq!(pinned, ["▌ /begin"]);
        assert_eq!(
            under[..4],
            ["The plan is set.", &"─".repeat(40), "", "▌ And the end?"]
        );
        talk.scroll(-4, &rows, 40, height);
        let (pinned, under) = pane(&talk, height);
        assert_eq!(pinned, ["▌ /begin"]);
        assert_eq!(under[0], "  · 3 earlier tool calls");
        talk.scroll(-5, &rows, 40, height);
        let (pinned, under) = pane(&talk, height);
        assert_eq!(pinned, ["▌ Where does it start?"]);
        assert_eq!(under[0], "In main.");
        assert_eq!(talk.scroll, Scroll::At(5));
    }

    #[test]
    fn the_turn_keys_go_to_each_turns_remark_and_past_the_last_follow_the_latest() {
        let mut talk = three();
        let height = 8;
        let rows = talk.rows(40, layout::spacing(height));
        let starts = [3, 8, 17];
        talk.turn(Way::Back, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(starts[2]));
        talk.turn(Way::Back, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(starts[1]));
        talk.turn(Way::Back, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(starts[0]));
        talk.turn(Way::Back, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(0));
        talk.turn(Way::On, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(starts[0]));
        talk.turn(Way::On, &rows, 40, height);
        talk.turn(Way::On, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(starts[2]));
        talk.turn(Way::On, &rows, 40, height);
        assert_eq!(talk.scroll, Scroll::Latest);
        talk.latest(&rows, 40, height);
        assert_eq!(talk.scroll, Scroll::At(starts[2]));
    }

    #[test]
    fn streaming_never_changes_a_row_above_the_last() {
        let mut talk = three();
        talk.open(Opener::Remark(remark("More?")));
        talk.push(Entry::Tool("Read a.rs".into()));
        let mut before = shown(&talk);
        let words = "Each word of this reply arrives in two or three pieces, and the rows \
                     above it must stay as they are while it wraps.";
        for chunk in words.as_bytes().chunks(3) {
            talk.stream(std::str::from_utf8(chunk).unwrap());
            let after = shown(&talk);
            let kept = before.len().saturating_sub(1);
            assert_eq!(after[..kept], before[..kept], "{chunk:?}");
            before = after;
        }
    }
}
