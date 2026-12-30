//! The owner's standing settings and the one order in which they are settled. Each setting is
//! taken from the first of these that gives it, most specific first:
//!
//! 1. the command-line flag (`--model`, `--follow`, `--theme`, `--highlight`, `--zoom`,
//!    `--changes`, `--depth`, `--aide` and the rest of [`Key`]);
//! 2. what is remembered with the session, on resume (the model and the follow choice only: the
//!    theme, the highlight, the zoom and the marks on changes belong to the terminal and the
//!    editor, not to the session);
//! 3. the environment variable (`QUACK_MODEL`, `QUACK_FOLLOW`, `QUACK_THEME`, `QUACK_HIGHLIGHT`,
//!    `QUACK_ZOOM`, `QUACK_CHANGES`, `QUACK_DEPTH`, `QUACK_AIDE` and the rest);
//! 4. the config file, `<config>/quack/config.toml`;
//! 5. the built-in default: the agent's own model, Emacs when its server answers, the theme
//!    `COLORFGBG` suggests, a highlight derived from the editor's own colours, a zoom on the
//!    feedback and the batch panes, and marks on what a change under review altered.

use std::fmt;
use std::path::{Path, PathBuf};

use agent::Model;
use host::{Consent, Leave, Permissions, Secrets, Sites, Switch};
use tui::{Keys, Motion, Theme, Tint};

use crate::follow::Choice;
use crate::highlight::{self, Colour, Highlight};

/// A setting the owner can give, by its name in the config file and its flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Model,
    Follow,
    Theme,
    Highlight,
    Zoom,
    Changes,
    Depth,
    Aide,
    Blind,
    Accent,
    Motion,
    Keys,
    Reads,
    Code,
    Outside,
    Folders,
    Never,
    Git,
    GitHub,
    Web,
    Sites,
}

/// The box a setting is shown and changed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Settings,
    /// What the agent may reach.
    Permissions,
}

/// Whose tools the agent reads the code with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reads {
    /// The skill's, whose every read passes the permissions.
    #[default]
    Quack,
    /// Claude Code's own, under its own rules.
    Claude,
}

/// Directories outside the workspace that are read without asking, as the owner wrote them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Folders(Vec<String>);

impl Folders {
    const NONE: &'static str = "none";

    /// `none`, or absolute paths separated by commas, where `~` is the owner's home.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if text == Self::NONE {
            return Ok(Self::default());
        }
        let folders: Vec<String> = text.split(',').map(|path| path.trim().into()).collect();
        let wrong = folders.iter().find(|path| {
            !(path.starts_with('/') || path.starts_with("~/") || path.as_str() == "~")
        });
        match wrong {
            Some(wrong) => Err(format!(
                "The folders must be none or whole paths separated by commas, such as \
                 ~/code/lib, and \"{wrong}\" is not one."
            )),
            None => Ok(Self(folders)),
        }
    }

    pub(crate) fn spelling(&self) -> String {
        match self.0.is_empty() {
            true => Self::NONE.to_owned(),
            false => self.0.join(", "),
        }
    }

    /// These and `path`, or why it cannot be among them.
    pub(crate) fn with(&self, path: &Path) -> Result<Self, String> {
        let added = Self::parse(&path.display().to_string())?;
        let mut folders = self.0.clone();
        folders.extend(added.0.into_iter().filter(|path| !self.0.contains(path)));
        Ok(Self(folders))
    }

    /// The directories themselves, with links followed for those that exist.
    pub(crate) fn paths(&self) -> Vec<PathBuf> {
        let home = std::env::home_dir();
        let whole = |path: &String| match (path.strip_prefix('~'), &home) {
            (Some(rest), Some(home)) => home.join(rest.trim_start_matches('/')),
            _ => PathBuf::from(path),
        };
        let real = |path: PathBuf| path.canonicalize().unwrap_or(path);
        self.0.iter().map(whole).map(real).collect()
    }
}

/// How deep a new review goes, which the skill hears as the command of that name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Depth {
    Skim,
    #[default]
    Standard,
    Thorough,
}

impl Depth {
    const ALL: [Depth; 3] = [Depth::Skim, Depth::Standard, Depth::Thorough];

    /// The word the owner gives, and the skill's command.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Depth::Skim => "skim",
            Depth::Standard => "standard",
            Depth::Thorough => "thorough",
        }
    }
}

/// Whether a new review hides the agent's read of each piece until the owner has given theirs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Blind {
    #[default]
    Off,
    On,
}

impl Blind {
    /// The skill's command that turns it on, when it is on.
    pub(crate) fn command(self) -> Option<&'static str> {
        match self {
            Blind::Off => None,
            Blind::On => Some("blind on"),
        }
    }
}

/// The colour of the interface's accent: the sky blue, or the owner's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Accent {
    #[default]
    Sky,
    Rgb(u8, u8, u8),
}

impl Accent {
    /// The accent as the terminal can show it.
    pub(crate) fn tint(self, depth: tui::Depth) -> Tint {
        match (self, depth) {
            (Accent::Sky, _) => Tint::Theme,
            (Accent::Rgb(r, g, b), tui::Depth::True) => Tint::Rgb(r, g, b),
            (Accent::Rgb(r, g, b), tui::Depth::Indexed) => {
                Tint::Indexed(highlight::indexed(r, g, b))
            }
        }
    }
}

/// Whether what the change under review altered is marked in the code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Changes {
    #[default]
    On,
    Off,
}

/// The aide, the second agent that runs the owner's errands beside the review: the model it
/// runs, or none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Aide {
    Off,
    Runs(Model),
}

impl Default for Aide {
    /// The quickest model, which finding code and answering from the help ask no more than.
    fn default() -> Self {
        Self::Runs(Model::new("haiku"))
    }
}

/// The panes that are zoomed on for as long as they have focus, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Zooms(Vec<String>);

/// A value for each setting, as far as one level gives them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Values {
    pub(crate) model: Option<Model>,
    pub(crate) follow: Option<Choice>,
    pub(crate) theme: Option<Theme>,
    pub(crate) highlight: Option<Highlight>,
    pub(crate) zoom: Option<Zooms>,
    pub(crate) changes: Option<Changes>,
    pub(crate) depth: Option<Depth>,
    pub(crate) aide: Option<Aide>,
    pub(crate) blind: Option<Blind>,
    pub(crate) accent: Option<Accent>,
    pub(crate) motion: Option<Motion>,
    pub(crate) keys: Option<Keys>,
    pub(crate) reads: Option<Reads>,
    pub(crate) code: Option<Leave>,
    pub(crate) outside: Option<Leave>,
    pub(crate) folders: Option<Folders>,
    pub(crate) never: Option<Secrets>,
    pub(crate) git: Option<Switch>,
    pub(crate) github: Option<Switch>,
    pub(crate) web: Option<Consent>,
    pub(crate) sites: Option<Sites>,
}

/// Where a setting in force came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The settings box, while the session runs.
    Chosen,
    Flag,
    Remembered,
    Environment,
    File,
    Default,
}

/// A setting in force and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Setting<T> {
    pub(crate) value: T,
    pub(crate) source: Source,
}

/// What each level gives, in the order of precedence.
#[derive(Clone, Debug, Default)]
pub(crate) struct Levels {
    pub(crate) chosen: Values,
    pub(crate) flag: Values,
    pub(crate) remembered: Values,
    pub(crate) environment: Values,
    pub(crate) file: Values,
}

/// Every setting in force. `None` for the model is the agent's own; for the follow choice it is
/// Emacs when its server answers, else the code pane.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub(crate) model: Setting<Option<Model>>,
    pub(crate) follow: Setting<Option<Choice>>,
    pub(crate) theme: Setting<Theme>,
    pub(crate) highlight: Setting<Highlight>,
    pub(crate) zoom: Setting<Zooms>,
    pub(crate) changes: Setting<Changes>,
    pub(crate) depth: Setting<Depth>,
    pub(crate) aide: Setting<Aide>,
    pub(crate) blind: Setting<Blind>,
    pub(crate) accent: Setting<Accent>,
    pub(crate) motion: Setting<Motion>,
    pub(crate) keys: Setting<Keys>,
    pub(crate) reads: Setting<Reads>,
    pub(crate) code: Setting<Leave>,
    pub(crate) outside: Setting<Leave>,
    pub(crate) folders: Setting<Folders>,
    pub(crate) never: Setting<Secrets>,
    pub(crate) git: Setting<Switch>,
    pub(crate) github: Setting<Switch>,
    pub(crate) web: Setting<Consent>,
    pub(crate) sites: Setting<Sites>,
}

impl Zooms {
    /// No pane is zoomed on.
    const NONE: &'static str = "none";

    /// `none`, or pane ids separated by commas.
    fn parse(text: &str) -> Result<Self, String> {
        if text == Self::NONE {
            return Ok(Self(Vec::new()));
        }
        let panes: Vec<String> = text.split(',').map(|id| id.trim().to_owned()).collect();
        if panes.iter().any(String::is_empty) {
            return Err(format!(
                "The zoom must be none or pane ids separated by commas, such as feedback, batch, \
                 and \"{text}\" leaves an id out."
            ));
        }
        Ok(Self(panes))
    }

    /// The panes as [`Zooms::parse`] reads them.
    fn spelling(&self) -> String {
        match self.0.is_empty() {
            true => Self::NONE.to_owned(),
            false => self.0.join(", "),
        }
    }

    pub(crate) fn panes(&self) -> &[String] {
        &self.0
    }
}

impl Default for Zooms {
    /// The review's two panes of long text, which the side column is narrow for.
    fn default() -> Self {
        Self(vec!["feedback".into(), "batch".into()])
    }
}

impl Key {
    pub(crate) const ALL: [Key; 21] = [
        Key::Model,
        Key::Follow,
        Key::Theme,
        Key::Highlight,
        Key::Zoom,
        Key::Changes,
        Key::Depth,
        Key::Aide,
        Key::Blind,
        Key::Accent,
        Key::Motion,
        Key::Keys,
        Key::Reads,
        Key::Code,
        Key::Outside,
        Key::Folders,
        Key::Never,
        Key::Git,
        Key::GitHub,
        Key::Web,
        Key::Sites,
    ];

    pub(crate) fn group(self) -> Group {
        match self {
            Key::Code
            | Key::Outside
            | Key::Folders
            | Key::Never
            | Key::Git
            | Key::GitHub
            | Key::Web
            | Key::Sites => Group::Permissions,
            Key::Model
            | Key::Follow
            | Key::Theme
            | Key::Highlight
            | Key::Zoom
            | Key::Changes
            | Key::Depth
            | Key::Aide
            | Key::Blind
            | Key::Accent
            | Key::Motion
            | Key::Keys
            | Key::Reads => Group::Settings,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Key::Model => "model",
            Key::Follow => "follow",
            Key::Theme => "theme",
            Key::Highlight => "highlight",
            Key::Zoom => "zoom",
            Key::Changes => "changes",
            Key::Depth => "depth",
            Key::Aide => "aide",
            Key::Blind => "blind",
            Key::Accent => "accent",
            Key::Motion => "motion",
            Key::Keys => "keys",
            Key::Reads => "reads",
            Key::Code => "code",
            Key::Outside => "outside",
            Key::Folders => "folders",
            Key::Never => "never",
            Key::Git => "git",
            Key::GitHub => "github",
            Key::Web => "web",
            Key::Sites => "sites",
        }
    }

    /// The key whose name or flag is `text`.
    pub(crate) fn find(text: &str) -> Option<Self> {
        let name = text.strip_prefix("--").unwrap_or(text);
        Self::ALL.into_iter().find(|key| key.name() == name)
    }

    pub(crate) fn variable(self) -> &'static str {
        match self {
            Key::Model => "QUACK_MODEL",
            Key::Follow => "QUACK_FOLLOW",
            Key::Theme => "QUACK_THEME",
            Key::Highlight => "QUACK_HIGHLIGHT",
            Key::Zoom => "QUACK_ZOOM",
            Key::Changes => "QUACK_CHANGES",
            Key::Depth => "QUACK_DEPTH",
            Key::Aide => "QUACK_AIDE",
            Key::Blind => "QUACK_BLIND",
            Key::Accent => "QUACK_ACCENT",
            Key::Motion => "QUACK_MOTION",
            Key::Keys => "QUACK_KEYS",
            Key::Reads => "QUACK_READS",
            Key::Code => "QUACK_CODE",
            Key::Outside => "QUACK_OUTSIDE",
            Key::Folders => "QUACK_FOLDERS",
            Key::Never => "QUACK_NEVER",
            Key::Git => "QUACK_GIT",
            Key::GitHub => "QUACK_GITHUB",
            Key::Web => "QUACK_WEB",
            Key::Sites => "QUACK_SITES",
        }
    }

    /// What the setting does and the values it takes, as the config file's comment says it.
    pub(crate) fn about(self) -> &'static str {
        match self {
            Key::Model => "The model the agent runs: haiku, sonnet, opus, or a full model name.",
            Key::Follow => {
                "Where you read the code: emacs, emacs:<server name or socket>, nvim, \
                 nvim:<address>, none, or a command template with {file}, {first}, {last} and \
                 {title}."
            }
            Key::Theme => "The code pane's colours, for a dark or a light terminal: dark or light.",
            Key::Highlight => {
                "The highlight over the piece in your editor and the code pane: a colour as \
                 #rrggbb or a colour name, or face: and an Emacs face or a Neovim highlight \
                 group to inherit it."
            }
            Key::Zoom => {
                "The panes that fill the screen for as long as they have focus: pane ids \
                 separated by commas, as the review's code, plan, synopsis, feedback and batch, \
                 or none."
            }
            Key::Changes => {
                "Whether a review of a change marks the lines it changed, in your editor and the \
                 code pane, and shows the lines it removed: on or off."
            }
            Key::Depth => {
                "How deep a new review goes, which /skim, /standard and /thorough change while \
                 it runs: skim, standard or thorough."
            }
            Key::Aide => {
                "The model of the aide, the second agent that finds the code you dig into and \
                 answers /help questions: haiku, sonnet, opus, a full model name, or off for \
                 no aide, when the agent itself runs those errands."
            }
            Key::Blind => {
                "Whether a new review hides the agent's read of each piece until you have said \
                 what you make of the piece, which /blind on and /blind off change while it \
                 runs: on or off."
            }
            Key::Accent => {
                "The colour of the interface's accent, in place of the sky blue of the focused \
                 pane, the marks and the keys: a colour as #rrggbb."
            }
            Key::Motion => {
                "Whether the screen moves for a moment when the view changes, a piece newly \
                 shown glowing, the title of a changed pane lit and a finding that joins the \
                 batch celebrated: on or off."
            }
            Key::Keys => {
                "Whose habits the keys follow: emacs, with chords on Control and Meta, or vim, \
                 where a character is a key in a pane, Space begins the rarer keys and Esc \
                 leaves the input line. /help shows the keys of the one in use."
            }
            Key::Reads => {
                "Whose tools the agent reads the code with: quack, whose every read passes your \
                 permissions, or claude, Claude Code's own, which keep to the directory under \
                 review and never ask you."
            }
            Key::Code => "Whether the agent reads the code under review: allow, ask or deny.",
            Key::Outside => {
                "Whether the agent reads files outside the directory under review, such as a \
                 dependency's source: allow, ask or deny."
            }
            Key::Folders => {
                "Directories outside the one under review that the agent reads without asking: \
                 whole paths separated by commas, or none."
            }
            Key::Never => {
                "The files the agent is never given, wherever they are, also from git's history: \
                 patterns for their names separated by commas, or none."
            }
            Key::Git => "Whether the agent reads the repository's history: on or off.",
            Key::GitHub => {
                "Whether the agent reads pull requests from GitHub, with your sign-in: on or off."
            }
            Key::Web => {
                "Whether the agent asks you for pages and searches of the web, each time and one by \
                 one, or has none: ask or deny."
            }
            Key::Sites => {
                "Sites whose pages the agent opens without asking, by whole names separated by \
                 commas, or none. A site learns all that is in an address, so name only those you \
                 would trust with your code."
            }
        }
    }

    /// A value the config file shows for the setting.
    pub(crate) fn example(self) -> &'static str {
        match self {
            Key::Model => "sonnet",
            Key::Follow => "emacs",
            Key::Theme => "dark",
            Key::Highlight => "#2a3340",
            Key::Zoom => "feedback, batch",
            Key::Changes => "off",
            Key::Depth => "skim",
            Key::Aide => "off",
            Key::Blind => "on",
            Key::Accent => "#ffd700",
            Key::Motion => "off",
            Key::Keys => "vim",
            Key::Reads => "claude",
            Key::Code => "ask",
            Key::Outside => "deny",
            Key::Folders => "~/.cargo/registry/src",
            Key::Never => ".env, *.pem, secrets",
            Key::Git => "off",
            Key::GitHub => "off",
            Key::Web => "deny",
            Key::Sites => "docs.rs, doc.rust-lang.org",
        }
    }

    /// When a change made in the settings box holds.
    pub(crate) fn effect(self) -> &'static str {
        match self {
            Key::Theme | Key::Zoom | Key::Changes | Key::Accent | Key::Motion | Key::Keys => {
                "at once"
            }
            Key::Code
            | Key::Outside
            | Key::Folders
            | Key::Never
            | Key::Git
            | Key::GitHub
            | Key::Web
            | Key::Sites => "at once",
            Key::Highlight => "at once here, and in your editor when it next starts to follow",
            Key::Model | Key::Aide | Key::Follow | Key::Reads => "from the next time quack starts",
            Key::Depth | Key::Blind => "for the next new review",
        }
    }

    /// What holds when nothing gives the setting a value that can be written.
    pub(crate) fn otherwise(self) -> &'static str {
        match self {
            Key::Model => "the agent's own",
            Key::Follow => "Emacs when its server answers",
            Key::Highlight => "a shade of the theme",
            Key::Accent => "sky blue",
            Key::Theme
            | Key::Zoom
            | Key::Changes
            | Key::Depth
            | Key::Aide
            | Key::Blind
            | Key::Motion
            | Key::Keys
            | Key::Reads
            | Key::Code
            | Key::Outside
            | Key::Folders
            | Key::Never
            | Key::Git
            | Key::GitHub
            | Key::Web
            | Key::Sites => "",
        }
    }

    /// The names of every setting, as a sentence lists them.
    pub(crate) fn names() -> String {
        let names: Vec<&str> = Self::ALL.iter().map(|key| key.name()).collect();
        match names.split_last() {
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        }
    }
}

impl Settings {
    /// What the agent may reach, as the settings give it.
    pub(crate) fn permissions(&self) -> Permissions {
        Permissions {
            code: self.code.value,
            outside: self.outside.value,
            folders: self.folders.value.paths(),
            secrets: self.never.value.clone(),
            git: self.git.value,
            github: self.github.value,
            web: self.web.value,
            sites: self.sites.value.clone(),
        }
    }

    /// The value of `key` as [`Values::set`] reads it, when it has one that can be written, and
    /// where it came from.
    pub(crate) fn told(&self, key: Key) -> (Option<String>, Source) {
        fn switch(on: bool) -> Option<String> {
            Some(if on { "on" } else { "off" }.to_owned())
        }
        match key {
            Key::Model => {
                let name = self
                    .model
                    .value
                    .as_ref()
                    .map(|model| model.name().to_owned());
                (name, self.model.source)
            }
            Key::Follow => {
                let choice = self.follow.value.as_ref().map(Choice::spelling);
                (choice, self.follow.source)
            }
            Key::Theme => {
                let word = match self.theme.value {
                    Theme::Dark => "dark",
                    Theme::Light => "light",
                };
                (Some(word.into()), self.theme.source)
            }
            Key::Highlight => (self.highlight.value.spelling(), self.highlight.source),
            Key::Zoom => (Some(self.zoom.value.spelling()), self.zoom.source),
            Key::Changes => (
                switch(self.changes.value == Changes::On),
                self.changes.source,
            ),
            Key::Depth => (Some(self.depth.value.word().into()), self.depth.source),
            Key::Aide => {
                let word = match &self.aide.value {
                    Aide::Off => "off",
                    Aide::Runs(model) => model.name(),
                };
                (Some(word.to_owned()), self.aide.source)
            }
            Key::Blind => (switch(self.blind.value == Blind::On), self.blind.source),
            Key::Accent => {
                let colour = match self.accent.value {
                    Accent::Sky => None,
                    Accent::Rgb(r, g, b) => Some(Colour::Rgb(r, g, b).spelling()),
                };
                (colour, self.accent.source)
            }
            Key::Motion => (switch(self.motion.value == Motion::On), self.motion.source),
            Key::Keys => {
                let word = match self.keys.value {
                    Keys::Emacs => "emacs",
                    Keys::Vim => "vim",
                };
                (Some(word.into()), self.keys.source)
            }
            Key::Reads => {
                let word = match self.reads.value {
                    Reads::Quack => "quack",
                    Reads::Claude => "claude",
                };
                (Some(word.into()), self.reads.source)
            }
            Key::Code => (Some(word(self.code.value).into()), self.code.source),
            Key::Outside => (Some(word(self.outside.value).into()), self.outside.source),
            Key::Folders => (Some(self.folders.value.spelling()), self.folders.source),
            Key::Never => (Some(listed(self.never.value.patterns())), self.never.source),
            Key::Git => (switch(self.git.value == Switch::On), self.git.source),
            Key::GitHub => (switch(self.github.value == Switch::On), self.github.source),
            Key::Web => {
                let word = match self.web.value {
                    Consent::Asked => "ask",
                    Consent::Refused => "deny",
                };
                (Some(word.into()), self.web.source)
            }
            Key::Sites => (Some(listed(self.sites.value.names())), self.sites.source),
        }
    }
}

impl Values {
    /// Gives `key` no value.
    pub(crate) fn clear(&mut self, key: Key) {
        match key {
            Key::Model => self.model = None,
            Key::Follow => self.follow = None,
            Key::Theme => self.theme = None,
            Key::Highlight => self.highlight = None,
            Key::Zoom => self.zoom = None,
            Key::Changes => self.changes = None,
            Key::Depth => self.depth = None,
            Key::Aide => self.aide = None,
            Key::Blind => self.blind = None,
            Key::Accent => self.accent = None,
            Key::Motion => self.motion = None,
            Key::Keys => self.keys = None,
            Key::Reads => self.reads = None,
            Key::Code => self.code = None,
            Key::Outside => self.outside = None,
            Key::Folders => self.folders = None,
            Key::Never => self.never = None,
            Key::Git => self.git = None,
            Key::GitHub => self.github = None,
            Key::Web => self.web = None,
            Key::Sites => self.sites = None,
        }
    }

    /// Sets the value of `key` from its spelling, the same on the command line, in the
    /// environment and in the config file; a mistake is said in a sentence.
    pub(crate) fn set(&mut self, key: Key, text: &str) -> Result<(), String> {
        let text = text.trim();
        match key {
            Key::Model if text.is_empty() || text.contains(char::is_whitespace) => {
                return Err(format!(
                    "The model must be one name, such as haiku or sonnet, and \"{text}\" is not."
                ));
            }
            Key::Model => self.model = Some(Model::new(text)),
            Key::Aide if text.is_empty() || text.contains(char::is_whitespace) => {
                return Err(format!(
                    "The aide must be off or one model name, such as haiku, and \"{text}\" is \
                     not."
                ));
            }
            Key::Aide if text == "off" => self.aide = Some(Aide::Off),
            Key::Aide => self.aide = Some(Aide::Runs(Model::new(text))),
            Key::Follow => self.follow = Some(Choice::parse(text)?),
            Key::Theme => {
                let theme = Theme::parse(text).ok_or_else(|| {
                    format!("The theme must be dark or light, and \"{text}\" is neither.")
                })?;
                self.theme = Some(theme);
            }
            Key::Highlight => self.highlight = Some(Highlight::parse(text)?),
            Key::Zoom => self.zoom = Some(Zooms::parse(text)?),
            Key::Changes => {
                self.changes = Some(match text {
                    "on" => Changes::On,
                    "off" => Changes::Off,
                    _ => {
                        return Err(format!(
                            "The changes must be on or off, and \"{text}\" is neither."
                        ));
                    }
                });
            }
            Key::Blind => {
                self.blind = Some(match on(text, "blind")? {
                    true => Blind::On,
                    false => Blind::Off,
                })
            }
            Key::Motion => {
                self.motion = Some(match on(text, "motion")? {
                    true => Motion::On,
                    false => Motion::Off,
                });
            }
            Key::Keys => {
                self.keys = Some(match text {
                    "emacs" => Keys::Emacs,
                    "vim" => Keys::Vim,
                    _ => {
                        return Err(format!(
                            "The keys must be emacs or vim, and \"{text}\" is neither."
                        ));
                    }
                });
            }
            Key::Reads => {
                self.reads = Some(match text {
                    "quack" => Reads::Quack,
                    "claude" => Reads::Claude,
                    _ => {
                        return Err(format!(
                            "The reads must be quack or claude, and \"{text}\" is neither."
                        ));
                    }
                });
            }
            Key::Code => self.code = Some(leave(text, "code")?),
            Key::Outside => self.outside = Some(leave(text, "outside")?),
            Key::Folders => self.folders = Some(Folders::parse(text)?),
            Key::Never => {
                self.never = Some(Secrets::new(list(text))?);
            }
            Key::Web => {
                self.web = Some(match text {
                    "ask" => Consent::Asked,
                    "deny" => Consent::Refused,
                    _ => {
                        return Err(format!(
                            "The setting web must be ask or deny, and \"{text}\" is neither."
                        ));
                    }
                });
            }
            Key::Sites => self.sites = Some(Sites::new(list(text))?),
            Key::Git => self.git = Some(switched(on(text, "git")?)),
            Key::GitHub => self.github = Some(switched(on(text, "github")?)),
            Key::Accent => {
                let colour = match Highlight::parse(text) {
                    Ok(Highlight::Colour(Colour::Rgb(r, g, b))) => Some(Accent::Rgb(r, g, b)),
                    _ => None,
                };
                self.accent = Some(colour.ok_or_else(|| {
                    format!("The accent must be a colour as #rrggbb, and \"{text}\" is not.")
                })?);
            }
            Key::Depth => {
                let depth = Depth::ALL.into_iter().find(|depth| depth.word() == text);
                self.depth = Some(depth.ok_or_else(|| {
                    format!(
                        "The depth must be skim, standard or thorough, and \"{text}\" is none \
                         of them."
                    )
                })?);
            }
        }
        Ok(())
    }

    /// The values the environment gives through `read`; a variable set to nothing gives none.
    pub(crate) fn environment(read: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut values = Self::default();
        for key in Key::ALL {
            let Some(text) = read(key.variable()).filter(|text| !text.trim().is_empty()) else {
                continue;
            };
            values
                .set(key, &text)
                .map_err(|why| format!("{} cannot be used. {why}", key.variable()))?;
        }
        Ok(values)
    }
}

impl Levels {
    /// Every setting from the first level that gives it, else its default; `guess` is the theme
    /// the terminal suggests.
    pub(crate) fn settle(self, guess: Theme) -> Settings {
        let Self {
            chosen,
            flag,
            remembered,
            environment,
            file,
        } = self;
        let levels = [
            (Source::Chosen, chosen),
            (Source::Flag, flag),
            (Source::Remembered, remembered),
            (Source::Environment, environment),
            (Source::File, file),
        ];
        let standard = Permissions::default();
        Settings {
            model: settle(each(&levels, |v| v.model.clone().map(Some)), None),
            follow: settle(each(&levels, |v| v.follow.clone().map(Some)), None),
            theme: settle(each(&levels, |v| v.theme), guess),
            highlight: settle(each(&levels, |v| v.highlight.clone()), Highlight::Derived),
            zoom: settle(each(&levels, |v| v.zoom.clone()), Zooms::default()),
            changes: settle(each(&levels, |v| v.changes), Changes::default()),
            depth: settle(each(&levels, |v| v.depth), Depth::default()),
            aide: settle(each(&levels, |v| v.aide.clone()), Aide::default()),
            blind: settle(each(&levels, |v| v.blind), Blind::default()),
            accent: settle(each(&levels, |v| v.accent), Accent::default()),
            motion: settle(each(&levels, |v| v.motion), Motion::On),
            keys: settle(each(&levels, |v| v.keys), Keys::default()),
            reads: settle(each(&levels, |v| v.reads), Reads::default()),
            code: settle(each(&levels, |v| v.code), standard.code),
            outside: settle(each(&levels, |v| v.outside), standard.outside),
            folders: settle(each(&levels, |v| v.folders.clone()), Folders::default()),
            never: settle(each(&levels, |v| v.never.clone()), standard.secrets),
            git: settle(each(&levels, |v| v.git), standard.git),
            github: settle(each(&levels, |v| v.github), standard.github),
            web: settle(each(&levels, |v| v.web), standard.web),
            sites: settle(each(&levels, |v| v.sites.clone()), standard.sites),
        }
    }
}

fn word(leave: Leave) -> &'static str {
    match leave {
        Leave::Given => "allow",
        Leave::Asked => "ask",
        Leave::Refused => "deny",
    }
}

fn leave(text: &str, name: &str) -> Result<Leave, String> {
    let all = [Leave::Given, Leave::Asked, Leave::Refused];
    let found = all.into_iter().find(|leave| word(*leave) == text);
    found.ok_or_else(|| {
        format!("The setting {name} must be allow, ask or deny, and \"{text}\" is none of them.")
    })
}

/// The items of a list as the owner writes it: none, or separated by commas.
fn list(text: &str) -> Vec<String> {
    match text {
        "none" => Vec::new(),
        _ => text.split(',').map(|item| item.trim().to_owned()).collect(),
    }
}

/// A list as the owner writes it.
fn listed(items: &[String]) -> String {
    match items {
        [] => "none".into(),
        items => items.join(", "),
    }
}

fn switched(on: bool) -> Switch {
    match on {
        true => Switch::On,
        false => Switch::Off,
    }
}

/// A setting spelled on or off.
fn on(text: &str, name: &str) -> Result<bool, String> {
    match text {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!(
            "The {name} must be on or off, and \"{text}\" is neither."
        )),
    }
}

/// One setting's value at each level, in the order of precedence.
fn each<T>(
    levels: &[(Source, Values); 5],
    pick: impl Fn(&Values) -> Option<T>,
) -> [(Source, Option<T>); 5] {
    levels
        .each_ref()
        .map(|(source, values)| (*source, pick(values)))
}

/// The value of the first level that has one, else the default.
fn settle<T>(levels: [(Source, Option<T>); 5], default: T) -> Setting<T> {
    levels
        .into_iter()
        .find_map(|(source, value)| value.map(|value| Setting { value, source }))
        .unwrap_or(Setting {
            value: default,
            source: Source::Default,
        })
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Source::Chosen => "the settings box",
            Source::Flag => "the command line",
            Source::Remembered => "the session",
            Source::Environment => "the environment",
            Source::File => "the config file",
            Source::Default => "quack's default",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::follow::Server;

    /// Values that give every setting, each a spelling of its own for `level`.
    fn all(level: usize) -> Values {
        let mut values = Values::default();
        let spelled = [
            ["haiku", "sonnet", "opus", "claude-x"],
            ["none", "emacs", "nvim:/run/nvim.1.0", "emacs:other"],
            ["dark", "light", "dark", "light"],
            ["#111111", "#222222", "face:region", "navy"],
            ["none", "plan", "feedback", "plan, batch"],
            ["off", "on", "off", "on"],
            ["skim", "thorough", "standard", "skim"],
            ["off", "haiku", "sonnet", "opus"],
            ["on", "off", "on", "off"],
            ["#010203", "#040506", "#070809", "#0a0b0c"],
            ["off", "on", "off", "on"],
            ["vim", "emacs", "vim", "emacs"],
            ["claude", "quack", "claude", "quack"],
            ["ask", "deny", "allow", "ask"],
            ["deny", "allow", "ask", "deny"],
            ["/a", "none", "/b, ~/c", "/d"],
            [".env", "none", "*.pem, x", "y"],
            ["off", "on", "off", "on"],
            ["on", "off", "on", "off"],
            ["deny", "ask", "deny", "ask"],
            ["docs.rs", "none", "a.org, b.org", "c.org"],
        ];
        for (key, values_of) in Key::ALL.iter().zip(spelled) {
            values.set(*key, values_of[level]).unwrap();
        }
        values
    }

    fn levels(given: [bool; 4]) -> Levels {
        let pick = |n: usize| match given[n] {
            true => all(n),
            false => Values::default(),
        };
        Levels {
            chosen: Values::default(),
            flag: pick(0),
            remembered: pick(1),
            environment: pick(2),
            file: pick(3),
        }
    }

    #[test]
    fn each_setting_comes_from_the_most_specific_level_that_gives_it() {
        let sources = [
            Source::Flag,
            Source::Remembered,
            Source::Environment,
            Source::File,
        ];
        for (n, source) in sources.into_iter().enumerate() {
            // Every level from `n` on gives every setting; the one at `n` wins.
            let given = [0, 1, 2, 3].map(|level| level >= n);
            let settings = levels(given).settle(Theme::Light);
            let expected = all(n);
            assert_eq!(settings.model.value, expected.model, "{source:?}");
            assert_eq!(settings.follow.value, expected.follow, "{source:?}");
            assert_eq!(Some(settings.theme.value), expected.theme, "{source:?}");
            assert_eq!(Some(settings.highlight.value), expected.highlight);
            assert_eq!(Some(settings.zoom.value), expected.zoom, "{source:?}");
            assert_eq!(Some(settings.changes.value), expected.changes);
            assert_eq!(Some(settings.depth.value), expected.depth);
            assert_eq!(Some(settings.keys.value), expected.keys);
            assert_eq!(Some(settings.reads.value), expected.reads);
            assert_eq!(Some(settings.code.value), expected.code);
            assert_eq!(Some(settings.outside.value), expected.outside);
            assert_eq!(Some(settings.folders.value), expected.folders);
            assert_eq!(Some(settings.never.value), expected.never);
            assert_eq!(Some(settings.git.value), expected.git);
            assert_eq!(Some(settings.github.value), expected.github);
            assert_eq!(Some(settings.web.value), expected.web);
            assert_eq!(Some(settings.sites.value), expected.sites);
            for found in [
                settings.model.source,
                settings.follow.source,
                settings.theme.source,
                settings.highlight.source,
                settings.zoom.source,
                settings.changes.source,
                settings.depth.source,
            ] {
                assert_eq!(found, source);
            }
        }
        let settings = levels([false; 4]).settle(Theme::Light);
        assert_eq!(
            settings,
            Settings {
                model: Setting {
                    value: None,
                    source: Source::Default
                },
                follow: Setting {
                    value: None,
                    source: Source::Default
                },
                theme: Setting {
                    value: Theme::Light,
                    source: Source::Default
                },
                highlight: Setting {
                    value: Highlight::Derived,
                    source: Source::Default
                },
                zoom: Setting {
                    value: Zooms::default(),
                    source: Source::Default
                },
                changes: Setting {
                    value: Changes::On,
                    source: Source::Default
                },
                depth: Setting {
                    value: Depth::Standard,
                    source: Source::Default
                },
                aide: Setting {
                    value: Aide::default(),
                    source: Source::Default
                },
                blind: Setting {
                    value: Blind::Off,
                    source: Source::Default
                },
                accent: Setting {
                    value: Accent::Sky,
                    source: Source::Default
                },
                motion: Setting {
                    value: Motion::On,
                    source: Source::Default
                },
                keys: Setting {
                    value: Keys::Emacs,
                    source: Source::Default
                },
                reads: Setting {
                    value: Reads::Quack,
                    source: Source::Default
                },
                code: Setting {
                    value: Leave::Given,
                    source: Source::Default
                },
                outside: Setting {
                    value: Leave::Asked,
                    source: Source::Default
                },
                folders: Setting {
                    value: Folders::default(),
                    source: Source::Default
                },
                never: Setting {
                    value: Secrets::default(),
                    source: Source::Default
                },
                git: Setting {
                    value: Switch::On,
                    source: Source::Default
                },
                github: Setting {
                    value: Switch::On,
                    source: Source::Default
                },
                web: Setting {
                    value: Consent::Asked,
                    source: Source::Default
                },
                sites: Setting {
                    value: Sites::default(),
                    source: Source::Default
                },
            }
        );
    }

    #[test]
    fn a_level_that_gives_one_setting_leaves_the_others_to_the_levels_below() {
        let mut flag = Values::default();
        flag.set(Key::Theme, "light").unwrap();
        let settings = Levels {
            flag,
            file: all(3),
            ..Levels::default()
        }
        .settle(Theme::Dark);
        assert_eq!(settings.theme.source, Source::Flag);
        assert_eq!(settings.model.source, Source::File);
        assert_eq!(
            settings.follow.value,
            Some(Choice::Emacs(Server::Named("other".into())))
        );
    }

    #[test]
    fn the_environment_is_read_by_variable_and_an_empty_one_is_unset() {
        let read = |name: &str| match name {
            "QUACK_MODEL" => Some("haiku".to_owned()),
            "QUACK_THEME" => Some("  ".to_owned()),
            "QUACK_HIGHLIGHT" => Some("face:hl-line".to_owned()),
            _ => None,
        };
        let values = Values::environment(read).unwrap();
        assert_eq!(values.model, Some(Model::new("haiku")));
        assert_eq!(values.theme, None);
        assert!(matches!(values.highlight, Some(Highlight::Face(_))));
        let wrong = Values::environment(|name| (name == "QUACK_THEME").then(|| "dim".into()));
        assert_eq!(
            wrong,
            Err(
                "QUACK_THEME cannot be used. The theme must be dark or light, and \"dim\" is \
                 neither."
                    .into()
            )
        );
    }

    #[test]
    fn a_flag_names_its_key() {
        assert_eq!(Key::find("--highlight"), Some(Key::Highlight));
        assert_eq!(Key::find("theme"), Some(Key::Theme));
        assert_eq!(Key::find("--colour"), None);
        assert_eq!(
            Key::names(),
            "model, follow, theme, highlight, zoom, changes, depth, aide, blind, accent, motion, \
             keys, reads, code, outside, folders, never, git, github, web and sites"
        );
    }

    #[test]
    fn the_zoom_is_none_or_pane_ids_and_by_default_the_feedback_and_the_batch() {
        let zoom = |text: &str| {
            let mut values = Values::default();
            values.set(Key::Zoom, text).map(|()| values.zoom)
        };
        assert_eq!(zoom("none"), Ok(Some(Zooms(Vec::new()))));
        assert_eq!(
            zoom(" plan,batch "),
            Ok(Some(Zooms(vec!["plan".into(), "batch".into()])))
        );
        assert_eq!(
            zoom("plan,,batch"),
            Err(
                "The zoom must be none or pane ids separated by commas, such as feedback, batch, \
                 and \"plan,,batch\" leaves an id out."
                    .into()
            )
        );
        assert_eq!(Zooms::default().panes(), ["feedback", "batch"]);
    }

    #[test]
    fn the_permissions_are_the_settings_and_by_default_the_hosts() {
        let settings = Levels::default().settle(Theme::Dark);
        assert_eq!(settings.permissions(), Permissions::default());
        let home = std::env::home_dir().unwrap();
        let folders = Folders::parse("~/no-such-dir, /no/such").unwrap();
        assert_eq!(
            folders.paths(),
            [home.join("no-such-dir"), "/no/such".into()]
        );
        assert_eq!(folders.with(Path::new("/no/such")), Ok(folders.clone()));
        let more = folders.with(Path::new("/x")).unwrap();
        assert_eq!(more.spelling(), "~/no-such-dir, /no/such, /x");
        for wrong in ["", "src", "/a,", "/a, b"] {
            assert!(Folders::parse(wrong).is_err(), "{wrong:?}");
        }
        assert!(folders.with(Path::new("/a,b")).is_err());
    }
}
