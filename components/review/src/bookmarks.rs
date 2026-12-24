//! The owner's bookmarks: lines of the code they set aside to come back to, kept in the order
//! they were set, and the pane that lists them.

use crate::bindings::exports::quack::skill::session::{Effect, Way};
use crate::bindings::quack::skill::view::Tone;
use crate::bindings::quack::walk::walker::Reference;
use crate::inner::Inner;
use crate::pick::{Listing, Verb};
use crate::refusal::Refusal;
use crate::review::Review;
use crate::text::Ordinal;
use crate::view::{self, Spot};
use kit::types::Span;

/// Lines the owner bookmarked, with the title of what the code pane showed when they did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bookmark {
    pub(crate) span: Span,
    pub(crate) from: String,
}

/// The bookmarks, in the order they were set.
#[derive(Debug, Default)]
pub(crate) struct Bookmarks(Vec<Bookmark>);

/// What bookmarking lines came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Toggled {
    /// The lines are a bookmark now, with this number.
    Set(Ordinal),
    /// This many bookmarks on the lines were taken off.
    Removed(usize),
}

impl Bookmarks {
    /// Takes off every bookmark that shares a line with the span, or bookmarks it when none does.
    pub(crate) fn toggle(&mut self, span: Span, from: String) -> Toggled {
        let before = self.0.len();
        let meets = |held: &Span| {
            held.path == span.path && held.first <= span.last && span.first <= held.last
        };
        self.0.retain(|bookmark| !meets(&bookmark.span));
        match before - self.0.len() {
            0 => {
                self.0.push(Bookmark { span, from });
                Toggled::Set(Ordinal::of(narrow(before)))
            }
            removed => Toggled::Removed(removed),
        }
    }

    fn remove(&mut self, bookmark: &Bookmark) {
        self.0.retain(|held| held != bookmark);
    }

    fn all(&self) -> Vec<Bookmark> {
        self.0.clone()
    }

    /// The first line of each bookmark in the file at `path`, in the file's order.
    pub(crate) fn of(&self, path: &str) -> Vec<u32> {
        let own = self.0.iter().filter(|bookmark| bookmark.span.path == path);
        let mut lines: Vec<u32> = own.map(|bookmark| bookmark.span.first).collect();
        lines.sort_unstable();
        lines
    }
}

fn narrow(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// A bookmark as its pane lists it: its number, and whether the code pane shows its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    number: Ordinal,
    bookmark: Bookmark,
    on_screen: bool,
}

impl Listed {
    fn every(inner: &impl Inner) -> Vec<Self> {
        let spot = Spot::read(inner);
        let shown = spot.on_screen();
        let all = inner.bookmarks(|bookmarks| bookmarks.all());
        let listed = (0..).zip(all).map(|(index, bookmark)| Self {
            number: Ordinal::of(index),
            on_screen: shown == Some(&bookmark.span),
            bookmark,
        });
        listed.collect()
    }

    /// The bookmark as a reference to lay over the screen.
    pub(crate) fn reference(&self) -> Reference {
        Reference {
            span: self.bookmark.span.clone(),
            title: format!("bookmark {}", self.number),
        }
    }

    pub(crate) fn on_screen(&self) -> bool {
        self.on_screen
    }
}

/// Whether these lines are a bookmark's.
pub(crate) fn holds(inner: &impl Inner, span: &Span) -> bool {
    inner.bookmarks(|bookmarks| bookmarks.0.iter().any(|held| held.span == *span))
}

/// The bookmark the owner goes to with this pick of the bookmarks pane, if it is one that goes.
pub(crate) fn picked(inner: &impl Inner, item: &str, verb: &str) -> Option<Listed> {
    let found = Listed::every(inner).into_iter();
    let mut found = found.filter(|listed| Marks::id(listed) == item);
    found.next().filter(|_| verb == MarkVerb::Go.name())
}

/// The bookmark after or before the one on screen, around the ends; the first or the last when
/// none is on screen.
pub(crate) fn toward(inner: &impl Inner, way: Way) -> Result<Listed, Refusal> {
    let mut all = Listed::every(inner);
    let count = all.len();
    if count == 0 {
        return Err(Refusal::NoBookmarks);
    }
    let here = all.iter().position(Listed::on_screen);
    let next = match (here, way) {
        (Some(here), Way::Next) => (here + 1) % count,
        (Some(here), Way::Previous) => (here + count - 1) % count,
        (None, Way::Next) => 0,
        (None, Way::Previous) => count - 1,
    };
    Ok(all.swap_remove(next))
}

/// The bookmarks pane.
pub(crate) struct Marks;

/// What the owner may do to a bookmark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkVerb {
    /// Shows its lines, laid over what the code pane shows.
    Go,
    Remove,
}

impl Verb for MarkVerb {
    fn name(&self) -> &'static str {
        match self {
            Self::Go => "go",
            Self::Remove => "remove",
        }
    }
}

impl Listing for Marks {
    const PANE: &'static str = "marks";
    const TITLE: &'static str = "Bookmarks";
    type Subject = Listed;
    type Verb = MarkVerb;

    fn subjects(inner: &impl Inner) -> Vec<Listed> {
        Listed::every(inner)
    }

    fn tally(listed: &[Listed]) -> String {
        listed.len().to_string()
    }

    fn id(listed: &Listed) -> String {
        listed.number.to_string()
    }

    fn label(listed: &Listed) -> String {
        format!("{}. {}", listed.number, view::place(&listed.bookmark.span))
    }

    fn detail(listed: &Listed) -> Vec<String> {
        match listed.bookmark.from.as_str() {
            "" => Vec::new(),
            from => vec![format!("Set at \"{from}\".")],
        }
    }

    fn tone(listed: &Listed) -> Tone {
        match listed.on_screen {
            true => Tone::Pending,
            false => Tone::Plain,
        }
    }

    fn depth(_: &Listed) -> u8 {
        0
    }

    fn offers(_: &Listed) -> Vec<MarkVerb> {
        vec![MarkVerb::Go, MarkVerb::Remove]
    }

    // Going lays the lines over the screen in `review::go`, which may wait; here it is told.
    fn apply(
        verb: MarkVerb,
        listed: Listed,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        match verb {
            MarkVerb::Go => Ok(review.hopped(inner)),
            MarkVerb::Remove => {
                inner.bookmarks(|bookmarks| bookmarks.remove(&listed.bookmark));
                Ok(Vec::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, span};
    use crate::inner::Flagged;

    fn set(fake: &Fake, path: &str, first: u32, last: u32) -> Toggled {
        fake.bookmarks(|bookmarks| bookmarks.toggle(span(path, first, last), "the fold".into()))
    }

    #[test]
    fn bookmarking_lines_sets_one_and_again_on_a_line_of_it_takes_it_off() {
        let fake = Fake::walking();
        assert_eq!(set(&fake, "a.rs", 4, 6), Toggled::Set(Ordinal::of(0)));
        assert_eq!(set(&fake, "b.rs", 2, 2), Toggled::Set(Ordinal::of(1)));
        assert_eq!(set(&fake, "a.rs", 9, 9), Toggled::Set(Ordinal::of(2)));
        assert_eq!(fake.bookmarks(|bookmarks| bookmarks.of("a.rs")), [4, 9]);
        assert_eq!(set(&fake, "a.rs", 5, 5), Toggled::Removed(1));
        assert_eq!(fake.bookmarks(|bookmarks| bookmarks.of("a.rs")), [9]);
    }

    #[test]
    fn the_way_through_the_bookmarks_goes_around_from_the_one_on_screen() {
        let fake = Fake::walking().shown(4, 9);
        assert_eq!(toward(&fake, Way::Next), Err(Refusal::NoBookmarks));
        set(&fake, "b.rs", 1, 3);
        set(&fake, "c.rs", 2, 6);
        let path = |fake: &Fake, way| toward(fake, way).map(|to| to.reference().span.path);
        assert_eq!(path(&fake, Way::Next), Ok("b.rs".into()));
        assert_eq!(path(&fake, Way::Previous), Ok("c.rs".into()));
        let fake = fake.dug("c.rs", 2, 6, "bookmark 2");
        assert_eq!(path(&fake, Way::Next), Ok("b.rs".into()));
        assert_eq!(path(&fake, Way::Previous), Ok("b.rs".into()));
    }

    #[test]
    fn the_pane_lists_each_bookmark_by_number_with_where_it_was_set() {
        let fake = Fake::walking().shown(4, 9);
        set(&fake, "b.rs", 1, 3);
        set(&fake, "a.rs", 4, 9);
        let listed = Marks::subjects(&fake);
        assert_eq!(Marks::label(&listed[0]), "1. b.rs:1-3");
        assert_eq!(Marks::detail(&listed[0]), ["Set at \"the fold\"."]);
        assert_eq!(Marks::tone(&listed[1]), Tone::Pending);
        assert_eq!(Marks::tally(&listed), "2");
        assert!(picked(&fake, "2", "go").is_some());
        assert!(picked(&fake, "2", "remove").is_none());
        assert!(picked(&fake, "3", "go").is_none());
    }
}
