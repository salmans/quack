//! How deep a review goes: how many places it stops at, and how much is written of each.

/// How deep the review goes. One where nobody said is thorough, as every review was before depths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Depth {
    Skim,
    Standard,
    #[default]
    Thorough,
}

impl Depth {
    /// The word the owner types, which is also the command that chooses it.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Depth::Skim => "skim",
            Depth::Standard => "standard",
            Depth::Thorough => "thorough",
        }
    }

    /// The depth as a sentence names it: "a skim".
    pub(crate) fn a(self) -> &'static str {
        match self {
            Depth::Skim => "a skim",
            Depth::Standard => "a standard review",
            Depth::Thorough => "a thorough review",
        }
    }

    /// The most places a plan may count, when the depth bounds them.
    pub(crate) fn cap(self) -> Option<u32> {
        match self {
            Depth::Skim => Some(12),
            Depth::Standard => Some(30),
            Depth::Thorough => None,
        }
    }

    /// How many places it stops at, in quarters of a thorough review's.
    fn share(self) -> u32 {
        match self {
            Depth::Skim => 1,
            Depth::Standard => 2,
            Depth::Thorough => 4,
        }
    }

    /// Where it stands among the depths, from 1 for the lightest, and how many there are.
    pub(crate) fn level(self) -> (u32, u32) {
        let level = match self {
            Depth::Skim => 1,
            Depth::Standard => 2,
            Depth::Thorough => 3,
        };
        (level, 3)
    }

    pub(crate) fn lighter(self) -> Option<Depth> {
        match self {
            Depth::Skim => None,
            Depth::Standard => Some(Depth::Skim),
            Depth::Thorough => Some(Depth::Standard),
        }
    }

    pub(crate) fn deeper(self) -> Option<Depth> {
        match self {
            Depth::Skim => Some(Depth::Standard),
            Depth::Standard => Some(Depth::Thorough),
            Depth::Thorough => None,
        }
    }

    /// What the agent writes of a piece at this depth.
    pub(crate) fn writing(self) -> &'static str {
        match self {
            Depth::Skim => {
                "At a skim, write the ◆ line and at most one more marked line of a piece, with \
                 no fold unless the owner asks, and give only concerns and recommendations in \
                 your read."
            }
            Depth::Standard => {
                "At a standard review, write the marked lines of a piece and keep the rest in \
                 folds."
            }
            Depth::Thorough => {
                "At a thorough review, also say in a fold what each piece assumes and where it \
                 could fail."
            }
        }
    }
}

/// A section still to be walked, as a change of depth weighs it.
pub(crate) struct Left {
    /// Its index across the plan.
    pub(crate) section: u32,
    /// The places the plan counted in it.
    pub(crate) planned: u32,
    /// The pieces of it already shown.
    pub(crate) shown: u32,
}

/// The places each section still to be walked has room for, after the owner changed the depth
/// during the walk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Room(Vec<(u32, u32)>);

impl Room {
    /// The room `to` leaves in the sections left of a plan made at `from`: the places not yet
    /// shown scaled together, the whole kept nearest to the scale, beside those shown.
    pub(crate) fn scale(left: &[Left], from: Depth, to: Depth) -> Self {
        let (times, over) = (u64::from(to.share()), u64::from(from.share()));
        let scaled = |left: &Left| u64::from(left.planned.saturating_sub(left.shown)) * times;
        let whole: u64 = left.iter().map(scaled).sum();
        let target = ((whole + over / 2) / over).max(u64::from(whole > 0));
        let mut places: Vec<u64> = left.iter().map(|l| scaled(l) / over).collect();
        let mut spare = target.saturating_sub(places.iter().sum());
        let mut order: Vec<usize> = (0..left.len()).collect();
        order.sort_by_key(|&n| std::cmp::Reverse(scaled(&left[n]) % over));
        for n in order {
            if spare == 0 {
                break;
            }
            places[n] += 1;
            spare -= 1;
        }
        let room = left.iter().zip(places).map(|(l, places)| {
            let places = u32::try_from(places).unwrap_or(u32::MAX);
            (l.section, l.shown.saturating_add(places))
        });
        Self(room.collect())
    }

    /// The room as given, by the index of each section.
    pub(crate) fn given(room: Vec<(u32, u32)>) -> Self {
        Self(room)
    }

    /// The places the section at this index has room for, when it was still to be walked.
    pub(crate) fn of(&self, section: u32) -> Option<u32> {
        let found = self.0.iter().find(|(index, _)| *index == section);
        found.map(|(_, places)| *places)
    }

    pub(crate) fn total(&self) -> u32 {
        self.0.iter().map(|(_, places)| places).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(planned: &[u32]) -> Vec<Left> {
        let sections = (0..).zip(planned);
        sections
            .map(|(section, planned)| Left {
                section,
                planned: *planned,
                shown: 0,
            })
            .collect()
    }

    fn places(room: &Room) -> Vec<u32> {
        room.0.iter().map(|(_, places)| *places).collect()
    }

    #[test]
    fn a_skim_keeps_a_quarter_of_a_thorough_plans_places_where_they_are_densest() {
        let room = Room::scale(&left(&[8, 2, 5, 1]), Depth::Thorough, Depth::Skim);
        assert_eq!(places(&room), [2, 1, 1, 0]);
        assert_eq!(room.total(), 4);
        assert_eq!(room.of(2), Some(1));
        assert_eq!(room.of(9), None);
    }

    #[test]
    fn a_deeper_review_gives_more_room_than_the_plan_counted() {
        let room = Room::scale(&left(&[3, 1]), Depth::Skim, Depth::Standard);
        assert_eq!(places(&room), [6, 2]);
        let same = Room::scale(&left(&[3, 1]), Depth::Standard, Depth::Standard);
        assert_eq!(places(&same), [3, 1]);
    }

    #[test]
    fn what_is_left_keeps_one_place_and_a_section_what_it_has_shown() {
        let room = Room::scale(&left(&[1]), Depth::Thorough, Depth::Skim);
        assert_eq!(places(&room), [1]);
        let mut shown = left(&[4, 4]);
        shown[0].shown = 3;
        let room = Room::scale(&shown, Depth::Thorough, Depth::Skim);
        assert_eq!(places(&room), [3, 1]);
        assert_eq!(Room::scale(&[], Depth::Thorough, Depth::Skim).total(), 0);
    }

    #[test]
    fn each_depth_is_lighter_than_the_next() {
        for depth in [Depth::Skim, Depth::Standard, Depth::Thorough] {
            assert_eq!(
                depth.lighter().and_then(Depth::deeper),
                depth.lighter().map(|_| depth)
            );
        }
        assert_eq!(Depth::Skim.cap(), Some(12));
        assert_eq!(Depth::Thorough.cap(), None);
    }
}
