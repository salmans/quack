use std::path::Path;
use std::sync::{LazyLock, mpsc};
use std::thread;
use std::time::Duration;

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;

use crate::style::{self, Theme};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_nonewlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

/// How long one line may take to highlight before the rest of its file is left plain: a syntax's
/// rules can backtrack without end on some lines, as the JavaScript ones do under deep nesting.
const STALL: Duration = Duration::from_millis(500);

/// A file's lines, highlighted once when the caller supplies them.
pub(crate) struct Source {
    pub(crate) lines: Vec<Line<'static>>,
    /// The line, counted from 1, where highlighting took too long and stopped.
    pub(crate) stalled: Option<usize>,
}

impl Source {
    pub(crate) fn new(path: &str, lines: &[String], theme: Theme) -> Self {
        let lines: Vec<String> = lines.iter().map(|line| plain(line)).collect();
        let syntax = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .and_then(|e| SYNTAXES.find_syntax_by_extension(e));
        let colours = THEMES.themes.get(style::syntax(theme));
        match (syntax, colours) {
            (Some(syntax), Some(theme)) => {
                let mut highlighter = HighlightLines::new(syntax, theme);
                guarded(lines, STALL, move |line| coloured(&mut highlighter, line))
            }
            _ => Self {
                lines: lines.into_iter().map(Line::from).collect(),
                stalled: None,
            },
        }
    }
}

impl Source {
    /// The text of a line counted from 0, as the pane draws it.
    pub(crate) fn text(&self, line: usize) -> Option<String> {
        let line = self.lines.get(line)?;
        Some(line.spans.iter().map(|span| &*span.content).collect())
    }

    /// The line that opens the block the line `top` is inside: the nearest line above it that is
    /// indented less than the first line with text from `top` on. A line that only closes or
    /// continues what an earlier line opened, as `) -> T {` does, stands for that earlier line.
    pub(crate) fn head(&self, top: usize) -> Option<usize> {
        let depth = |line: usize| {
            let text = self.text(line)?;
            let depth = text.len() - text.trim_start().len();
            (!text.trim().is_empty()).then_some((depth, text.trim_start().starts_with(CLOSERS)))
        };
        let (mut under, _) = (top..self.lines.len()).find_map(depth)?;
        (0..top).rev().find(|&line| match depth(line) {
            Some((depth, false)) => depth < under,
            Some((depth, true)) => {
                under = under.min(depth + 1);
                false
            }
            None => false,
        })
    }
}

/// What a line opens with when it closes a block or a list an earlier line opened.
const CLOSERS: [char; 3] = ['}', ')', ']'];

fn coloured(highlighter: &mut HighlightLines<'static>, line: &str) -> Line<'static> {
    match highlighter.highlight_line(line, &SYNTAXES) {
        Ok(pieces) => Line::from(
            pieces
                .into_iter()
                .map(|(style, text)| {
                    Span::styled(
                        text.to_string(),
                        Style::new().fg(quantize(style.foreground)),
                    )
                })
                .collect::<Vec<_>>(),
        ),
        Err(_) => Line::from(line.to_string()),
    }
}

/// Each line through `colour`, in order, on a thread of its own. When one line takes longer than
/// `stall`, it and the lines after it stay plain, and the thread stops after the line it is on.
fn guarded(
    lines: Vec<String>,
    stall: Duration,
    mut colour: impl FnMut(&str) -> Line<'static> + Send + 'static,
) -> Source {
    let (send, receive) = mpsc::channel();
    let todo = lines.clone();
    let spawned = thread::Builder::new()
        .name("highlight".into())
        .spawn(move || {
            for line in &todo {
                // The receiver is gone once it gave up waiting.
                if send.send(colour(line)).is_err() {
                    return;
                }
            }
        });
    let mut done = Vec::with_capacity(lines.len());
    if spawned.is_ok() {
        while done.len() < lines.len() {
            match receive.recv_timeout(stall) {
                Ok(line) => done.push(line),
                Err(_) => break,
            }
        }
    }
    let stalled = (done.len() < lines.len()).then_some(done.len() + 1);
    done.extend(lines.into_iter().skip(done.len()).map(Line::from));
    Source {
        lines: done,
        stalled,
    }
}

/// A line of code as the pane draws it, its tabs as spaces.
pub(crate) fn plain(line: &str) -> String {
    line.replace('\t', "    ")
}

/// The nearest colour in the xterm 256-colour cube, which more terminals show than 24-bit colour.
fn quantize(c: syntect::highlighting::Color) -> Color {
    let step = |v: u8| (u16::from(v) * 5 + 127) / 255;
    let index = 16 + 36 * step(c.r) + 6 * step(c.g) + step(c.b);
    Color::Indexed(u8::try_from(index).unwrap_or(15))
}

#[cfg(test)]
mod heads {
    use super::*;

    #[test]
    fn the_head_of_a_line_is_the_line_that_opens_the_block_it_is_in() {
        let lines = [
            "impl Fold {",
            "    fn run(",
            "        &self,",
            "    ) -> u32 {",
            "        let n = 1;",
            "",
            "        if n > 0 {",
            "            n",
            "        } else {",
            "            0",
            "        }",
            "    }",
            "}",
        ]
        .map(String::from);
        let source = Source::new("a.txt", &lines, Theme::Dark);
        let heads: Vec<Option<usize>> = (0..lines.len()).map(|top| source.head(top)).collect();
        assert_eq!(
            heads,
            [
                None,
                Some(0),
                Some(1),
                Some(0),
                Some(1),
                Some(1),
                Some(1),
                Some(6),
                Some(1),
                Some(6),
                Some(1),
                Some(0),
                None
            ]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_is_highlighted() {
        let source = Source::new("a.rs", &["fn main() {}".to_string()], Theme::Dark);
        assert!(source.lines[0].spans.len() > 1);
    }

    #[test]
    fn both_themes_exist() {
        for theme in [Theme::Dark, Theme::Light] {
            assert!(THEMES.themes.contains_key(style::syntax(theme)));
        }
    }

    #[test]
    fn unknown_extensions_stay_plain() {
        let source = Source::new("a.wit", &["record span {".to_string()], Theme::Light);
        assert_eq!(source.lines[0].spans.len(), 1);
    }

    #[test]
    fn a_file_is_highlighted_exactly_as_one_highlighter_on_this_thread_would() {
        let lines: Vec<String> = include_str!("source.rs").lines().map(plain).collect();
        let source = Source::new("source.rs", &lines, Theme::Dark);
        assert_eq!(source.stalled, None);
        let syntax = SYNTAXES.find_syntax_by_extension("rs").unwrap();
        let theme = &THEMES.themes[style::syntax(Theme::Dark)];
        let mut highlighter = HighlightLines::new(syntax, theme);
        let direct: Vec<Line<'static>> = lines
            .iter()
            .map(|line| coloured(&mut highlighter, line))
            .collect();
        assert_eq!(source.lines, direct);
        assert!(source.lines.iter().any(|line| line.spans.len() > 1));
    }

    #[test]
    fn a_line_that_stalls_leaves_it_and_the_rest_plain_and_says_where() {
        let lines: Vec<String> = ["one", "two", "three"].map(String::from).to_vec();
        let source = guarded(lines, Duration::from_millis(50), |line| {
            if line == "two" {
                thread::sleep(Duration::from_secs(5));
            }
            Line::from(vec![Span::raw(line.to_owned()), Span::raw("!")])
        });
        assert_eq!(source.stalled, Some(2));
        let drawn: Vec<String> = source.lines.iter().map(Line::to_string).collect();
        assert_eq!(drawn, ["one!", "two", "three"]);
    }

    #[test]
    fn javascript_that_backtracks_without_end_does_not_hang_the_screen() {
        let nested = [
            "    lambda_signature: $ => seq(",
            "    lambda_param: $ => seq(",
            "    _results: $ => choice(",
            "    named_results: $ => seq(",
            "    named_result_field: $ => seq(",
            "    _type: $ => choice(",
            "    primitive_type: $ => choice(",
            "    tuple_type: $ => seq(",
            "    map_type: $ => prec(1, seq(",
            "      \">\",",
            "    )),",
            "    result_type: $ => prec.left(1, seq(",
            "    stream_type: $ => prec.left(1, seq(",
            "      optional(seq(\"<\", field(\"payload\", $._type), \">\")),",
            "    )),",
            "    future_type: $ => prec.left(1, seq(",
            "    _expression: $ => choice(",
            "    seq_expression: $ => prec.right(0, seq(",
            "    let_expression: $ => prec(0, seq(",
            "    binary_expression: $ => choice(",
            "      ].map(([op, p]) =>",
        ];
        let lines: Vec<String> = nested.map(String::from).to_vec();
        let source = Source::new("grammar.js", &lines, Theme::Dark);
        assert_eq!(source.stalled, Some(21));
        assert_eq!(source.lines.len(), 21);
        assert!(
            source.lines[0].spans.len() > 1,
            "the lines before it keep their colours"
        );
        assert_eq!(source.lines[20].to_string(), "      ].map(([op, p]) =>");
    }

    #[test]
    fn tabs_become_spaces() {
        let source = Source::new("a.txt", &["\tx".to_string()], Theme::Dark);
        assert_eq!(source.lines[0].to_string(), "    x");
    }
}
