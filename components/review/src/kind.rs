use schemars::JsonSchema;
use serde::Deserialize;

/// What the review is for, which decides whom its batch is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    /// The owner reviews their own code; the batch is what they will fix.
    Code,
    /// The owner reviews someone else's change; the batch is feedback for its author.
    Pr,
}

impl Kind {
    pub(crate) const ALL: [Kind; 2] = [Kind::Code, Kind::Pr];

    /// The word the owner types.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Kind::Code => "code",
            Kind::Pr => "pr",
        }
    }

    pub(crate) fn find(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    /// The kind as a sentence names it: "a PR review".
    pub(crate) fn a(self) -> &'static str {
        match self {
            Kind::Code => "a code review",
            Kind::Pr => "a PR review",
        }
    }

    /// Whom the batch is for, as a clause.
    pub(crate) fn batch(self) -> &'static str {
        match self {
            Kind::Code => "the batch is the owner's action items for their own code",
            Kind::Pr => "the batch is feedback for the change's author",
        }
    }
}

/// Who said what kind the review is. The owner's word stands over the agent's proposal, and a
/// review where nobody said is a code review, as every review was before kinds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Choice {
    #[default]
    Unsaid,
    Proposed(Kind),
    Owner(Kind),
}

impl Choice {
    pub(crate) fn kind(self) -> Kind {
        self.said().unwrap_or(Kind::Code)
    }

    /// The kind someone said, if anyone did.
    pub(crate) fn said(self) -> Option<Kind> {
        match self {
            Choice::Unsaid => None,
            Choice::Proposed(kind) | Choice::Owner(kind) => Some(kind),
        }
    }
}
