//! The owner's standing settings and the one order in which they are settled. Each setting is
//! taken from the first of these that gives it, most specific first:
//!
//! 1. the command-line flag (`--model`, `--follow`, `--theme`, `--highlight`, `--zoom`,
//!    `--changes`, `--depth`, `--aide`);
//! 2. what is remembered with the session, on resume (the model and the follow choice only: the
//!    theme, the highlight, the zoom and the marks on changes belong to the terminal and the
//!    editor, not to the session);
//! 3. the environment variable (`QUACK_MODEL`, `QUACK_FOLLOW`, `QUACK_THEME`, `QUACK_HIGHLIGHT`,
//!    `QUACK_ZOOM`, `QUACK_CHANGES`, `QUACK_DEPTH`, `QUACK_AIDE`);
//! 4. the config file, `<config>/quack/config.toml`;
//! 5. the built-in default: the agent's own model, Emacs when its server answers, the theme
//!    `COLORFGBG` suggests, a highlight derived from the editor's own colours, a zoom on the
//!    feedback and the batch panes, and marks on what a change under review altered.

use std::fmt;

use agent::Model;
use tui::Theme;

use crate::follow::Choice;
use crate::highlight::Highlight;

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
}

/// Where a setting in force came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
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
#[derive(Debug, Default)]
pub(crate) struct Levels {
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
    pub(crate) const ALL: [Key; 8] = [
        Key::Model,
        Key::Follow,
        Key::Theme,
        Key::Highlight,
        Key::Zoom,
        Key::Changes,
        Key::Depth,
        Key::Aide,
    ];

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
        }
    }

    /// What the setting does and the values it takes, as the config file's comment says it.
    pub(crate) fn about(self) -> &'static str {
        match self {
            Key::Model => "The model the agent runs: haiku, sonnet, opus, or a full model name.",
            Key::Follow => {
                "Where you read the code: emacs, emacs:<server name or socket>, none, or a \
                 command template with {file}, {first}, {last} and {title}."
            }
            Key::Theme => "The code pane's colours, for a dark or a light terminal: dark or light.",
            Key::Highlight => {
                "The highlight over the piece in Emacs and the code pane: a colour as #rrggbb or a \
                 colour name, or face:<emacs face> to inherit that face."
            }
            Key::Zoom => {
                "The panes that fill the screen for as long as they have focus: pane ids \
                 separated by commas, as the review's code, plan, synopsis, feedback and batch, \
                 or none."
            }
            Key::Changes => {
                "Whether a review of a change marks the lines it changed, in Emacs and the code \
                 pane, and shows the lines it removed: on or off."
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

impl Values {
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
            flag,
            remembered,
            environment,
            file,
        } = self;
        let levels = [
            (Source::Flag, flag),
            (Source::Remembered, remembered),
            (Source::Environment, environment),
            (Source::File, file),
        ];
        Settings {
            model: settle(each(&levels, |v| v.model.clone().map(Some)), None),
            follow: settle(each(&levels, |v| v.follow.clone().map(Some)), None),
            theme: settle(each(&levels, |v| v.theme), guess),
            highlight: settle(each(&levels, |v| v.highlight.clone()), Highlight::Derived),
            zoom: settle(each(&levels, |v| v.zoom.clone()), Zooms::default()),
            changes: settle(each(&levels, |v| v.changes), Changes::default()),
            depth: settle(each(&levels, |v| v.depth), Depth::default()),
            aide: settle(each(&levels, |v| v.aide.clone()), Aide::default()),
        }
    }
}

/// One setting's value at each level, in the order of precedence.
fn each<T>(
    levels: &[(Source, Values); 4],
    pick: impl Fn(&Values) -> Option<T>,
) -> [(Source, Option<T>); 4] {
    levels
        .each_ref()
        .map(|(source, values)| (*source, pick(values)))
}

/// The value of the first level that has one, else the default.
fn settle<T>(levels: [(Source, Option<T>); 4], default: T) -> Setting<T> {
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
            ["none", "emacs", "emacs:work", "emacs:other"],
            ["dark", "light", "dark", "light"],
            ["#111111", "#222222", "face:region", "navy"],
            ["none", "plan", "feedback", "plan, batch"],
            ["off", "on", "off", "on"],
            ["skim", "thorough", "standard", "skim"],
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
            "model, follow, theme, highlight, zoom, changes, depth and aide"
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
}
