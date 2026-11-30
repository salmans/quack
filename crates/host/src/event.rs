use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::bindings::exports::quack::skill::session::{Action, Effect};
use crate::error::Error;
use crate::log;
use crate::read::{Read, Reads};
use crate::session::Position;
use crate::skill::Skill;

/// Something that changes a skill's state: the one place it is applied, live and on replay.
pub(crate) trait Event: Serialize + DeserializeOwned {
    type Output: Clone + PartialEq + Serialize + DeserializeOwned;

    async fn apply(&self, skill: &mut Skill) -> Result<Self::Output, Error>;

    fn done(self, reads: Vec<Read>, outcome: Outcome<Self::Output>) -> Entry;
}

/// A tool call from the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Call {
    pub(crate) tool: String,
    pub(crate) args: String,
}

/// An action by the owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Act {
    pub(crate) action: Action,
}

/// What came of running an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Outcome<T> {
    Returned(T),
    Trapped(String),
}

/// An event, what the component read from the host while it ran, and what came of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound = "")]
pub(crate) struct Done<E: Event> {
    #[serde(flatten)]
    pub(crate) event: E,
    pub(crate) reads: Vec<Read>,
    #[serde(flatten)]
    pub(crate) outcome: Outcome<E::Output>,
}

/// One line of a session log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Entry {
    Call(Done<Call>),
    Act(Done<Act>),
}

impl Event for Call {
    type Output = Result<String, String>;

    async fn apply(&self, skill: &mut Skill) -> Result<Self::Output, Error> {
        skill.call(&self.tool, &self.args).await
    }

    fn done(self, reads: Vec<Read>, outcome: Outcome<Self::Output>) -> Entry {
        Entry::Call(Done {
            event: self,
            reads,
            outcome,
        })
    }
}

impl Event for Act {
    type Output = Result<Vec<Effect>, String>;

    async fn apply(&self, skill: &mut Skill) -> Result<Self::Output, Error> {
        skill.act(self.action.clone()).await
    }

    fn done(self, reads: Vec<Read>, outcome: Outcome<Self::Output>) -> Entry {
        Entry::Act(Done {
            event: self,
            reads,
            outcome,
        })
    }
}

/// Runs the event at `position` with its reads served from `reads`, turning a trap into its
/// outcome: live, it hands back what was read; replayed, it fails if the reads were not the
/// recorded ones.
pub(crate) async fn run<E: Event>(
    skill: &mut Skill,
    event: &E,
    position: Position,
    reads: impl Into<Reads>,
) -> Result<(Outcome<E::Output>, Vec<Read>), Error> {
    let (applied, reads) = skill
        .reading(reads.into(), async |skill| event.apply(skill).await)
        .await;
    let reads = reads.finish().map_err(|difference| Error::Diverged {
        position,
        event: log::show(event),
        difference,
    })?;
    match applied {
        Ok(output) => Ok((Outcome::Returned(output), reads)),
        Err(Error::Trapped(trap)) => Ok((Outcome::Trapped(trap), reads)),
        Err(other) => Err(other),
    }
}
