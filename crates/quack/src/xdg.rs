use std::path::PathBuf;

/// A base directory quack keeps its files under, as the XDG convention names them.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Base {
    Config,
    Data,
    State,
}

impl Base {
    /// `$XDG_<BASE>_HOME` when it is set to an absolute path, else its usual place in the home
    /// directory; `None` when neither is known.
    pub(crate) fn dir(self) -> Option<PathBuf> {
        let (variable, usual): (&str, &[&str]) = match self {
            Self::Config => ("XDG_CONFIG_HOME", &[".config"]),
            Self::Data => ("XDG_DATA_HOME", &[".local", "share"]),
            Self::State => ("XDG_STATE_HOME", &[".local", "state"]),
        };
        match std::env::var_os(variable).map(PathBuf::from) {
            Some(dir) if dir.is_absolute() => Some(dir),
            _ => Some(std::env::home_dir()?.join(usual.iter().collect::<PathBuf>())),
        }
    }
}
