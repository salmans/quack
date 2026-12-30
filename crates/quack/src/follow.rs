//! Following: the owner's own editor shows each piece the review shows. The core decides when a
//! piece is sent; a task of its own sends it, so a slow editor never holds up the session.

mod emacs;
mod neovim;
#[cfg(test)]
mod script;
mod template;

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use host::{Delta, Span};
use tokio::sync::mpsc;
use tui::{Keys, Old};

use crate::closing::Closing;
use crate::highlight::Highlight;
use crate::settings::{Setting, Source};

pub(crate) use emacs::{Emacs, Server};
pub(crate) use neovim::{Address, Haunts, Neovim};
#[cfg(test)]
pub(crate) use script::Script;
pub(crate) use template::Template;

/// How long the probe at the start waits for the editor.
const PROBE: Duration = Duration::from_secs(2);
/// How long one order waits for the editor.
const ORDER: Duration = Duration::from_secs(3);

/// Where the owner chose to read code, spelled `emacs`, `emacs:<server>`, `nvim`,
/// `nvim:<address>`, `none` or a command template, in every place a setting is given and in the
/// session's note alike.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Choice {
    Emacs(Server),
    Neovim(Address),
    Template(Template),
    Off,
}

impl Choice {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        match text.trim() {
            "none" => Ok(Self::Off),
            "emacs" => Ok(Self::Emacs(Server::Usual)),
            "nvim" => Ok(Self::Neovim(Address::Usual)),
            spelled => match (
                spelled.strip_prefix("emacs:"),
                spelled.strip_prefix("nvim:"),
            ) {
                (Some(""), _) => {
                    Err("emacs: needs a server name or socket after the colon.".into())
                }
                (_, Some("")) => Err("nvim: needs the address Neovim listens at after the \
                                      colon, which :echo v:servername shows there."
                    .into()),
                (Some(server), _) => Ok(Self::Emacs(Server::Named(server.to_owned()))),
                (_, Some(address)) => Ok(Self::Neovim(Address::Named(address.to_owned()))),
                (None, None) => Template::parse(spelled).map(Self::Template),
            },
        }
    }

    /// The choice spelled as [`Choice::parse`] reads it.
    pub(crate) fn spelling(&self) -> String {
        match self {
            Self::Off => "none".into(),
            Self::Emacs(Server::Usual) => "emacs".into(),
            Self::Emacs(Server::Named(server)) => format!("emacs:{server}"),
            Self::Neovim(Address::Usual) => "nvim".into(),
            Self::Neovim(Address::Named(address)) => format!("nvim:{address}"),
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
    /// What the owner is told came of a selection in `editor` wanted for this.
    pub(crate) fn said(&self, want: Want, editor: &str) -> String {
        let (nothing, lines) = match want {
            Want::Attach => ("nothing was attached", "attached"),
            Want::Bookmark => ("nothing was bookmarked", "bookmarked"),
        };
        match self {
            Self::NoFile => {
                format!("The window of {editor} that you read in shows no file, so {nothing}.")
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
    /// What to tell the owner about the highlight the setting gave `editor`, if anything.
    fn note(self, highlight: &Setting<Highlight>, editor: Known) -> Option<String> {
        let Setting { value, source } = highlight;
        match (self, value) {
            (Paint::Unknown, Highlight::Colour(colour)) => Some(format!(
                "{editor} does not know the colour \"{}\" that {source} gives for the highlight, \
                 so the piece is shaded from your {editor} theme instead.",
                colour.spelling()
            )),
            (Paint::Owners, _) if *source != Source::Default => Some(format!(
                "Your own {} in {editor} is kept, so the highlight {source} gives is not used \
                 there.",
                match editor {
                    Known::Emacs => "quack-piece face",
                    Known::Neovim => "QuackPiece highlight",
                }
            )),
            (Paint::Set | Paint::Unknown | Paint::Owners, _) => None,
        }
    }
}

/// An editor quack talks with: it shows a piece, answers questions and opens places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Emacs,
    Neovim,
}

impl Known {
    /// The editor the follow key asks when the owner chose none: Neovim when quack runs in a
    /// terminal inside it or the keys are Vim's, else Emacs.
    pub(crate) fn likely(keys: Keys) -> Self {
        match (Haunts::here().parent, keys) {
            (Some(_), _) | (None, Keys::Vim) => Self::Neovim,
            (None, Keys::Emacs) => Self::Emacs,
        }
    }

    /// The editor found by itself, with the highlight in force.
    pub(crate) fn usual(self, highlight: &Highlight) -> (Choice, Follower) {
        let highlight = highlight.clone();
        match self {
            Self::Emacs => (
                Choice::Emacs(Server::Usual),
                Follower::Emacs(Emacs {
                    server: Server::Usual,
                    highlight,
                }),
            ),
            Self::Neovim => (
                Choice::Neovim(Address::Usual),
                Follower::Neovim(Neovim {
                    address: Address::Usual,
                    highlight,
                }),
            ),
        }
    }

    /// How the owner has the editor answer when it did not.
    fn remedy(self) -> &'static str {
        match self {
            Self::Emacs => "start a server in Emacs with M-x server-start",
            Self::Neovim => {
                "start Neovim, or set follow to nvim:<address> with what :echo v:servername \
                 shows there"
            }
        }
    }
}

impl fmt::Display for Known {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Emacs => "Emacs",
            Self::Neovim => "Neovim",
        })
    }
}

/// Which kind of program follows: an editor quack talks with, or a command that only shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Known(Known),
    Template,
}

/// The editor that follows, by its transport. A closed enum keeps one type for the core.
#[derive(Clone)]
pub(crate) enum Follower {
    Emacs(Emacs),
    Neovim(Neovim),
    Template(Template),
    #[cfg(test)]
    Script(Script),
}

impl Follower {
    /// The follower the choice names, with the highlight in force; none while following is off.
    pub(crate) fn chosen(choice: &Choice, highlight: &Highlight) -> Option<Self> {
        let highlight = highlight.clone();
        match choice.clone() {
            Choice::Off => None,
            Choice::Template(template) => Some(Self::Template(template)),
            Choice::Emacs(server) => Some(Self::Emacs(Emacs { server, highlight })),
            Choice::Neovim(address) => Some(Self::Neovim(Neovim { address, highlight })),
        }
    }

    /// Takes the highlight now in force, for the next time the editor is probed.
    pub(crate) fn paint(&mut self, highlight: Highlight) {
        match self {
            Self::Emacs(emacs) => emacs.highlight = highlight,
            Self::Neovim(neovim) => neovim.highlight = highlight,
            Self::Template(_) => {}
            #[cfg(test)]
            Self::Script(_) => {}
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Emacs(_) => Kind::Known(Known::Emacs),
            Self::Neovim(_) => Kind::Known(Known::Neovim),
            Self::Template(_) => Kind::Template,
            #[cfg(test)]
            Self::Script(script) => script.kind(),
        }
    }

    /// What the owner calls this editor.
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Emacs(_) => Known::Emacs.to_string(),
            Self::Neovim(_) => Known::Neovim.to_string(),
            Self::Template(template) => template.program().to_owned(),
            #[cfg(test)]
            Self::Script(script) => script.name(),
        }
    }

    async fn probe(&self) -> Result<Paint, Fault> {
        match self {
            Self::Emacs(emacs) => emacs.probe().await,
            Self::Neovim(neovim) => neovim.probe().await,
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
            (Self::Neovim(neovim), Order::Show(piece, marks)) => neovim.show(piece, marks).await,
            (Self::Neovim(neovim), Order::Mark(piece, marks)) => neovim.mark(piece, marks).await,
            (Self::Neovim(neovim), Order::Clear) => neovim.clear().await,
            (Self::Neovim(neovim), Order::Visit(piece)) => neovim.visit(piece).await,
            (Self::Neovim(neovim), Order::Select(want)) => {
                let selected = neovim.selection().await?;
                return Ok(Report::Selected(*want, selected));
            }
            (Self::Neovim(neovim), Order::Point) => {
                return neovim.point().await.map(Report::Pointed);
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
    /// No choice was made and neither editor answered; with the one looked for first.
    Unanswered(Known, Fault),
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
            Self::Unanswered(editor, fault) => Found::Unanswered(editor, fault),
        }
    }
}

impl Found {
    /// One sentence for the opening notice, when there is something to say.
    pub(crate) fn sentence(&self) -> Option<String> {
        match self {
            Self::Live(follower, note) => {
                let mut said = format!(
                    "Each piece is shown in {}, so the code pane is hidden; {{key code}} shows it.",
                    follower.name()
                );
                if let Some(note) = note {
                    said.push_str(&format!(" {note}"));
                }
                Some(said)
            }
            Self::Down(follower, fault) => {
                let remedy = match follower.kind() {
                    Kind::Known(editor) => editor.remedy(),
                    Kind::Template => "set follow to a command that runs",
                };
                Some(format!(
                    "{} did not answer ({}), so the code is shown in the pane until it does; \
                     {remedy} and the next piece goes there.",
                    follower.name(),
                    Unclosed(fault)
                ))
            }
            Self::Unanswered(_, fault) if fault.trouble == Trouble::Unstarted => None,
            Self::Unanswered(editor, _) => Some(format!(
                "{editor} did not answer, so the code is shown in the pane; to read it in \
                 {editor}, {} and press {{key follow}}.",
                editor.remedy()
            )),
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

/// Looks for the chosen follower, or for an Emacs server when nothing was chosen, probing the
/// editor once within [`PROBE`]; the editor defines its highlight then. Neovim is looked for only
/// when it was chosen.
pub(crate) async fn reach(
    choice: Option<Choice>,
    highlight: &Setting<Highlight>,
) -> Found<Follower> {
    let probe = async |follower: Follower| {
        let probed = tokio::time::timeout(PROBE, follower.probe())
            .await
            .unwrap_or_else(|_| Err(Fault::slow(PROBE)));
        let note = |paint: Paint| match follower.kind() {
            Kind::Known(editor) => paint.note(highlight, editor),
            Kind::Template => None,
        };
        match probed {
            Ok(paint) => Ok((note(paint), follower)),
            Err(fault) => Err((follower, fault)),
        }
    };
    let Some(choice) = choice else {
        return match probe(Known::Emacs.usual(&highlight.value).1).await {
            Ok((note, follower)) => Found::Live(follower, note),
            Err((_, fault)) => Found::Unanswered(Known::Emacs, fault),
        };
    };
    match Follower::chosen(&choice, &highlight.value) {
        None => Found::Off,
        Some(follower @ Follower::Template(_)) => Found::Live(follower, None),
        Some(follower) => match probe(follower).await {
            Ok((note, follower)) => Found::Live(follower, note),
            Err((follower, fault)) => Found::Down(follower, fault),
        },
    }
}

#[cfg(test)]
mod emacs_tests;

#[cfg(test)]
mod neovim_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_spelled_as_it_is_parsed() {
        for spelled in [
            "none",
            "emacs",
            "emacs:/tmp/x y/server",
            "nvim",
            "nvim:/tmp/x y/nvim.sock",
            "nvim:127.0.0.1:6666",
            "code --goto {file}:{first}",
        ] {
            assert_eq!(Choice::parse(spelled).unwrap().spelling(), spelled);
        }
        assert_eq!(
            Choice::parse("emacs:work"),
            Ok(Choice::Emacs(Server::Named("work".into())))
        );
        assert!(Choice::parse("emacs:").is_err());
        assert_eq!(
            Choice::parse("nvim:/run/nvim.1.0"),
            Ok(Choice::Neovim(Address::Named("/run/nvim.1.0".into())))
        );
        assert!(Choice::parse("nvim:").is_err());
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
