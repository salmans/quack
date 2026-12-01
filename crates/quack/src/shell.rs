use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream,
};
use crossterm::execute;
use crossterm::terminal::{Clear, ClearType, EnterAlternateScreen, enable_raw_mode};
use futures_util::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::{DefaultTerminal, Terminal};
use signal_hook::consts::SIGINT;
use tokio::sync::mpsc;
use tokio::time::{self, MissedTickBehavior};

use crate::core::{Core, End, Flow, Input, Opening};
use crate::editor::Edit;
use crate::follow::Found;
use crate::notes::Notes;

/// Runs the session on the terminal until it ends, then restores the terminal.
pub(crate) async fn run(
    core: &mut Core,
    inbox: &mut mpsc::UnboundedReceiver<Input>,
    opening: Opening,
    notes: &Notes,
    found: Found,
) -> io::Result<End> {
    let interrupt = Interrupt::install()?;
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        leave();
        before(info);
    }));
    let mut terminal = enter()?;
    let opened = core.open(opening, notes, found).await;
    let ended = drive(&mut terminal, core, inbox, opened, &interrupt).await;
    leave();
    ended
}

/// How often the spinner turns while the agent works.
const SPIN: Duration = Duration::from_millis(100);

/// Draws, waits for a key, for anything else bound for the core or, only while the screen spins,
/// for the spinner's next beat, and hands it over.
async fn drive(
    terminal: &mut DefaultTerminal,
    core: &mut Core,
    inbox: &mut mpsc::UnboundedReceiver<Input>,
    mut flow: Flow,
    interrupt: &Interrupt,
) -> io::Result<End> {
    let mut keys = EventStream::new();
    let mut beat = time::interval(SPIN);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        match flow {
            Flow::Go => {}
            Flow::End(end) => return Ok(end),
            Flow::Edit(edit) => {
                // The editor reads the keys while it runs.
                drop(keys);
                let outcome = hand_over(edit, interrupt).await;
                *terminal = enter()?;
                keys = EventStream::new();
                core.edited(outcome);
            }
        }
        terminal.draw(|frame| tui::draw(frame, core.screen()))?;
        let input = tokio::select! {
            key = keys.next() => match key {
                Some(Ok(Event::Key(key))) => Input::Key(key),
                Some(Ok(Event::Mouse(mouse))) => Input::Mouse(mouse),
                Some(Ok(Event::Paste(text))) => Input::Paste(text),
                Some(Ok(Event::Resize(width, height))) => Input::Resize(width, height),
                Some(Ok(_)) => {
                    flow = Flow::Go;
                    continue;
                }
                Some(Err(error)) => return Err(error),
                None => return Ok(End::Quit),
            },
            Some(input) = inbox.recv() => input,
            _ = beat.tick(), if core.screen().spinning() => Input::Tick,
        };
        flow = core.handle(input).await;
    }
}

/// Gives the terminal back to its normal mode and runs the editor on it, which alone decides
/// what the terminal's interrupt means while it runs.
pub(crate) async fn hand_over(
    edit: Edit,
    interrupt: &Interrupt,
) -> io::Result<std::process::ExitStatus> {
    leave();
    lend(edit, interrupt).await
}

/// Runs the editor on a terminal in its normal mode, with the terminal's interrupt lent to it.
pub(crate) async fn lend(
    edit: Edit,
    interrupt: &Interrupt,
) -> io::Result<std::process::ExitStatus> {
    let _lent = interrupt.lend();
    edit.run().await
}

/// The terminal's interrupt (SIGINT): it ends quack as it normally would, except while it is
/// lent to the editor. A handler that does nothing, unlike an ignored signal, is not inherited,
/// so the editor gets the interrupt's usual meaning.
pub(crate) struct Interrupt {
    ends: Arc<AtomicBool>,
}

/// The interrupt lent to the editor, until this is dropped.
pub(crate) struct Lent<'a>(&'a AtomicBool);

impl Interrupt {
    pub(crate) fn install() -> io::Result<Self> {
        let ends = Arc::new(AtomicBool::new(true));
        signal_hook::flag::register_conditional_default(SIGINT, Arc::clone(&ends))?;
        Ok(Self { ends })
    }

    pub(crate) fn lend(&self) -> Lent<'_> {
        self.ends.store(false, Ordering::SeqCst);
        Lent(&self.ends)
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// The one place the terminal's modes are set: raw input, a fresh alternate screen, pasted text
/// marked as a paste, and the mouse reported, with a terminal whose first draw paints every cell.
fn enter() -> io::Result<DefaultTerminal> {
    enable_raw_mode()?;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableBracketedPaste,
        EnableMouseCapture,
        Clear(ClearType::All)
    )?;
    Terminal::new(CrosstermBackend::new(io::stdout()))
}

/// Gives the terminal back the modes it had before [`enter`].
fn leave() {
    // A terminal that is gone cannot be given its modes back; there is nothing more to do.
    let _gone = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
}
