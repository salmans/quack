use std::path::Path;
use std::sync::LazyLock;

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;

use crate::style::{self, Theme};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_nonewlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

/// A file's lines, highlighted once when the caller supplies them.
pub(crate) struct Source {
    pub(crate) lines: Vec<Line<'static>>,
}

impl Source {
    pub(crate) fn new(path: &str, lines: &[String], theme: Theme) -> Self {
        let lines: Vec<String> = lines.iter().map(|line| plain(line)).collect();
        let syntax = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .and_then(|e| SYNTAXES.find_syntax_by_extension(e));
        let colours = THEMES.themes.get(style::syntax(theme));
        let lines = match (syntax, colours) {
            (Some(syntax), Some(theme)) => {
                let mut highlighter = HighlightLines::new(syntax, theme);
                lines
                    .into_iter()
                    .map(|line| match highlighter.highlight_line(&line, &SYNTAXES) {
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
                        Err(_) => Line::from(line),
                    })
                    .collect()
            }
            _ => lines.into_iter().map(Line::from).collect(),
        };
        Self { lines }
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
    fn tabs_become_spaces() {
        let source = Source::new("a.txt", &["\tx".to_string()], Theme::Dark);
        assert_eq!(source.lines[0].to_string(), "    x");
    }
}
