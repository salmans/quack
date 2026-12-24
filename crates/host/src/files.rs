use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::bindings::quack::workspace::types::{Failure, Span};
use crate::permit::{Gate, Want};
use crate::read::{Answered, Import, Read};
use crate::web::Finder;

/// A read-only view of the directory under review, and of what else the owner lets the agent
/// read.
#[derive(Clone)]
pub struct Workspace {
    root: PathBuf,
    gate: Gate,
    /// What searches the web, where something does.
    finder: Option<Finder>,
}

impl fmt::Debug for Workspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Workspace")
            .field("root", &self.root)
            .field("gate", &self.gate)
            .finish_non_exhaustive()
    }
}

/// A path to be read: one the gate let through, or one the owner is shown.
pub(crate) struct Open(pub(crate) PathBuf);

impl Workspace {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            root: root.as_ref().canonicalize()?,
            gate: Gate::default(),
            finder: None,
        })
    }

    /// The workspace at a root made canonical when its session was created; it may be gone.
    pub(crate) fn recorded(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            gate: Gate::default(),
            finder: None,
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn gate(&self) -> &Gate {
        &self.gate
    }

    /// The same view, through this gate.
    pub(crate) fn through(&self, gate: Gate) -> Self {
        Self {
            root: self.root.clone(),
            gate,
            finder: self.finder.clone(),
        }
    }

    /// The same view, with the web searched by `finder`.
    pub(crate) fn finding(self, finder: Finder) -> Self {
        Self {
            finder: Some(finder),
            ..self
        }
    }

    pub(crate) fn finder(&self) -> Option<&Finder> {
        self.finder.as_ref()
    }

    /// Every line of a file, for showing it to the owner, whom nothing is kept from.
    pub async fn lines(&self, path: &str) -> Result<Vec<String>, Failure> {
        self.split(&Open(self.root.join(path))).await
    }

    async fn split(&self, file: &Open) -> Result<Vec<String>, Failure> {
        let text = self.text(file).await?;
        Ok(text.lines().map(str::to_owned).collect())
    }

    async fn line_count(&self, path: &str) -> Result<u32, Failure> {
        let text = self.text(&self.resolve(path, Want::Read).await?).await?;
        Ok(count(&text))
    }

    async fn read(&self, span: &Span) -> Result<Vec<String>, Failure> {
        let mut lines = self
            .split(&self.resolve(&span.path, Want::Read).await?)
            .await?;
        let total = u32::try_from(lines.len()).unwrap_or(u32::MAX);
        if span.first == 0 || span.first > span.last || span.last > total {
            return Err(Failure::OutOfRange(total));
        }
        lines.truncate(span.last as usize);
        Ok(lines.split_off(span.first as usize - 1))
    }

    /// The file or directory at `path`, once the gate has let the agent have it.
    pub(crate) async fn resolve(&self, path: &str, want: Want) -> Result<Open, Failure> {
        let asked = Path::new(path);
        let full = match tokio::fs::canonicalize(self.root.join(asked)).await {
            Ok(full) => full,
            // What is missing outside the root is not told from what is there.
            Err(_) if !confined(asked) && !asked.starts_with(&self.root) => {
                return Err(Failure::OutsideWorkspace);
            }
            Err(error) => return Err(failure(error)),
        };
        // A link is judged by its own name and by what it leads to.
        if self.gate.keeps(&self.root, &self.root.join(asked)) {
            return Err(Failure::Kept);
        }
        self.gate.pass(&self.root, &full, want).await?;
        Ok(Open(full))
    }

    /// A path as the agent is told it: relative to the root when it is under it.
    pub(crate) fn shown(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    async fn text(&self, file: &Open) -> Result<String, Failure> {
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
    async fn the_owner_is_shown_any_file_that_is_text() {
        let (_dir, ws) = workspace();
        let secret = ws.root().join(".env");
        std::fs::write(&secret, "KEY=1\n").unwrap();
        let whole = secret.display().to_string();
        assert_eq!(ws.lines(&whole).await, Ok(vec!["KEY=1".to_owned()]));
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
        assert_eq!(ws.line_count("/etc/hosts").await, Err(Failure::Refused));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlink_out_of_root_is_outside_workspace() {
        let (dir, ws) = workspace();
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        assert_eq!(ws.line_count("link").await, Err(Failure::Refused));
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

    #[tokio::test]
    async fn a_secret_is_kept_under_any_name_that_leads_to_it() {
        let (dir, ws) = workspace();
        std::fs::write(dir.path().join(".env"), "KEY=1\n").unwrap();
        assert_eq!(ws.line_count(".env").await, Err(Failure::Kept));
        assert_eq!(ws.line_count("./sub/../.env").await, Err(Failure::Kept));
        let whole = ws.root().join(".env").display().to_string();
        assert_eq!(ws.line_count(&whole).await, Err(Failure::Kept));
        #[cfg(unix)]
        {
            let link = |to: &str, from: &str| {
                std::os::unix::fs::symlink(dir.path().join(to), dir.path().join(from)).unwrap();
            };
            link(".env", "plain.txt");
            link("a.rs", "server.pem");
            assert_eq!(ws.line_count("plain.txt").await, Err(Failure::Kept));
            assert_eq!(ws.line_count("server.pem").await, Err(Failure::Kept));
        }
        let inside = ws.root().join("a.rs").display().to_string();
        assert_eq!(ws.line_count(&inside).await, Ok(3));
    }
}
