use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::bindings::exports::quack::change::pulls::{Comment, Note, Pull, Refusal, Touched};
use crate::bindings::quack::workspace::forge::{Failure, Source};
use crate::reference::Reference;

/// The forge as the component reaches it.
pub(crate) trait Forge {
    async fn get(&self, path: String) -> Result<String, Failure>;
    async fn checkout(&self, source: Source) -> Result<String, Failure>;
}

/// The most files GitHub lists in one answer, which is as many as a pull request is opened with.
const PAGE: u32 = 100;

/// The most answers read of each kind of comment, after which the pull request says there are
/// more.
const PAGES: u32 = 3;
/// The most characters kept of one comment or reply.
const LONGEST: usize = 2000;

/// A pull request as GitHub's API gives it, in the fields the review uses.
#[derive(Deserialize)]
struct Answer {
    number: u32,
    title: String,
    body: Option<String>,
    user: User,
    html_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged: bool,
    base: Side,
    head: Side,
    changed_files: u32,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

/// One end of a pull request: a branch, its commit, and the repository it is in.
#[derive(Deserialize)]
struct Side {
    #[serde(rename = "ref")]
    branch: String,
    sha: String,
    /// Missing once the repository is deleted, as a fork may be.
    repo: Option<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    clone_url: String,
}

#[derive(Deserialize)]
struct File {
    filename: String,
    status: String,
    additions: u32,
    deletions: u32,
}

/// Who wrote something; missing once the account is deleted.
#[derive(Deserialize)]
struct Written {
    user: Option<User>,
    body: Option<String>,
}

impl Written {
    fn writer(&self) -> String {
        self.user
            .as_ref()
            .map_or_else(|| "a deleted account".to_owned(), |user| user.login.clone())
    }

    /// What was written, cut to [`LONGEST`]; none when it is blank.
    fn text(&self) -> Option<String> {
        let body = self.body.as_deref().unwrap_or_default().trim();
        match body.char_indices().nth(LONGEST) {
            _ if body.is_empty() => None,
            Some((at, _)) => Some(format!("{} […]", body[..at].trim_end())),
            None => Some(body.to_owned()),
        }
    }
}

/// A comment on lines of the diff. `line` is missing once the change rewrote those lines.
#[derive(Deserialize)]
struct Inline {
    id: u64,
    in_reply_to_id: Option<u64>,
    #[serde(flatten)]
    written: Written,
    path: String,
    line: Option<u32>,
    start_line: Option<u32>,
    side: Option<String>,
    start_side: Option<String>,
}

/// A review as a whole: its verdict and what its author wrote with it.
#[derive(Deserialize)]
struct Verdict {
    id: u64,
    #[serde(flatten)]
    written: Written,
    state: String,
}

/// The state of a review its writer has not sent, which GitHub shows to its writer alone.
const PENDING: &str = "PENDING";

/// The comments on the diff as threads: each first comment with its replies under it, on the
/// head's lines where it is still on them, and as a note where it is not.
fn threads(inline: Vec<Inline>) -> (Vec<Comment>, Vec<Note>) {
    let mut comments = Vec::new();
    let mut notes = Vec::new();
    let (roots, replies): (Vec<_>, Vec<_>) = inline
        .into_iter()
        .partition(|comment| comment.in_reply_to_id.is_none());
    for root in roots {
        let Some(mut text) = root.written.text() else {
            continue;
        };
        for reply in replies
            .iter()
            .filter(|reply| reply.in_reply_to_id == Some(root.id))
        {
            if let Some(said) = reply.written.text() {
                text.push_str(&format!("\n{} replied: {said}", reply.written.writer()));
            }
        }
        // The left side of a diff is the base, which is not what is checked out.
        let head = |side: &Option<String>| side.as_deref() != Some("LEFT");
        match root.line.filter(|_| head(&root.side)) {
            Some(last) => comments.push(Comment {
                reviewer: root.written.writer(),
                path: root.path,
                first: root
                    .start_line
                    .filter(|first| head(&root.start_side) && *first <= last)
                    .unwrap_or(last),
                last,
                text,
            }),
            None => notes.push(Note {
                writer: root.written.writer(),
                place: format!("on lines of {} that the change no longer has", root.path),
                text,
            }),
        }
    }
    (comments, notes)
}

/// Every answer to a list in GitHub's API, a page at a time, and whether pages were left.
async fn pages<T: DeserializeOwned>(
    forge: &impl Forge,
    path: &str,
    what: &str,
) -> Result<(Vec<T>, bool), Refusal> {
    let mut all = Vec::new();
    for page in 1..=PAGES {
        let answer = forge
            .get(format!("{path}?per_page={PAGE}&page={page}"))
            .await
            .map_err(Refusal::Forge)?;
        let some: Vec<T> = read(&answer, what)?;
        let full = some.len() >= PAGE as usize;
        all.extend(some);
        if !full {
            return Ok((all, false));
        }
    }
    Ok((all, true))
}

/// Reads the pull request and its files from GitHub and checks its head commit out.
pub(crate) async fn open(forge: &impl Forge, reference: &str) -> Result<Pull, Refusal> {
    let reference =
        Reference::parse(reference).ok_or_else(|| Refusal::Unreadable(reference.trim().into()))?;
    let get = async |rest: &str| {
        forge
            .get(reference.path(rest))
            .await
            .map_err(Refusal::Forge)
    };
    let answer: Answer = read(&get("").await?, "the pull request")?;
    let files: Vec<File> = read(
        &get(&format!("/files?per_page={PAGE}")).await?,
        "the pull request's files",
    )?;
    let (inline, more_inline) = pages::<Inline>(
        forge,
        &reference.path("/comments"),
        "the pull request's comments",
    )
    .await?;
    let (talk, more_talk) = pages::<Written>(
        forge,
        &reference.issue("/comments"),
        "the pull request's conversation",
    )
    .await?;
    let (verdicts, more_verdicts) = pages::<Verdict>(
        forge,
        &reference.path("/reviews"),
        "the pull request's reviews",
    )
    .await?;
    // The comments of a review the owner has begun and not sent are listed only under it.
    let mut inline = inline;
    let mut more_drafted = false;
    for verdict in verdicts.iter().filter(|verdict| verdict.state == PENDING) {
        let (drafted, more) = pages::<Inline>(
            forge,
            &reference.path(&format!("/reviews/{}/comments", verdict.id)),
            "the comments of a review not yet sent",
        )
        .await?;
        inline.extend(drafted);
        more_drafted |= more;
    }
    let (comments, outdated) = threads(inline);
    let said = |written: &Written, place: String| {
        written.text().map(|text| Note {
            writer: written.writer(),
            place,
            text,
        })
    };
    let notes = talk
        .iter()
        .filter_map(|written| said(written, "in the conversation".into()))
        .chain(verdicts.iter().filter_map(|verdict| {
            let state = verdict.state.to_lowercase().replace('_', " ");
            said(&verdict.written, format!("with a review, {state}"))
        }))
        .chain(outdated)
        .collect();
    let Some(repository) = answer.base.repo else {
        return Err(Refusal::Unexpected(
            "GitHub did not say which repository the pull request is to merge into.".into(),
        ));
    };
    // GitHub keeps every pull request's head under this ref of the repository it is opened on.
    let source = Source {
        repository: repository.clone_url,
        refs: vec![
            format!("pull/{}/head", answer.number),
            format!("refs/heads/{}", answer.base.branch),
        ],
        commit: answer.head.sha.clone(),
        name: format!("pull-{}", answer.number),
    };
    let directory = forge.checkout(source).await.map_err(Refusal::Forge)?;
    let state = match (answer.merged, answer.draft) {
        (true, _) => "merged".to_owned(),
        (false, true) => format!("{}, a draft", answer.state),
        (false, false) => answer.state,
    };
    Ok(Pull {
        number: answer.number,
        title: answer.title,
        description: answer.body.unwrap_or_default(),
        author: answer.user.login,
        url: answer.html_url,
        state,
        base: answer.base.branch,
        base_commit: answer.base.sha,
        head_commit: answer.head.sha,
        directory,
        files: files
            .into_iter()
            .map(|file| Touched {
                path: file.filename,
                status: file.status,
                additions: file.additions,
                deletions: file.deletions,
            })
            .collect(),
        touches: answer.changed_files,
        comments,
        notes,
        more: more_inline || more_talk || more_verdicts || more_drafted,
    })
}

/// GitHub's answer as the type it should be, or what about `what` was not as expected.
fn read<T: DeserializeOwned>(text: &str, what: &str) -> Result<T, Refusal> {
    serde_json::from_str(text).map_err(|error| {
        Refusal::Unexpected(format!(
            "GitHub's answer about {what} could not be read: {error}."
        ))
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;

    const PULL: &str = r#"{
        "number": 7, "title": "Wrap long labels", "body": "Labels were cut.",
        "user": {"login": "ada"}, "html_url": "https://github.com/salmans/quack/pull/7",
        "state": "open", "draft": true, "merged": false, "changed_files": 2,
        "base": {"ref": "main", "sha": "b000000000000000000000000000000000000000",
                 "repo": {"clone_url": "https://github.com/salmans/quack.git"}},
        "head": {"ref": "wrap", "sha": "a000000000000000000000000000000000000000", "repo": null},
        "more": "fields the review does not use"
    }"#;
    const FILES: &str = r#"[
        {"filename": "crates/tui/src/wrap.rs", "status": "modified", "additions": 12, "deletions": 3},
        {"filename": "README.md", "status": "added", "additions": 4, "deletions": 0, "patch": "@@"}
    ]"#;

    const INLINE: &str = r#"[
        {"id": 1, "user": {"login": "bob"}, "body": "Why a loop?", "path": "crates/tui/src/wrap.rs",
         "line": 12, "start_line": 10, "side": "RIGHT", "start_side": "RIGHT"},
        {"id": 2, "in_reply_to_id": 1, "user": {"login": "ada"}, "body": "It reads better.",
         "path": "crates/tui/src/wrap.rs", "line": 12, "side": "RIGHT"},
        {"id": 3, "user": null, "body": "Gone since.", "path": "README.md", "line": null,
         "side": "RIGHT"},
        {"id": 4, "user": {"login": "bob"}, "body": "This was fine.", "path": "README.md",
         "line": 3, "side": "LEFT"},
        {"id": 5, "user": {"login": "bob"}, "body": " ", "path": "README.md", "line": 4}
    ]"#;
    const TALK: &str = r#"[{"user": {"login": "cy"}, "body": "Ship it?"}]"#;
    const VERDICTS: &str = r#"[
        {"id": 31, "user": {"login": "bob"}, "body": "Two things first.",
         "state": "CHANGES_REQUESTED"},
        {"id": 32, "user": {"login": "bob"}, "body": "", "state": "COMMENTED"}
    ]"#;
    /// The reviews with one the owner has begun and not sent, and that review's comments.
    const BEGUN: &str = r#"[
        {"id": 31, "user": {"login": "bob"}, "body": "", "state": "COMMENTED"},
        {"id": 40, "user": {"login": "owner"}, "body": "", "state": "PENDING"}
    ]"#;
    const DRAFTED: &str = r#"[
        {"id": 9, "user": {"login": "owner"}, "body": "Name the unit.", "path": "README.md",
         "line": 2, "side": "RIGHT"}
    ]"#;

    /// A forge that answers each path from a script and remembers what was checked out.
    struct Scripted {
        pull: Result<String, Failure>,
        files: Result<String, Failure>,
        inline: String,
        verdicts: &'static str,
        asked: RefCell<Vec<String>>,
        source: RefCell<Option<Source>>,
    }

    impl Scripted {
        fn new(pull: &str, files: &str) -> Self {
            Self {
                pull: Ok(pull.into()),
                files: Ok(files.into()),
                inline: "[]".into(),
                verdicts: VERDICTS,
                asked: RefCell::new(Vec::new()),
                source: RefCell::new(None),
            }
        }
    }

    impl Forge for Scripted {
        async fn get(&self, path: String) -> Result<String, Failure> {
            let answer = match &path {
                path if path.contains("/files") => self.files.clone(),
                path if path.contains("/pulls/7/comments") => Ok(self.inline.clone()),
                path if path.contains("/issues/7/comments") => Ok(TALK.into()),
                path if path.contains("/reviews/40/comments") => Ok(DRAFTED.into()),
                path if path.contains("/reviews") => Ok(self.verdicts.into()),
                _ => self.pull.clone(),
            };
            self.asked.borrow_mut().push(path);
            answer
        }

        async fn checkout(&self, source: Source) -> Result<String, Failure> {
            let directory = format!(".quack/changes/{}", source.name);
            *self.source.borrow_mut() = Some(source);
            Ok(directory)
        }
    }

    // The scripted forge never waits, so one poll finishes.
    fn ready<T>(future: impl Future<Output = T>) -> T {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the scripted forge does not wait"),
        }
    }

    #[test]
    fn a_pull_request_is_read_from_two_paths_and_its_head_checked_out() {
        let forge = Scripted::new(PULL, FILES);
        let pull = ready(open(&forge, " #7 ")).unwrap();
        assert_eq!(
            *forge.asked.borrow(),
            [
                "repos/{owner}/{repo}/pulls/7",
                "repos/{owner}/{repo}/pulls/7/files?per_page=100",
                "repos/{owner}/{repo}/pulls/7/comments?per_page=100&page=1",
                "repos/{owner}/{repo}/issues/7/comments?per_page=100&page=1",
                "repos/{owner}/{repo}/pulls/7/reviews?per_page=100&page=1"
            ]
        );
        assert_eq!(
            forge.source.take(),
            Some(Source {
                repository: "https://github.com/salmans/quack.git".into(),
                refs: vec!["pull/7/head".into(), "refs/heads/main".into()],
                commit: "a000000000000000000000000000000000000000".into(),
                name: "pull-7".into(),
            })
        );
        assert_eq!(pull.title, "Wrap long labels");
        assert_eq!(pull.author, "ada");
        assert_eq!(pull.state, "open, a draft");
        assert_eq!(pull.base, "main");
        assert_eq!(pull.directory, ".quack/changes/pull-7");
        assert_eq!(pull.touches, 2);
        assert_eq!(
            pull.files[0],
            Touched {
                path: "crates/tui/src/wrap.rs".into(),
                status: "modified".into(),
                additions: 12,
                deletions: 3,
            }
        );
    }

    #[test]
    fn a_thread_on_the_heads_lines_is_a_comment_and_everything_else_said_is_a_note() {
        let mut forge = Scripted::new(PULL, FILES);
        forge.inline = INLINE.into();
        let pull = ready(open(&forge, "7")).unwrap();
        assert_eq!(
            pull.comments,
            [Comment {
                reviewer: "bob".into(),
                path: "crates/tui/src/wrap.rs".into(),
                first: 10,
                last: 12,
                text: "Why a loop?\nada replied: It reads better.".into(),
            }]
        );
        let notes: Vec<_> = pull
            .notes
            .iter()
            .map(|note| {
                (
                    note.writer.as_str(),
                    note.place.as_str(),
                    note.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            notes,
            [
                ("cy", "in the conversation", "Ship it?"),
                (
                    "bob",
                    "with a review, changes requested",
                    "Two things first."
                ),
                (
                    "a deleted account",
                    "on lines of README.md that the change no longer has",
                    "Gone since."
                ),
                (
                    "bob",
                    "on lines of README.md that the change no longer has",
                    "This was fine."
                ),
            ]
        );
        assert!(!pull.more);
    }

    #[test]
    fn the_comments_of_a_review_begun_and_not_sent_are_read_from_under_it() {
        let mut forge = Scripted::new(PULL, FILES);
        forge.verdicts = BEGUN;
        let pull = ready(open(&forge, "#7")).unwrap();
        assert_eq!(
            forge.asked.borrow().last().map(String::as_str),
            Some("repos/{owner}/{repo}/pulls/7/reviews/40/comments?per_page=100&page=1")
        );
        let drafted: Vec<_> = pull
            .comments
            .iter()
            .map(|c| (&*c.reviewer, &*c.text))
            .collect();
        assert_eq!(drafted, [("owner", "Name the unit.")]);
    }

    #[test]
    fn more_comments_than_three_pages_hold_are_said_to_be_left_and_a_long_one_is_cut() {
        let long = "x".repeat(LONGEST + 10);
        let one = format!(
            r#"{{"id": 1, "user": {{"login": "bob"}}, "body": "{long}", "path": "a.rs", "line": 1}}"#
        );
        let mut forge = Scripted::new(PULL, FILES);
        forge.inline = format!("[{}]", vec![one; PAGE as usize].join(","));
        let pull = ready(open(&forge, "7")).unwrap();
        assert!(pull.more);
        assert_eq!(pull.comments.len(), (PAGE * PAGES) as usize);
        assert_eq!(
            pull.comments[0].text,
            format!("{} […]", "x".repeat(LONGEST))
        );
    }

    #[test]
    fn a_merged_pull_request_without_a_description_says_so() {
        let merged = PULL
            .replace(r#""merged": false"#, r#""merged": true"#)
            .replace(r#""body": "Labels were cut.""#, r#""body": null"#);
        let pull = ready(open(&Scripted::new(&merged, FILES), "7")).unwrap();
        assert_eq!(pull.state, "merged");
        assert_eq!(pull.description, "");
    }

    #[test]
    fn what_is_no_reference_is_refused_before_the_forge_is_asked() {
        let forge = Scripted::new(PULL, FILES);
        assert_eq!(
            ready(open(&forge, " the wrap one ")),
            Err(Refusal::Unreadable("the wrap one".into()))
        );
        assert!(forge.asked.borrow().is_empty());
    }

    #[test]
    fn the_forges_failure_and_an_answer_that_is_no_pull_request_are_refused() {
        let mut forge = Scripted::new(PULL, FILES);
        forge.pull = Err(Failure::Failed("Not Found".into()));
        assert_eq!(
            ready(open(&forge, "7")),
            Err(Refusal::Forge(Failure::Failed("Not Found".into())))
        );
        let forge = Scripted::new(r#"{"message": "moved"}"#, FILES);
        let Err(Refusal::Unexpected(said)) = ready(open(&forge, "7")) else {
            panic!("an answer without a number is no pull request");
        };
        assert!(
            said.starts_with("GitHub's answer about the pull request could not be read: "),
            "{said}"
        );
        assert!(forge.source.borrow().is_none());
    }
}
