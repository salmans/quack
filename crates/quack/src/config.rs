//! The config file, `<config>/quack/config.toml`: a flat file of the settings in [`Key`], each
//! once as `key = "value"`, with `#` comments and blank lines. It is the TOML subset that shape
//! needs, read by hand: a basic string in double quotes with TOML's escapes, or a literal string
//! in single quotes.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::failure::Failure;
use crate::notes::{self, Unmade};
use crate::settings::{Key, Values};
use crate::xdg::Base;

const NAME: &str = "config.toml";

/// A mistake in the config file: the file, the line counted from 1, and what is wrong there.
#[derive(Debug, PartialEq)]
pub(crate) struct Mistake {
    path: PathBuf,
    line: usize,
    what: String,
}

/// Why the config file was not read.
#[derive(Debug)]
pub(crate) enum Unread {
    Io(PathBuf, io::Error),
    Mistake(Mistake),
}

/// Where the config file is: `<config>/quack/config.toml`.
pub(crate) fn path() -> Result<PathBuf, Failure> {
    let config = Base::Config.dir().ok_or(Failure::Configless)?;
    Ok(config.join("quack").join(NAME))
}

/// The settings the file at `path` gives; a missing file gives none.
pub(crate) async fn read(path: &Path) -> Result<Values, Unread> {
    match tokio::fs::read(path).await {
        Ok(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| {
                Unread::Mistake(Mistake {
                    path: path.to_owned(),
                    line: 1,
                    what: "The file is not UTF-8 text.".into(),
                })
            })?;
            parse(&text).map_err(|(line, what)| {
                Unread::Mistake(Mistake {
                    path: path.to_owned(),
                    line,
                    what,
                })
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Values::default()),
        Err(e) => Err(Unread::Io(path.to_owned(), e)),
    }
}

/// Makes the file with every setting commented out when it is missing.
pub(crate) async fn prepare(path: &Path) -> Result<(), Unmade> {
    if let Some(dir) = path.parent() {
        notes::create_dir(dir).await?;
    }
    match notes::create(path, &template()).await {
        Err(Unmade(_, e)) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        made => made,
    }
}

/// Gives `key` this value in the file at `path`, or none, and leaves every other line as it is.
/// A file that is missing is made first, and one with a mistake in it is not touched.
pub(crate) async fn keep(path: &Path, key: Key, value: Option<&str>) -> Result<(), String> {
    prepare(path).await.map_err(|unmade| unmade.to_string())?;
    read(path).await.map_err(|unread| unread.to_string())?;
    let failed = |e| format!("The config file {} cannot be changed: {e}", path.display());
    let text = tokio::fs::read_to_string(path).await.map_err(failed)?;
    tokio::fs::write(path, changed(&text, key, value))
        .await
        .map_err(failed)
}

/// The file's text with the setting's line changed, taken out, or put in: under the commented line
/// that shows the setting where there is one, else at the end. A comment after the value stays.
fn changed(text: &str, key: Key, value: Option<&str>) -> String {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let gives = |line: &str| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim() == key.name())
    };
    let given = value.map(|value| {
        let value = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{} = \"{value}\"", key.name())
    });
    let at = lines.iter().position(|line| gives(line));
    let comment = at.and_then(|at| {
        let (_, rest) = lines[at].split_once('=')?;
        let (_, comment) = string(rest.trim(), key).ok()?;
        (!comment.is_empty()).then(|| comment.to_owned())
    });
    match (at, given) {
        (Some(at), Some(given)) => {
            lines[at] = match comment {
                Some(comment) => format!("{given} {comment}"),
                None => given,
            };
        }
        (Some(at), None) => match comment {
            Some(comment) => lines[at] = comment,
            None => {
                lines.remove(at);
            }
        },
        (None, Some(given)) => {
            let shown = |line: &String| line.trim().strip_prefix('#').is_some_and(gives);
            let at = lines
                .iter()
                .position(shown)
                .map_or(lines.len(), |at| at + 1);
            lines.insert(at, given);
        }
        (None, None) => {}
    }
    lines.iter().map(|line| format!("{line}{end}")).collect()
}

/// The file quack makes: what it is, then each setting commented out under a line saying what it
/// does and the values it takes.
pub(crate) fn template() -> String {
    let mut text = String::from(
        "# quack's settings. Each is optional: remove the # before one to set it. A command-line\n\
         # flag, a session's remembered choice and a QUACK_ environment variable come first.\n",
    );
    for key in Key::ALL {
        text.push_str(&format!(
            "\n# {}\n# {} = \"{}\"\n",
            key.about(),
            key.name(),
            key.example()
        ));
    }
    text
}

/// The settings in `text`, or the line of the first mistake and what it is.
fn parse(text: &str) -> Result<Values, (usize, String)> {
    let mut values = Values::default();
    let mut seen: Vec<(Key, usize)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let wrong = |what: String| (number, what);
        if line.starts_with('[') {
            return Err(wrong(
                "quack's config file has no tables; each setting is a line of its own.".into(),
            ));
        }
        let Some((name, rest)) = line.split_once('=') else {
            return Err(wrong(format!(
                "\"{line}\" is not a setting; each setting is a line of the form \
                 key = \"value\"."
            )));
        };
        let name = name.trim();
        let key = Key::find(name)
            .filter(|_| !name.starts_with('-'))
            .ok_or_else(|| {
                wrong(format!(
                    "There is no setting named \"{name}\"; the settings are {}.",
                    Key::names()
                ))
            })?;
        if let Some((_, first)) = seen.iter().find(|(k, _)| *k == key) {
            return Err(wrong(format!(
                "{} is set a second time, after line {first}.",
                key.name()
            )));
        }
        seen.push((key, number));
        let (value, _) = string(rest.trim(), key).map_err(wrong)?;
        values.set(key, &value).map_err(wrong)?;
    }
    Ok(values)
}

/// The string `text` holds, quoted, and the comment after it, which is all that may follow.
fn string(text: &str, key: Key) -> Result<(String, &str), String> {
    let unquoted = || {
        format!(
            "The value of {} must be in quotes, as {} = \"{}\".",
            key.name(),
            key.name(),
            key.example()
        )
    };
    let mut chars = text.chars();
    let (value, rest) = match chars.next() {
        Some('"') => basic(&mut chars)?,
        Some('\'') => {
            let rest = chars.as_str();
            let end = rest
                .find('\'')
                .ok_or_else(|| "The value has no closing quote.".to_owned())?;
            (rest[..end].to_owned(), &rest[end + 1..])
        }
        _ => return Err(unquoted()),
    };
    let rest = rest.trim();
    match rest.is_empty() || rest.starts_with('#') {
        true => Ok((value, rest)),
        false => Err(format!(
            "\"{rest}\" follows the value of {}; only a comment may.",
            key.name()
        )),
    }
}

/// A basic string after its opening quote, and what follows its closing one.
fn basic<'a>(chars: &mut std::str::Chars<'a>) -> Result<(String, &'a str), String> {
    let mut value = String::new();
    loop {
        match chars.next() {
            None => return Err("The value has no closing quote.".into()),
            Some('"') => return Ok((value, chars.as_str())),
            Some('\\') => {
                let escaped = match chars.next() {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('b') => '\u{8}',
                    Some('t') => '\t',
                    Some('n') => '\n',
                    Some('f') => '\u{c}',
                    Some('r') => '\r',
                    Some(wide @ ('u' | 'U')) => {
                        let digits = if wide == 'u' { 4 } else { 8 };
                        let hex: String = chars.by_ref().take(digits).collect();
                        u32::from_str_radix(&hex, 16)
                            .ok()
                            .filter(|_| hex.len() == digits)
                            .and_then(char::from_u32)
                            .ok_or_else(|| format!("\\{wide}{hex} is not a character's code."))?
                    }
                    Some(other) => return Err(format!("\\{other} is not an escape TOML knows.")),
                    None => return Err("The value has no closing quote.".into()),
                };
                value.push(escaped);
            }
            Some(c) => value.push(c),
        }
    }
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "The config file {} has a mistake on line {}. {}",
            self.path.display(),
            self.line,
            self.what
        )
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, error) => write!(
                f,
                "The config file {} cannot be read: {}",
                path.display(),
                crate::closing::Closing(error)
            ),
            Self::Mistake(mistake) => mistake.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use agent::Model;
    use tui::Theme;

    use super::*;
    use crate::follow::{Choice, Server};
    use crate::highlight::Highlight;

    #[test]
    fn every_key_is_read_past_comments_and_blank_lines() {
        let text = "# mine\n\nmodel = \"haiku\"   # the quick one\n  follow='emacs:work'\n\
                    theme = \"light\"\nhighlight = \"face:hl-line\"\n";
        let values = parse(text).unwrap();
        assert_eq!(values.model, Some(Model::new("haiku")));
        assert_eq!(
            values.follow,
            Some(Choice::Emacs(Server::Named("work".into())))
        );
        assert_eq!(values.theme, Some(Theme::Light));
        assert!(matches!(values.highlight, Some(Highlight::Face(_))));
        assert_eq!(parse(""), Ok(Values::default()));
    }

    #[test]
    fn a_basic_string_keeps_its_escapes() {
        let values = parse(r#"follow = "code --goto {file}:{first} \"a\\b\" é""#).unwrap();
        assert_eq!(
            values.follow.map(|c| c.spelling()),
            Some("code --goto {file}:{first} \"a\\b\" é".into())
        );
    }

    #[test]
    fn changing_a_setting_leaves_every_other_line_as_it_is() {
        let text = "# mine\ntheme = \"dark\"  # at night\n\nmodel = 'opus'\n";
        assert_eq!(
            changed(text, Key::Theme, Some("light")),
            "# mine\ntheme = \"light\" # at night\n\nmodel = 'opus'\n"
        );
        assert_eq!(
            changed(text, Key::Theme, None),
            "# mine\n# at night\n\nmodel = 'opus'\n"
        );
        assert_eq!(
            changed(text, Key::Model, None),
            "# mine\ntheme = \"dark\"  # at night\n\n"
        );
        assert_eq!(changed(text, Key::Zoom, None), text);
        let template = template();
        let set = changed(&template, Key::Accent, Some("#010203"));
        assert!(
            set.contains("# accent = \"#ffd700\"\naccent = \"#010203\"\n"),
            "{set}"
        );
        assert_eq!(changed(&set, Key::Accent, None), template);
        let quoted = r#"code "a\b" {file}"#;
        let values = parse(&changed("", Key::Follow, Some(quoted))).unwrap();
        assert_eq!(values.follow.unwrap().spelling(), quoted);
        assert_eq!(
            changed("a = 1\r\n", Key::Theme, Some("dark")),
            "a = 1\r\ntheme = \"dark\"\r\n"
        );
    }

    #[tokio::test]
    async fn a_file_with_a_mistake_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "theme = dark\n").unwrap();
        let refused = keep(&path, Key::Zoom, Some("none")).await.unwrap_err();
        assert!(refused.contains("has a mistake on line 1"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theme = dark\n");
    }

    #[test]
    fn each_mistake_names_its_line_and_what_is_wrong() {
        let cases = [
            (
                "model = \"haiku\"\ncolour = \"red\"",
                2,
                "There is no setting named \"colour\"; the settings are model, follow, theme, \
                 highlight, zoom, changes, depth, aide, blind, accent, motion, keys, reads, \
                 code, outside, folders, never, git, github, web and sites.",
            ),
            (
                "\n\ntheme = \"dim\"",
                3,
                "The theme must be dark or light, and \"dim\" is neither.",
            ),
            (
                "theme = dark",
                1,
                "The value of theme must be in quotes, as theme = \"dark\".",
            ),
            ("theme = \"dark", 1, "The value has no closing quote."),
            (
                "theme = \"dark\" light",
                1,
                "\"light\" follows the value of theme; only a comment may.",
            ),
            (
                "theme = \"dark\"\n# x\ntheme = \"light\"",
                3,
                "theme is set a second time, after line 1.",
            ),
            (
                "[quack]",
                1,
                "quack's config file has no tables; each setting is a line of its own.",
            ),
            (
                "highlight",
                1,
                "\"highlight\" is not a setting; each setting is a line of the form key = \
                 \"value\".",
            ),
            (
                "highlight = \"#12\"",
                1,
                "The highlight must be a colour as #rrggbb or a colour name, or face: and a \
                 face of your editor, and \"#12\" is none of them.",
            ),
            ("model = \"a\\qb\"", 1, "\\q is not an escape TOML knows."),
        ];
        for (text, line, what) in cases {
            assert_eq!(parse(text), Err((line, what.to_owned())), "{text}");
        }
    }

    #[test]
    fn the_made_file_sets_nothing_and_names_every_setting() {
        let text = template();
        assert_eq!(parse(&text), Ok(Values::default()));
        for key in Key::ALL {
            assert!(text.contains(&format!("\n# {} = ", key.name())), "{text}");
            let uncommented = text.replace(
                &format!("# {} = ", key.name()),
                &format!("{} = ", key.name()),
            );
            assert!(parse(&uncommented).is_ok(), "{}", key.name());
        }
    }

    #[tokio::test]
    async fn a_missing_file_is_no_mistake_and_a_wrong_one_says_where() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quack").join(NAME);
        assert_eq!(read(&path).await.unwrap(), Values::default());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "theme = \"dark\"\nmodel = \"\"\n").unwrap();
        let said = read(&path).await.unwrap_err().to_string();
        assert_eq!(
            said,
            format!(
                "The config file {} has a mistake on line 2. The model must be one name, such \
                 as haiku or sonnet, and \"\" is not.",
                path.display()
            )
        );
    }

    #[tokio::test]
    async fn preparing_makes_the_commented_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quack").join(NAME);
        prepare(&path).await.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), template());
        std::fs::write(&path, "theme = \"light\"\n").unwrap();
        prepare(&path).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "theme = \"light\"\n"
        );
    }
}
