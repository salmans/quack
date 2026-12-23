//! Following: the owner's own editor shows each piece the review shows. The core decides when a
//! piece is sent; a task of its own sends it, so a slow editor never holds up the session.

mod emacs;
#[cfg(test)]
mod script;
mod template;

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use host::{Delta, Span};
use tokio::sync::mpsc;
use tui::Old;

use crate::closing::Closing;
use crate::highlight::Highlight;
use crate::settings::{Setting, Source};

pub(crate) use emacs::{Emacs, Server};
#[cfg(test)]
pub(crate) use script::Script;
pub(crate) use template::Template;

/// How long the probe at the start waits for the editor.
const PROBE: Duration = Duration::from_secs(2);
/// How long one order waits for the editor.
const ORDER: Duration = Duration::from_secs(3);

/// Where the owner chose to read code, spelled `emacs`, `emacs:<server>`, `none` or a command
/// template, in every place a setting is given and in the session's note alike.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Choice {
    Emacs(Server),
    Template(Template),
    Off,
}

impl Choice {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        match text.trim() {
            "none" => Ok(Self::Off),
            "emacs" => Ok(Self::Emacs(Server::Usual)),
            spelled => match spelled.strip_prefix("emacs:") {
                Some("") => Err("emacs: needs a server name or socket after the colon.".into()),
                Some(server) => Ok(Self::Emacs(Server::Named(server.to_owned()))),
                None => Template::parse(spelled).map(Self::Template),
            },
        }
    }

    /// The choice spelled as [`Choice::parse`] reads it.
    pub(crate) fn spelling(&self) -> String {
        match self {
            Self::Off => "none".into(),
            Self::Emacs(Server::Usual) => "emacs".into(),
            Self::Emacs(Server::Named(server)) => format!("emacs:{server}"),
            Self::Template(template) => template.text().to_owned(),
        }
    }
}

/// A piece for the editor: the workspace root, the span in it, and the piece's title.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub(crate) root: PathBuf,
    pub(crate) span: Span,
    pub(crate) title: String,
}

impl Piece {
    /// The piece's file, absolute.
    pub(crate) fn file(&self) -> PathBuf {
        self.root.join(&self.span.path)
    }
}

/// What the change under review did to a piece's file, and which of the lines it removed show.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Marks {
    pub(crate) delta: Delta,
    pub(crate) old: Old,
}

/// What the core asks of the follower.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Order {
    /// Show this piece, highlighted and with its file's changes marked, in place of the one before.
    Show(Piece, Marks),
    /// Mark the changes in the file of the piece on screen again, leaving the window where it is.
    Mark(Piece, Marks),
    /// No piece is shown any more.
    Clear,
    /// Open the piece's first line for the owner to work at, without a highlight.
    Visit(Piece),
    /// Say what the owner has selected, which is wanted for this.
    Select(Want),
    /// Say what name the owner's point is on.
    Point,
}

/// What the owner's selection in the editor is wanted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Want {
    /// To attach to the owner's next remark.
    Attach,
    /// To bookmark, or to take the bookmarks on it off.
    Bookmark,
}

/// What the editor's point is on: no name, or a name on a line of a file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pointed {
    Nothing,
    Name {
        name: String,
        file: PathBuf,
        line: u32,
    },
}

/// What the editor has selected: nothing in a file, or lines of a file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Selected {
    Nothing,
    Lines {
        file: PathBuf,
        first: u32,
        last: u32,
    },
}

/// Lines of a file inside the workspace, named relative to its root. Only [`Selected::within`]
/// makes one.
#[derive(Debug, PartialEq)]
pub(crate) struct Inside(Span);

/// Why a selection cannot be attached.
#[derive(Debug, PartialEq)]
pub(crate) enum Outside {
    NoFile,
    Elsewhere(PathBuf),
}

impl Selected {
    /// The selection as lines of the workspace at `root`, which is canonical.
    pub(crate) async fn within(self, root: &Path) -> Result<Inside, Outside> {
        let Self::Lines { file, first, last } = self else {
            return Err(Outside::NoFile);
        };
        let real = tokio::fs::canonicalize(&file).await.unwrap_or(file);
        let path = match real.strip_prefix(root) {
            Ok(path) if path.as_os_str().is_empty() => None,
            Ok(path) => path.to_str().map(str::to_owned),
            Err(_) => None,
        };
        match path {
            Some(path) => Ok(Inside(Span { path, first, last })),
            None => Err(Outside::Elsewhere(real)),
        }
    }
}

impl Inside {
    pub(crate) fn span(self) -> Span {
        self.0
    }
}

impl Outside {
    /// What the owner is told came of a selection wanted for this.
    pub(crate) fn said(&self, want: Want) -> String {
        let (nothing, lines) = match want {
            Want::Attach => ("nothing was attached", "attached"),
            Want::Bookmark => ("nothing was bookmarked", "bookmarked"),
        };
        match self {
            Self::NoFile => {
                format!("The selected window in Emacs shows no file, so {nothing}.")
            }
            Self::Elsewhere(file) => format!(
                "{} is outside the reviewed directory, so its lines were not {lines}.",
                file.display()
            ),
        }
    }
}

/// Why the editor did not carry out an order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fault {
    pub(crate) trouble: Trouble,
    detail: String,
}

/// The kinds of fault, each noticed once while the editor stays down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// No answer within the time limit.
    Slow,
    /// The editor answered with an error, or could not be reached.
    Refused,
    /// The program could not be started.
    Unstarted,
}

impl Fault {
    pub(crate) fn slow(limit: Duration) -> Self {
        Self {
            trouble: Trouble::Slow,
            detail: format!("it did not answer within {} seconds", limit.as_secs()),
        }
    }

    pub(crate) fn refused(detail: String) -> Self {
        Self {
            trouble: Trouble::Refused,
            detail,
        }
    }

    pub(crate) fn unstarted(program: &str, error: &std::io::Error) -> Self {
        Self {
            trouble: Trouble::Unstarted,
            detail: format!("{program} could not be started: {error}"),
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", Closing(&self.detail))
    }
}

/// What the follower's task reports to the core.
#[derive(Debug)]
pub(crate) enum Report {
    /// The editor carried out a show, a clear or a visit.
    Done,
    /// The editor said what is selected, which was wanted for this.
    Selected(Want, Selected),
    /// The editor said what name its point is on.
    Pointed(Pointed),
    /// The editor did not carry out the order.
    Failed(Errand, Fault),
}

/// What a failed order was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Errand {
    Follow,
    Select,
    Point,
}

/// What came of defining the highlight when the editor was probed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Paint {
    /// Defined as the setting asks, or nothing to define.
    Set,
    /// The setting names a colour the editor does not know, so the highlight is derived.
    Unknown,
    /// The owner defined the face in the editor, which is kept.
    Owners,
}

impl Paint {
    /// What to tell the owner about the highlight the setting gave, if anything.
    fn note(self, highlight: &Setting<Highlight>) -> Option<String> {
        let Setting { value, source } = highlight;
        match (self, value) {
            (Paint::Unknown, Highlight::Colour(colour)) => Some(format!(
                "Emacs does not know the colour \"{}\" that {source} gives for the highlight, so \
                 the piece is shaded from your Emacs theme instead.",
                colour.spelling()
            )),
            (Paint::Owners, _) if *source != Source::Default => Some(format!(
                "Your own quack-piece face in Emacs is kept, so the highlight {source} gives is \
                 not used there."
            )),
            (Paint::Set | Paint::Unknown | Paint::Owners, _) => None,
        }
    }
}

/// Which kind of editor follows: Emacs answers questions and opens places; a template only shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Emacs,
    Template,
}

/// The editor that follows, by its transport. A closed enum keeps one type for the core.
#[derive(Clone)]
pub(crate) enum Follower {
    Emacs(Emacs),
    Template(Template),
    #[cfg(test)]
    Script(Script),
}

impl Follower {
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Emacs(_) => Kind::Emacs,
            Self::Template(_) => Kind::Template,
            #[cfg(test)]
            Self::Script(script) => script.kind(),
        }
    }

    /// What the owner calls this editor.
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Emacs(_) => "Emacs".into(),
            Self::Template(template) => template.program().to_owned(),
            #[cfg(test)]
            Self::Script(script) => script.name(),
        }
    }

    async fn probe(&self) -> Result<Paint, Fault> {
        match self {
            Self::Emacs(emacs) => emacs.probe().await,
            Self::Template(_) => Ok(Paint::Set),
            #[cfg(test)]
            Self::Script(script) => script.probe().map(|()| Paint::Set),
        }
    }

    async fn carry(&self, order: &Order) -> Result<Report, Fault> {
        match (self, order) {
            (Self::Emacs(server), Order::Show(piece, marks)) => server.show(piece, marks).await,
            (Self::Emacs(server), Order::Mark(piece, marks)) => server.mark(piece, marks).await,
            (Self::Emacs(server), Order::Clear) => server.clear().await,
            (Self::Emacs(server), Order::Visit(piece)) => server.visit(piece).await,
            (Self::Emacs(server), Order::Select(want)) => {
                let selected = server.selection().await?;
                return Ok(Report::Selected(*want, selected));
            }
            (Self::Template(template), Order::Show(piece, _) | Order::Visit(piece)) => {
                template.show(piece).await
            }
            (Self::Emacs(server), Order::Point) => {
                return server.point().await.map(Report::Pointed);
            }
            (Self::Template(_), Order::Clear | Order::Mark(..)) => Ok(()),
            (Self::Template(_), Order::Select(want)) => {
                return Ok(Report::Selected(*want, Selected::Nothing));
            }
            (Self::Template(_), Order::Point) => return Ok(Report::Pointed(Pointed::Nothing)),
            #[cfg(test)]
            (Self::Script(script), order) => return script.carry(order),
        }
        .map(|()| Report::Done)
    }
}

/// The core's handle on the follower, which runs on a task of its own and carries out orders in
/// the order they were given, each within [`ORDER`].
pub(crate) struct Follow {
    orders: mpsc::UnboundedSender<Order>,
    kind: Kind,
    name: String,
}

impl Follow {
    pub(crate) fn spawn<R>(follower: Follower, report: R) -> Self
    where
        R: Fn(Report) + Send + 'static,
    {
        let (orders, mut waiting) = mpsc::unbounded_channel::<Order>();
        let (kind, name) = (follower.kind(), follower.name());
        tokio::spawn(async move {
            while let Some(order) = waiting.recv().await {
                let errand = match order {
                    Order::Select(_) => Errand::Select,
                    Order::Point => Errand::Point,
                    Order::Show(..) | Order::Mark(..) | Order::Clear | Order::Visit(_) => {
                        Errand::Follow
                    }
                };
                let carried = tokio::time::timeout(ORDER, follower.carry(&order)).await;
                report(match carried {
                    Ok(Ok(report)) => report,
                    Ok(Err(fault)) => Report::Failed(errand, fault),
                    Err(_) => Report::Failed(errand, Fault::slow(ORDER)),
                });
            }
        });
        Self { orders, kind, name }
    }

    pub(crate) fn order(&self, order: Order) {
        // The task ends only when this handle is dropped.
        let _sent = self.orders.send(order);
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

/// The follower as quack found it at the start: probed, then running with [`Found::spawn`].
pub(crate) enum Found<F = Follow> {
    /// It answered, or is a template, which is not probed; with what to say of the highlight.
    Live(F, Option<String>),
    /// It was chosen and did not answer; it is tried again at the next piece.
    Down(F, Fault),
    /// Following is off.
    Off,
    /// No choice was made and no Emacs server answered.
    Unanswered(Fault),
}

impl Found<Follower> {
    /// Runs the follower found on a task of its own, which reports to `report`.
    pub(crate) fn spawn<R>(self, report: R) -> Found
    where
        R: Fn(Report) + Send + 'static,
    {
        match self {
            Self::Live(follower, note) => Found::Live(Follow::spawn(follower, report), note),
            Self::Down(follower, fault) => Found::Down(Follow::spawn(follower, report), fault),
            Self::Off => Found::Off,
            Self::Unanswered(fault) => Found::Unanswered(fault),
        }
    }
}

impl Found {
    /// One sentence for the opening notice, when there is something to say.
    pub(crate) fn sentence(&self) -> Option<String> {
        match self {
            Self::Live(follower, note) => {
                let mut said = format!(
                    "Each piece is shown in {}, so the code pane is hidden; C-x p shows it.",
                    follower.name()
                );
                if let Some(note) = note {
                    said.push_str(&format!(" {note}"));
                }
                Some(said)
            }
            Self::Down(follower, fault) => Some(format!(
                "{} did not answer ({}), so the code is shown in the pane until it does; start \
                 a server in Emacs with M-x server-start and the next piece goes there.",
                follower.name(),
                Unclosed(fault)
            )),
            Self::Unanswered(fault) if fault.trouble == Trouble::Unstarted => None,
            Self::Unanswered(_) => Some(
                "No Emacs server answered, so the code is shown in the pane; to read it in \
                 Emacs, start a server there with M-x server-start and press C-x C-e."
                    .into(),
            ),
            Self::Off => None,
        }
    }
}

/// A fault inside a sentence, without its closing full stop.
struct Unclosed<'a>(&'a Fault);

impl fmt::Display for Unclosed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let closed = self.0.to_string();
        f.write_str(closed.strip_suffix('.').unwrap_or(&closed))
    }
}

/// Looks for the chosen follower, or for an Emacs server when nothing was chosen, probing Emacs
/// once within [`PROBE`]; Emacs defines its face for the highlight then.
pub(crate) async fn reach(
    choice: Option<Choice>,
    highlight: &Setting<Highlight>,
) -> Found<Follower> {
    let emacs = |server| {
        Follower::Emacs(Emacs {
            server,
            highlight: highlight.value.clone(),
        })
    };
    let (follower, chosen) = match choice {
        Some(Choice::Off) => return Found::Off,
        Some(Choice::Template(template)) => return Found::Live(Follower::Template(template), None),
        Some(Choice::Emacs(server)) => (emacs(server), true),
        None => (emacs(Server::Usual), false),
    };
    let probed = tokio::time::timeout(PROBE, follower.probe())
        .await
        .unwrap_or_else(|_| Err(Fault::slow(PROBE)));
    match (probed, chosen) {
        (Ok(paint), _) => Found::Live(follower, paint.note(highlight)),
        (Err(fault), true) => Found::Down(follower, fault),
        (Err(fault), false) => Found::Unanswered(fault),
    }
}

#[cfg(test)]
mod emacs_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_spelled_as_it_is_parsed() {
        for spelled in [
            "none",
            "emacs",
            "emacs:/tmp/x y/server",
            "code --goto {file}:{first}",
        ] {
            assert_eq!(Choice::parse(spelled).unwrap().spelling(), spelled);
        }
        assert_eq!(
            Choice::parse("emacs:work"),
            Ok(Choice::Emacs(Server::Named("work".into())))
        );
        assert!(Choice::parse("emacs:").is_err());
        assert!(Choice::parse("emac").is_err());
    }

    #[tokio::test]
    async fn a_selection_inside_the_workspace_is_named_relative_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/a b.rs"), "x\n").unwrap();
        let inside = Selected::Lines {
            file: dir.path().join("src/a b.rs"),
            first: 2,
            last: 5,
        };
        assert_eq!(
            inside.within(&root).await.map(Inside::span),
            Ok(Span {
                path: "src/a b.rs".into(),
                first: 2,
                last: 5
            })
        );
        let outside = Selected::Lines {
            file: "/etc/hosts".into(),
            first: 1,
            last: 1,
        };
        assert!(matches!(
            outside.within(&root).await,
            Err(Outside::Elsewhere(_))
        ));
        assert_eq!(Selected::Nothing.within(&root).await, Err(Outside::NoFile));
    }
}
