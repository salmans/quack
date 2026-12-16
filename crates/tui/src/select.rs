//! Text chosen with the mouse. A drag starts in the text of one place and stays inside it, so a
//! selection never takes in a frame, a gutter or a neighbouring pane.

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};

/// The cells from where a drag began to where it is, read like text: the first row from the
/// earlier end to the right edge, whole rows between, the last row up to the later end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    /// The text of the place the drag began in; both ends stay inside it.
    area: Rect,
    anchor: Position,
    head: Position,
}

impl Selection {
    /// A selection of nothing yet, at the cell of `area` nearest the press, so that a press on a
    /// gutter or a title starts at the text beside it; none when the area is empty.
    pub(crate) fn begin(area: Rect, at: Position) -> Option<Self> {
        if area.is_empty() {
            return None;
        }
        let mut selection = Self {
            area,
            anchor: at,
            head: at,
        };
        selection.extend(at);
        selection.anchor = selection.head;
        Some(selection)
    }

    /// Moves the dragged end to the cell, or to the nearest cell of the area when it is outside.
    pub(crate) fn extend(&mut self, to: Position) {
        let x = to.x.clamp(self.area.left(), self.area.right() - 1);
        let y = to.y.clamp(self.area.top(), self.area.bottom() - 1);
        self.head = Position::new(x, y);
    }

    /// The cell the drag began in.
    pub(crate) fn start(&self) -> Position {
        self.anchor
    }

    /// Whether the drag has not left the cell it began in, as a plain click does not.
    pub(crate) fn is_click(&self) -> bool {
        self.anchor == self.head
    }

    /// Each selected row as its y and the first and last x, both included.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (u16, u16, u16)> + '_ {
        let (start, end) = match (self.anchor.y, self.anchor.x) <= (self.head.y, self.head.x) {
            true => (self.anchor, self.head),
            false => (self.head, self.anchor),
        };
        let right = self.area.right().saturating_sub(1);
        (start.y..=end.y).map(move |y| {
            let first = if y == start.y {
                start.x
            } else {
                self.area.left()
            };
            let last = if y == end.y { end.x } else { right };
            (y, first, last)
        })
    }

    /// The text drawn in the selected cells, one line per row, without the spaces that pad a row
    /// out to the edge or the margin the place draws its text in; deeper indentation, as in code,
    /// stays.
    pub(crate) fn text(&self, buf: &Buffer) -> String {
        let read = |y: u16, first: u16, last: u16| -> String {
            (first..=last)
                .filter_map(|x| buf.cell((x, y)).map(|cell| cell.symbol()))
                .collect::<String>()
                .trim_end()
                .to_owned()
        };
        let right = self.area.right() - 1;
        let margin = (self.area.top()..self.area.bottom())
            .map(|y| read(y, self.area.left(), right))
            .filter(|row| !row.is_empty())
            .map(|row| row.len() - row.trim_start_matches(' ').len())
            .min()
            .unwrap_or(0);
        let lines: Vec<String> = self
            .rows()
            .map(|(y, first, last)| {
                let row = read(y, first, last);
                match first == self.area.left() {
                    true => row.get(margin..).unwrap_or_default().to_owned(),
                    // A row taken from the middle starts where the drag did.
                    false => row,
                }
            })
            .collect();
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::text::Line;
    use ratatui::widgets::Widget;

    fn drawn(rows: &[&str]) -> Buffer {
        let width = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        let mut buf = Buffer::empty(Rect::new(0, 0, width as u16, rows.len() as u16));
        for (y, row) in rows.iter().enumerate() {
            Line::from(*row).render(Rect::new(0, y as u16, width as u16, 1), &mut buf);
        }
        buf
    }

    fn dragged(area: Rect, from: (u16, u16), to: (u16, u16)) -> Selection {
        let mut selection = Selection::begin(area, Position::new(from.0, from.1)).unwrap();
        selection.extend(Position::new(to.0, to.1));
        selection
    }

    #[test]
    fn a_drag_reads_like_text_from_its_start_to_its_end() {
        let buf = drawn(&["|alpha beta |", "|gamma      |", "|delta omega|"]);
        let area = Rect::new(1, 0, 11, 3);
        assert_eq!(
            dragged(area, (7, 0), (5, 2)).text(&buf),
            "beta\ngamma\ndelta"
        );
    }

    #[test]
    fn a_drag_backwards_reads_the_same_text() {
        let buf = drawn(&["|alpha beta |", "|gamma      |"]);
        let area = Rect::new(1, 0, 11, 2);
        assert_eq!(
            dragged(area, (5, 1), (1, 0)).text(&buf),
            dragged(area, (1, 0), (5, 1)).text(&buf)
        );
    }

    #[test]
    fn a_drag_past_the_area_stops_at_its_edge() {
        let buf = drawn(&["|alpha|beta", "|gamma|zeta"]);
        let area = Rect::new(1, 0, 5, 2);
        assert_eq!(dragged(area, (1, 0), (10, 5)).text(&buf), "alpha\ngamma");
    }

    #[test]
    fn a_press_beside_the_area_starts_at_its_nearest_cell_and_an_empty_area_selects_nothing() {
        let buf = drawn(&["123 alpha", "456 gamma"]);
        let area = Rect::new(4, 0, 5, 2);
        assert_eq!(dragged(area, (0, 0), (8, 0)).text(&buf), "alpha");
        assert_eq!(
            Selection::begin(Rect::new(1, 1, 0, 3), Position::new(1, 1)),
            None
        );
    }

    #[test]
    fn the_margin_every_row_shares_is_left_out_and_deeper_indentation_kept() {
        let buf = drawn(&["| fn a() {   |", "|     b();   |", "| }          |"]);
        let area = Rect::new(1, 0, 12, 3);
        assert_eq!(
            dragged(area, (1, 0), (12, 2)).text(&buf),
            "fn a() {\n    b();\n}"
        );
        assert_eq!(dragged(area, (5, 0), (12, 1)).text(&buf), "a() {\n    b();");
    }

    #[test]
    fn a_click_is_a_click() {
        let area = Rect::new(1, 1, 5, 2);
        assert!(dragged(area, (2, 1), (2, 1)).is_click());
        assert!(!dragged(area, (2, 1), (3, 1)).is_click());
    }
}
