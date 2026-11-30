use agent::{Agent, Error, Event, Session, SessionId};
use tokio::sync::{mpsc, oneshot};

/// What the agent's task reports to the core.
#[derive(Debug)]
pub(crate) enum Heard {
    Event(Event),
    /// The agent had no conversation under the session's id, so a new one was started under it.
    Restarted,
    /// The agent is gone and takes no more turns.
    Lost(Error),
}

/// The core's handle on the agent, which runs on a task of its own. A turn sent while another
/// is under way waits in the channel until it ends.
pub(crate) struct Talk {
    turns: mpsc::UnboundedSender<String>,
    controls: mpsc::UnboundedSender<Control>,
}

enum Control {
    Interrupt,
    Close(oneshot::Sender<()>),
}

/// How a turn ended for the task: the agent is free, or it is to close.
enum After {
    Turn,
    Close(Option<oneshot::Sender<()>>),
}

impl Talk {
    /// Runs `agent` on its own task, reporting to `heard`. A resume the agent does not know is
    /// started again with `restart`, as a new conversation under `id`.
    pub(crate) fn spawn<R, H>(agent: Agent, restart: R, id: SessionId, heard: H) -> Self
    where
        R: FnMut(Session) -> Result<Agent, Error> + Send + 'static,
        H: Fn(Heard) + Send + 'static,
    {
        let (turns, waiting) = mpsc::unbounded_channel();
        let (controls, ordered) = mpsc::unbounded_channel();
        let task = Task {
            restart,
            id,
            heard,
            controls: ordered,
        };
        tokio::spawn(task.run(agent, waiting));
        Self { turns, controls }
    }

    pub(crate) fn turn(&self, text: String) {
        // A send fails only once the task has reported the agent lost.
        let _sent = self.turns.send(text);
    }

    pub(crate) fn interrupt(&self) {
        let _sent = self.controls.send(Control::Interrupt);
    }

    /// Closes the agent and waits until its process has ended.
    pub(crate) async fn close(self) {
        let (done, closed) = oneshot::channel();
        if self.controls.send(Control::Close(done)).is_ok() {
            let _ended = closed.await;
        }
    }
}

struct Task<R, H> {
    restart: R,
    id: SessionId,
    heard: H,
    controls: mpsc::UnboundedReceiver<Control>,
}

impl<R, H> Task<R, H>
where
    R: FnMut(Session) -> Result<Agent, Error> + Send + 'static,
    H: Fn(Heard) + Send + 'static,
{
    async fn run(mut self, mut agent: Agent, mut turns: mpsc::UnboundedReceiver<String>) {
        loop {
            // A turn sent first goes first, so an interrupt sent after it reaches it.
            let text = tokio::select! {
                biased;
                text = turns.recv() => match text {
                    Some(text) => text,
                    None => return close(agent, None).await,
                },
                control = self.controls.recv() => match control {
                    Some(Control::Interrupt) => continue,
                    Some(Control::Close(done)) => return close(agent, Some(done)).await,
                    None => return close(agent, None).await,
                },
            };
            match self.converse(&mut agent, &text).await {
                Ok(After::Turn) => {}
                Ok(After::Close(done)) => return close(agent, done).await,
                Err(error) => {
                    (self.heard)(Heard::Lost(error));
                    let done = self.closing().await;
                    return close(agent, done).await;
                }
            }
        }
    }

    async fn converse(&mut self, agent: &mut Agent, text: &str) -> Result<After, Error> {
        match self.exchange(agent, text).await {
            Err(Error::UnknownSession(_)) => {
                let fresh = (self.restart)(Session::New(self.id))?;
                std::mem::replace(agent, fresh).close().await;
                (self.heard)(Heard::Restarted);
                self.exchange(agent, text).await
            }
            other => other,
        }
    }

    async fn exchange(&mut self, agent: &mut Agent, text: &str) -> Result<After, Error> {
        let mut turn = agent.turn(text).await?;
        loop {
            tokio::select! {
                biased;
                control = self.controls.recv() => match control {
                    Some(Control::Interrupt) => turn.interrupt().await?,
                    Some(Control::Close(done)) => return Ok(After::Close(Some(done))),
                    None => return Ok(After::Close(None)),
                },
                next = turn.next() => match next? {
                    Some(event) => (self.heard)(Heard::Event(event)),
                    None => return Ok(After::Turn),
                },
            }
        }
    }

    /// Waits for the core to close a lost agent.
    async fn closing(&mut self) -> Option<oneshot::Sender<()>> {
        loop {
            match self.controls.recv().await {
                Some(Control::Interrupt) => {}
                Some(Control::Close(done)) => return Some(done),
                None => return None,
            }
        }
    }
}

async fn close(agent: Agent, done: Option<oneshot::Sender<()>>) {
    agent.close().await;
    if let Some(done) = done {
        let _closed = done.send(());
    }
}
