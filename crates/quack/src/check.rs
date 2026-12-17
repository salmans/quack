//! `quack check`: a recorded session replayed against the skill as it is now, without a terminal
//! or an agent, and without writing to the session's directory.

use agent::SessionId;
use host::{Body, Divergence, Runtime, View};

use crate::closing::Closing;
use crate::core::{Parting, place};
use crate::failure::Failure;
use crate::store::Store;

/// Replays session `id` and says whether it replays as recorded, the divergence if not, and the
/// skill's status and view when it opens: as recorded, or anyway when `divergence` accepts.
pub(crate) async fn check(
    store: &Store,
    runtime: &Runtime,
    id: SessionId,
    divergence: Divergence,
) -> Result<Parting, Failure> {
    let (said, mut replayed) = match store.check(runtime, id, Divergence::Refuse).await {
        Ok(replayed) => (format!("Session {id} replays as recorded."), replayed),
        Err(Failure::Diverged(_, error)) if divergence == Divergence::Accept => {
            let said = format!(
                "Session {id} no longer replays as it was recorded: {} It opens with the changed \
                 component, as resuming it with --accept-divergence would.",
                Closing(&error)
            );
            (said, store.check(runtime, id, Divergence::Accept).await?)
        }
        Err(failure) => return Err(failure),
    };
    let view = replayed.render().await.map_err(Failure::Host)?;
    Ok(Parting::Plain(format!("{said}\n\n{}", stands(&view))))
}

/// Where the review stands, as the view shows it: the status line, then each pane in turn.
fn stands(view: &View) -> String {
    let mut text = format!("Status: {}", view.status);
    for pane in &view.panes {
        text.push_str(&format!("\n\n{}", pane.title));
        match &pane.body {
            Body::Code(excerpt) => text.push_str(&format!(": {}", place(&excerpt.span))),
            Body::Items(outline) if outline.items.is_empty() => {
                text.push_str("\n  There is nothing here yet.")
            }
            Body::Items(outline) => {
                for item in &outline.items {
                    let indent = "  ".repeat(usize::from(item.depth) + 1);
                    let mark = tui::mark(item.tone);
                    text.push_str(&format!("\n{indent}{mark} {}", item.label));
                }
            }
            Body::Prose(prose) => {
                for line in prose.lines() {
                    text.push_str(&format!("\n  {line}"));
                }
            }
        }
    }
    text
}
