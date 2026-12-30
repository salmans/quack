//! The standing settings while a session runs: what each level gives, what the owner turned in
//! the settings box, and the box's rows.

use std::path::PathBuf;

use tui::{Colour, Depth, Dial, Duck, Look, Swatch, Takes, Theme};

use crate::config;
use crate::settings::{Group, Key, Levels, Settings, Source, Values};

/// What the terminal can show, which no setting changes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Terminal {
    pub(crate) colour: Colour,
    pub(crate) depth: Depth,
    pub(crate) duck: Duck,
}

/// The settings in force and where a change of one is kept.
#[derive(Debug)]
pub(crate) struct Standing {
    pub(crate) levels: Levels,
    /// The config file.
    pub(crate) file: PathBuf,
    /// The theme the terminal suggests.
    pub(crate) guess: Theme,
    pub(crate) terminal: Terminal,
}

impl Standing {
    pub(crate) fn settings(&self) -> Settings {
        self.levels.clone().settle(self.guess)
    }

    pub(crate) fn look(&self, settings: &Settings) -> Look {
        let Terminal {
            colour,
            depth,
            duck,
        } = self.terminal;
        Look {
            theme: settings.theme.value,
            colour,
            depth,
            tint: settings.highlight.value.tint(depth),
            duck,
            accent: settings.accent.value.tint(depth),
            motion: settings.motion.value,
        }
    }

    /// The look were `key` given this value, which is not kept.
    pub(crate) fn trying(&self, key: Key, text: &str) -> Result<Look, String> {
        let mut levels = self.levels.clone();
        levels.chosen.set(key, text)?;
        Ok(self.look(&levels.settle(self.guess)))
    }

    /// Gives `key` this value from now on, or with none its default, in the config file and in
    /// this session, and says what came of it.
    pub(crate) async fn keep(&mut self, key: Key, text: Option<&str>) -> Result<String, String> {
        let mut file = self.levels.file.clone();
        let mut chosen = self.levels.chosen.clone();
        file.clear(key);
        chosen.clear(key);
        if let Some(text) = text {
            file.set(key, text)?;
            chosen.set(key, text)?;
        }
        config::keep(&self.file, key, text).await?;
        self.levels.file = file;
        self.levels.chosen = chosen;
        let next = Levels {
            chosen: Values::default(),
            flag: Values::default(),
            ..self.levels.clone()
        };
        let source = next.settle(self.guess).told(key).1;
        let name = key.name();
        Ok(match (source, text) {
            (Source::Environment | Source::Remembered, _) => {
                format!("Saved, but {source} also gives {name} and comes first at a start.")
            }
            (_, None) => format!("The config file no longer gives {name}."),
            (_, Some(_)) => format!("Saved in the config file. It holds {}.", key.effect()),
        })
    }

    /// The rows of the box of this group.
    pub(crate) fn dials(&self, group: Group) -> Vec<Dial> {
        let settings = self.settings();
        let dial = |key: Key| {
            let (value, source) = settings.told(key);
            Dial {
                name: key.name().into(),
                value,
                otherwise: key.otherwise().into(),
                source: source.to_string(),
                about: format!("{} A change holds {}.", key.about(), key.effect()),
                takes: self.takes(key, &settings),
            }
        };
        let shown = Key::ALL.into_iter().filter(|key| key.group() == group);
        shown.map(dial).collect()
    }

    fn takes(&self, key: Key, settings: &Settings) -> Takes {
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        let look = self.look(settings);
        match key {
            Key::Model => Takes::Text(words(&["haiku", "sonnet", "opus"])),
            Key::Aide => Takes::Text(words(&["haiku", "sonnet", "opus", "off"])),
            Key::Follow => Takes::Text(words(&["emacs", "nvim", "none"])),
            Key::Keys => Takes::Word(words(&["emacs", "vim"])),
            Key::Zoom => Takes::Text(words(&["feedback, batch", "feedback", "batch", "none"])),
            Key::Theme => Takes::Word(words(&["dark", "light"])),
            Key::Depth => Takes::Word(words(&["skim", "standard", "thorough"])),
            Key::Reads => Takes::Word(words(&["quack", "claude"])),
            Key::Code | Key::Outside => Takes::Word(words(&["allow", "ask", "deny"])),
            Key::Folders => Takes::Text(words(&["none", "~/.cargo/registry/src"])),
            Key::Never => Takes::Text(words(&[".env, *.pem", "none"])),
            Key::Web => Takes::Word(words(&["ask", "deny"])),
            Key::Sites => Takes::Text(words(&["none", "docs.rs, doc.rust-lang.org"])),
            Key::Changes | Key::Blind | Key::Motion | Key::Git | Key::GitHub => {
                Takes::Word(words(&["on", "off"]))
            }
            Key::Highlight => Takes::Colour {
                now: look.tint,
                palette: self.palette(key, look.theme),
            },
            Key::Accent => Takes::Colour {
                now: look.accent,
                palette: self.palette(key, look.theme),
            },
        }
    }

    /// The colours offered for `key`: twelve hues at three strengths, strong enough to read as
    /// text for the accent, and faint enough to read the code over for the highlight.
    fn palette(&self, key: Key, theme: Theme) -> Vec<Swatch> {
        let (saturation, strengths) = match (key, theme) {
            (Key::Highlight, Theme::Dark) => (0.45, [0.16, 0.22, 0.28]),
            (Key::Highlight, Theme::Light) => (0.75, [0.93, 0.88, 0.82]),
            (_, Theme::Dark) => (0.95, [0.75, 0.62, 0.50]),
            (_, Theme::Light) => (0.90, [0.48, 0.38, 0.28]),
        };
        let shades = strengths
            .into_iter()
            .flat_map(|strength| (0..12u8).map(move |n| (f32::from(n) * 30.0, strength)));
        shades
            .filter_map(|(hue, strength)| {
                let (r, g, b) = rgb(hue, saturation, strength);
                let text = format!("#{r:02x}{g:02x}{b:02x}");
                let look = self.trying(key, &text).ok()?;
                let tint = match key {
                    Key::Highlight => look.tint,
                    _ => look.accent,
                };
                Some(Swatch { text, tint })
            })
            .collect()
    }
}

/// The colour of a hue in degrees, a saturation and a lightness, both from 0 to 1.
fn rgb(hue: f32, saturation: f32, lightness: f32) -> (u8, u8, u8) {
    let reach = saturation * lightness.min(1.0 - lightness);
    let channel = |offset: f32| {
        let k = (offset + hue / 30.0) % 12.0;
        let level = lightness - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        // The clamp keeps the level inside a byte.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = (level.clamp(0.0, 1.0) * 255.0).round() as u8;
        byte
    };
    (channel(0.0), channel(8.0), channel(4.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tui::Tint;

    fn standing(file: PathBuf) -> Standing {
        Standing {
            levels: Levels::default(),
            file,
            guess: Theme::Dark,
            terminal: Terminal {
                depth: Depth::True,
                ..Terminal::default()
            },
        }
    }

    #[test]
    fn a_hue_becomes_its_colour() {
        assert_eq!(rgb(0.0, 1.0, 0.5), (255, 0, 0));
        assert_eq!(rgb(120.0, 1.0, 0.5), (0, 255, 0));
        assert_eq!(rgb(240.0, 1.0, 0.5), (0, 0, 255));
        assert_eq!(rgb(60.0, 0.0, 0.5), (128, 128, 128));
    }

    #[tokio::test]
    async fn a_setting_kept_is_in_force_at_once_and_in_the_file_and_unset_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quack").join("config.toml");
        let mut standing = standing(path.clone());
        let said = standing.keep(Key::Accent, Some("#ffd700")).await.unwrap();
        assert_eq!(said, "Saved in the config file. It holds at once.");
        let settings = standing.settings();
        assert_eq!(standing.look(&settings).accent, Tint::Rgb(255, 215, 0));
        let read = config::read(&path).await.unwrap();
        assert_eq!(read, standing.levels.file);
        standing.keep(Key::Accent, None).await.unwrap();
        assert_eq!(config::read(&path).await.unwrap(), Values::default());
        let settings = standing.settings();
        assert_eq!(standing.look(&settings).accent, Tint::Theme);
    }

    #[tokio::test]
    async fn a_value_that_is_wrong_changes_nothing_and_one_overruled_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut standing = standing(path.clone());
        let wrong = standing.keep(Key::Accent, Some("mauve")).await;
        assert_eq!(
            wrong.unwrap_err(),
            "The accent must be a colour as #rrggbb, and \"mauve\" is not."
        );
        assert!(!path.exists());
        standing
            .levels
            .environment
            .set(Key::Theme, "light")
            .unwrap();
        let said = standing.keep(Key::Theme, Some("dark")).await.unwrap();
        assert!(said.contains("the environment also gives theme"), "{said}");
        assert_eq!(standing.settings().theme.value, Theme::Dark);
    }

    #[test]
    fn every_value_offered_is_one_its_setting_takes() {
        let standing = standing(PathBuf::new());
        let dials = [Group::Settings, Group::Permissions].map(|group| standing.dials(group));
        let dials: Vec<Dial> = dials.into_iter().flatten().collect();
        assert_eq!(dials.len(), Key::ALL.len());
        for dial in dials {
            let key = Key::find(&dial.name).unwrap();
            let offered = match dial.takes {
                Takes::Word(offered) | Takes::Text(offered) => offered,
                Takes::Colour { palette, .. } => {
                    assert_eq!(palette.len(), 36);
                    palette.into_iter().map(|swatch| swatch.text).collect()
                }
            };
            for text in offered {
                let mut values = Values::default();
                values.set(key, &text).unwrap();
                let levels = Levels {
                    file: values,
                    ..Levels::default()
                };
                let (value, source) = levels.settle(Theme::Dark).told(key);
                assert_eq!((value, source), (Some(text), Source::File));
            }
        }
    }
}
