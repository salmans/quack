use std::cmp::Reverse;
use std::io;
use std::path::{Component as Part, Path, PathBuf};

use agent::{Model, SessionId};
use host::{Divergence, Document, Error, Header, Replayed, Runtime, Session, Workspace};

use crate::component::Component;
use crate::failure::Failure;
use crate::follow::Choice;
use crate::settings::Values;
use crate::xdg::Base;

const DOCUMENTS: &str = "documents";

/// Where sessions live: a directory per session, named by its id, holding the host's files, a
/// `documents` directory for what the skill keeps, and quack's own notes beside them.
pub(crate) struct Store {
    root: PathBuf,
}

/// A document's file name: one plain name that stays inside the documents directory.
#[derive(Debug, PartialEq)]
pub(crate) struct DocumentName(String);

impl Store {
    /// `$XDG_STATE_HOME/quack/sessions`, or `~/.local/state/quack/sessions` without it.
    pub(crate) fn locate() -> Result<Self, Failure> {
        let state = Base::State.dir().ok_or(Failure::Homeless)?;
        Ok(Self::at(state.join("quack").join("sessions")))
    }

    pub(crate) fn at(root: PathBuf) -> Self {
        Self { root }
    }

    /// A new session over `dir`, which must not hold the sessions themselves.
    pub(crate) async fn create(
        &self,
        runtime: &Runtime,
        component: &Component,
        dir: &Path,
    ) -> Result<Session, Failure> {
        let reviewed = dir
            .canonicalize()
            .map_err(|e| Failure::Directory(dir.to_owned(), e))?;
        tokio::fs::create_dir_all(&self.root)
            .await
            .map_err(|e| Failure::State(self.root.clone(), e))?;
        let root = self
            .root
            .canonicalize()
            .map_err(|e| Failure::State(self.root.clone(), e))?;
        if root.starts_with(&reviewed) {
            return Err(Failure::Inside { root, reviewed });
        }
        let workspace =
            Workspace::open(&reviewed).map_err(|e| Failure::Directory(reviewed.clone(), e))?;
        Session::create(runtime, &root, component.path(), workspace)
            .await
            .map_err(Failure::Host)
    }

    pub(crate) async fn open(
        &self,
        runtime: &Runtime,
        id: SessionId,
        divergence: Divergence,
    ) -> Result<Session, Failure> {
        let dir = self.root.join(id.to_string());
        if !dir.is_dir() {
            return Err(Failure::Unknown(id));
        }
        Session::open(runtime, &dir, divergence)
            .await
            .map_err(|error| match error {
                Error::Diverged { .. } => Failure::Diverged(id, error),
                other => Failure::Host(other),
            })
    }

    /// Replays session `id` without writing to its directory.
    pub(crate) async fn check(
        &self,
        runtime: &Runtime,
        id: SessionId,
        divergence: Divergence,
    ) -> Result<Replayed, Failure> {
        let dir = self.root.join(id.to_string());
        if !dir.is_dir() {
            return Err(Failure::Unknown(id));
        }
        Session::check(runtime, &dir, divergence)
            .await
            .map_err(|error| match error {
                Error::Diverged { .. } => Failure::Diverged(id, error),
                other => Failure::Host(other),
            })
    }

    /// The headers of the sessions over `dir`, newest first.
    pub(crate) async fn over(&self, dir: &Path) -> Result<Vec<Header>, Failure> {
        let reviewed = dir
            .canonicalize()
            .map_err(|e| Failure::Directory(dir.to_owned(), e))?;
        let mut entries = match tokio::fs::read_dir(&self.root).await {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(Failure::State(self.root.clone(), e)),
        };
        let mut headers = Vec::new();
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| Failure::State(self.root.clone(), e))?
        {
            if let Ok(header) = Header::read(&entry.path()).await
                && header.workspace() == reviewed
            {
                headers.push(header);
            }
        }
        headers.sort_by_key(|header| Reverse(header.created()));
        Ok(headers)
    }

    /// The status line last recorded for the session, read without opening it.
    pub(crate) async fn status(&self, header: &Header) -> Option<String> {
        read(&self.root.join(header.id()), Note::Status).await
    }

    /// The newest session over `dir`.
    pub(crate) async fn latest(&self, dir: &Path) -> Result<SessionId, Failure> {
        match self.over(dir).await?.first() {
            Some(header) => Failure::id(header.id()),
            None => Err(Failure::None(dir.to_owned())),
        }
    }
}

/// Writes the document into the session's documents directory and says where it went.
pub(crate) async fn keep(session: &Session, document: &Document) -> Result<PathBuf, Refusal> {
    let name =
        DocumentName::parse(&document.name).ok_or_else(|| Refusal::Name(document.name.clone()))?;
    let dir = session.dir().join(DOCUMENTS);
    let path = dir.join(&name.0);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| Refusal::Write(path.clone(), e))?;
    tokio::fs::write(&path, &document.text)
        .await
        .map_err(|e| Refusal::Write(path.clone(), e))?;
    Ok(path)
}

/// Where the documents a session kept are.
pub(crate) fn documents(session: &Session) -> PathBuf {
    session.dir().join(DOCUMENTS)
}

/// What quack keeps beside a session's own files, one text file each.
#[derive(Clone, Copy, Debug)]
enum Note {
    /// The model the session's agent last ran with.
    Model,
    /// The status line of the session's latest view, for `quack list`.
    Status,
    /// Where the owner chose to read code, as `--follow` spells it.
    Follow,
    /// What the conversation pane showed, as the screen spells it.
    Conversation,
}

impl Note {
    fn file(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Status => "status",
            Self::Follow => "follow",
            Self::Conversation => "conversation",
        }
    }
}

/// Remembers the model and the follow choice the flags give with the session, for its next run.
pub(crate) async fn remember(session: &Session, flags: &Values) -> Result<(), Failure> {
    if let Some(model) = &flags.model {
        write(session.dir(), Note::Model, model.name()).await?;
    }
    if let Some(choice) = &flags.follow {
        write(session.dir(), Note::Follow, &choice.spelling()).await?;
    }
    Ok(())
}

/// The model and the follow choice remembered with the session, those that were given and still
/// read.
pub(crate) async fn remembered(session: &Session) -> Values {
    let follow = read(session.dir(), Note::Follow).await;
    Values {
        model: read(session.dir(), Note::Model)
            .await
            .map(|name| Model::new(&name)),
        follow: follow.and_then(|spelled| Choice::parse(&spelled).ok()),
        ..Values::default()
    }
}

/// Records the status line of the session's latest view.
pub(crate) async fn record(session: &Session, status: &str) -> Result<(), Failure> {
    write(session.dir(), Note::Status, status).await
}

/// Keeps the text of the session's conversation, in place of what was kept before.
pub(crate) async fn transcribe(session: &Session, text: &str) -> Result<(), Failure> {
    write(session.dir(), Note::Conversation, text).await
}

/// The text of the conversation kept with the session, if one was.
pub(crate) async fn conversation(session: &Session) -> Option<String> {
    read(session.dir(), Note::Conversation).await
}

// Written aside and renamed, so a reader never sees half a note.
async fn write(dir: &Path, note: Note, text: &str) -> Result<(), Failure> {
    let path = dir.join(note.file());
    let aside = dir.join(format!(".{}.new", note.file()));
    tokio::fs::write(&aside, text)
        .await
        .map_err(|e| Failure::State(aside.clone(), e))?;
    tokio::fs::rename(&aside, &path)
        .await
        .map_err(|e| Failure::State(path, e))
}

/// The note, unless it was never written or cannot be read.
async fn read(dir: &Path, note: Note) -> Option<String> {
    let text = tokio::fs::read_to_string(dir.join(note.file()))
        .await
        .ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Why a document was not kept.
#[derive(Debug)]
pub(crate) enum Refusal {
    Name(String),
    Write(PathBuf, io::Error),
}

impl DocumentName {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        let mut parts = Path::new(name).components();
        let plain = matches!(parts.next(), Some(Part::Normal(part)) if part == name)
            && parts.next().is_none()
            && !name.contains(['/', '\\', '\0'])
            && !name.starts_with('.');
        plain.then(|| Self(name.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_name_is_one_plain_name() {
        assert_eq!(
            DocumentName::parse("batch.md"),
            Some(DocumentName("batch.md".into()))
        );
        for name in [
            "",
            ".",
            "..",
            "../batch.md",
            "a/b.md",
            "/etc/passwd",
            "a\\b",
            ".hidden",
            "docs/",
        ] {
            assert_eq!(DocumentName::parse(name), None, "{name:?}");
        }
    }
}
