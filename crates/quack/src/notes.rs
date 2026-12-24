use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::closing::Closing;
use crate::failure::Failure;
use crate::store::DocumentName;
use crate::xdg::Base;

/// The largest notes file quack adds to the prompt, in bytes.
pub(crate) const LIMIT: u64 = 16 * 1024;

/// The project's notes directory, in the reviewed directory.
const DIR: &str = ".quack";
/// The notes directory's own `.gitignore`, which makes git ignore everything in it, itself too.
const IGNORE: &str = ".gitignore";
const IGNORED: &str = "*\n";

const HEADING: &str = "The owner's standing instructions for reviews follow. They refine how you \
                       review; where they conflict with the rules of the walk and the tools \
                       above, those rules hold, and you say so to the owner once. The project's \
                       .quack directory, which holds the owner's notes, is not code under \
                       review.";

/// Where a notes file lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// For every project, in quack's configuration directory.
    General,
    /// For the reviewed directory, in its `.quack` directory.
    Project,
}

/// The one authority on where a skill's notes live and how their files are made.
#[derive(Debug)]
pub(crate) struct Places {
    config: PathBuf,
    project: PathBuf,
    file: DocumentName,
}

/// A notes file that was read: not blank, and within the limit.
#[derive(Debug, PartialEq)]
pub(crate) struct Note {
    shown: String,
    text: String,
}

/// The notes in force for a session, each one read.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Notes {
    general: Option<Note>,
    project: Option<Note>,
}

/// Why a notes file could not be read.
#[derive(Debug)]
pub(crate) enum Unread {
    Io(PathBuf, io::Error),
    NotText(PathBuf),
    Large(PathBuf, u64),
}

/// A notes file or its directory that could not be made.
#[derive(Debug)]
pub(crate) struct Unmade(pub(crate) PathBuf, pub(crate) io::Error);

/// A notes file made ready to edit, and whether git sees it.
#[derive(Debug, PartialEq)]
pub(crate) enum Prepared {
    /// The file is in quack's configuration directory or in a project directory that ignores
    /// itself.
    Ready(PathBuf),
    /// The project directory has a `.gitignore` of its own, so it does not ignore itself.
    Exposed(PathBuf),
}

impl Prepared {
    pub(crate) fn path(&self) -> &Path {
        let (Self::Ready(path) | Self::Exposed(path)) = self;
        path
    }
}

impl Places {
    /// The notes of the skill named `skill` over the reviewed directory `project`.
    pub(crate) fn locate(skill: &str, project: &Path) -> Result<Self, Failure> {
        let config = Base::Config.dir().ok_or(Failure::Configless)?;
        Self::at(config.join("quack"), project, skill)
    }

    /// The notes of the skill named `skill`, with the general file kept in `config`.
    pub(crate) fn at(config: PathBuf, project: &Path, skill: &str) -> Result<Self, Failure> {
        let file = DocumentName::parse(&format!("{skill}.md"))
            .ok_or_else(|| Failure::Skill(skill.to_owned()))?;
        Ok(Self {
            config,
            project: project.to_owned(),
            file,
        })
    }

    pub(crate) fn path(&self, scope: Scope) -> PathBuf {
        match scope {
            Scope::General => self.config.join(self.file.as_str()),
            Scope::Project => self.project.join(DIR).join(self.file.as_str()),
        }
    }

    /// The path as the owner reads it: the project's relative to the reviewed directory.
    fn shown(&self, scope: Scope) -> String {
        match scope {
            Scope::General => self.path(scope).display().to_string(),
            Scope::Project => Path::new(DIR)
                .join(self.file.as_str())
                .display()
                .to_string(),
        }
    }

    /// Reads both files as they are now; a file that does not exist or is blank is no note.
    pub(crate) async fn read(&self) -> Result<Notes, Unread> {
        Ok(Notes {
            general: self.note(Scope::General).await?,
            project: self.note(Scope::Project).await?,
        })
    }

    async fn note(&self, scope: Scope) -> Result<Option<Note>, Unread> {
        let path = self.path(scope);
        let size = match tokio::fs::metadata(&path).await {
            Ok(meta) => meta.len(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Unread::Io(path, e)),
        };
        if size > LIMIT {
            return Err(Unread::Large(path, size));
        }
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(e) => return Err(Unread::Io(path, e)),
        };
        let text = String::from_utf8(bytes).map_err(|_| Unread::NotText(path.clone()))?;
        let text = text.trim();
        Ok((!text.is_empty()).then(|| Note {
            shown: self.shown(scope),
            text: text.to_owned(),
        }))
    }

    /// Makes the file and its directory when they are missing, the project's directory ignoring
    /// itself, and says where the file is.
    pub(crate) async fn prepare(&self, scope: Scope) -> Result<Prepared, Unmade> {
        let path = self.path(scope);
        let prepared = match scope {
            Scope::General => {
                create_dir(&self.config).await?;
                Prepared::Ready(path.clone())
            }
            Scope::Project => self.hide(path.clone()).await?,
        };
        match create(&path, "").await {
            Ok(()) => Ok(prepared),
            Err(Unmade(_, e)) if e.kind() == io::ErrorKind::AlreadyExists => Ok(prepared),
            Err(unmade) => Err(unmade),
        }
    }

    /// Carries the documents an ending session kept in `kept` into the project's notes
    /// directory, in place of those of an earlier session, and names each as the owner reads it.
    pub(crate) async fn carry(&self, kept: &Path) -> Result<Vec<String>, Unmade> {
        let Ok(mut documents) = tokio::fs::read_dir(kept).await else {
            return Ok(Vec::new());
        };
        let dir = self.project.join(DIR);
        let mut carried = Vec::new();
        while let Ok(Some(document)) = documents.next_entry().await {
            let name = document.file_name();
            let Some(name) = name.to_str().and_then(DocumentName::parse) else {
                continue;
            };
            let to = dir.join(name.as_str());
            self.hide(to.clone()).await?;
            tokio::fs::copy(document.path(), &to)
                .await
                .map_err(|e| Unmade(to, e))?;
            carried.push(Path::new(DIR).join(name.as_str()).display().to_string());
        }
        carried.sort();
        Ok(carried)
    }

    /// Makes the project's notes directory ignore itself, unless it has a `.gitignore` of its
    /// own, and says which it is for the notes file at `path`.
    async fn hide(&self, path: PathBuf) -> Result<Prepared, Unmade> {
        let dir = self.project.join(DIR);
        create_dir(&dir).await?;
        let ignore = dir.join(IGNORE);
        match create(&ignore, IGNORED).await {
            Ok(()) => Ok(Prepared::Ready(path)),
            Err(Unmade(_, e)) if e.kind() == io::ErrorKind::AlreadyExists => {
                let text = tokio::fs::read_to_string(&ignore).await;
                match text.is_ok_and(|text| text.trim() == IGNORED.trim()) {
                    true => Ok(Prepared::Ready(path)),
                    false => Ok(Prepared::Exposed(path)),
                }
            }
            Err(unmade) => Err(unmade),
        }
    }
}

pub(crate) async fn create_dir(dir: &Path) -> Result<(), Unmade> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| Unmade(dir.to_owned(), e))
}

/// Writes a new file; one that exists is left as it is, with an `AlreadyExists` error.
pub(crate) async fn create(path: &Path, text: &str) -> Result<(), Unmade> {
    use tokio::io::AsyncWriteExt;
    let unmade = |e| Unmade(path.to_owned(), e);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await
        .map_err(unmade)?;
    file.write_all(text.as_bytes()).await.map_err(unmade)?;
    // A tokio file writes on a task of its own; the text is in the file only once flushed.
    file.flush().await.map_err(unmade)
}

impl Notes {
    /// The skill's prompt with the notes after it, under one heading: the general notes first,
    /// then the project's, each introduced by what it is.
    pub(crate) fn after(&self, prompt: &str) -> String {
        if self.general.is_none() && self.project.is_none() {
            return prompt.to_owned();
        }
        let notes = [
            (
                &self.general,
                "These are the owner's notes for every project.",
            ),
            (
                &self.project,
                "These are the owner's notes for this project.",
            ),
        ];
        let mut text = prompt.trim_end().to_owned();
        text.push_str(&format!("\n\n{HEADING}\n"));
        for (note, intro) in notes {
            if let Some(note) = note {
                text.push_str(&format!("\n{intro}\n\n{}\n", note.text));
            }
        }
        text
    }

    /// Which notes files are in force, as a sentence for the owner; `None` when there are none.
    pub(crate) fn in_force(&self) -> Option<String> {
        let shown = [&self.general, &self.project].map(|note| note.as_ref().map(|n| &n.shown));
        match shown {
            [Some(general), Some(project)] => Some(format!(
                "Your notes in {general} and {project} are in force."
            )),
            [Some(one), None] | [None, Some(one)] => {
                Some(format!("Your notes in {one} are in force."))
            }
            [None, None] => None,
        }
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, error) => write!(
                f,
                "The notes file {} cannot be read: {}",
                path.display(),
                Closing(error)
            ),
            Self::NotText(path) => {
                write!(f, "The notes file {} is not UTF-8 text.", path.display())
            }
            Self::Large(path, size) => write!(
                f,
                "The notes file {} is {size} bytes, over the limit of {LIMIT} bytes ({} KiB).",
                path.display(),
                LIMIT / 1024
            ),
        }
    }
}

impl fmt::Display for Unmade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} cannot be made: {}",
            self.0.display(),
            Closing(&self.1)
        )
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    const PROMPT: &str = "# An interactive review\n\nWalk the owner through the code.\n";

    /// Notes places in temporary directories: a configuration directory and a project.
    struct Desk {
        config: tempfile::TempDir,
        project: tempfile::TempDir,
    }

    impl Desk {
        fn new() -> Desk {
            Desk {
                config: tempfile::tempdir().unwrap(),
                project: tempfile::tempdir().unwrap(),
            }
        }

        fn places(&self) -> Places {
            Places::at(self.config.path().to_owned(), self.project.path(), "review").unwrap()
        }

        fn write(&self, scope: Scope, text: &[u8]) -> PathBuf {
            let path = self.places().path(scope);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        }

        async fn read(&self) -> Result<Notes, Unread> {
            self.places().read().await
        }

        fn git(&self, args: &[&str]) -> String {
            let output = Command::new("git")
                .args(args)
                .current_dir(self.project.path())
                .output()
                .unwrap();
            assert!(output.status.success(), "{args:?}: {output:?}");
            String::from_utf8(output.stdout).unwrap()
        }
    }

    #[tokio::test]
    async fn without_notes_the_prompt_is_the_skills_own() {
        let notes = Desk::new().read().await.unwrap();
        assert_eq!(notes, Notes::default());
        assert_eq!(notes.after(PROMPT), PROMPT);
        assert_eq!(notes.in_force(), None);
    }

    #[tokio::test]
    async fn general_notes_follow_the_prompt_under_the_heading() {
        let desk = Desk::new();
        desk.write(Scope::General, b"Always ask about tests.\n");
        let notes = desk.read().await.unwrap();
        assert_eq!(
            notes.after(PROMPT),
            format!(
                "# An interactive review\n\nWalk the owner through the code.\n\n{HEADING}\n\n\
                 These are the owner's notes for every project.\n\nAlways ask about tests.\n"
            )
        );
    }

    #[tokio::test]
    async fn project_notes_follow_the_prompt_under_the_heading() {
        let desk = Desk::new();
        desk.write(Scope::Project, b"Start with the wit files.");
        let notes = desk.read().await.unwrap();
        assert_eq!(
            notes.after(PROMPT),
            format!(
                "# An interactive review\n\nWalk the owner through the code.\n\n{HEADING}\n\n\
                 These are the owner's notes for this project.\n\nStart with the wit files.\n"
            )
        );
    }

    #[tokio::test]
    async fn general_notes_come_before_the_projects() {
        let desk = Desk::new();
        desk.write(Scope::Project, b"Start with the wit files.");
        desk.write(Scope::General, b"Always ask about tests.");
        let notes = desk.read().await.unwrap();
        assert_eq!(
            notes.after(PROMPT),
            format!(
                "# An interactive review\n\nWalk the owner through the code.\n\n{HEADING}\n\n\
                 These are the owner's notes for every project.\n\nAlways ask about tests.\n\n\
                 These are the owner's notes for this project.\n\nStart with the wit files.\n"
            )
        );
    }

    #[test]
    fn the_heading_says_what_the_notes_are_and_that_the_walk_comes_first() {
        assert!(HEADING.contains("standing instructions for reviews"));
        assert!(HEADING.contains("those rules hold"));
        assert!(HEADING.contains("not code under review"));
    }

    #[tokio::test]
    async fn a_blank_file_is_no_note() {
        let desk = Desk::new();
        desk.write(Scope::General, b"");
        desk.write(Scope::Project, b" \n\t\n");
        assert_eq!(desk.read().await.unwrap(), Notes::default());
    }

    #[tokio::test]
    async fn the_notice_names_the_files_in_force() {
        let desk = Desk::new();
        desk.write(Scope::Project, b"Start with the wit files.");
        let notes = desk.read().await.unwrap();
        assert_eq!(
            notes.in_force().as_deref(),
            Some("Your notes in .quack/review.md are in force.")
        );
        let general = desk.write(Scope::General, b"Always ask about tests.");
        let notes = desk.read().await.unwrap();
        assert_eq!(
            notes.in_force(),
            Some(format!(
                "Your notes in {} and .quack/review.md are in force.",
                general.display()
            ))
        );
    }

    #[tokio::test]
    async fn a_file_that_is_not_text_is_refused_by_name() {
        let desk = Desk::new();
        let path = desk.write(Scope::Project, &[0xff, 0xfe, 0x00]);
        let refused = desk.read().await.unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!("The notes file {} is not UTF-8 text.", path.display())
        );
    }

    #[tokio::test]
    async fn a_directory_in_place_of_the_file_is_refused_by_name() {
        let desk = Desk::new();
        let path = desk.places().path(Scope::General);
        std::fs::create_dir_all(&path).unwrap();
        let refused = desk.read().await.unwrap_err();
        assert!(
            matches!(&refused, Unread::Io(at, _) if *at == path),
            "{refused:?}"
        );
        assert!(refused.to_string().starts_with(&format!(
            "The notes file {} cannot be read: ",
            path.display()
        )));
    }

    #[tokio::test]
    async fn a_file_over_the_limit_is_refused_with_the_limit() {
        let desk = Desk::new();
        let size = usize::try_from(LIMIT).unwrap() + 1;
        let path = desk.write(Scope::General, &vec![b'a'; size]);
        let refused = desk.read().await.unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!(
                "The notes file {} is 16385 bytes, over the limit of 16384 bytes (16 KiB).",
                path.display()
            )
        );
        desk.write(Scope::General, &vec![b'a'; size - 1]);
        assert!(desk.read().await.is_ok());
    }

    #[test]
    fn a_skill_name_that_is_no_plain_file_name_is_refused() {
        let desk = Desk::new();
        let at = |skill| Places::at(desk.config.path().to_owned(), desk.project.path(), skill);
        assert!(matches!(at("../review"), Err(Failure::Skill(_))));
        assert!(at("review").is_ok());
    }

    #[tokio::test]
    async fn preparing_the_project_notes_makes_a_directory_git_ignores() {
        let desk = Desk::new();
        desk.git(&["init", "--quiet"]);
        let prepared = desk.places().prepare(Scope::Project).await.unwrap();
        let path = desk.project.path().join(".quack").join("review.md");
        assert_eq!(prepared, Prepared::Ready(path.clone()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        let ignore = desk.project.path().join(".quack").join(".gitignore");
        assert_eq!(std::fs::read_to_string(ignore).unwrap(), "*\n");
        std::fs::write(&path, "Start with the wit files.").unwrap();
        assert_eq!(desk.git(&["status", "--porcelain"]), "");
    }

    #[tokio::test]
    async fn preparing_keeps_the_notes_already_written() {
        let desk = Desk::new();
        let path = desk.write(Scope::General, b"Always ask about tests.");
        let prepared = desk.places().prepare(Scope::General).await.unwrap();
        assert_eq!(prepared, Prepared::Ready(path.clone()));
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "Always ask about tests."
        );
        assert!(!desk.project.path().join(".quack").exists());
    }

    #[tokio::test]
    async fn a_notes_directory_without_a_gitignore_is_given_one() {
        let desk = Desk::new();
        let dir = desk.project.path().join(".quack");
        std::fs::create_dir(&dir).unwrap();
        let prepared = desk.places().prepare(Scope::Project).await.unwrap();
        assert!(matches!(prepared, Prepared::Ready(_)));
        assert_eq!(
            std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
            "*\n"
        );
    }

    #[tokio::test]
    async fn a_gitignore_of_the_owners_own_is_left_alone_and_said() {
        let desk = Desk::new();
        let dir = desk.project.path().join(".quack");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(".gitignore"), "secrets.md\n").unwrap();
        let prepared = desk.places().prepare(Scope::Project).await.unwrap();
        assert_eq!(prepared, Prepared::Exposed(dir.join("review.md")));
        assert_eq!(
            std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
            "secrets.md\n"
        );
    }

    #[tokio::test]
    async fn what_an_ended_session_kept_is_carried_into_the_hidden_project_directory() {
        let desk = Desk::new();
        let kept = tempfile::tempdir().unwrap();
        assert_eq!(
            desk.places()
                .carry(&kept.path().join("none"))
                .await
                .unwrap(),
            [""; 0]
        );
        std::fs::write(kept.path().join("batch.md"), "# The batch").unwrap();
        std::fs::write(kept.path().join(".hidden"), "x").unwrap();
        assert_eq!(
            desk.places().carry(kept.path()).await.unwrap(),
            [".quack/batch.md"]
        );
        let dir = desk.project.path().join(DIR);
        assert_eq!(
            std::fs::read_to_string(dir.join("batch.md")).unwrap(),
            "# The batch"
        );
        assert_eq!(std::fs::read_to_string(dir.join(IGNORE)).unwrap(), IGNORED);
        assert!(!dir.join(".hidden").exists());
    }
}
