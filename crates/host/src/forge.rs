//! The forge imports: what GitHub's API answers, through the owner's `gh`, and a change's code
//! fetched with git and checked out under the workspace. They are the only imports that reach a
//! network or write, and what they write is git's own store and a directory git ignores.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::timeout;

use crate::bindings::quack::workspace::forge::{Failure, Source};
use crate::files::Workspace;
use crate::permit::Switch;
use crate::read::{Answered, Import, Read};

/// The program that reaches GitHub with the owner's sign-in.
const CLIENT: &str = "gh";
/// How long one request to the forge may take.
const REQUEST: Duration = Duration::from_secs(30);
/// How long one git command of a checkout may take; a fetch brings a branch's history.
const FETCH: Duration = Duration::from_secs(180);
/// The most of an answer or of an error message kept.
const ANSWER: usize = 4 * 1024 * 1024;
const MESSAGE: usize = 4 * 1024;

/// quack's own directory in the workspace, which ignores itself, and the checkouts in it.
const DIR: &str = ".quack";
const IGNORE: &str = ".gitignore";
const IGNORED: &str = "*\n";
const CHANGES: &str = "changes";

/// `forge.get`: what the forge's API answers to a GET of a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Get {
    pub(crate) path: String,
}

/// `forge.checkout`: a commit of a repository on the forge, checked out under the workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Checkout {
    pub(crate) source: Source,
}

impl Import for Get {
    const NAME: &'static str = "get";

    type Answer = Result<String, Failure>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        permitted(workspace)?;
        get(CLIENT.as_ref(), workspace.root(), &self.path).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Get(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Get(answered) => Some(answered),
            _ => None,
        }
    }
}

impl Import for Checkout {
    const NAME: &'static str = "checkout";

    type Answer = Result<String, Failure>;

    async fn answer(&self, workspace: &Workspace) -> Self::Answer {
        permitted(workspace)?;
        checkout(workspace.root(), &self.source).await
    }

    fn read(answered: Answered<Self>) -> Read {
        Read::Checkout(answered)
    }

    fn of(read: &Read) -> Option<&Answered<Self>> {
        match read {
            Read::Checkout(answered) => Some(answered),
            _ => None,
        }
    }
}

/// Refuses while the owner has GitHub turned off.
fn permitted(workspace: &Workspace) -> Result<(), Failure> {
    match workspace.gate().permit().standing().github {
        Switch::On => Ok(()),
        Switch::Off => Err(Failure::NotAllowed(
            "The owner has turned GitHub off in /permissions.".into(),
        )),
    }
}

/// A finished process: whether it succeeded, what it printed, and what it said went wrong.
struct Done {
    succeeded: bool,
    output: String,
    message: String,
}

/// Runs `program` in `root` with the owner's environment, which holds their sign-in, and never
/// a prompt.
async fn run(
    program: &std::ffi::OsStr,
    root: &Path,
    args: &[&str],
    patience: Duration,
) -> Result<Done, Failure> {
    let name = program.to_string_lossy().into_owned();
    let mut command = Command::new(program);
    command
        .current_dir(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Failure::NoClient(name.clone()),
        _ => Failure::Failed(format!("{name} could not be started: {error}")),
    })?;
    let seconds = u32::try_from(patience.as_secs()).unwrap_or(u32::MAX);
    let output = timeout(patience, child.wait_with_output())
        .await
        .map_err(|_| Failure::TooSlow(seconds))?
        .map_err(|error| Failure::Failed(format!("{name} could not be waited for: {error}")))?;
    if output.stdout.len() > ANSWER {
        return Err(Failure::Failed(format!(
            "{name} answered with more than {} MiB.",
            ANSWER / (1024 * 1024)
        )));
    }
    let mut message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if let Some((at, _)) = message.char_indices().nth(MESSAGE) {
        message.truncate(at);
    }
    Ok(Done {
        succeeded: output.status.success(),
        output: String::from_utf8_lossy(&output.stdout).into_owned(),
        message,
    })
}

/// What the forge's API answers to a GET of `path`, asked through `client`.
async fn get(client: &std::ffi::OsStr, root: &Path, path: &str) -> Result<String, Failure> {
    readable(path)?;
    let args = [
        "api",
        "--method",
        "GET",
        "-H",
        "Accept: application/vnd.github+json",
        path,
    ];
    let done = run(client, root, &args, REQUEST).await?;
    match done.succeeded {
        true => Ok(done.output),
        false if done.message.is_empty() => Err(Failure::Failed(done.output.trim().to_owned())),
        false => Err(Failure::Failed(done.message)),
    }
}

/// Whether a path is one the host asks the API for: a repository's, in plain characters, so
/// that it is neither an option of the client nor another kind of request.
fn readable(path: &str) -> Result<(), Failure> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-{}?=&%".contains(c);
    if !path.starts_with("repos/") {
        return Err(Failure::NotAllowed(format!(
            "Only a repository's own paths are read, which start with repos/, and \"{path}\" \
             does not."
        )));
    }
    if !path.chars().all(plain) || path.contains("..") {
        return Err(Failure::NotAllowed(format!(
            "The path \"{path}\" has a character or a \"..\" that no path the host reads has."
        )));
    }
    Ok(())
}

/// Fetches the source's refs into the repository at `root` and checks its commit out in the
/// source's own directory under quack's, returning the directory relative to `root`.
async fn checkout(root: &Path, source: &Source) -> Result<String, Failure> {
    fetchable(source)?;
    let git = async |args: &[&str]| run("git".as_ref(), root, args, FETCH).await;
    let failed = |done: Done| Failure::Failed(done.message);
    if !git(&["rev-parse", "--git-dir"]).await?.succeeded {
        return Err(Failure::NotARepository);
    }
    let remotes = git(&["config", "--get-regexp", r"^remote\..*\.url$"]).await?;
    let from =
        remote(&remotes.output, &source.repository).unwrap_or_else(|| source.repository.clone());
    let mut fetch = vec!["fetch", "--no-tags", "--quiet", from.as_str()];
    fetch.extend(source.refs.iter().map(String::as_str));
    let fetched = git(&fetch).await?;
    if !fetched.succeeded {
        return Err(failed(fetched));
    }
    let place = PathBuf::from(DIR).join(CHANGES).join(&source.name);
    let Some(directory) = place.to_str() else {
        return Err(Failure::Failed("The checkout's name is not text.".into()));
    };
    hide(root).await?;
    // No hook of the repository runs for a checkout the owner did not make by hand.
    let quiet = ["-c", "core.hooksPath=/dev/null"];
    let done = match tokio::fs::try_exists(root.join(&place).join(".git")).await {
        Ok(true) => {
            let within = ["-C", directory, "checkout", "--detach", "--quiet"];
            git(&[&quiet[..], &within[..], &[source.commit.as_str()]].concat()).await?
        }
        _ => {
            // A checkout deleted by hand is still on git's list until it is pruned.
            git(&["worktree", "prune"]).await?;
            let add = ["worktree", "add", "--detach", "--quiet", directory];
            git(&[&quiet[..], &add[..], &[source.commit.as_str()]].concat()).await?
        }
    };
    match done.succeeded {
        true => Ok(directory.to_owned()),
        false => Err(failed(done)),
    }
}

/// Removes every change checked out in the workspace at `root`, and git's record of each.
pub(crate) async fn clear(root: &Path) -> io::Result<()> {
    let changes = root.join(DIR).join(CHANGES);
    let mut entries = match tokio::fs::read_dir(&changes).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let git = async |args: &[&str]| run("git".as_ref(), root, args, FETCH).await;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        // Git removes its own record with the directory; what it will not remove is deleted.
        let removed = match path.to_str() {
            Some(directory) => git(&["worktree", "remove", "--force", directory]).await,
            None => Err(Failure::Failed(String::new())),
        };
        if !matches!(
            removed,
            Ok(Done {
                succeeded: true,
                ..
            })
        ) {
            match entry.file_type().await?.is_dir() {
                true => tokio::fs::remove_dir_all(&path).await?,
                false => tokio::fs::remove_file(&path).await?,
            }
        }
    }
    let _pruned = git(&["worktree", "prune"]).await;
    tokio::fs::remove_dir(&changes).await
}

/// Whether a source is one git may be given: nothing in it can be read as an option or reach
/// outside the checkouts' directory.
fn fetchable(source: &Source) -> Result<(), Failure> {
    let refused = |what: String| Err(Failure::NotAllowed(what));
    let hash = matches!(source.commit.len(), 40 | 64)
        && source.commit.chars().all(|c| c.is_ascii_hexdigit());
    if !hash {
        return refused(format!(
            "A commit is checked out by its full hash, which \"{}\" is not.",
            source.commit
        ));
    }
    let named = !source.name.is_empty()
        && source.name.len() <= 64
        && source
            .name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !named {
        return refused(format!(
            "A checkout's name is lowercase letters, digits and dashes, which \"{}\" is not.",
            source.name
        ));
    }
    let address = source.repository.starts_with("https://")
        && !source.repository.contains(char::is_whitespace);
    if !address {
        return refused(format!(
            "A repository is fetched from its https address, which \"{}\" is not.",
            source.repository
        ));
    }
    let plain = |name: &String| {
        !name.is_empty()
            && !name.starts_with('-')
            && !name.contains("..")
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
    };
    match source.refs.iter().find(|name| !plain(name)) {
        Some(name) => refused(format!("\"{name}\" is not a ref the host fetches.")),
        None if source.refs.is_empty() => refused("A checkout fetches at least one ref.".into()),
        None => Ok(()),
    }
}

/// The remote of the workspace's repository that is `repository`, from git's list of remote
/// addresses, so that the fetch uses the owner's own way of reaching it.
fn remote(remotes: &str, repository: &str) -> Option<String> {
    let wanted = key(repository);
    remotes.lines().find_map(|line| {
        let (name, address) = line.split_once(' ')?;
        let name = name.strip_prefix("remote.")?.strip_suffix(".url")?;
        (key(address) == wanted && !name.starts_with('-')).then(|| name.to_owned())
    })
}

/// A repository's address without what differs between its https and ssh forms.
fn key(address: &str) -> String {
    let address = address.trim().to_lowercase();
    let rest = ["https://", "http://", "ssh://", "git://"]
        .iter()
        .find_map(|scheme| address.strip_prefix(scheme))
        .unwrap_or(&address);
    let rest = rest.split_once('@').map_or(rest, |(_, host)| host);
    let rest = rest.replacen(':', "/", 1);
    let rest = rest.trim_end_matches('/');
    rest.strip_suffix(".git").unwrap_or(rest).to_owned()
}

/// Makes quack's directory in the workspace, ignoring itself unless it has a `.gitignore` of
/// its own.
async fn hide(root: &Path) -> Result<(), Failure> {
    let unmade = |error: io::Error| Failure::Failed(format!("{DIR} could not be made: {error}"));
    let dir = root.join(DIR);
    tokio::fs::create_dir_all(&dir).await.map_err(unmade)?;
    let ignore: OsString = dir.join(IGNORE).into();
    let created = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&ignore)
        .await;
    match created {
        Ok(_) => tokio::fs::write(&ignore, IGNORED).await.map_err(unmade),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(unmade(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command as Process;

    use super::*;

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Process::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// A repository on "the forge" with a pull request's head under its ref, and a clone of
    /// its main branch whose remote is the forge by its https address.
    struct Desk {
        _dir: tempfile::TempDir,
        clone: PathBuf,
        forge: PathBuf,
        head: String,
    }

    const ADDRESS: &str = "https://forge.example/owner/name.git";

    impl Desk {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let forge = dir.path().join("forge");
            std::fs::create_dir(&forge).unwrap();
            git(&forge, &["init", "--quiet", "--initial-branch=main"]);
            std::fs::write(forge.join("a.rs"), "fn main() {}\n").unwrap();
            git(&forge, &["add", "a.rs"]);
            git(&forge, &["commit", "--quiet", "-m", "first"]);
            let clone = dir.path().join("clone");
            git(
                dir.path(),
                &["clone", "--quiet", forge.to_str().unwrap(), "clone"],
            );
            git(&forge, &["checkout", "--quiet", "-b", "change"]);
            std::fs::write(forge.join("a.rs"), "fn main() { changed(); }\n").unwrap();
            git(&forge, &["commit", "--quiet", "-am", "second"]);
            let head = git(&forge, &["rev-parse", "HEAD"]);
            git(&forge, &["update-ref", "refs/pull/7/head", &head]);
            git(&forge, &["checkout", "--quiet", "main"]);
            // The clone knows the forge by its https address, which git rewrites to the path.
            git(&clone, &["remote", "set-url", "origin", ADDRESS]);
            let rewrite = format!("url.{}.insteadOf", forge.to_str().unwrap());
            git(&clone, &["config", &rewrite, ADDRESS]);
            git(&clone, &["config", "protocol.file.allow", "always"]);
            Self {
                _dir: dir,
                clone,
                forge,
                head,
            }
        }

        fn source(&self) -> Source {
            Source {
                repository: ADDRESS.into(),
                refs: vec!["pull/7/head".into(), "refs/heads/main".into()],
                commit: self.head.clone(),
                name: "pull-7".into(),
            }
        }
    }

    #[tokio::test]
    async fn a_checkout_brings_the_commit_into_an_ignored_directory_and_leaves_the_tree_clean() {
        let desk = Desk::new();
        let directory = checkout(&desk.clone, &desk.source()).await.unwrap();
        assert_eq!(directory, ".quack/changes/pull-7");
        let there = desk.clone.join(&directory);
        assert_eq!(
            std::fs::read_to_string(there.join("a.rs")).unwrap(),
            "fn main() { changed(); }\n"
        );
        assert_eq!(
            std::fs::read_to_string(desk.clone.join("a.rs")).unwrap(),
            "fn main() {}\n",
            "the owner's own tree is as it was"
        );
        assert_eq!(git(&desk.clone, &["status", "--porcelain"]), "");
        assert_eq!(git(&desk.clone, &["branch", "--show-current"]), "main");
    }

    #[tokio::test]
    async fn clearing_removes_every_checkout_and_gits_record_of_it_and_nothing_else() {
        let desk = Desk::new();
        clear(&desk.clone).await.unwrap();
        checkout(&desk.clone, &desk.source()).await.unwrap();
        std::fs::create_dir(desk.clone.join(".quack/changes/stray")).unwrap();
        std::fs::write(desk.clone.join(".quack/review.md"), "notes").unwrap();
        clear(&desk.clone).await.unwrap();
        assert!(!desk.clone.join(".quack/changes").exists());
        assert!(desk.clone.join(".quack/review.md").exists());
        assert!(!git(&desk.clone, &["worktree", "list"]).contains("pull-7"));
        assert_eq!(git(&desk.clone, &["status", "--porcelain"]), "");
        checkout(&desk.clone, &desk.source()).await.unwrap();
    }

    #[tokio::test]
    async fn a_checkout_made_before_is_brought_to_the_new_commit() {
        let desk = Desk::new();
        checkout(&desk.clone, &desk.source()).await.unwrap();
        git(&desk.forge, &["checkout", "--quiet", "change"]);
        std::fs::write(desk.forge.join("a.rs"), "fn main() { again(); }\n").unwrap();
        git(&desk.forge, &["commit", "--quiet", "-am", "third"]);
        let head = git(&desk.forge, &["rev-parse", "HEAD"]);
        git(&desk.forge, &["update-ref", "refs/pull/7/head", &head]);
        let source = Source {
            commit: head,
            ..desk.source()
        };
        let directory = checkout(&desk.clone, &source).await.unwrap();
        let text = std::fs::read_to_string(desk.clone.join(directory).join("a.rs")).unwrap();
        assert_eq!(text, "fn main() { again(); }\n");
    }

    #[tokio::test]
    async fn a_directory_that_is_no_repository_and_a_ref_the_forge_lacks_are_failures() {
        let dir = tempfile::tempdir().unwrap();
        let desk = Desk::new();
        assert_eq!(
            checkout(dir.path(), &desk.source()).await,
            Err(Failure::NotARepository)
        );
        let source = Source {
            refs: vec!["pull/8/head".into()],
            ..desk.source()
        };
        let failed = checkout(&desk.clone, &source).await;
        assert!(
            matches!(&failed, Err(Failure::Failed(message)) if message.contains("pull/8/head")),
            "{failed:?}"
        );
        assert!(!desk.clone.join(".quack").exists());
    }

    #[test]
    fn a_source_git_could_misread_is_not_allowed() {
        let good = Source {
            repository: ADDRESS.into(),
            refs: vec!["pull/7/head".into()],
            commit: "a".repeat(40),
            name: "pull-7".into(),
        };
        assert_eq!(fetchable(&good), Ok(()));
        let cases = [
            Source {
                commit: "HEAD".into(),
                ..good.clone()
            },
            Source {
                name: "../x".into(),
                ..good.clone()
            },
            Source {
                repository: "--upload-pack=x".into(),
                ..good.clone()
            },
            Source {
                refs: vec!["--force".into()],
                ..good.clone()
            },
            Source {
                refs: vec!["a..b".into()],
                ..good.clone()
            },
            Source {
                refs: Vec::new(),
                ..good.clone()
            },
        ];
        for source in cases {
            assert!(
                matches!(fetchable(&source), Err(Failure::NotAllowed(_))),
                "{source:?}"
            );
        }
    }

    #[test]
    fn a_remote_is_found_by_its_repository_however_its_address_is_written() {
        let remotes = "remote.fork.url git@github.com:ada/quack.git\n\
                       remote.origin.url git@GitHub.com:salmans/quack.git\n";
        for address in [
            "https://github.com/salmans/quack.git",
            "https://github.com/salmans/quack",
            "ssh://git@github.com/salmans/quack.git",
        ] {
            assert_eq!(remote(remotes, address).as_deref(), Some("origin"));
        }
        assert_eq!(remote(remotes, "https://github.com/else/quack.git"), None);
    }

    #[test]
    fn only_a_repositorys_plain_paths_are_read() {
        assert_eq!(
            readable("repos/{owner}/{repo}/pulls/7/files?per_page=100"),
            Ok(())
        );
        for path in [
            "user",
            "/repos/a/b",
            "--method",
            "repos/a/b/../../user",
            "repos/a/b -X POST",
            "repos/a/b\n",
        ] {
            assert!(
                matches!(readable(path), Err(Failure::NotAllowed(_))),
                "{path:?}"
            );
        }
    }

    #[tokio::test]
    async fn the_client_is_asked_for_the_path_and_its_failure_is_the_message() {
        let dir = tempfile::tempdir().unwrap();
        let client = dir.path().join("client");
        std::fs::write(
            &client,
            "#!/bin/sh\ncase \"$6\" in\n  repos/a/b/pulls/1) echo \"$1 $2 $3 $6\" ;;\n  \
             *) echo 'gh: Not Found (HTTP 404)' >&2; exit 1 ;;\nesac\n",
        )
        .unwrap();
        std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ask = async |path: &str| get(client.as_os_str(), dir.path(), path).await;
        assert_eq!(
            ask("repos/a/b/pulls/1").await,
            Ok("api --method GET repos/a/b/pulls/1\n".into())
        );
        assert_eq!(
            ask("repos/a/b/pulls/2").await,
            Err(Failure::Failed("gh: Not Found (HTTP 404)".into()))
        );
        let missing = dir.path().join("none");
        assert_eq!(
            get(missing.as_os_str(), dir.path(), "repos/a/b/pulls/1").await,
            Err(Failure::NoClient(missing.to_string_lossy().into_owned()))
        );
    }
}
