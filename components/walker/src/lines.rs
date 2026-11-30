use std::num::NonZeroU32;

use crate::bindings::exports::quack::walk::walker::Refusal;
use crate::bindings::quack::workspace::files::Span;

/// The most lines a piece or a reference may span.
const LONGEST: u32 = 80;

/// Lines `first` through `last` of a file, known to lie within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Site {
    first: u32,
    last: u32,
}

impl Site {
    pub(crate) fn within(first: u32, last: u32, lines: NonZeroU32) -> Result<Self, Refusal> {
        if 1 <= first && first <= last && last <= lines.get() {
            Ok(Self { first, last })
        } else {
            Err(Refusal::OutOfRange(lines.get()))
        }
    }

    /// The site, when it is short enough to put in front of the owner at once.
    pub(crate) fn sized(self) -> Result<Self, Refusal> {
        match self.length() {
            length if length > LONGEST => Err(Refusal::TooLong(LONGEST)),
            _ => Ok(self),
        }
    }

    fn length(self) -> u32 {
        self.last - self.first + 1
    }

    pub(crate) fn span(self, path: &str) -> Span {
        Span {
            path: path.to_owned(),
            first: self.first,
            last: self.last,
        }
    }

    fn overlap(self, other: Self) -> u32 {
        let first = self.first.max(other.first);
        let last = self.last.min(other.last);
        if first <= last { last - first + 1 } else { 0 }
    }

    fn touches(self, other: Self) -> bool {
        self.first <= other.last.saturating_add(1) && other.first <= self.last.saturating_add(1)
    }

    fn join(self, other: Self) -> Self {
        Self {
            first: self.first.min(other.first),
            last: self.last.max(other.last),
        }
    }
}

/// A set of lines, held as sites that neither overlap nor touch, in order.
#[derive(Debug, Default)]
pub(crate) struct Lines(Vec<Site>);

impl Lines {
    pub(crate) fn add(&mut self, site: Site) {
        let (touching, mut apart): (Vec<Site>, Vec<Site>) =
            self.0.drain(..).partition(|s| s.touches(site));
        apart.push(touching.into_iter().fold(site, Site::join));
        apart.sort_by_key(|s| s.first);
        self.0 = apart;
    }

    pub(crate) fn count(&self) -> u32 {
        self.0.iter().map(|s| s.length()).sum()
    }

    /// How many lines this set shares with `other`.
    pub(crate) fn overlap(&self, other: &Self) -> u32 {
        self.0
            .iter()
            .flat_map(|a| other.0.iter().map(|b| a.overlap(*b)))
            .sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(first: u32, last: u32) -> Site {
        Site { first, last }
    }

    fn lines(sites: &[(u32, u32)]) -> Lines {
        let mut lines = Lines::default();
        for &(first, last) in sites {
            lines.add(site(first, last));
        }
        lines
    }

    #[test]
    fn site_must_lie_within_the_file() {
        let ten = NonZeroU32::new(10).unwrap();
        assert_eq!(Site::within(1, 10, ten), Ok(site(1, 10)));
        assert_eq!(Site::within(0, 3, ten), Err(Refusal::OutOfRange(10)));
        assert_eq!(Site::within(4, 3, ten), Err(Refusal::OutOfRange(10)));
        assert_eq!(Site::within(9, 11, ten), Err(Refusal::OutOfRange(10)));
    }

    #[test]
    fn a_site_of_eighty_lines_is_sized_and_one_more_is_too_long() {
        assert_eq!(site(1, 80).sized(), Ok(site(1, 80)));
        assert_eq!(site(1, 81).sized(), Err(Refusal::TooLong(80)));
    }

    #[test]
    fn overlapping_sites_count_once() {
        assert_eq!(lines(&[(1, 5), (3, 8)]).count(), 8);
    }

    #[test]
    fn adjacent_sites_merge() {
        assert_eq!(lines(&[(1, 5), (6, 8)]).0, vec![site(1, 8)]);
    }

    #[test]
    fn a_site_bridging_two_merges_all_three() {
        assert_eq!(lines(&[(1, 2), (8, 9), (3, 7)]).0, vec![site(1, 9)]);
    }

    #[test]
    fn apart_sites_stay_apart_in_order() {
        assert_eq!(lines(&[(8, 9), (1, 2)]).0, vec![site(1, 2), site(8, 9)]);
    }

    #[test]
    fn overlap_counts_shared_lines() {
        assert_eq!(lines(&[(1, 5), (10, 12)]).overlap(&lines(&[(4, 11)])), 4);
    }
}
