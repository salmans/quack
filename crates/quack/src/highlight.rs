use tui::Tint;

/// How the piece is highlighted in the owner's editor and, where it can be, in the code pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Highlight {
    /// A shade quack derives from the editor's own background and foreground.
    Derived,
    Colour(Colour),
    /// Inherit this Emacs face.
    Face(Face),
}

/// A colour as the owner wrote it: `#rrggbb`, or a name for the editor to know. Only
/// [`Highlight::parse`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Colour {
    Rgb(u8, u8, u8),
    Named(String),
}

/// The name of an Emacs face: letters, digits and `-_/+.:`. Only [`Highlight::parse`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Face(String);

/// How many colours the terminal shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Depth {
    /// Any colour given as red, green and blue.
    True,
    /// The 256 indexed colours.
    Indexed,
}

const FACE: &str = "face:";

impl Highlight {
    /// A colour as `#rrggbb` or a colour name, or `face:` and an Emacs face.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let wrong = || {
            format!(
                "The highlight must be a colour as #rrggbb or a colour name, or face: and an Emacs \
                 face, and \"{text}\" is none of them."
            )
        };
        if let Some(name) = text.strip_prefix(FACE) {
            let named = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_/+.:".contains(c));
            return named
                .then(|| Self::Face(Face(name.to_owned())))
                .ok_or_else(wrong);
        }
        if let Some(hex) = text.strip_prefix('#') {
            let byte = |at: usize| {
                hex.get(at..at + 2)
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            };
            return match (hex.len(), byte(0), byte(2), byte(4)) {
                (6, Some(r), Some(g), Some(b)) => Ok(Self::Colour(Colour::Rgb(r, g, b))),
                _ => Err(wrong()),
            };
        }
        let named = text.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && text.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ');
        match named {
            true => Ok(Self::Colour(Colour::Named(text.to_owned()))),
            false => Err(wrong()),
        }
    }

    /// The code pane's shade for the span: the colour when the terminal can show it, else the
    /// theme's own.
    pub(crate) fn tint(&self, depth: Depth) -> Tint {
        match (self, depth) {
            (Self::Colour(Colour::Rgb(r, g, b)), Depth::True) => Tint::Rgb(*r, *g, *b),
            (Self::Colour(Colour::Rgb(r, g, b)), Depth::Indexed) => {
                Tint::Indexed(indexed(*r, *g, *b))
            }
            (Self::Colour(Colour::Named(_)) | Self::Derived | Self::Face(_), _) => Tint::Theme,
        }
    }
}

impl Colour {
    /// The colour as Emacs reads it.
    pub(crate) fn spelling(&self) -> String {
        match self {
            Self::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            Self::Named(name) => name.clone(),
        }
    }
}

impl Face {
    pub(crate) fn name(&self) -> &str {
        &self.0
    }
}

impl Depth {
    /// Every colour where `COLORTERM` says `truecolor` or `24bit`, else the 256.
    pub(crate) fn detect() -> Self {
        match std::env::var("COLORTERM").as_deref() {
            Ok("truecolor" | "24bit") => Self::True,
            _ => Self::Indexed,
        }
    }
}

/// The nearest of the 256 indexed colours that are fixed: the 6x6x6 cube and the 24 greys.
fn indexed(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |c: u8| (0..6).min_by_key(|&n| LEVELS[n].abs_diff(c)).unwrap_or(0);
    let distance = |(x, y, z): (u8, u8, u8)| {
        [(x, r), (y, g), (z, b)]
            .iter()
            .map(|(a, b)| u32::from(a.abs_diff(*b)).pow(2))
            .sum::<u32>()
    };
    let (lr, lg, lb) = (level(r), level(g), level(b));
    let cube = (LEVELS[lr], LEVELS[lg], LEVELS[lb]);
    let cube_index = 16 + 36 * lr + 6 * lg + lb;
    let mean = (u32::from(r) + u32::from(g) + u32::from(b)) / 3;
    let step = (mean.saturating_sub(8) / 10).min(23);
    let grey = u8::try_from(8 + 10 * step).unwrap_or(238);
    let grey_index = 232 + usize::try_from(step).unwrap_or(23);
    let index = match distance((grey, grey, grey)) < distance(cube) {
        true => grey_index,
        false => cube_index,
    };
    u8::try_from(index).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_highlight_is_a_colour_a_name_or_a_face() {
        assert_eq!(
            Highlight::parse("#2A3340"),
            Ok(Highlight::Colour(Colour::Rgb(0x2a, 0x33, 0x40)))
        );
        assert_eq!(
            Highlight::parse("dark slate gray"),
            Ok(Highlight::Colour(Colour::Named("dark slate gray".into())))
        );
        assert_eq!(
            Highlight::parse("face:hl-line"),
            Ok(Highlight::Face(Face("hl-line".into())))
        );
        for wrong in [
            "#12345", "#gg0000", "face:", "face:a b", "", "4ever", "red;",
        ] {
            assert!(Highlight::parse(wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(
            Highlight::parse("#12345"),
            Err(
                "The highlight must be a colour as #rrggbb or a colour name, or face: and an \
                 Emacs face, and \"#12345\" is none of them."
                    .into()
            )
        );
    }

    #[test]
    fn the_pane_shows_a_hex_colour_as_the_terminal_can_and_keeps_its_own_for_the_rest() {
        let hex = Highlight::parse("#303030").unwrap();
        assert_eq!(hex.tint(Depth::True), Tint::Rgb(0x30, 0x30, 0x30));
        assert_eq!(hex.tint(Depth::Indexed), Tint::Indexed(236));
        let blue = Highlight::parse("#005f87").unwrap();
        assert_eq!(blue.tint(Depth::Indexed), Tint::Indexed(24));
        for theirs in ["navy", "face:region"] {
            let highlight = Highlight::parse(theirs).unwrap();
            assert_eq!(highlight.tint(Depth::True), Tint::Theme);
        }
        assert_eq!(Highlight::Derived.tint(Depth::True), Tint::Theme);
    }
}
