use std::cell::RefCell;
use std::collections::BTreeMap;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use kit::types::Failure;

use crate::bindings::quack::workspace::search::{Hit, Hits, Query, Refusal};
use crate::code::Code;

/// Code in memory, all of whose files every search finds.
#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) asked: RefCell<Option<Query>>,
    pub(crate) refusal: Option<Refusal>,
}

impl Fake {
    pub(crate) fn file(mut self, path: &str, text: &str) -> Self {
        self.files.insert(path.into(), text.into());
        self
    }
}

impl Code for Fake {
    async fn text(&self, path: &str) -> Result<String, Failure> {
        self.files.get(path).cloned().ok_or(Failure::Missing)
    }

    async fn grep(&self, query: Query) -> Result<Hits, Refusal> {
        self.asked.replace(Some(query));
        if let Some(refusal) = &self.refusal {
            return Err(refusal.clone());
        }
        let hit = |path: &String| Hit {
            path: path.clone(),
            lines: Vec::new(),
        };
        Ok(Hits {
            files: self.files.keys().map(hit).collect(),
            cut: false,
        })
    }
}

/// The result of a future that never suspends.
pub(crate) fn ready<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the fake suspended"),
    }
}
