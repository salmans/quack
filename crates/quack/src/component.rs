use std::fmt;
use std::path::{Path, PathBuf};

use crate::xdg::Base;

const VARIABLE: &str = "QUACK_SKILL";

/// The name of the skill quack runs when none is named, which is also its component's file name.
pub(crate) const DEFAULT: &str = "review";

/// A skill component file that exists, found once.
#[derive(Debug)]
pub(crate) struct Component(PathBuf);

/// Every place quack looked for the component, in order, and found nothing.
#[derive(Debug)]
pub(crate) struct Missing {
    looked: Vec<(Place, PathBuf)>,
}

/// Where a component's path came from, in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Flag,
    Variable,
    Data,
    Build,
}

impl Component {
    /// The component named by `--skill`, else by `QUACK_SKILL`; with neither, the first that
    /// exists of `quack/review.wasm` in the user's data directory, where `just install` puts it,
    /// and `quack/review.wasm` beside the directory that holds the executable, where a cargo build
    /// puts it.
    pub(crate) fn locate(flag: Option<PathBuf>) -> Result<Self, Missing> {
        let variable = std::env::var_os(VARIABLE).map(PathBuf::from);
        Self::search(places(flag, variable, data(), built()))
    }

    fn search(places: Vec<(Place, PathBuf)>) -> Result<Self, Missing> {
        match places.iter().find(|(_, path)| path.is_file()) {
            Some((_, path)) => Ok(Self(path.clone())),
            None => Err(Missing { looked: places }),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

/// The places to look, in order: one named place, else the installed one and the built one.
fn places(
    flag: Option<PathBuf>,
    variable: Option<PathBuf>,
    data: Option<PathBuf>,
    built: PathBuf,
) -> Vec<(Place, PathBuf)> {
    match (flag, variable) {
        (Some(path), _) => vec![(Place::Flag, path)],
        (None, Some(path)) => vec![(Place::Variable, path)],
        (None, None) => data
            .map(|path| (Place::Data, path))
            .into_iter()
            .chain([(Place::Build, built)])
            .collect(),
    }
}

/// `$XDG_DATA_HOME/quack/review.wasm`, or `~/.local/share/quack/review.wasm` without it.
fn data() -> Option<PathBuf> {
    Some(Base::Data.dir()?.join("quack").join(file()))
}

fn built() -> PathBuf {
    let exe = std::env::current_exe().and_then(|exe| exe.canonicalize());
    let target = exe
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_owned()));
    target.unwrap_or_default().join("quack").join(file())
}

fn file() -> String {
    format!("{DEFAULT}.wasm")
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let looked: Vec<String> = self
            .looked
            .iter()
            .map(|(place, path)| {
                let place = match place {
                    Place::Flag => "named by --skill",
                    Place::Variable => "named by QUACK_SKILL",
                    Place::Data => "where `just install` puts it",
                    Place::Build => "where a build of this repository puts it",
                };
                format!("{} ({place})", path.display())
            })
            .collect();
        write!(
            f,
            "There is no skill component at {}. Run `just components` to build it or `just \
             install` to install it, or name a component with --skill or the QUACK_SKILL \
             variable.",
            looked.join(" or at ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(places: &[(Place, PathBuf)]) -> Vec<Place> {
        places.iter().map(|(place, _)| *place).collect()
    }

    #[test]
    fn a_named_component_is_the_only_place() {
        let flag = places(
            Some("f".into()),
            Some("v".into()),
            Some("d".into()),
            "b".into(),
        );
        assert_eq!(named(&flag), [Place::Flag]);
        let variable = places(None, Some("v".into()), Some("d".into()), "b".into());
        assert_eq!(named(&variable), [Place::Variable]);
    }

    #[test]
    fn without_a_name_the_installed_component_comes_before_the_built_one() {
        let both = places(None, None, Some("d".into()), "b".into());
        assert_eq!(named(&both), [Place::Data, Place::Build]);
        let homeless = places(None, None, None, "b".into());
        assert_eq!(named(&homeless), [Place::Build]);
    }

    #[test]
    fn the_first_place_that_holds_a_file_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let built = dir.path().join("built.wasm");
        std::fs::write(&built, b"").unwrap();
        let found = Component::search(places(None, None, Some(dir.path().join("no")), built));
        assert_eq!(found.unwrap().path(), dir.path().join("built.wasm"));
    }

    #[test]
    fn missing_lists_every_place_it_looked() {
        let missing = Component::search(places(
            None,
            None,
            Some("/data/quack/review.wasm".into()),
            "/build/quack/review.wasm".into(),
        ))
        .unwrap_err();
        assert_eq!(
            missing.to_string(),
            "There is no skill component at /data/quack/review.wasm (where `just install` puts \
             it) or at /build/quack/review.wasm (where a build of this repository puts it). Run \
             `just components` to build it or `just install` to install it, or name a component \
             with --skill or the QUACK_SKILL variable."
        );
    }
}
