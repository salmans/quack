//! Where the owner's arrangement of the screen is kept: one file for every session and every
//! project, `<state>/quack/arrangement`, in the text form `tui::Arrangement` reads and writes.

use std::io;
use std::path::PathBuf;

use tui::Arrangement;

use crate::closing::Closing;
use crate::failure::Failure;
use crate::xdg::Base;

/// The file the arrangement is kept in.
pub(crate) struct Place {
    path: PathBuf,
}

impl Place {
    /// `$XDG_STATE_HOME/quack/arrangement`, or `~/.local/state/quack/arrangement` without it.
    pub(crate) fn locate() -> Result<Self, Failure> {
        let state = Base::State.dir().ok_or(Failure::Homeless)?;
        Ok(Self::at(state.join("quack").join("arrangement")))
    }

    pub(crate) fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The arrangement kept, the empty one when none is, or what to tell the owner when the
    /// file cannot be used.
    pub(crate) async fn read(&self) -> Result<Arrangement, String> {
        let unread = |why: String| {
            format!(
                "The arrangement of the screen in {} cannot be used, so the screen starts as quack \
                 lays it out, and your next change to the arrangement replaces the file. {why}",
                self.path.display()
            )
        };
        match tokio::fs::read_to_string(&self.path).await {
            Ok(text) => text
                .parse()
                .map_err(|damage| unread(format!("The mistake is on {damage}"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Arrangement::default()),
            Err(e) => Err(unread(format!("It cannot be read: {}", Closing(e)))),
        }
    }

    /// Writes the arrangement aside and renames it into place, so a reader never sees half of it.
    pub(crate) async fn write(&self, arrangement: &Arrangement) -> Result<(), String> {
        let unwritten = |e: io::Error| {
            format!(
                "The arrangement of the screen could not be saved in {}: {}",
                self.path.display(),
                Closing(e)
            )
        };
        if let Some(dir) = self.path.parent() {
            tokio::fs::create_dir_all(dir).await.map_err(unwritten)?;
        }
        let aside = self.path.with_extension("new");
        tokio::fs::write(&aside, arrangement.to_string())
            .await
            .map_err(unwritten)?;
        tokio::fs::rename(&aside, &self.path)
            .await
            .map_err(unwritten)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_missing_file_is_the_empty_arrangement_and_a_written_one_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place::at(dir.path().join("quack").join("arrangement"));
        assert_eq!(place.read().await, Ok(Arrangement::default()));
        let arrangement: Arrangement =
            "side 45%\npane \"plan\" column main rank 0\npane \"x\" hidden\n"
                .parse()
                .unwrap();
        place.write(&arrangement).await.unwrap();
        assert_eq!(place.read().await, Ok(arrangement));
        assert!(!dir.path().join("quack").join("arrangement.new").exists());
    }
}
