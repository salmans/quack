use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
};

use crate::{Error, Event, Outcome, TurnEnd};

/// The events a fake agent plays, one list per owner turn, each closed by its end.
#[derive(Clone, Default)]
pub struct Script {
    turns: VecDeque<(Vec<Event>, TurnEnd)>,
    heard: Arc<Mutex<Vec<String>>>,
}

impl Script {
    pub fn new() -> Script {
        Script::default()
    }

    pub fn turn(mut self, events: impl IntoIterator<Item = Event>, end: TurnEnd) -> Script {
        self.turns.push_back((events.into_iter().collect(), end));
        self
    }

    /// The owner's turns the agent has been sent so far, shared by every clone.
    pub fn heard(&self) -> Vec<String> {
        self.heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn play(self) -> Scripted {
        Scripted {
            script: self,
            current: VecDeque::new(),
        }
    }
}

pub(crate) struct Scripted {
    script: Script,
    current: VecDeque<Event>,
}

impl Scripted {
    pub(crate) fn send(&mut self, text: &str) -> Result<(), Error> {
        self.script
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(text.to_owned());
        let (events, end) = self.script.turns.pop_front().ok_or_else(ended)?;
        self.current = events.into();
        self.current.push_back(Event::TurnEnded(end));
        Ok(())
    }

    pub(crate) fn next(&mut self) -> Result<Event, Error> {
        self.current.pop_front().ok_or_else(ended)
    }

    /// Drops what is left of the turn and ends it as interrupted.
    pub(crate) fn interrupt(&mut self) {
        if let Some(Event::TurnEnded(end)) = self.current.pop_back() {
            self.current = VecDeque::from([Event::TurnEnded(TurnEnd {
                outcome: Outcome::Interrupted,
                ..end
            })]);
        }
    }
}

fn ended() -> Error {
    Error::Exited {
        code: None,
        stderr: "the script has no more turns".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Agent, Cost, Usage};

    fn end() -> TurnEnd {
        TurnEnd {
            outcome: Outcome::Completed,
            duration: Duration::from_secs(1),
            usage: Usage::default(),
            cost: Cost::default(),
        }
    }

    fn text(text: &str) -> Event {
        Event::Text(text.into())
    }

    async fn play(agent: &mut Agent, said: &str) -> Vec<Event> {
        let mut turn = agent.turn(said).await.unwrap();
        let mut events = vec![];
        while let Some(event) = turn.next().await.unwrap() {
            events.push(event);
        }
        events
    }

    #[tokio::test]
    async fn each_turn_plays_its_events_then_its_end() {
        let script = Script::new()
            .turn([text("one")], end())
            .turn([text("two"), text("three")], end());
        let mut agent = Agent::scripted(script.clone());
        assert_eq!(
            play(&mut agent, "a").await,
            [text("one"), Event::TurnEnded(end())]
        );
        assert_eq!(
            play(&mut agent, "b").await,
            [text("two"), text("three"), Event::TurnEnded(end())]
        );
        assert_eq!(script.heard(), ["a", "b"]);
    }

    #[tokio::test]
    async fn an_interrupt_drops_the_rest_and_ends_interrupted() {
        let mut agent = Agent::scripted(Script::new().turn([text("one"), text("two")], end()));
        let mut turn = agent.turn("a").await.unwrap();
        assert_eq!(turn.next().await.unwrap(), Some(text("one")));
        turn.interrupt().await.unwrap();
        let interrupted = TurnEnd {
            outcome: Outcome::Interrupted,
            ..end()
        };
        assert_eq!(
            turn.next().await.unwrap(),
            Some(Event::TurnEnded(interrupted))
        );
        assert_eq!(turn.next().await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_turn_dropped_early_does_not_leak_into_the_next() {
        let script = Script::new()
            .turn([text("one"), text("stale")], end())
            .turn([text("two")], end());
        let mut agent = Agent::scripted(script);
        let mut first = agent.turn("a").await.unwrap();
        assert_eq!(first.next().await.unwrap(), Some(text("one")));
        assert_eq!(
            play(&mut agent, "b").await,
            [text("two"), Event::TurnEnded(end())]
        );
    }

    #[tokio::test]
    async fn a_script_out_of_turns_is_an_exited_agent() {
        let mut agent = Agent::scripted(Script::new());
        assert!(matches!(agent.turn("a").await, Err(Error::Exited { .. })));
    }
}
