use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bindings::quack::workspace::files::{Failure, Span};
use crate::read::{Answered, Import, Read};

/// A read-only view of the directory under review.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
}

// A path that resolved to an existing file under the root.
struct Inside(PathBuf);

impl Workspace {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            root: root.as_ref().canonicalize()?,
        })
    }

    /// The workspace at a root made canonical when its session was created; it may be gone.
    pub(crate) fn recorded(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Every line of a file, for showing code.
    pub async fn lines(&self, path: &str) -> Result<Vec<String>, Failure> {
        let text = self.text(&self.resolve(path).await?).await?;
        Ok(text.lines().map(str::to_owned).collect())
    }

    async fn line_count(&self, path: &str) -> Result<u32, Failure> {
        let text = self.text(&self.resolve(path).await?).await?;
        Ok(count(&text))
    }

    async fn read(&self, span: &Span) -> Result<Vec<String>, Failure> {
        let mut lines = self.lines(&span.path).await?;
        let total = u32::try_from(lines.len()).unwrap_or(u32::MAX);
        if span.first == 0 || span.first > span.last || span.last > total {
            return Err(Failure::OutOfRange(total));
        }
        lines.truncate(span.last as usize);
        Ok(lines.split_off(span.first as usize - 1))
    }

    async fn resolve(&self, path: &str) -> Result<Inside, Failure> {
        let relative = Path::new(path);
        if !confined(relative) {
            return Err(Failure::OutsideWorkspace);
        }
        let full = tokio::fs::canonicalize(self.root.join(relative))
            .await
            .map_err(failure)?;
        // A symlink may still point outside.
        if !full.starts_with(&self.root) {
            return Err(Failure::OutsideWorkspace);
        }
        Ok(Inside(full))
    }

    async fn text(&self, file: &Inside) -> Result<String, Failure> {
        let bytes = tokio::fs::read(&file.0).await.map_err(failure)?;
        String::from_utf8(bytes).map_err(|_| Failure::NotText)
    }
}

/// Whether a relative path stays under the root: only plain names, since `..`, a root or a
/// drive prefix would leave it.
pub(crate) fn confined(path: &Path) -> bool {
    path.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

// Only a path that does not exist is missing; anything else that stops a read is unreadable.
fn failure(error: io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Failure::Missing,
        _ => Failure::Unreadable,
    }
}

fn count(text: &str) -> u32 {
    u32::try_from(text.lines().count()).unwrap_or(u32::MAX)
}

/// `files.line-count`: how many lines a file has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LineCount {
    pub(crate) path: String,
}

/// `files.read`: the lines of a span.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Lines {
    #[serde(flatten)]
    pub(crate) span: Span,
}

impl Import for LineCount {
    const NAME: &'static str = "line-count";

    type Answer = Result<u32, Failure>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        workspace.line_count(&self.path).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::LineCount(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::LineCount(answered) => Some(answered),
            _ => None,
        }
    }
}

impl Import for Lines {
    const NAME: &'static str = "read";

    type Answer = Result<Vec<String>, Failure>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        workspace.read(&self.span).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Lines(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Lines(answered) => Some(answered),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "one\ntwo\nthree\n").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/b.bin"), [0xff, 0xfe, 0x00]).unwrap();
        let workspace = Workspace::open(dir.path()).unwrap();
        (dir, workspace)
    }

    fn span(path: &str, first: u32, last: u32) -> Span {
        Span {
            path: path.into(),
            first,
            last,
        }
    }

    #[tokio::test]
    async fn counts_lines() {
        let (_dir, ws) = workspace();
        assert_eq!(ws.line_count("a.rs").await, Ok(3));
    }

    #[tokio::test]
    async fn reads_inclusive_one_based_span() {
        let (_dir, ws) = workspace();
        assert_eq!(
            ws.read(&span("a.rs", 2, 3)).await,
            Ok(vec!["two".to_owned(), "three".to_owned()])
        );
        assert_eq!(
            ws.read(&span("./a.rs", 1, 1)).await,
            Ok(vec!["one".to_owned()])
        );
    }

    #[tokio::test]
    async fn lines_are_the_whole_file() {
        let (_dir, ws) = workspace();
        assert_eq!(
            ws.lines("a.rs").await,
            Ok(vec!["one".to_owned(), "two".to_owned(), "three".to_owned()])
        );
    }

    #[tokio::test]
    async fn lines_fail_as_reads_do() {
        let (_dir, ws) = workspace();
        assert_eq!(ws.lines("../a.rs").await, Err(Failure::OutsideWorkspace));
        assert_eq!(ws.lines("nope.rs").await, Err(Failure::Missing));
        assert_eq!(ws.lines("sub/b.bin").await, Err(Failure::NotText));
        assert_eq!(ws.lines("sub").await, Err(Failure::Unreadable));
    }

    #[tokio::test]
    async fn span_outside_file_is_out_of_range() {
        let (_dir, ws) = workspace();
        assert_eq!(
            ws.read(&span("a.rs", 0, 1)).await,
            Err(Failure::OutOfRange(3))
        );
        assert_eq!(
            ws.read(&span("a.rs", 3, 4)).await,
            Err(Failure::OutOfRange(3))
        );
        assert_eq!(
            ws.read(&span("a.rs", 3, 2)).await,
            Err(Failure::OutOfRange(3))
        );
    }

    #[tokio::test]
    async fn escaping_paths_are_outside_workspace() {
        let (_dir, ws) = workspace();
        assert_eq!(
            ws.line_count("../a.rs").await,
            Err(Failure::OutsideWorkspace)
        );
        assert_eq!(
            ws.line_count("sub/../../a.rs").await,
            Err(Failure::OutsideWorkspace)
        );
        assert_eq!(
            ws.line_count("/etc/hosts").await,
            Err(Failure::OutsideWorkspace)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlink_out_of_root_is_outside_workspace() {
        let (dir, ws) = workspace();
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        assert_eq!(ws.line_count("link").await, Err(Failure::OutsideWorkspace));
    }

    #[tokio::test]
    async fn missing_and_binary_files() {
        let (_dir, ws) = workspace();
        assert_eq!(ws.line_count("nope.rs").await, Err(Failure::Missing));
        assert_eq!(ws.line_count("a.rs/x").await, Err(Failure::Missing));
        assert_eq!(ws.line_count("sub/b.bin").await, Err(Failure::NotText));
    }

    #[tokio::test]
    async fn directory_is_unreadable() {
        let (_dir, ws) = workspace();
        assert_eq!(ws.line_count("sub").await, Err(Failure::Unreadable));
        assert_eq!(ws.read(&span("sub", 1, 1)).await, Err(Failure::Unreadable));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn file_without_read_permission_is_unreadable() {
        use std::os::unix::fs::PermissionsExt;

        let (dir, ws) = workspace();
        let file = dir.path().join("locked.rs");
        std::fs::write(&file, "secret\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(ws.line_count("locked.rs").await, Err(Failure::Unreadable));
    }
}
