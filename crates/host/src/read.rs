use std::collections::VecDeque;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use wasmtime::component::{Accessor, HasData};

use crate::bindings::quack::workspace::files;
use crate::bindings::quack::workspace::forge::{self, Source};
use crate::bindings::quack::workspace::history::{self, Refusal};
use crate::bindings::quack::workspace::search;
use crate::bindings::quack::workspace::types::{Failure, Span};
use crate::bindings::quack::workspace::web;
use crate::files::{LineCount, Lines, Workspace};
use crate::forge::{Checkout, Get};
use crate::history::Git;
use crate::log;
use crate::search::{Glob, Grep};
use crate::session::{Difference, Divergence};
use crate::web::{Fetch, Search};

/// A host import the component may call: what it asks, and how the workspace answers.
pub(crate) trait Import:
    Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static
{
    /// The import's name in WIT, which is also its key in the log.
    const NAME: &'static str;

    type Answer: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static;

    fn answer(&self, workspace: &Workspace) -> impl Future<Output = Self::Answer> + Send;

    fn read(answered: Answered<Self>) -> Read;

    fn of(read: &Read) -> Option<&Answered<Self>>;
}

/// A question the component asked the host, together with its answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound = "")]
pub(crate) struct Answered<Q: Import> {
    #[serde(flatten)]
    pub(crate) question: Q,
    pub(crate) returned: Q::Answer,
}

/// One call the component made to a host import during an event, as the log keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Read {
    LineCount(Answered<LineCount>),
    #[serde(rename = "read")]
    Lines(Answered<Lines>),
    Grep(Answered<Grep>),
    Glob(Answered<Glob>),
    Git(Answered<Git>),
    Get(Answered<Get>),
    Checkout(Answered<Checkout>),
    Fetch(Answered<Fetch>),
    Search(Answered<Search>),
}

impl Read {
    /// The question alone, for a person reading a divergence.
    fn question(&self) -> String {
        match self {
            Self::LineCount(answered) => shown(&answered.question),
            Self::Lines(answered) => shown(&answered.question),
            Self::Grep(answered) => shown(&answered.question),
            Self::Glob(answered) => shown(&answered.question),
            Self::Git(answered) => shown(&answered.question),
            Self::Get(answered) => shown(&answered.question),
            Self::Checkout(answered) => shown(&answered.question),
            Self::Fetch(answered) => shown(&answered.question),
            Self::Search(answered) => shown(&answered.question),
        }
    }
}

fn shown<Q: Import>(question: &Q) -> String {
    format!("{} {}", Q::NAME, log::show(question))
}

/// Where the component's reads come from, held by its store.
pub(crate) enum Reads {
    /// No event is running: a read now is refused, and the component traps.
    Closed,
    Live(Recorder),
    Replay(Script),
}

/// The workspace, with every answer it gives recorded in order.
pub(crate) struct Recorder {
    workspace: Workspace,
    reads: Vec<Read>,
}

/// The reads recorded with an event, served back in order as the component asks for them.
pub(crate) struct Script {
    reads: VecDeque<Read>,
    asked: usize,
    unmatched: Unmatched,
    difference: Option<Difference>,
}

/// What a script does when the component asks for a read other than the recorded one.
enum Unmatched {
    /// Refuse it: the component traps, and the replay stops with the difference.
    Refuse,
    /// Answer it from the workspace as it is now.
    Answer(Workspace),
}

/// What the store has for one read.
enum Step<A> {
    Answered(A),
    Ask(Workspace),
    Refused(String),
}

impl Recorder {
    pub(crate) fn new(workspace: Workspace) -> Self {
        Self {
            workspace,
            reads: Vec::new(),
        }
    }
}

impl Script {
    pub(crate) fn new(reads: &[Read], divergence: Divergence, workspace: &Workspace) -> Self {
        let unmatched = match divergence {
            Divergence::Refuse => Unmatched::Refuse,
            Divergence::Accept => Unmatched::Answer(workspace.clone()),
        };
        Self {
            reads: reads.iter().cloned().collect(),
            asked: 0,
            unmatched,
            difference: None,
        }
    }

    fn next<Q: Import>(&mut self, question: &Q) -> Step<Q::Answer> {
        self.asked += 1;
        let recorded = self.reads.front();
        if let Some(answered) = recorded.and_then(Q::of)
            && answered.question == *question
        {
            let answer = answered.returned.clone();
            self.reads.pop_front();
            return Step::Answered(answer);
        }
        let difference = match recorded {
            Some(read) => Difference::Read {
                read: self.asked,
                recorded: read.question(),
                asked: shown(question),
            },
            None => Difference::More {
                read: self.asked,
                asked: shown(question),
            },
        };
        match &self.unmatched {
            Unmatched::Answer(workspace) => Step::Ask(workspace.clone()),
            Unmatched::Refuse => {
                let refusal = format!("the replay diverged: {difference}");
                self.difference.get_or_insert(difference);
                Step::Refused(refusal)
            }
        }
    }

    fn finish(mut self) -> Result<(), Difference> {
        if let Some(difference) = self.difference {
            return Err(difference);
        }
        match (self.reads.pop_front(), self.unmatched) {
            (Some(read), Unmatched::Refuse) => Err(Difference::Fewer {
                read: self.asked + 1,
                recorded: read.question(),
            }),
            _ => Ok(()),
        }
    }
}

impl Reads {
    fn next<Q: Import>(&mut self, question: &Q) -> Step<Q::Answer> {
        match self {
            Self::Closed => Step::Refused(format!(
                "the component called {} outside an event, where the host serves no reads",
                Q::NAME
            )),
            Self::Live(recorder) => Step::Ask(recorder.workspace.clone()),
            Self::Replay(script) => script.next(question),
        }
    }

    // Only a live event records; what an accepting script answered from the workspace is not kept.
    fn keep(&mut self, read: Read) {
        if let Self::Live(recorder) = self {
            recorder.reads.push(read);
        }
    }

    /// What was asked for, each in a line, without what was answered.
    pub(crate) fn asked(&self) -> Vec<String> {
        match self {
            Self::Closed | Self::Replay(_) => Vec::new(),
            Self::Live(recorder) => recorder.reads.iter().map(Read::question).collect(),
        }
    }

    /// The reads to log once the event is over: a live event's; none for a replay, whose reads
    /// are in the log already, unless they were not the ones it asked for.
    pub(crate) fn finish(self) -> Result<Vec<Read>, Difference> {
        match self {
            Self::Closed => Ok(Vec::new()),
            Self::Live(recorder) => Ok(recorder.reads),
            Self::Replay(script) => script.finish().map(|()| Vec::new()),
        }
    }
}

impl From<Recorder> for Reads {
    fn from(recorder: Recorder) -> Self {
        Self::Live(recorder)
    }
}

impl From<Script> for Reads {
    fn from(script: Script) -> Self {
        Self::Replay(script)
    }
}

// Every import goes through here: it answers from the store's reads and records what it answered.
async fn ask<Q: Import>(
    accessor: &Accessor<Reads, Imports>,
    question: Q,
) -> wasmtime::Result<Q::Answer> {
    match accessor.with(|mut store| store.get().next(&question)) {
        Step::Answered(answer) => Ok(answer),
        Step::Ask(workspace) => {
            let returned = question.answer(&workspace).await;
            let read = Q::read(Answered {
                question,
                returned: returned.clone(),
            });
            accessor.with(|mut store| store.get().keep(read));
            Ok(returned)
        }
        Step::Refused(reason) => Err(wasmtime::Error::msg(reason)),
    }
}

/// The one implementation of every host interface linked into a skill.
pub(crate) struct Imports;

impl HasData for Imports {
    type Data<'a> = &'a mut Reads;
}

impl files::Host for Reads {}

impl files::HostWithStore<Reads> for Imports {
    async fn line_count(
        accessor: &Accessor<Reads, Self>,
        path: String,
    ) -> wasmtime::Result<Result<u32, Failure>> {
        ask(accessor, LineCount { path }).await
    }

    async fn read(
        accessor: &Accessor<Reads, Self>,
        span: Span,
    ) -> wasmtime::Result<Result<Vec<String>, Failure>> {
        ask(accessor, Lines { span }).await
    }
}

impl search::Host for Reads {}

impl search::HostWithStore<Reads> for Imports {
    async fn grep(
        accessor: &Accessor<Reads, Self>,
        query: search::Query,
    ) -> wasmtime::Result<Result<search::Hits, search::Refusal>> {
        ask(accessor, Grep { query }).await
    }

    async fn glob(
        accessor: &Accessor<Reads, Self>,
        pattern: String,
        within: Option<String>,
    ) -> wasmtime::Result<Result<search::Listing, search::Refusal>> {
        ask(accessor, Glob { pattern, within }).await
    }
}

impl history::Host for Reads {}

impl history::HostWithStore<Reads> for Imports {
    async fn git(
        accessor: &Accessor<Reads, Self>,
        args: Vec<String>,
    ) -> wasmtime::Result<Result<String, Refusal>> {
        ask(accessor, Git { args }).await
    }
}

impl forge::Host for Reads {}

impl forge::HostWithStore<Reads> for Imports {
    async fn get(
        accessor: &Accessor<Reads, Self>,
        path: String,
    ) -> wasmtime::Result<Result<String, forge::Failure>> {
        ask(accessor, Get { path }).await
    }

    async fn checkout(
        accessor: &Accessor<Reads, Self>,
        source: Source,
    ) -> wasmtime::Result<Result<String, forge::Failure>> {
        ask(accessor, Checkout { source }).await
    }
}

impl web::Host for Reads {}

impl web::HostWithStore<Reads> for Imports {
    async fn fetch(
        accessor: &Accessor<Reads, Self>,
        address: String,
    ) -> wasmtime::Result<Result<web::Page, web::Refusal>> {
        ask(accessor, Fetch { address }).await
    }

    async fn search(
        accessor: &Accessor<Reads, Self>,
        query: String,
    ) -> wasmtime::Result<Result<web::Found, web::Refusal>> {
        ask(accessor, Search { query }).await
    }
}
