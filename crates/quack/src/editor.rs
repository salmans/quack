use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use host::Span;

/// The owner's editor, read once from `$VISUAL`, else `$EDITOR`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Editor {
    Set { program: String, args: Vec<String> },
    Unset,
}

/// The editor to run at one line of one file of the workspace: `program args +line path`.
#[derive(Debug, PartialEq)]
pub(crate) struct Edit {
    program: String,
    args: Vec<String>,
    root: PathBuf,
}

impl Editor {
    pub(crate) fn from_env() -> Self {
        let var = |name| std::env::var(name).ok();
        Self::read([var("VISUAL"), var("EDITOR")])
    }

    pub(crate) fn read(commands: [Option<String>; 2]) -> Self {
        commands
            .into_iter()
            .flatten()
            .find_map(|command| {
                let mut words = command.split_whitespace().map(str::to_owned);
                let program = words.next()?;
                Some(Self::Set {
                    program,
                    args: words.collect(),
                })
            })
            .unwrap_or(Self::Unset)
    }

    /// The editor at the span's first line, run in the workspace root; `None` when none is set.
    pub(crate) fn at(&self, root: &Path, span: &Span) -> Option<Edit> {
        self.on(root, [format!("+{}", span.first), span.path.clone()])
    }

    /// The editor on a whole file, run in the file's directory; `None` when none is set.
    pub(crate) fn open(&self, path: &Path) -> Option<Edit> {
        let root = path.parent().unwrap_or(path);
        self.on(root, [path.display().to_string()])
    }

    fn on<const N: usize>(&self, root: &Path, more: [String; N]) -> Option<Edit> {
        let Self::Set { program, args } = self else {
            return None;
        };
        let mut args = args.clone();
        args.extend(more);
        Some(Edit {
            program: program.clone(),
            args,
            root: root.to_owned(),
        })
    }
}

impl Edit {
    /// Runs the editor on the terminal quack has handed over, until it exits.
    pub(crate) async fn run(self) -> io::Result<ExitStatus> {
        tokio::process::Command::new(&self.program)
            .args(&self.args)
            .current_dir(&self.root)
            .status()
            .await
    }

    /// The command line, as the owner would type it.
    #[cfg(test)]
    pub(crate) fn line(&self) -> String {
        std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span() -> Span {
        Span {
            path: "lib.rs".into(),
            first: 4,
            last: 8,
        }
    }

    #[test]
    fn visual_comes_before_editor_and_keeps_its_arguments() {
        let editor = Editor::read([Some("code --wait".into()), Some("vi".into())]);
        let edit = editor.at(Path::new("/ws"), &span());
        assert_eq!(
            edit.map(|e| e.line()).as_deref(),
            Some("code --wait +4 lib.rs")
        );
    }

    #[test]
    fn an_empty_variable_is_unset() {
        let editor = Editor::read([Some("  ".into()), Some("vi".into())]);
        assert_eq!(
            editor,
            Editor::Set {
                program: "vi".into(),
                args: vec![]
            }
        );
        assert_eq!(Editor::read([None, None]).at(Path::new("/"), &span()), None);
    }

    #[test]
    fn a_whole_file_opens_at_its_path() {
        let editor = Editor::read([None, Some("vi".into())]);
        let edit = editor.open(Path::new("/ws/.quack/review.md"));
        assert_eq!(
            edit.map(|e| e.line()).as_deref(),
            Some("vi /ws/.quack/review.md")
        );
        assert_eq!(Editor::Unset.open(Path::new("/ws/a.md")), None);
    }
}
