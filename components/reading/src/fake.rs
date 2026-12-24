//! The host as the tools' tests have it.

use std::cell::RefCell;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use kit::history;
use kit::types::{Failure, Span};

use crate::bindings::quack::workspace::search::{self, Hits, Listing, Query};
use crate::code::Code;

#[derive(Default)]
pub(crate) struct Fake {
    code: RefCell<Option<Result<u32, Failure>>>,
    hits: RefCell<Option<Result<Hits, search::Refusal>>>,
    listing: RefCell<Option<Listing>>,
    /// The last search.
    query: RefCell<Option<Query>>,
    git: RefCell<Option<Result<String, history::Refusal>>>,
}

pub(crate) fn ready<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a fake suspended"),
    }
}

impl Fake {
    /// Has the next file read have this many lines, or fail.
    pub(crate) fn answers(&self, lines: Result<u32, Failure>) {
        self.code.replace(Some(lines));
    }

    pub(crate) fn finds(&self, hits: Result<Hits, search::Refusal>) {
        self.hits.replace(Some(hits));
    }

    pub(crate) fn lists(&self, listing: Listing) {
        self.listing.replace(Some(listing));
    }

    pub(crate) fn sought(&self) -> Query {
        self.query
            .borrow()
            .clone()
            .expect("nothing was searched for")
    }

    /// Has git print this, or fail.
    pub(crate) fn says(&self, printed: Result<String, history::Refusal>) {
        self.git.replace(Some(printed));
    }
}

impl Code for Fake {
    async fn lines(&self, path: &str) -> Result<u32, Failure> {
        self.code.take().unwrap_or(match path {
            "a.rs" => Ok(100),
            "b.rs" => Ok(50),
            "c.rs" => Ok(10),
            _ => Err(Failure::Missing),
        })
    }

    async fn text(&self, span: Span) -> Result<Vec<String>, Failure> {
        let count = self.lines(&span.path).await?;
        match (1..=count).contains(&span.first) && span.last <= count {
            true => Ok((span.first..=span.last)
                .map(|n| format!("line {n}"))
                .collect()),
            false => Err(Failure::OutOfRange(count)),
        }
    }

    async fn grep(&self, query: Query) -> Result<Hits, search::Refusal> {
        self.query.replace(Some(query));
        self.hits.take().expect("no hits were given")
    }

    async fn glob(&self, _: String, _: Option<String>) -> Result<Listing, search::Refusal> {
        Ok(self.listing.take().unwrap_or(Listing {
            paths: Vec::new(),
            cut: false,
        }))
    }

    async fn git(&self, args: Vec<String>) -> Result<String, history::Refusal> {
        let printed = self.git.take();
        printed.unwrap_or_else(|| Ok(format!("git {}\n", args.join(" "))))
    }
}
