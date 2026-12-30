//! Neovim as the follower, through `nvim --server <address> --remote-expr`. Every line of Lua
//! quack sends Neovim is in `neovim.lua`, sent whole with each question beside the question
//! itself as JSON, so no word of a file name or a title is ever read as code.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::SystemTime;

use host::{Delta, Span};
use serde_json::{Value, json};
use tokio::process::Command;
use tui::Old;

use super::{Fault, Marks, Paint, Piece, Pointed, Selected};
use crate::highlight::{Colour, Highlight, indexed};

const PROGRAM: &str = "nvim";

const LUA: &str = include_str!("neovim.lua");

/// Runs [`LUA`] on the question, which is the second of the two strings the expression is given.
const CALL: &str = "assert(loadstring(_A[1]))(vim.json.decode(_A[2]))";

/// Which Neovim to ask: the one quack finds by itself, or the one that listens at an address.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Address {
    Usual,
    Named(String),
}

/// The Neovim that follows: where it listens, and the highlight `QuackPiece` is defined for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Neovim {
    pub(crate) address: Address,
    pub(crate) highlight: Highlight,
}

/// Where quack looks for a Neovim it was given no address of.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Haunts {
    /// The Neovim whose terminal quack runs in, as `$NVIM` names it.
    pub(crate) parent: Option<String>,
    /// The directories Neovim keeps in, or one level under, the socket each instance opens.
    pub(crate) run: Vec<PathBuf>,
}

impl Haunts {
    /// The places this process's environment gives.
    pub(crate) fn here() -> Self {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let user = set("USER").unwrap_or_default();
        let temporary = set("TMPDIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
        let mut shared = std::ffi::OsString::from("nvim.");
        shared.push(user);
        Self {
            parent: set("NVIM").and_then(|address| address.into_string().ok()),
            run: set("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .into_iter()
                .chain([temporary.join(shared)])
                .collect(),
        }
    }

    /// The addresses to try, in order: the parent alone when there is one, else every socket a
    /// Neovim opened for itself, the newest first.
    fn addresses(&self) -> Vec<Sought> {
        if let Some(parent) = &self.parent {
            return vec![Sought::Parent(parent.clone())];
        }
        let mut sockets: Vec<(SystemTime, PathBuf)> = self
            .run
            .iter()
            .flat_map(|dir| entries(dir))
            .flat_map(|path| match path.is_dir() {
                true => entries(&path),
                false => vec![path],
            })
            .filter(|path| {
                let name = path.file_name().and_then(|name| name.to_str());
                name.is_some_and(|name| name.starts_with("nvim.") && name.ends_with(".0"))
            })
            .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
            .collect();
        sockets.sort_by(|a, b| b.cmp(a));
        let found = sockets.into_iter();
        found
            .filter_map(|(_, path)| Some(Sought::Found(path.to_str()?.to_owned())))
            .collect()
    }
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let listed = std::fs::read_dir(dir).into_iter().flatten().flatten();
    listed.map(|entry| entry.path()).collect()
}

/// An address quack came by itself, and how.
enum Sought {
    Parent(String),
    /// A socket found on the disk, which may be of a Neovim no one looks at, such as one a
    /// plugin runs; it is taken only when it has an interface attached.
    Found(String),
}

impl Neovim {
    /// Whether Neovim answers, and what came of defining the highlight.
    pub(super) async fn probe(&self) -> Result<Paint, Fault> {
        let answer = self.ask(json!({ "what": "probe" })).await?;
        match answer["paint"].as_str() {
            Some("set") => Ok(Paint::Set),
            Some("unknown") => Ok(Paint::Unknown),
            Some("owners") => Ok(Paint::Owners),
            _ => Err(odd("the probe", &answer)),
        }
    }

    pub(super) async fn show(&self, piece: &Piece, marks: &Marks) -> Result<(), Fault> {
        let question = |shown| {
            json!({
                "what": "show",
                "file": path(&piece.file()),
                "first": piece.span.first,
                "last": piece.span.last,
                "title": piece.title,
                "hunks": hunks(&marks.delta, shown, &piece.span),
            })
        };
        self.ask(fitting(marks, question)).await.map(drop)
    }

    pub(super) async fn mark(&self, piece: &Piece, marks: &Marks) -> Result<(), Fault> {
        let question = |shown| {
            json!({
                "what": "mark",
                "file": path(&piece.file()),
                "hunks": hunks(&marks.delta, shown, &piece.span),
            })
        };
        self.ask(fitting(marks, question)).await.map(drop)
    }

    pub(super) async fn clear(&self) -> Result<(), Fault> {
        self.ask(json!({ "what": "clear" })).await.map(drop)
    }

    pub(super) async fn visit(&self, piece: &Piece) -> Result<(), Fault> {
        let question = json!({
            "what": "visit",
            "file": path(&piece.file()),
            "line": piece.span.first,
        });
        self.ask(question).await.map(drop)
    }

    pub(super) async fn selection(&self) -> Result<Selected, Fault> {
        let answer = self.ask(json!({ "what": "selection" })).await?;
        selected(&answer).ok_or_else(|| odd("the question for its selection", &answer))
    }

    pub(super) async fn point(&self) -> Result<Pointed, Fault> {
        let answer = self.ask(json!({ "what": "point" })).await?;
        pointed(&answer).ok_or_else(|| odd("the question for the name under the cursor", &answer))
    }

    /// The highlight as `neovim.lua` reads it.
    fn highlight(&self) -> Value {
        match &self.highlight {
            Highlight::Derived => json!({}),
            Highlight::Colour(Colour::Rgb(r, g, b)) => json!({
                "colour": format!("#{r:02x}{g:02x}{b:02x}"),
                "cterm": indexed(*r, *g, *b),
            }),
            Highlight::Colour(Colour::Named(name)) => json!({ "colour": name }),
            Highlight::Face(face) => json!({ "group": face.name() }),
        }
    }

    /// Asks the Neovim at the address, or the first of those quack finds that answers.
    async fn ask(&self, question: Value) -> Result<Value, Fault> {
        match &self.address {
            Address::Named(address) => self.send(address, question, false).await,
            Address::Usual => self.seek(&Haunts::here(), question).await,
        }
    }

    async fn seek(&self, haunts: &Haunts, question: Value) -> Result<Value, Fault> {
        for sought in haunts.addresses() {
            let (address, seen) = match &sought {
                Sought::Parent(address) => (address, false),
                Sought::Found(address) => (address, true),
            };
            match (self.send(address, question.clone(), seen).await, sought) {
                (Err(_), Sought::Found(_)) => {}
                (answer, Sought::Found(_) | Sought::Parent(_)) => return answer,
            }
        }
        Err(Fault::refused("no running Neovim was found".into()))
    }

    /// Sends one question to the Neovim at `address`, which must be one someone looks at when
    /// `seen` says so, and gives back its answer.
    async fn send(&self, address: &str, mut question: Value, seen: bool) -> Result<Value, Fault> {
        question["highlight"] = self.highlight();
        question["seen"] = Value::Bool(seen);
        let expression = format!(
            "luaeval({}, [{}, {}])",
            vim(CALL),
            vim(LUA),
            vim(&question.to_string())
        );
        let output = Command::new(PROGRAM)
            .arg("--server")
            .arg(address)
            .arg("--remote-expr")
            .arg(expression)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| Fault::unstarted(PROGRAM, &error))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            let first = said.lines().map(str::trim).find(|line| !line.is_empty());
            return Err(Fault::refused(first.map_or_else(
                || format!("nvim ended with {}", output.status),
                |line| line.trim_end_matches('.').to_owned(),
            )));
        }
        let printed = String::from_utf8_lossy(&output.stdout);
        let answer: Value = serde_json::from_str(printed.trim()).map_err(|_| {
            Fault::refused(format!(
                "Neovim answered with {}, which quack does not understand",
                printed.trim()
            ))
        })?;
        match answer["fault"].as_str() {
            Some(fault) => Err(Fault::refused(fault.to_owned())),
            None => Ok(answer),
        }
    }
}

fn odd(question: &str, answer: &Value) -> Fault {
    Fault::refused(format!(
        "Neovim answered {question} with {answer}, which quack does not understand"
    ))
}

/// The most bytes of marks one question carries: the system bounds how long an argument may be.
const MOST: usize = 96 * 1024;

/// The question with the removed lines that are to show, or fewer of them when they are too many
/// for one question.
fn fitting(marks: &Marks, question: impl Fn(Option<Old>) -> Value) -> Value {
    [Some(marks.old), Some(Old::Brief)]
        .into_iter()
        .map(&question)
        .find(|asked| asked.to_string().len() <= MOST)
        .unwrap_or_else(|| question(None))
}

/// What the change did, as `neovim.lua` marks it, with the removed lines that `shown` says, if any.
fn hunks(delta: &Delta, shown: Option<Old>, span: &Span) -> Value {
    let edited = match delta {
        // The marks of a new file stop where the file does.
        Delta::Created => {
            return json!([{ "kind": "made", "first": 1, "added": u32::MAX, "rest": 0, "lines": [] }]);
        }
        Delta::Unchanged | Delta::Deleted(_) => return json!([]),
        Delta::Edited(hunks) => hunks,
    };
    let hunks = edited.iter().map(|hunk| {
        let kind = match (hunk.added, hunk.removed.is_empty()) {
            (0, _) => "gone",
            (_, true) => "added",
            (_, false) => "modified",
        };
        let held = shown.map(|old| old.held(hunk, span));
        let (lines, rest) = held.map_or((&[][..], 0), |held| (held.lines, held.rest));
        json!({ "kind": kind, "first": hunk.first, "added": hunk.added, "rest": rest, "lines": lines })
    });
    Value::Array(hunks.collect())
}

/// `text` as a Vim string literal, in which only the quote that would end it has a meaning.
fn vim(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn path(file: &Path) -> String {
    file.to_string_lossy().into_owned()
}

fn line(answer: &Value, field: &str) -> Option<u32> {
    answer[field].as_u64().and_then(|line| line.try_into().ok())
}

/// What the script answered for the selection: lines of a file, or no file.
fn selected(answer: &Value) -> Option<Selected> {
    let Some(file) = answer.get("file") else {
        return Some(Selected::Nothing);
    };
    Some(Selected::Lines {
        file: PathBuf::from(file.as_str()?),
        first: line(answer, "first")?,
        last: line(answer, "last")?,
    })
}

/// What the script answered for the cursor: a name on a line of a file, or none.
fn pointed(answer: &Value) -> Option<Pointed> {
    let Some(file) = answer.get("file") else {
        return Some(Pointed::Nothing);
    };
    Some(Pointed::Name {
        name: answer["name"].as_str()?.to_owned(),
        file: PathBuf::from(file.as_str()?),
        line: line(answer, "line")?,
    })
}

#[cfg(test)]
impl Neovim {
    /// Asks as [`Address::Usual`] does, looking in `haunts`.
    pub(super) async fn probe_in(&self, haunts: &Haunts) -> Result<Paint, Fault> {
        self.seek(haunts, json!({ "what": "probe" }))
            .await
            .map(|_| Paint::Set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vim_string_doubles_the_quote_and_leaves_the_rest() {
        assert_eq!(vim("plain"), "'plain'");
        assert_eq!(vim("it's \"x\"\n\\"), "'it''s \"x\"\n\\'");
    }

    #[test]
    fn the_answers_are_read_and_an_odd_one_is_not() {
        assert_eq!(
            selected(&json!({ "paint": "set" })),
            Some(Selected::Nothing)
        );
        assert_eq!(
            selected(&json!({ "file": "/a b", "first": 3, "last": 7 })),
            Some(Selected::Lines {
                file: PathBuf::from("/a b"),
                first: 3,
                last: 7
            })
        );
        assert_eq!(
            selected(&json!({ "file": "/a", "first": "x", "last": 7 })),
            None
        );
        assert_eq!(pointed(&json!({})), Some(Pointed::Nothing));
        assert_eq!(
            pointed(&json!({ "file": "/a", "line": 12, "name": "apply" })),
            Some(Pointed::Name {
                name: "apply".into(),
                file: PathBuf::from("/a"),
                line: 12
            })
        );
        assert_eq!(pointed(&json!({ "file": "/a", "line": 12 })), None);
    }

    #[test]
    fn the_parent_is_the_only_address_tried_when_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("nvim.1.0"), "").unwrap();
        let haunts = Haunts {
            parent: Some("/parent".into()),
            run: vec![dir.path().to_owned()],
        };
        assert!(matches!(&haunts.addresses()[..], [Sought::Parent(at)] if at == "/parent"));
    }

    #[test]
    fn sockets_are_found_in_a_run_directory_and_one_level_under_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("x")).unwrap();
        for name in ["nvim.1.0", "x/nvim.22.0", "other.sock", "x/nvim.log"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let haunts = Haunts {
            parent: None,
            run: vec![dir.path().to_owned(), dir.path().join("missing")],
        };
        let mut found: Vec<String> = haunts
            .addresses()
            .into_iter()
            .map(|sought| match sought {
                Sought::Found(at) => at.rsplit('/').next().unwrap().to_owned(),
                Sought::Parent(_) => panic!("there is no parent"),
            })
            .collect();
        found.sort();
        assert_eq!(found, ["nvim.1.0", "nvim.22.0"]);
    }
}
