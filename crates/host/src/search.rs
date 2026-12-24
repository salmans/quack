//! `search`: the workspace's text and its file names, searched in this process. The walk leaves
//! out what git ignores, git's own directory and the owner's secrets, and follows no link.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use globset::{GlobBuilder, GlobMatcher};
use ignore::types::TypesBuilder;
use ignore::{DirEntry, WalkBuilder};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::bindings::quack::workspace::search::{Hit, Hits, Line, Listing, Query, Refusal};
use crate::files::Workspace;
use crate::permit::{Secrets, Want};
use crate::read::{Answered, Import, Read};

/// The most lines a search gives, the ones around the matches included, and files a listing does.
const LINES: usize = 5_000;
const FILES: usize = 1_000;
/// A longer line is cut: such lines are generated code.
const WIDTH: usize = 500;
/// A larger file is not searched.
const SIZE: u64 = 8 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(30);

/// `search.grep`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Grep {
    pub(crate) query: Query,
}

/// `search.glob`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Glob {
    pub(crate) pattern: String,
    pub(crate) within: Option<String>,
}

impl Import for Grep {
    const NAME: &'static str = "grep";

    type Answer = Result<Hits, Refusal>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        let query = self.query.clone();
        let sought = Sought::new(&query)?;
        let walk = Walk::over(workspace, query.within.as_deref()).await?;
        apart(move || walk.grep(&sought, &query)).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Grep(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Grep(answered) => Some(answered),
            _ => None,
        }
    }
}

impl Import for Glob {
    const NAME: &'static str = "glob";

    type Answer = Result<Listing, Refusal>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        let named = Named::new(&self.pattern)?;
        let walk = Walk::over(workspace, self.within.as_deref()).await?;
        apart(move || walk.glob(&named)).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Glob(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Glob(answered) => Some(answered),
            _ => None,
        }
    }
}

/// Runs a search off the threads that serve the session and the screen.
async fn apart<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(Refusal::Malformed(format!("The search failed: {error}."))))
}

/// A glob over paths relative to where the search starts. One without a slash is matched
/// against the file's name, at any depth.
struct Named(GlobMatcher);

impl Named {
    fn new(pattern: &str) -> Result<Self, Refusal> {
        let deep = match pattern.contains('/') {
            true => pattern.trim_start_matches("./").to_owned(),
            false => format!("**/{pattern}"),
        };
        let glob = GlobBuilder::new(&deep).literal_separator(true).build();
        let glob = glob.map_err(|error| {
            Refusal::Malformed(format!("\"{pattern}\" is not a glob: {}.", error.kind()))
        })?;
        Ok(Self(glob.compile_matcher()))
    }

    fn matches(&self, path: &Path) -> bool {
        self.0.is_match(path)
    }
}

/// What a query looks for, compiled.
struct Sought {
    pattern: Regex,
    glob: Option<Named>,
}

impl Sought {
    fn new(query: &Query) -> Result<Self, Refusal> {
        let pattern = RegexBuilder::new(&query.pattern)
            .case_insensitive(query.ignore_case)
            .multi_line(true)
            .dot_matches_new_line(query.multiline)
            .build()
            .map_err(|error| Refusal::Malformed(format!("The pattern does not read: {error}")))?;
        let glob = query.glob.as_deref().map(Named::new).transpose()?;
        Ok(Self { pattern, glob })
    }
}

/// The files a search goes over.
struct Walk {
    /// What the paths given are relative to.
    workspace: Workspace,
    from: PathBuf,
    secrets: Secrets,
    deadline: Instant,
}

impl Walk {
    async fn over(workspace: &Workspace, within: Option<&str>) -> Result<Self, Refusal> {
        let from = workspace
            .resolve(within.unwrap_or("."), Want::Search)
            .await
            .map_err(Refusal::Unreachable)?;
        Ok(Self {
            workspace: workspace.clone(),
            from: from.0,
            secrets: workspace.gate().permit().standing().secrets,
            deadline: Instant::now() + PATIENCE,
        })
    }

    fn entries(
        &self,
        kind: Option<&str>,
    ) -> Result<impl Iterator<Item = Result<DirEntry, Refusal>>, Refusal> {
        let mut builder = WalkBuilder::new(&self.from);
        builder
            .hidden(false)
            .sort_by_file_path(|a, b| a.cmp(b))
            .filter_entry({
                let (secrets, from) = (self.secrets.clone(), self.from.clone());
                move |entry| {
                    let below = entry.path().strip_prefix(&from).unwrap_or(entry.path());
                    entry.file_name() != ".git" && !secrets.hold(below)
                }
            });
        if let Some(kind) = kind {
            let mut types = TypesBuilder::new();
            types.add_defaults().select(kind);
            let types = types.build().map_err(|_| {
                Refusal::Malformed(format!(
                    "\"{kind}\" is not a kind of file the search knows; give a glob instead."
                ))
            })?;
            builder.types(types);
        }
        let deadline = self.deadline;
        let late = Refusal::TooSlow(u32::try_from(PATIENCE.as_secs()).unwrap_or(u32::MAX));
        let files = builder.build().filter_map(move |entry| {
            if Instant::now() > deadline {
                return Some(Err(late.clone()));
            }
            // What cannot be read is passed over, as the rest still answers.
            let entry = entry.ok()?;
            entry
                .file_type()
                .is_some_and(|kind| kind.is_file())
                .then_some(Ok(entry))
        });
        Ok(files)
    }

    /// The path a glob is matched against: below where the search starts, or the name of the
    /// one file searched.
    fn below<'a>(&self, path: &'a Path) -> &'a Path {
        match path.strip_prefix(&self.from) {
            Ok(below) if !below.as_os_str().is_empty() => below,
            _ => path.file_name().map_or(path, Path::new),
        }
    }

    fn glob(&self, named: &Named) -> Result<Listing, Refusal> {
        let mut found: Vec<(SystemTime, PathBuf)> = Vec::new();
        for entry in self.entries(None)? {
            let entry = entry?;
            if named.matches(self.below(entry.path())) {
                let modified = entry.metadata().ok().and_then(|data| data.modified().ok());
                found.push((
                    modified.unwrap_or(SystemTime::UNIX_EPOCH),
                    entry.into_path(),
                ));
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let cut = found.len() > FILES;
        found.truncate(FILES);
        let paths = found.iter().map(|(_, path)| self.workspace.shown(path));
        Ok(Listing {
            paths: paths.collect(),
            cut,
        })
    }

    fn grep(&self, sought: &Sought, query: &Query) -> Result<Hits, Refusal> {
        let mut hits = Hits {
            files: Vec::new(),
            cut: false,
        };
        let mut room = LINES;
        for entry in self.entries(query.kind.as_deref())? {
            let entry = entry?;
            let named = |glob: &Named| glob.matches(self.below(entry.path()));
            if !sought.glob.as_ref().is_none_or(named) {
                continue;
            }
            let Some(text) = text(&entry) else { continue };
            let mut lines = matching(&text, sought, query);
            if lines.is_empty() {
                continue;
            }
            if lines.len() > room {
                hits.cut = true;
                lines.truncate(room);
            }
            room -= lines.len();
            if !lines.is_empty() {
                hits.files.push(Hit {
                    path: self.workspace.shown(entry.path()),
                    lines,
                });
            }
            if hits.cut {
                break;
            }
        }
        Ok(hits)
    }
}

/// The text of a file, unless it is too large or is not text.
fn text(entry: &DirEntry) -> Option<String> {
    let size = entry.metadata().ok()?.len();
    let bytes = (size <= SIZE).then(|| std::fs::read(entry.path()))?.ok()?;
    (!bytes.contains(&0)).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// The lines of a text that match, with those asked for around them.
fn matching(text: &str, sought: &Sought, query: &Query) -> Vec<Line> {
    let lines: Vec<&str> = text.lines().collect();
    let mut matched = vec![false; lines.len()];
    match query.multiline {
        false => {
            for (line, matched) in lines.iter().zip(&mut matched) {
                *matched = sought.pattern.is_match(line);
            }
        }
        true => {
            // Where each line starts, to find those a match lies on.
            let starts: Vec<usize> = std::iter::once(0)
                .chain(text.match_indices('\n').map(|(at, _)| at + 1))
                .collect();
            let on = |at: usize| starts.partition_point(|start| *start <= at) - 1;
            for found in sought.pattern.find_iter(text) {
                let last = on(found.end().saturating_sub(1).max(found.start()));
                for n in on(found.start())..=last {
                    if let Some(matched) = matched.get_mut(n) {
                        *matched = true;
                    }
                }
            }
        }
    }
    let (before, after) = (query.before as usize, query.after as usize);
    let mut given = vec![false; lines.len()];
    for n in (0..lines.len()).filter(|n| matched[*n]) {
        let last = n.saturating_add(after).min(lines.len() - 1);
        given[n.saturating_sub(before)..=last].fill(true);
    }
    let kept = (0..lines.len()).filter(|n| given[*n]);
    kept.map(|n| Line {
        number: u32::try_from(n + 1).unwrap_or(u32::MAX),
        text: short(lines[n]),
        matches: matched[n],
    })
    .collect()
}

fn short(line: &str) -> String {
    match line.char_indices().nth(WIDTH) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::quack::workspace::files::Failure;

    fn workspace() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in [
            (
                "src/a.rs",
                "fn one() {}\n\nstruct Two;\nfn three() {\n    one();\n}\n",
            ),
            ("src/deep/b.rs", "// ONE\n"),
            ("notes.md", "one note\n"),
            (".hidden/c.rs", "one hidden\n"),
            (".git/config", "one token\n"),
            ("app/.env", "one=secret\n"),
            ("out/built.rs", "one built\n"),
            (".gitignore", "out/\n"),
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(dir.path().join("one.bin"), b"one\0two").unwrap();
        let workspace = Workspace::open(dir.path()).unwrap();
        (dir, workspace)
    }

    fn query(pattern: &str) -> Query {
        Query {
            pattern: pattern.into(),
            within: None,
            glob: None,
            kind: None,
            ignore_case: false,
            multiline: false,
            before: 0,
            after: 0,
        }
    }

    async fn grep(workspace: &Workspace, query: Query) -> Vec<String> {
        let hits = Grep { query }.answer(workspace).await.unwrap();
        let line = |path: &str, line: &Line| {
            let mark = if line.matches { ':' } else { '-' };
            format!("{path}{mark}{}{mark}{}", line.number, line.text)
        };
        let files = hits.files.iter();
        files
            .flat_map(|hit| hit.lines.iter().map(|l| line(&hit.path, l)))
            .collect()
    }

    async fn glob(workspace: &Workspace, pattern: &str, within: Option<&str>) -> Vec<String> {
        let glob = Glob {
            pattern: pattern.into(),
            within: within.map(str::to_owned),
        };
        let mut paths = glob.answer(workspace).await.unwrap().paths;
        paths.sort();
        paths
    }

    #[tokio::test]
    async fn a_search_leaves_out_what_is_ignored_binary_gits_own_or_secret() {
        let (_dir, ws) = workspace();
        assert_eq!(
            grep(&ws, query("one")).await,
            [
                ".hidden/c.rs:1:one hidden",
                "notes.md:1:one note",
                "src/a.rs:1:fn one() {}",
                "src/a.rs:5:    one();",
            ]
        );
        assert_eq!(
            glob(&ws, "*", None).await,
            [
                ".gitignore",
                ".hidden/c.rs",
                "notes.md",
                "one.bin",
                "src/a.rs",
                "src/deep/b.rs"
            ]
        );
    }

    #[tokio::test]
    async fn a_search_is_narrowed_by_place_glob_kind_and_case() {
        let (_dir, ws) = workspace();
        let narrowed = |narrow: fn(&mut Query)| {
            let mut query = query("one");
            narrow(&mut query);
            query
        };
        let markdown = ["notes.md:1:one note"];
        assert_eq!(
            grep(&ws, narrowed(|q| q.glob = Some("*.md".into()))).await,
            markdown
        );
        assert_eq!(
            grep(&ws, narrowed(|q| q.kind = Some("markdown".into()))).await,
            markdown
        );
        assert_eq!(
            grep(&ws, narrowed(|q| q.within = Some("notes.md".into()))).await,
            markdown
        );
        let deep = narrowed(|q| {
            q.within = Some("src/deep".into());
            q.ignore_case = true;
        });
        assert_eq!(grep(&ws, deep).await, ["src/deep/b.rs:1:// ONE"]);
        assert_eq!(glob(&ws, "src/*.rs", None).await, ["src/a.rs"]);
        assert_eq!(
            glob(&ws, "src/**/*.rs", None).await,
            ["src/a.rs", "src/deep/b.rs"]
        );
        assert_eq!(glob(&ws, "*.rs", Some("src/deep")).await, ["src/deep/b.rs"]);
    }

    #[tokio::test]
    async fn a_match_comes_with_the_lines_around_it_and_may_span_lines() {
        let (_dir, ws) = workspace();
        let around = Query {
            before: 1,
            after: 1,
            ..query("Two")
        };
        assert_eq!(
            grep(&ws, around).await,
            [
                "src/a.rs-2-",
                "src/a.rs:3:struct Two;",
                "src/a.rs-4-fn three() {"
            ]
        );
        let spanning = "three.*?one";
        assert!(grep(&ws, query(spanning)).await.is_empty());
        let multiline = Query {
            multiline: true,
            ..query(spanning)
        };
        assert_eq!(
            grep(&ws, multiline).await,
            ["src/a.rs:4:fn three() {", "src/a.rs:5:    one();"]
        );
        assert_eq!(
            grep(&ws, query("^fn t.*\\{$")).await,
            ["src/a.rs:4:fn three() {"]
        );
    }

    #[tokio::test]
    async fn what_cannot_be_searched_is_refused_with_why() {
        let (_dir, ws) = workspace();
        let within = |path: &str| Query {
            within: Some(path.into()),
            ..query("one")
        };
        let refused = async |query: Query| Grep { query }.answer(&ws).await.unwrap_err();
        let unreachable = Refusal::Unreachable;
        assert_eq!(refused(within("/")).await, unreachable(Failure::Refused));
        assert_eq!(
            refused(within("../none")).await,
            unreachable(Failure::OutsideWorkspace)
        );
        assert_eq!(refused(within("none")).await, unreachable(Failure::Missing));
        assert_eq!(
            refused(within("app/.env")).await,
            unreachable(Failure::Kept)
        );
        let kind = Query {
            kind: Some("klingon".into()),
            ..query("one")
        };
        for wrong in [query("("), kind] {
            assert!(matches!(refused(wrong).await, Refusal::Malformed(_)));
        }
    }

    #[tokio::test]
    async fn a_search_with_too_many_lines_is_cut_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n".repeat(LINES + 1)).unwrap();
        std::fs::write(dir.path().join("b.txt"), "one".repeat(WIDTH)).unwrap();
        let ws = Workspace::open(dir.path()).unwrap();
        let hits = Grep {
            query: query("one"),
        }
        .answer(&ws)
        .await
        .unwrap();
        assert!(hits.cut);
        assert_eq!(hits.files.len(), 1);
        assert_eq!(hits.files[0].lines.len(), LINES);
        let long = Query {
            within: Some("b.txt".into()),
            ..query("one")
        };
        let hits = Grep { query: long }.answer(&ws).await.unwrap();
        assert_eq!(hits.files[0].lines[0].text.chars().count(), WIDTH + 1);
        assert!(!hits.cut);
    }
}
