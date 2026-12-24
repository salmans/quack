//! A file with what a change did to it: its lines, and among them the lines the change removed.

use std::ops::Range;

use host::{Delta, Excerpt, Hunk, Span};

/// How many removed lines in a row are shown before the rest are counted.
const BRIEF: usize = 10;

/// Which of the lines a change removed are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Old {
    /// Those in the piece on screen, a long run of them cut.
    #[default]
    Brief,
    /// All of the file's.
    Whole,
}

/// The removed lines of one hunk that are shown, and how many more it has.
#[derive(Debug, PartialEq, Eq)]
pub struct Held<'a> {
    pub lines: &'a [String],
    pub rest: usize,
}

/// One row of a code pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// A line of the file, counted from 0.
    Line(usize),
    /// A line a hunk removed: the hunk, and the line in it.
    Old(usize, usize),
    /// How many more lines a hunk removed than are shown.
    Cut(usize, usize),
}

/// Every row of a file, in order.
#[derive(Debug)]
pub(crate) struct Sheet(Vec<Row>);

/// What became of a line of a changed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    Added,
    Modified,
    /// The whole file is deleted.
    Deleted,
    /// Lines that are not shown were removed before this one.
    GoneAbove,
    /// Lines that are not shown were removed after this one, the last.
    GoneBelow,
}

impl Old {
    pub fn toggled(self) -> Self {
        match self {
            Self::Brief => Self::Whole,
            Self::Whole => Self::Brief,
        }
    }

    /// The lines `hunk` removed as they are shown around the piece at `span`.
    pub fn held<'a>(self, hunk: &'a Hunk, span: &Span) -> Held<'a> {
        let all = hunk.removed.as_slice();
        let shown = match self {
            Self::Whole => all.len(),
            Self::Brief if !touches(hunk, span) => 0,
            // A count takes a row, so it never stands for one line.
            Self::Brief if all.len() <= BRIEF + 1 => all.len(),
            Self::Brief => BRIEF,
        };
        Held {
            lines: &all[..shown],
            rest: all.len() - shown,
        }
    }
}

/// Whether a hunk is in the span or, when it only removed lines, at either end of it.
pub(crate) fn touches(hunk: &Hunk, span: &Span) -> bool {
    match hunk.added {
        0 => (span.first..=span.last.saturating_add(1)).contains(&hunk.first),
        added => hunk.first <= span.last && span.first < hunk.first.saturating_add(added),
    }
}

pub(crate) fn hunks(delta: &Delta) -> &[Hunk] {
    match delta {
        Delta::Edited(hunks) => hunks,
        Delta::Unchanged | Delta::Created | Delta::Deleted(_) => &[],
    }
}

impl Sheet {
    /// The rows of a file of `lines` lines.
    pub(crate) fn new(excerpt: &Excerpt, old: Old, lines: usize) -> Self {
        let mut rows = Vec::with_capacity(lines);
        let mut next = 0;
        for (n, hunk) in hunks(&excerpt.delta).iter().enumerate() {
            let before = crate::board::row(hunk.first).clamp(next, lines.max(next));
            rows.extend((next..before).map(Row::Line));
            next = before;
            let held = old.held(hunk, &excerpt.span);
            rows.extend((0..held.lines.len()).map(|line| Row::Old(n, line)));
            if !held.lines.is_empty() && held.rest > 0 {
                rows.push(Row::Cut(n, held.rest));
            }
        }
        rows.extend((next..lines).map(Row::Line));
        Self(rows)
    }

    pub(crate) fn rows(&self) -> &[Row] {
        &self.0
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// The row a line is on, or the last row when the file is shorter.
    pub(crate) fn at(&self, line: usize) -> usize {
        self.0
            .iter()
            .position(|row| matches!(row, Row::Line(n) if *n >= line))
            .unwrap_or(self.len().saturating_sub(1))
    }

    /// The first of the rows that belong with the line on row `at`: the removed lines above it.
    pub(crate) fn lead(&self, at: usize) -> usize {
        let above = self.0[..at.min(self.len())].iter().rev();
        at - above.take_while(|row| !matches!(row, Row::Line(_))).count()
    }

    /// The last of the rows that belong with the line on row `at`: the removed lines below it,
    /// when no line follows them.
    pub(crate) fn tail(&self, at: usize) -> usize {
        let below = self.0.get(at + 1..).unwrap_or_default();
        match below.iter().any(|row| matches!(row, Row::Line(_))) {
            true => at,
            false => at + below.len(),
        }
    }

    /// The line nearest row `at` among the rows from `top` in a pane `height` rows tall.
    pub(crate) fn nearest(&self, at: usize, top: usize, height: usize) -> Option<usize> {
        let shown = self.0.iter().enumerate().skip(top).take(height);
        shown
            .filter_map(|(n, row)| match row {
                Row::Line(line) => Some((n.abs_diff(at), *line)),
                Row::Old(..) | Row::Cut(..) => None,
            })
            .min()
            .map(|(_, line)| line)
    }

    /// The first and last line, counted from 1, among the rows from `top` in a pane `height`
    /// rows tall; none when only removed lines are there.
    pub(crate) fn lines(&self, top: usize, height: usize) -> Option<(usize, usize)> {
        let mut shown = self
            .0
            .iter()
            .skip(top)
            .take(height)
            .filter_map(|row| match row {
                Row::Line(line) => Some(line + 1),
                Row::Old(..) | Row::Cut(..) => None,
            });
        let first = shown.next()?;
        Some((first, shown.next_back().unwrap_or(first)))
    }
}

/// The mark of the line counted from 1, in a file of `lines` lines, if the change touched it.
pub(crate) fn mark(excerpt: &Excerpt, old: Old, line: u32, lines: usize) -> Option<Touch> {
    let hunks = match &excerpt.delta {
        Delta::Unchanged => return None,
        Delta::Created => return Some(Touch::Added),
        Delta::Deleted(_) => return Some(Touch::Deleted),
        Delta::Edited(hunks) => hunks,
    };
    let last = usize::try_from(line).is_ok_and(|line| line == lines);
    hunks.iter().find_map(|hunk| match hunk.added {
        0 if !old.held(hunk, &excerpt.span).lines.is_empty() => None,
        0 if hunk.first == line => Some(Touch::GoneAbove),
        0 if last && hunk.first > line => Some(Touch::GoneBelow),
        0 => None,
        added => (hunk.first..hunk.first.saturating_add(added))
            .contains(&line)
            .then_some(match hunk.removed.is_empty() {
                true => Touch::Added,
                false => Touch::Modified,
            }),
    })
}

/// The columns of a modified line that differ from the line it replaced: the line counted from 1
/// with its text `now`, paired with the removed line at the same place in its hunk. None when the
/// two share less than half of the shorter one, which are two lines and not one reworded.
pub(crate) fn reworded(hunks: &[Hunk], line: u32, now: &str) -> Option<Range<usize>> {
    let hunk = hunks
        .iter()
        .find(|hunk| (hunk.first..hunk.first.saturating_add(hunk.added)).contains(&line))?;
    let at = usize::try_from(line - hunk.first).ok()?;
    let was: Vec<char> = crate::source::plain(hunk.removed.get(at)?)
        .chars()
        .collect();
    let now: Vec<char> = now.chars().collect();
    let indent = now.iter().take_while(|c| c.is_whitespace()).count();
    let shorter = was.len().min(now.len());
    let head = was.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let tails = was[head..].iter().rev().zip(now[head..].iter().rev());
    let tail = tails.take_while(|(a, b)| a == b).count();
    let shared = (head + tail).saturating_sub(indent.min(head));
    let range = head..now.len() - tail;
    (!range.is_empty() && shared * 2 >= shorter.saturating_sub(indent)).then_some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(first: u32, added: u32, removed: usize) -> Hunk {
        Hunk {
            first,
            added,
            removed: vec!["old".into(); removed],
        }
    }

    /// Lines `first` to `last` of a file with these hunks.
    fn excerpt(first: u32, last: u32, hunks: Vec<Hunk>) -> Excerpt {
        Excerpt {
            span: Span {
                path: "a.rs".into(),
                first,
                last,
            },
            delta: Delta::Edited(hunks),
            places: Vec::new(),
            trail: Vec::new(),
            bookmarks: Vec::new(),
        }
    }

    #[test]
    fn removed_lines_stand_before_the_lines_that_took_their_place() {
        let excerpt = excerpt(1, 3, vec![hunk(2, 1, 2), hunk(4, 0, 1)]);
        assert_eq!(
            Sheet::new(&excerpt, Old::Brief, 3).rows(),
            [
                Row::Line(0),
                Row::Old(0, 0),
                Row::Old(0, 1),
                Row::Line(1),
                Row::Line(2),
                Row::Old(1, 0),
            ]
        );
    }

    #[test]
    fn outside_the_piece_removed_lines_show_only_when_all_do() {
        let excerpt = excerpt(5, 6, vec![hunk(2, 0, 2)]);
        assert_eq!(Sheet::new(&excerpt, Old::Brief, 8).len(), 8);
        assert_eq!(mark(&excerpt, Old::Brief, 2, 8), Some(Touch::GoneAbove));
        assert_eq!(Sheet::new(&excerpt, Old::Whole, 8).len(), 10);
        assert_eq!(mark(&excerpt, Old::Whole, 2, 8), None);
    }

    #[test]
    fn a_long_run_is_cut_and_counted_but_never_for_one_line() {
        let rows = |removed, old| {
            let excerpt = excerpt(1, 2, vec![hunk(1, 1, removed)]);
            Sheet::new(&excerpt, old, 2).rows().to_vec()
        };
        assert_eq!(rows(11, Old::Brief).len(), 13);
        let cut = rows(44, Old::Brief);
        assert_eq!(cut[BRIEF], Row::Cut(0, 34));
        assert_eq!(cut.len(), BRIEF + 3);
        assert_eq!(rows(44, Old::Whole).len(), 46);
    }

    #[test]
    fn each_line_is_marked_by_what_the_change_did_to_it() {
        let excerpt = excerpt(1, 1, vec![hunk(2, 2, 0), hunk(5, 1, 1), hunk(8, 0, 3)]);
        let marks: Vec<_> = (1..=7)
            .map(|line| mark(&excerpt, Old::Brief, line, 7))
            .collect();
        assert_eq!(
            marks,
            [
                None,
                Some(Touch::Added),
                Some(Touch::Added),
                None,
                Some(Touch::Modified),
                None,
                Some(Touch::GoneBelow),
            ]
        );
    }

    #[test]
    fn a_hunk_past_the_end_of_a_file_that_got_shorter_is_kept_inside_it() {
        let excerpt = excerpt(1, 2, vec![hunk(1, 1, 1), hunk(90, 1, 1)]);
        assert_eq!(Sheet::new(&excerpt, Old::Whole, 2).len(), 4);
        assert_eq!(Sheet::new(&excerpt, Old::Whole, 0).len(), 2);
    }

    #[test]
    fn a_reworded_line_marks_only_the_columns_that_differ() {
        let hunks = [Hunk {
            first: 4,
            added: 2,
            removed: vec!["    let n = old(a, b);".into(), "    done()".into()],
        }];
        assert_eq!(reworded(&hunks, 4, "    let n = new(a, b);"), Some(12..15));
        assert_eq!(reworded(&hunks, 5, "    while x { y }"), None);
        assert_eq!(reworded(&hunks, 5, "    done()"), None);
        assert_eq!(reworded(&hunks, 6, "    done()"), None);
    }
}
