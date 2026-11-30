use std::process::Stdio;

use tokio::process::Command;

use super::{Fault, Piece};

const PLACEHOLDERS: [&str; 4] = ["{file}", "{first}", "{last}", "{title}"];

/// A command line that shows a piece in an editor: a program and its arguments, split at
/// whitespace, in which `{file}`, `{first}`, `{last}` and `{title}` stand for the piece. Only
/// [`Template::parse`] makes one, so every template names a program and the file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Template {
    text: String,
    program: String,
    args: Vec<String>,
}

impl Template {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut words = text.split_whitespace().map(str::to_owned);
        let program = words
            .next()
            .ok_or_else(|| "The command template is empty.".to_owned())?;
        let args: Vec<String> = words.collect();
        if let Some(unknown) = std::iter::once(&program)
            .chain(&args)
            .flat_map(|word| braced(word))
            .find(|name| !PLACEHOLDERS.contains(name))
        {
            return Err(format!(
                "{unknown} in the command template is not a placeholder; the placeholders are \
                 {{file}}, {{first}}, {{last}} and {{title}}."
            ));
        }
        if !args.iter().any(|arg| arg.contains("{file}")) {
            return Err(format!(
                "The command template \"{text}\" does not name the file; put {{file}} where it \
                 goes."
            ));
        }
        Ok(Self {
            text: text.trim().to_owned(),
            program,
            args,
        })
    }

    /// The template as the owner wrote it.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn program(&self) -> &str {
        &self.program
    }

    /// The arguments for `piece`, each word filled in on its own, so a value with spaces or
    /// quotes stays one argument.
    pub(crate) fn fill(&self, piece: &Piece) -> Vec<String> {
        let file = piece.file().to_string_lossy().into_owned();
        self.args
            .iter()
            .map(|arg| {
                arg.replace("{file}", &file)
                    .replace("{first}", &piece.span.first.to_string())
                    .replace("{last}", &piece.span.last.to_string())
                    .replace("{title}", &piece.title)
            })
            .collect()
    }

    /// Runs the command for `piece` in the workspace root, with no shell and no terminal.
    pub(super) async fn show(&self, piece: &Piece) -> Result<(), Fault> {
        let output = Command::new(&self.program)
            .args(self.fill(piece))
            .current_dir(&piece.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| Fault::unstarted(&self.program, &error))?;
        if output.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        Err(Fault::refused(
            match said.lines().find(|l| !l.trim().is_empty()) {
                Some(line) => format!("{} said: {}", self.program, line.trim()),
                None => format!("{} ended with {}", self.program, output.status),
            },
        ))
    }
}

/// The `{...}` names in a word, braces included.
fn braced(word: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = word;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        names.push(&rest[open..=open + close]);
        rest = &rest[open + close + 1..];
    }
    names
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use host::Span;

    use super::*;

    fn piece(path: &str, title: &str) -> Piece {
        Piece {
            root: PathBuf::from("/ws"),
            span: Span {
                path: path.into(),
                first: 4,
                last: 9,
            },
            title: title.into(),
        }
    }

    #[test]
    fn a_template_is_split_at_whitespace_and_filled_per_argument() {
        let template = Template::parse("code  --goto {file}:{first} ").unwrap();
        assert_eq!(template.program(), "code");
        assert_eq!(template.text(), "code  --goto {file}:{first}");
        assert_eq!(
            template.fill(&piece("src/lib.rs", "a title")),
            ["--goto", "/ws/src/lib.rs:4"]
        );
    }

    #[test]
    fn a_name_with_spaces_and_quotes_arrives_as_one_argument() {
        let template = Template::parse("ed --at {first}-{last} {file} --title={title}").unwrap();
        let args = template.fill(&piece(r#"my "odd" dir/x y.rs"#, r#"it's "the" one"#));
        assert_eq!(
            args,
            [
                "--at",
                "4-9",
                r#"/ws/my "odd" dir/x y.rs"#,
                r#"--title=it's "the" one"#
            ]
        );
    }

    #[test]
    fn a_template_must_name_the_file_and_use_known_placeholders() {
        assert_eq!(
            Template::parse("  "),
            Err("The command template is empty.".into())
        );
        assert_eq!(
            Template::parse("subl {line}"),
            Err(
                "{line} in the command template is not a placeholder; the placeholders are \
                 {file}, {first}, {last} and {title}."
                    .into()
            )
        );
        assert_eq!(
            Template::parse("subl +{first}"),
            Err(
                "The command template \"subl +{first}\" does not name the file; put {file} \
                 where it goes."
                    .into()
            )
        );
    }

    #[tokio::test]
    async fn the_command_runs_with_each_argument_as_filled() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("args");
        let script = dir.path().join("editor.sh");
        std::fs::write(
            &script,
            format!("printf '%s\\n' \"$@\" > '{}'\n", out.display()),
        )
        .unwrap();
        let template =
            Template::parse(&format!("sh {} {{file}} {{title}}", script.display())).unwrap();
        let piece = Piece {
            root: dir.path().to_owned(),
            ..piece("a b/c'd.rs", "the \"x\" piece")
        };
        template.show(&piece).await.unwrap();
        let written = std::fs::read_to_string(&out).unwrap();
        assert_eq!(
            written,
            format!("{}/a b/c'd.rs\nthe \"x\" piece\n", dir.path().display())
        );
        let missing = Template::parse("quack-no-such-editor {file}").unwrap();
        let fault = missing.show(&piece).await.unwrap_err();
        assert!(
            fault
                .to_string()
                .starts_with("quack-no-such-editor could not be started"),
            "{fault}"
        );
    }
}
