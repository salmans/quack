use crate::bindings::exports::quack::feedback::reads::{Kind, State};
use crate::valid::Text;

/// What an observation is and where it stands; only a proposal can go to the batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stand {
    Remark(Remark, Heard),
    Proposal(Proposal, Course),
}

/// The kinds of observation that propose no change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Remark {
    Concern,
    Question,
    Strength,
    Nit,
}

/// Where a concern, a question, a strength or a nit stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Standing,
    Dismissed(Option<Text>),
}

/// The kinds of observation that propose a change to the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Proposal {
    Recommendation,
    CommentFix,
}

impl From<Proposal> for Kind {
    fn from(proposal: Proposal) -> Self {
        match proposal {
            Proposal::Recommendation => Self::Recommendation,
            Proposal::CommentFix => Self::CommentFix,
        }
    }
}

/// Where a proposal stands on its way to the batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Course {
    Standing,
    Confirmed,
    /// Recorded as the finding with this number.
    Recorded(u32),
    Dismissed(Option<Text>),
}

/// The change is not open to the observation where it stands.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unsuited;

impl Stand {
    pub(crate) fn new(kind: Kind) -> Self {
        let remark = |remark| Self::Remark(remark, Heard::Standing);
        match kind {
            Kind::Concern => remark(Remark::Concern),
            Kind::Question => remark(Remark::Question),
            Kind::Strength => remark(Remark::Strength),
            Kind::Nit => remark(Remark::Nit),
            Kind::Recommendation => Self::Proposal(Proposal::Recommendation, Course::Standing),
            Kind::CommentFix => Self::Proposal(Proposal::CommentFix, Course::Standing),
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Remark(Remark::Concern, _) => Kind::Concern,
            Self::Remark(Remark::Question, _) => Kind::Question,
            Self::Remark(Remark::Strength, _) => Kind::Strength,
            Self::Remark(Remark::Nit, _) => Kind::Nit,
            Self::Proposal(proposal, _) => (*proposal).into(),
        }
    }

    pub(crate) fn state(&self) -> State {
        let dismissed = |reason: &Option<Text>| {
            State::Dismissed(reason.as_ref().map(|reason| reason.as_str().to_owned()))
        };
        match self {
            Self::Remark(_, Heard::Standing) | Self::Proposal(_, Course::Standing) => {
                State::Standing
            }
            Self::Proposal(_, Course::Confirmed) => State::Confirmed,
            Self::Proposal(_, Course::Recorded(finding)) => State::Recorded(*finding),
            Self::Remark(_, Heard::Dismissed(reason))
            | Self::Proposal(_, Course::Dismissed(reason)) => dismissed(reason),
        }
    }

    /// Whether the owner has done nothing with it yet.
    pub(crate) fn standing(&self) -> bool {
        matches!(
            self,
            Self::Remark(_, Heard::Standing) | Self::Proposal(_, Course::Standing)
        )
    }

    pub(crate) fn confirm(&mut self) -> Result<(), Unsuited> {
        match self {
            Self::Proposal(_, course @ Course::Standing) => {
                *course = Course::Confirmed;
                Ok(())
            }
            _ => Err(Unsuited),
        }
    }

    pub(crate) fn dismiss(&mut self, reason: Option<Text>) -> Result<(), Unsuited> {
        match self {
            Self::Remark(_, heard @ Heard::Standing) => {
                *heard = Heard::Dismissed(reason);
                Ok(())
            }
            Self::Proposal(_, course @ (Course::Standing | Course::Confirmed)) => {
                *course = Course::Dismissed(reason);
                Ok(())
            }
            _ => Err(Unsuited),
        }
    }

    pub(crate) fn restore(&mut self) -> Result<(), Unsuited> {
        match self {
            Self::Remark(_, heard @ Heard::Dismissed(_)) => {
                *heard = Heard::Standing;
                Ok(())
            }
            Self::Proposal(_, course @ Course::Dismissed(_)) => {
                *course = Course::Standing;
                Ok(())
            }
            _ => Err(Unsuited),
        }
    }

    /// Whether the owner has confirmed it and it is not yet recorded as a finding.
    pub(crate) fn awaiting(&self) -> Result<(), Unsuited> {
        match self {
            Self::Proposal(_, Course::Confirmed) => Ok(()),
            _ => Err(Unsuited),
        }
    }

    pub(crate) fn fulfil(&mut self, finding: u32) -> Result<(), Unsuited> {
        match self {
            Self::Proposal(_, course @ Course::Confirmed) => {
                *course = Course::Recorded(finding);
                Ok(())
            }
            _ => Err(Unsuited),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 6] = [
        Kind::Concern,
        Kind::Question,
        Kind::Strength,
        Kind::Nit,
        Kind::Recommendation,
        Kind::CommentFix,
    ];

    fn reason() -> Option<Text> {
        Text::new("not here")
    }

    /// One observation in every reachable stand.
    fn every() -> Vec<Stand> {
        let mut stands = Vec::new();
        for kind in KINDS {
            stands.push(Stand::new(kind));
            let mut dismissed = Stand::new(kind);
            dismissed.dismiss(reason()).unwrap();
            stands.push(dismissed);
        }
        let mut confirmed = Stand::new(Kind::Recommendation);
        confirmed.confirm().unwrap();
        stands.push(confirmed.clone());
        confirmed.fulfil(3).unwrap();
        stands.push(confirmed);
        stands
    }

    #[test]
    fn a_new_observation_is_standing_with_its_kind() {
        for kind in KINDS {
            let stand = Stand::new(kind);
            assert_eq!((stand.kind(), stand.state()), (kind, State::Standing));
            assert!(stand.standing());
        }
    }

    #[test]
    fn only_a_standing_recommendation_can_be_confirmed() {
        for mut stand in every() {
            let open = matches!(stand, Stand::Proposal(_, Course::Standing));
            let before = stand.clone();
            assert_eq!(stand.confirm().is_ok(), open, "{before:?}");
            match open {
                true => assert_eq!(stand.state(), State::Confirmed),
                false => assert_eq!(stand, before),
            }
        }
    }

    #[test]
    fn only_a_standing_or_confirmed_observation_can_be_dismissed() {
        for mut stand in every() {
            let open = stand.standing() || matches!(stand, Stand::Proposal(_, Course::Confirmed));
            let before = stand.clone();
            assert_eq!(stand.dismiss(reason()).is_ok(), open, "{before:?}");
            match open {
                true => assert_eq!(stand.state(), State::Dismissed(Some("not here".into()))),
                false => assert_eq!(stand, before),
            }
        }
    }

    #[test]
    fn a_dismissal_without_a_reason_has_none() {
        let mut stand = Stand::new(Kind::Nit);
        stand.dismiss(None).unwrap();
        assert_eq!(stand.state(), State::Dismissed(None));
    }

    #[test]
    fn only_a_dismissed_observation_can_be_restored_and_it_stands_again() {
        for mut stand in every() {
            let open = matches!(stand.state(), State::Dismissed(_));
            let before = stand.clone();
            assert_eq!(stand.restore().is_ok(), open, "{before:?}");
            match open {
                true => assert!(stand.standing(), "{stand:?}"),
                false => assert_eq!(stand, before),
            }
        }
    }

    #[test]
    fn a_restored_confirmed_recommendation_must_be_confirmed_again() {
        let mut stand = Stand::new(Kind::Recommendation);
        stand.confirm().unwrap();
        stand.dismiss(None).unwrap();
        stand.restore().unwrap();
        assert_eq!(
            stand,
            Stand::Proposal(Proposal::Recommendation, Course::Standing)
        );
    }

    #[test]
    fn only_a_confirmed_recommendation_awaits_and_can_be_fulfilled() {
        for mut stand in every() {
            let open = matches!(stand, Stand::Proposal(_, Course::Confirmed));
            assert_eq!(stand.awaiting().is_ok(), open, "{stand:?}");
            let before = stand.clone();
            assert_eq!(stand.fulfil(7).is_ok(), open, "{before:?}");
            match open {
                true => assert_eq!(stand.state(), State::Recorded(7)),
                false => assert_eq!(stand, before),
            }
        }
    }
}
