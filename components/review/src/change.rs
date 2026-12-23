use std::collections::HashMap;

use crate::bindings::exports::quack::skill::session::{Delta, Excerpt, Hunk};
use crate::bindings::quack::workspace::files::Span;
use crate::bindings::quack::workspace::history;
use crate::inner::Inner;
use crate::refusal::{Reader, Refusal};
use crate::text::Closing;
use crate::view::Spot;

/// What the code under review is compared with, and what that says of each file shown so far.
#[derive(Debug, Default)]
pub(crate) struct Comparison {
    base: Option<Base>,
    deltas: HashMap<String, Delta>,
}

/// The commit a change started from. Only [`Base::find`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Base {
    /// The revision as the agent named it.
    name: String,
    commit: String,
}

/// Why a revision is not one to compare with.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Baseless {
    /// It is blank, a range or an option.
    NotOne(String),
    /// It shares no history with what is checked out.
    Unrelated(String),
}

/// How git is asked what changed in one file.
enum Scope {
    /// Between two commits, by the file's path in the repository.
    Range { range: String, path: String },
    /// From a commit to the file as it is on disk, by its path in the workspace.
    Tree { commit: String, path: String },
}

impl Comparison {
    /// Compares with `base` from now on, or with a pull request's own base alone.
    pub(crate) fn start(&mut self, base: Option<Base>) {
        *self = Self {
            base,
            deltas: HashMap::new(),
        };
    }

    /// Forgets what was read of each file, as after a new commit of a pull request.
    pub(crate) fn forget(&mut self) {
        self.deltas.clear();
    }

    /// The span with what is known to have changed in its file.
    pub(crate) fn excerpt(&self, span: &Span) -> Excerpt {
        Excerpt {
            span: span.clone(),
            delta: self
                .deltas
                .get(&span.path)
                .cloned()
                .unwrap_or(Delta::Unchanged),
            places: Vec::new(),
            trail: Vec::new(),
            bookmarks: Vec::new(),
        }
    }
}

impl Base {
    /// The commit where the revision and what is checked out parted.
    pub(crate) async fn find(inner: &impl Inner, name: &str) -> Result<Self, Refusal> {
        let name = name.trim();
        let one = !name.is_empty()
            && !name.starts_with('-')
            && !name.contains("..")
            && !name.contains(char::is_whitespace);
        if !one {
            return Err(Baseless::NotOne(name.into()).into());
        }
        let args = ["merge-base", name, "HEAD"].map(String::from).to_vec();
        match inner.git(args).await?.trim() {
            "" => Err(Baseless::Unrelated(name.into()).into()),
            commit => Ok(Self {
                name: name.into(),
                commit: commit.into(),
            }),
        }
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

impl Scope {
    /// How to ask about the file at `path`, if it is compared with anything: a pull request's
    /// files with its base, and any other with the base the plan gave.
    fn of(inner: &impl Inner, path: &str) -> Option<Self> {
        if let Some(pull) = inner.opened()
            && let Some(path) = path
                .strip_prefix(&pull.directory)
                .and_then(|path| path.strip_prefix('/'))
        {
            return Some(Self::Range {
                range: format!("{}...{}", pull.base_commit, pull.head_commit),
                path: path.into(),
            });
        }
        let base = inner.comparison(|comparison| comparison.base.clone())?;
        Some(Self::Tree {
            commit: base.commit,
            path: path.into(),
        })
    }

    fn diff(&self) -> Vec<String> {
        let (since, path) = match self {
            // The pathspec counts from the repository's root, which may be above the workspace.
            Self::Range { range, path } => (range.clone(), format!(":/{path}")),
            Self::Tree { commit, path } => (commit.clone(), path.clone()),
        };
        vec!["diff".into(), "-U0".into(), since, "--".into(), path]
    }

    async fn ask(&self, inner: &impl Inner) -> Result<Delta, history::Refusal> {
        let diff = inner.git(self.diff()).await?;
        // A diff leaves out a file git does not track yet, which is as new as a file can be.
        if let (true, Self::Tree { path, .. }) = (diff.is_empty(), self) {
            let args = ["ls-files", "--others", "--exclude-standard", "--", path];
            let untracked = inner.git(args.map(String::from).to_vec()).await?;
            return Ok(match untracked.is_empty() {
                true => Delta::Unchanged,
                false => Delta::Created,
            });
        }
        Ok(parse(&diff))
    }
}

/// Reads what changed in the file on screen unless it is known, and says so when it cannot be.
pub(crate) async fn mark(inner: &impl Inner) -> Option<String> {
    let path = Spot::read(inner).on_screen()?.path.clone();
    if inner.comparison(|comparison| comparison.deltas.contains_key(&path)) {
        return None;
    }
    let (delta, said) = match learn(inner, &path).await {
        Ok(delta) => (delta, None),
        Err(refusal) => {
            let why = Refusal::from(refusal).explain(Reader::Agent);
            let said = format!(
                " What changed in {path} could not be marked for the owner: {}",
                Closing(&why)
            );
            (Delta::Unchanged, Some(said))
        }
    };
    inner.comparison(|comparison| comparison.deltas.insert(path, delta));
    said
}

/// How many lines the file at `path` had before the change deleted it, if the change did; what
/// it held is then known.
pub(crate) async fn deleted(inner: &impl Inner, path: &str) -> Option<u32> {
    let delta = learn(inner, path).await.ok()?;
    let Delta::Deleted(lines) = &delta else {
        return None;
    };
    let count = u32::try_from(lines.len()).ok()?;
    inner.comparison(|comparison| comparison.deltas.insert(path.into(), delta));
    Some(count)
}

async fn learn(inner: &impl Inner, path: &str) -> Result<Delta, history::Refusal> {
    match Scope::of(inner, path) {
        Some(scope) => scope.ask(inner).await,
        None => Ok(Delta::Unchanged),
    }
}

/// What git's diff of one file says of it. Anything that is not a hunk's line ends the hunk, so
/// context lines and the host's note on output it cut are passed over.
fn parse(diff: &str) -> Delta {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut lines = diff.lines().peekable();
    while let Some(line) = lines.next_if(|line| !line.starts_with("@@ ")) {
        if line.starts_with("new file mode ") {
            return Delta::Created;
        }
        if line.starts_with("deleted file mode ") {
            let gone = lines
                .skip_while(|line| !line.starts_with("@@ "))
                .filter_map(|line| line.strip_prefix('-'));
            return Delta::Deleted(gone.map(String::from).collect());
        }
    }
    while let Some(line) = lines.next() {
        let Some(mut next) = start(line) else {
            continue;
        };
        let mut open = None;
        while let Some(line) = lines.next_if(|line| !line.starts_with("@@ ")) {
            match line.split_at_checked(1) {
                Some(("-", old)) => {
                    let hunk = open.get_or_insert_with(|| blank(next));
                    hunk.removed.push(old.into());
                }
                Some(("+", _)) => {
                    open.get_or_insert_with(|| blank(next)).added += 1;
                    next += 1;
                }
                Some(("\\", _)) => {}
                Some((" ", _)) | None => {
                    hunks.extend(open.take());
                    next += 1;
                }
                Some(_) => break,
            }
        }
        hunks.extend(open);
    }
    match hunks.is_empty() {
        true => Delta::Unchanged,
        false => Delta::Edited(hunks),
    }
}

fn blank(first: u32) -> Hunk {
    Hunk {
        first,
        added: 0,
        removed: Vec::new(),
    }
}

/// The line a hunk's header, `@@ -4,2 +4,3 @@`, has its first line at. One that puts nothing in
/// names the line before it.
fn start(header: &str) -> Option<u32> {
    let side = header.split(' ').find_map(|word| word.strip_prefix('+'))?;
    match side.split_once(',') {
        Some((before, "0")) => Some(before.parse::<u32>().ok()?.saturating_add(1)),
        Some((first, _)) => first.parse().ok(),
        None => side.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::bindings::exports::quack::skill::session::Body;
    use crate::fake::{Fake, pull, ready, span};
    use crate::inner::{Pulls, Walk};
    use crate::kind::Choice;
    use crate::{tools, view};

    fn hunk(first: u32, added: u32, removed: &[&str]) -> Hunk {
        Hunk {
            first,
            added,
            removed: removed.iter().map(|line| (*line).into()).collect(),
        }
    }

    fn call(fake: &Fake, tool: &str, args: serde_json::Value) -> Result<String, String> {
        let terms = crate::review::Review::default().terms();
        ready(tools::call(fake, terms, tool, &args.to_string()))
            .map(|reply| reply.text)
            .map_err(|refusal| refusal.explain(Reader::Agent))
    }

    fn plan(since: &str) -> serde_json::Value {
        json!({
            "synopsis": "What it does.",
            "parts": [{"title": "all", "about": "It all.", "sections": [{"path": "a.rs", "decisions": 1}]}],
            "compared_with": since,
        })
    }

    /// Walking a.rs, compared with main.
    fn compared() -> Fake {
        let fake = Fake::default().answering(Ok("abc123\n".into()));
        call(&fake, "propose_plan", plan("main")).unwrap();
        fake.begin().unwrap();
        fake
    }

    fn shown(fake: &Fake) -> Excerpt {
        let body = view::render(fake, Choice::Unsaid).panes.remove(0).body;
        match body {
            Body::Code(excerpt) => excerpt,
            other => panic!("no code is shown but {other:?}"),
        }
    }

    const EDITS: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n\
                         @@ -4,2 +4 @@ fn a() {\n--- old\n-two\n+new\n\
                         @@ -9,0 +9,2 @@\n+x\n+y\n\
                         @@ -20 +20,0 @@\n-gone\n\\ No newline at end of file\n";

    #[test]
    fn a_diff_is_read_as_what_each_hunk_put_in_and_took_out() {
        assert_eq!(
            parse(EDITS),
            Delta::Edited(vec![
                hunk(4, 1, &["-- old", "two"]),
                hunk(9, 2, &[]),
                hunk(21, 0, &["gone"]),
            ])
        );
    }

    #[test]
    fn context_between_changes_parts_them_and_a_cut_diff_keeps_what_it_has() {
        assert_eq!(
            parse("@@ -1,5 +1,5 @@\n-a\n+b\n same\n\n-c\n+d\n[cut] 9 more lines were left out."),
            Delta::Edited(vec![hunk(1, 1, &["a"]), hunk(4, 1, &["c"])])
        );
    }

    #[test]
    fn a_file_made_or_deleted_whole_is_said_to_be() {
        assert_eq!(
            parse("diff --git a/n b/n\nnew file mode 100644\n@@ -0,0 +1 @@\n+x\n"),
            Delta::Created
        );
        assert_eq!(
            parse(
                "diff --git a/o b/o\ndeleted file mode 100644\n--- a/o\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-x\n--y\n"
            ),
            Delta::Deleted(vec!["x".into(), "-y".into()])
        );
        assert_eq!(parse(""), Delta::Unchanged);
        assert_eq!(
            parse("old mode 100644\nnew mode 100755\n"),
            Delta::Unchanged
        );
    }

    #[test]
    fn a_piece_carries_what_changed_in_its_file_since_the_base() {
        let fake = compared().answering(Ok(EDITS.into()));
        let show = json!({"path": "a.rs", "first": 1, "last": 5, "title": "a"});
        call(&fake, "show", show.clone()).unwrap();
        assert_eq!(fake.asked(), ["diff", "-U0", "abc123", "--", "a.rs"]);
        let excerpt = shown(&fake);
        assert_eq!(excerpt.span, span("a.rs", 1, 5));
        assert_eq!(excerpt.delta, parse(EDITS));
        // The file's changes are read once.
        let fake = fake.answering(Ok("never asked for".into()));
        call(&fake, "show", show).unwrap();
        assert_eq!(shown(&fake).delta, parse(EDITS));
    }

    #[test]
    fn a_file_git_does_not_track_is_new() {
        let fake = compared()
            .answering(Ok(String::new()))
            .answering(Ok("a.rs\n".into()));
        let show = json!({"path": "a.rs", "first": 1, "last": 5, "title": "a"});
        call(&fake, "show", show).unwrap();
        assert_eq!(shown(&fake).delta, Delta::Created);
    }

    #[test]
    fn a_pull_requests_file_is_compared_over_its_own_range() {
        let fake = Fake::default().hosting(Ok(pull()));
        ready(fake.open("7".into())).unwrap();
        let scope = Scope::of(&fake, ".quack/changes/pull-7/src/a.rs").unwrap();
        let range = format!("{}...{}", pull().base_commit, pull().head_commit);
        assert_eq!(scope.diff(), ["diff", "-U0", &range, "--", ":/src/a.rs"]);
        assert!(Scope::of(&fake, "src/a.rs").is_none());
        assert!(Scope::of(&fake, ".quack/changes/pull-70/a.rs").is_none());
    }

    #[test]
    fn without_anything_to_compare_with_git_is_not_asked() {
        let fake = Fake::walking().answering(Err(history::Refusal::NoGit));
        let show = json!({"path": "a.rs", "first": 1, "last": 5, "title": "a"});
        let said = call(&fake, "show", show).unwrap();
        assert!(!said.contains("marked"), "{said}");
        assert_eq!(shown(&fake).delta, Delta::Unchanged);
    }

    #[test]
    fn a_diff_that_fails_shows_the_piece_unmarked_and_says_so() {
        let fake = compared().answering(Err(history::Refusal::TooSlow(30)));
        let show = json!({"path": "a.rs", "first": 1, "last": 5, "title": "a"});
        let said = call(&fake, "show", show).unwrap();
        assert!(
            said.contains(" What changed in a.rs could not be marked for the owner: The git"),
            "{said}"
        );
        assert_eq!(shown(&fake).delta, Delta::Unchanged);
    }

    #[test]
    fn a_deleted_file_is_referred_to_as_it_was() {
        let gone = "deleted file mode 100644\n@@ -1,2 +0,0 @@\n-x\n-y\n";
        let fake = compared().answering(Ok(gone.into()));
        let refer = json!({"path": "./old.rs", "first": 1, "last": 2, "title": "the old one"});
        let said = call(&fake, "refer", refer).unwrap();
        assert!(
            said.contains("The change deletes this file, so they see it as it was."),
            "{said}"
        );
        assert_eq!(
            shown(&fake).delta,
            Delta::Deleted(vec!["x".into(), "y".into()])
        );
    }

    #[test]
    fn the_plan_is_refused_a_base_that_is_not_one_commit_shared_with_the_checkout() {
        let fake = Fake::default();
        let said = call(&fake, "propose_plan", plan("main...HEAD")).unwrap_err();
        assert!(said.contains("\"main...HEAD\" is not one"), "{said}");
        let fake = fake.answering(Ok(String::new()));
        let said = call(&fake, "propose_plan", plan("other")).unwrap_err();
        assert!(said.contains("share no history"), "{said}");
        assert!(fake.plan().is_none());
    }
}
