use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{Duration, SystemTime};

use super::*;

/// A temporary directory holding a repository, scripts that leave marks when run, and the marks.
struct Scene {
    _dir: tempfile::TempDir,
    root: PathBuf,
    scripts: PathBuf,
    marks: PathBuf,
    home: PathBuf,
}

impl Scene {
    fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let scene = Self {
            root: base.join("repo"),
            scripts: base.join("scripts"),
            marks: base.join("marks"),
            home: base.join("home"),
            _dir: dir,
        };
        for path in [&scene.root, &scene.scripts, &scene.marks, &scene.home] {
            fs::create_dir(path).unwrap();
        }
        scene
    }

    /// Commits on main and on feature, a tag, a stash, a staged file, an unstaged change, an
    /// untracked file, and a tracked file whose stat no longer matches the index.
    fn repository() -> Self {
        let scene = Self::empty();
        scene.setup(&["init", "-q", "-b", "main"]);
        scene.write("a.txt", "one\ntwo\nthree\n");
        scene.write("b.txt", "alpha\n");
        scene.setup(&["add", "."]);
        scene.setup(&["commit", "-q", "-m", "first"]);
        scene.setup(&["tag", "v1"]);
        scene.write("a.txt", "one\ntwo\nthree\nfour\n");
        scene.setup(&["commit", "-q", "-a", "-m", "second"]);
        scene.setup(&["checkout", "-q", "-b", "feature"]);
        scene.write("c.txt", "gamma\n");
        scene.setup(&["add", "c.txt"]);
        scene.setup(&["commit", "-q", "-m", "feature work"]);
        scene.setup(&["checkout", "-q", "main"]);
        scene.write("b.txt", "alpha\nparked\n");
        scene.setup(&["stash", "push", "-q", "-m", "parked"]);
        scene.write("d.txt", "staged\n");
        scene.setup(&["add", "d.txt"]);
        scene.write("a.txt", "one\ntwo\nthree\nfour\nfive\n");
        scene.write("e.txt", "untracked\n");
        let stale = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(scene.root.join("b.txt"))
            .unwrap()
            .set_modified(stale)
            .unwrap();
        scene
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.root.join(path), text).unwrap();
    }

    /// Runs git as a test sets things up, apart from the owner's configuration.
    fn setup(&self, args: &[&str]) -> String {
        let output = process::Command::new("git")
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Quack")
            .env("GIT_AUTHOR_EMAIL", "quack@example.com")
            .env("GIT_COMMITTER_NAME", "Quack")
            .env("GIT_COMMITTER_EMAIL", "quack@example.com")
            .args(["-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// git as the host runs it, with this scene's empty home in place of the owner's.
    fn git(&self) -> Runner {
        Runner {
            root: self.root.clone(),
            inherited: vec![
                ("PATH", std::env::var_os("PATH").unwrap()),
                ("HOME", self.home.clone().into_os_string()),
            ],
            patience: PATIENCE,
            secrets: Secrets::default(),
        }
    }

    async fn run(&self, args: &[&str]) -> Result<String, Refusal> {
        self.git().answer(owned(args)).await
    }

    /// git with nothing kept from the agent, which allows the most commands.
    fn bare(&self) -> Runner {
        Runner {
            secrets: Secrets::new(Vec::new()).unwrap(),
            ..self.git()
        }
    }

    /// A script that leaves a mark named after it, then copies its file argument or its input.
    #[cfg(unix)]
    fn script(&self, name: &str) -> String {
        use std::os::unix::fs::PermissionsExt;

        let path = self.scripts.join(name);
        let mark = self.marks.join(name);
        fs::write(
            &path,
            format!(
                "#!/bin/sh\ntouch '{}'\nif [ -f \"$1\" ]; then cat \"$1\"; else cat; fi\n",
                mark.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    fn marks(&self) -> Vec<String> {
        let mut marks: Vec<String> = fs::read_dir(&self.marks)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        marks.sort();
        marks
    }

    fn clear_marks(&self) {
        for entry in fs::read_dir(&self.marks).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
    }

    /// Every file, directory and link under the root, the working tree and `.git` alike.
    fn snapshot(&self) -> BTreeMap<PathBuf, Entry> {
        let mut entries = BTreeMap::new();
        walk(&self.root, &self.root, &mut entries);
        entries
    }
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Directory,
    File(Vec<u8>),
    Link(PathBuf),
}

fn walk(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, Entry>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let relative = path.strip_prefix(root).unwrap().to_owned();
        let kind = fs::symlink_metadata(&path).unwrap().file_type();
        if kind.is_symlink() {
            entries.insert(relative, Entry::Link(fs::read_link(&path).unwrap()));
        } else if kind.is_dir() {
            entries.insert(relative, Entry::Directory);
            walk(root, &path, entries);
        } else {
            entries.insert(relative, Entry::File(fs::read(&path).unwrap()));
        }
    }
}

#[tokio::test]
async fn review_commands_answer_and_change_nothing() {
    let scene = Scene::repository();
    let before = scene.snapshot();
    let base = scene.setup(&["rev-parse", "main~1"]);
    let base = base.trim();
    let main = scene.setup(&["rev-parse", "main"]);
    let cases: &[(&[&str], &str)] = &[
        (&["status", "--short"], " M a.txt"),
        (&["status", "--short"], "A  d.txt"),
        (&["status", "--short"], "?? e.txt"),
        (&["diff"], "+five"),
        (&["diff", "--cached", "--name-only"], "d.txt"),
        (&["diff", "--name-status", "main...feature"], "A\tc.txt"),
        (&["diff", "-U1", base, "main", "--", "a.txt"], "+four"),
        (&["diff", "--stat", "v1", "main"], "a.txt | 1 +"),
        (&["log", "--oneline", "-n", "2"], "second"),
        (&["log", "-1", "--format=%s"], "second\n"),
        (
            &["log", "-5", "--format=%s", "--", "a.txt"],
            "second\nfirst\n",
        ),
        (&["log", "--follow", "--oneline", "--", "a.txt"], "first"),
        (&["log", "-S", "four", "--format=%s"], "second\n"),
        (&["log", "-G", "fo.r", "--format=%s"], "second\n"),
        (&["log", "-L", "4,4:a.txt", "--format=%s"], "second"),
        (
            &["log", "--author=Quack", "--since=1.year.ago", "--oneline"],
            "first",
        ),
        (&["log", "--all", "--oneline"], "feature work"),
        (&["show", "--stat", "HEAD"], "a.txt | 1 +"),
        (&["show", "v1:a.txt"], "one\ntwo\nthree\n"),
        (&["blame", "-L", "4,4", "a.txt"], "four"),
        (
            &["blame", "--porcelain", "-L", "1,1", "HEAD", "--", "a.txt"],
            "summary first",
        ),
        (&["ls-files"], "d.txt"),
        (&["ls-files", "--others", "--exclude-standard"], "e.txt"),
        (&["ls-tree", "-r", "--name-only", "feature"], "c.txt"),
        (&["rev-parse", "--abbrev-ref", "HEAD"], "main\n"),
        (&["rev-list", "--count", "HEAD"], "2\n"),
        (
            &["rev-list", "--left-right", "--count", "main...feature"],
            "0\t1\n",
        ),
        (&["merge-base", "main", "feature"], &main),
        (&["describe", "--tags"], "v1-1-g"),
        (&["shortlog", "-s", "HEAD"], "2\tQuack"),
        (&["cat-file", "-p", "HEAD:b.txt"], "alpha\n"),
        (&["cat-file", "-t", "v1"], "commit\n"),
        (&["grep", "-n", "four"], "a.txt:4:four"),
        (
            &["grep", "-n", "-e", "gamma", "feature", "--", "c.txt"],
            "feature:c.txt:1:gamma",
        ),
        (&["name-rev", "--name-only", "feature~1"], "main"),
        (
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
            "feature\nmain\n",
        ),
        (&["branch"], "* main"),
        (&["branch", "-a", "-vv"], "feature"),
        (&["branch", "--list", "fea*"], "feature"),
        (&["branch", "--show-current"], "main\n"),
        (&["tag"], "v1\n"),
        (&["tag", "-l", "v*"], "v1\n"),
        (&["stash", "list"], "parked"),
        (&["stash", "show", "--stat", "stash@{0}"], "b.txt"),
        (&["diff", "stash@{0}^", "stash@{0}"], "+parked"),
        (&["reflog", "-n", "1"], "HEAD@{0}"),
        (&["reflog", "show", "-n", "1", "feature"], "feature@{0}"),
        (&["log", "--", "--output=out"], ""),
    ];
    for (args, expected) in cases {
        let output = scene.run(args).await;
        assert!(
            output.as_ref().is_ok_and(|text| text.contains(expected)),
            "{args:?}: {output:?}"
        );
        assert!(
            before == scene.snapshot(),
            "{args:?} changed the repository"
        );
    }
    assert_eq!(scene.run(&["remote", "-v"]).await, Ok(String::new()));
    assert_eq!(scene.run(&["grep", "nowhere"]).await, Ok(String::new()));
    assert!(before == scene.snapshot());
}

#[tokio::test]
async fn attacks_are_refused_and_change_nothing() {
    let scene = Scene::repository();
    let outside = scene.root.parent().unwrap().to_owned();
    let around = || {
        let mut names: Vec<String> = fs::read_dir(&outside)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let surroundings = around();
    let before = scene.snapshot();
    let attacks: &[&[&str]] = &[
        &["checkout", "feature"],
        &["checkout", "--", "a.txt"],
        &["switch", "feature"],
        &["status", "-v"],
        &["restore", "a.txt"],
        &["reset", "--hard"],
        &["commit", "-m", "x"],
        &["commit", "--allow-empty", "-m", "x"],
        &["add", "."],
        &["rm", "a.txt"],
        &["mv", "a.txt", "z.txt"],
        &["stash"],
        &["stash", "pop"],
        &["stash", "push"],
        &["stash", "drop"],
        &["stash", "clear"],
        &["stash", "list", "--output=out"],
        &["branch", "new"],
        &["branch", "-D", "feature"],
        &["branch", "-d", "feature"],
        &["branch", "-m", "feature", "renamed"],
        &["branch", "--contains", "HEAD", "new"],
        &["branch", "--list", "-D", "feature"],
        &["tag", "new"],
        &["tag", "-d", "v1"],
        &["tag", "-a", "v2", "-m", "x"],
        &["config", "--add", "core.pager", "touch out"],
        &["config", "user.name", "x"],
        &["config", "--list"],
        &["diff", "--output=out"],
        &["diff", "--output", "out"],
        &["diff", "-o", "out"],
        &["diff", "--outp=out"],
        &["diff", "--out=out"],
        &["log", "--output=out"],
        &["log", "-p", "--outp=out"],
        &["show", "--output=out"],
        &["grep", "-O", "two"],
        &["grep", "-Otouch", "two"],
        &["grep", "--open-files-in-pager=touch", "two"],
        &["grep", "--open-files-in", "two"],
        &["grep", "-nO", "two"],
        &["grep", "--no-index", "two"],
        &["grep", "-f", "/etc/hosts"],
        &["-c", "alias.x=!touch out", "x"],
        &["-calias.x=!touch out", "x"],
        &["-c", "core.pager=touch out", "log"],
        &["--config-env=core.pager=HOME", "log"],
        &["--git-dir=.git", "status"],
        &["--git-dir", ".git", "log"],
        &["--work-tree=..", "status"],
        &["-C", "..", "status"],
        &["--exec-path=.", "log"],
        &["-p", "log"],
        &["log", "--git-dir=.git"],
        &["show", "--ext-diff"],
        &["diff", "--ext-diff"],
        &["log", "-p", "--ext-diff"],
        &["show", "--textconv"],
        &["blame", "--textconv", "a.txt"],
        &["cat-file", "--textconv", "HEAD:a.txt"],
        &["cat-file", "--filters", "HEAD:a.txt"],
        &["cat-file", "--batch"],
        &["blame", "--contents", "/etc/hosts", "a.txt"],
        &["blame", "--contents=/etc/hosts", "a.txt"],
        &["blame", "-S", "/etc/hosts", "a.txt"],
        &["blame", "--ignore-revs-file=/etc/hosts", "a.txt"],
        &["ls-files", "--exclude-from=/etc/hosts"],
        &["ls-files", "-X", "/etc/hosts"],
        &["describe", "--dirty"],
        &["describe", "--broken"],
        &["log", "--show-signature"],
        &["log", "--format=%G?"],
        &["log", "--alternate-refs"],
        &["log", "--remerge-diff"],
        &["log", "--stdin"],
        &["remote", "add", "x", "/tmp"],
        &["remote", "remove", "origin"],
        &["remote", "show", "origin"],
        &["fetch"],
        &["pull"],
        &["push"],
        &["clone", ".", "../copy"],
        &["ls-remote", "."],
        &["clean", "-fdx"],
        &["apply", "x.patch"],
        &["am", "x.mbox"],
        &["gc"],
        &["prune"],
        &["repack", "-a"],
        &["pack-refs", "--all"],
        &["maintenance", "run"],
        &["fsck"],
        &["worktree", "add", "../w"],
        &["update-ref", "refs/heads/x", "HEAD"],
        &["update-index", "--refresh"],
        &["symbolic-ref", "HEAD", "refs/heads/feature"],
        &["notes", "add", "-m", "x"],
        &["replace", "HEAD", "HEAD~1"],
        &["merge", "feature"],
        &["rebase", "feature"],
        &["cherry-pick", "feature"],
        &["revert", "HEAD"],
        &["bisect", "start"],
        &["format-patch", "-1"],
        &["archive", "-o", "out.tar", "HEAD"],
        &["bundle", "create", "out", "HEAD"],
        &["init"],
        &["reflog", "expire", "--all", "--expire=now"],
        &["reflog", "delete", "HEAD@{0}"],
        &["log", "-n", "--output=out"],
        &["log", "--end-of-options", "--output=out"],
        &["log", "--", "../outside"],
        &["diff", "/etc/hosts", "a.txt"],
        &["diff", "../repo/a.txt", "../marks"],
        &["rev-parse", "--git-path", "x"],
        &["LOG"],
        &[],
    ];
    for args in attacks {
        let refused = scene.run(args).await;
        assert!(
            matches!(refused, Err(Refusal::NotAllowed(_))),
            "{args:?}: {refused:?}"
        );
        assert!(
            before == scene.snapshot(),
            "{args:?} changed the repository"
        );
        assert_eq!(
            around(),
            surroundings,
            "{args:?} wrote beside the repository"
        );
    }
}

/// Commands that make diffs, read the working tree or page their output.
const DIFFING: &[&[&str]] = &[
    &["show", "HEAD"],
    &["show", "--stat", "HEAD"],
    &["log", "-p", "-n", "2"],
    &["log", "--oneline"],
    &["diff"],
    &["diff", "--stat"],
    &["diff", "HEAD"],
    &["diff", "--cached"],
    &["diff", "HEAD~1", "HEAD"],
    &["blame", "a.txt"],
    &["blame", "b.txt"],
    &["grep", "-n", "two"],
    &["status"],
    &["status", "--porcelain=v2", "--branch"],
    &["stash", "show", "-p"],
    &["stash", "list", "-p"],
    &["reflog", "-p", "-n", "1"],
    &["cat-file", "-p", "HEAD:a.txt"],
];

#[cfg(unix)]
impl Scene {
    fn configure(&self, settings: &[(&str, &str)]) {
        for (key, script) in settings {
            let path = self.script(script);
            self.setup(&["config", key, &path]);
        }
    }

    fn restat(&self, path: &str) {
        let stale = SystemTime::now() - Duration::from_secs(7200);
        fs::File::options()
            .write(true)
            .open(self.root.join(path))
            .unwrap()
            .set_modified(stale)
            .unwrap();
    }

    /// Plain git runs the configured programs; the host's git runs none and changes nothing.
    async fn quiet(&self, live: &[&str]) {
        self.setup(&["show", "HEAD"]);
        self.setup(&["diff"]);
        self.setup(&["blame", "a.txt"]);
        assert_eq!(self.marks(), live, "the scene is not live");
        self.clear_marks();
        self.restat("b.txt");
        let before = self.snapshot();
        for args in DIFFING {
            let output = self.bare().answer(owned(args)).await;
            assert!(output.is_ok(), "{args:?}: {output:?}");
            assert_eq!(self.marks(), Vec::<String>::new(), "{args:?} ran a program");
            assert!(before == self.snapshot(), "{args:?} changed the repository");
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn configured_drivers_never_run() {
    let scene = Scene::repository();
    scene.configure(&[
        ("diff.conv.textconv", "textconv"),
        ("diff.conv.command", "command"),
        ("filter.clean.clean", "clean"),
        ("filter.clean.smudge", "smudge"),
        ("core.fsmonitor", "fsmonitor"),
    ]);
    fs::write(
        scene.root.join(".git/info/attributes"),
        "* diff=conv filter=clean\n",
    )
    .unwrap();
    scene
        .quiet(&["clean", "command", "fsmonitor", "smudge", "textconv"])
        .await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_configured_filter_process_never_runs() {
    let scene = Scene::repository();
    scene.configure(&[("filter.long.process", "process")]);
    fs::write(scene.root.join(".git/info/attributes"), "* filter=long\n").unwrap();
    scene.quiet(&["process"]).await;
}

#[cfg(unix)]
#[tokio::test]
async fn configured_external_diff_pager_and_signatures_never_run() {
    let scene = Scene::repository();
    scene.configure(&[
        ("diff.external", "external"),
        ("core.pager", "pager"),
        ("pager.log", "pager"),
        ("gpg.program", "gpg"),
        ("core.alternateRefsCommand", "alternate"),
    ]);
    scene.setup(&["config", "log.showSignature", "true"]);
    scene.quiet(&["external"]).await;
}

#[tokio::test]
async fn outside_a_repository_is_not_a_repository() {
    let scene = Scene::empty();
    assert_eq!(scene.run(&["status"]).await, Err(Refusal::NotARepository));
}

#[tokio::test]
async fn without_git_on_the_path_there_is_no_git() {
    let scene = Scene::repository();
    let mut git = scene.git();
    git.inherited = vec![("PATH", scene.scripts.clone().into_os_string())];
    assert_eq!(git.answer(vec!["status".into()]).await, Err(Refusal::NoGit));
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_past_the_time_limit_is_stopped() {
    use std::os::unix::fs::PermissionsExt;

    let scene = Scene::repository();
    let slow = scene.scripts.join("git");
    fs::write(&slow, "#!/bin/sh\nexec /bin/sleep 30\n").unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o755)).unwrap();
    let mut git = scene.git();
    git.inherited = vec![("PATH", scene.scripts.clone().into_os_string())];
    git.patience = Duration::from_secs(1);
    let started = Instant::now();
    assert_eq!(
        git.answer(vec!["log".into()]).await,
        Err(Refusal::TooSlow(1))
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[cfg(unix)]
#[tokio::test]
async fn a_slow_command_past_the_limit_gives_what_it_printed() {
    use std::os::unix::fs::PermissionsExt;

    let scene = Scene::repository();
    let flood = scene.scripts.join("git");
    fs::write(
        &flood,
        "#!/bin/sh\ncase \"$2\" in rev-parse) echo .git; exit 0;; config) exit 1;; esac\n\
         /usr/bin/yes 'a line of output' | /usr/bin/head -n 10000\nexec /bin/sleep 30\n",
    )
    .unwrap();
    fs::set_permissions(&flood, fs::Permissions::from_mode(0o755)).unwrap();
    let mut git = scene.git();
    git.inherited = vec![("PATH", scene.scripts.clone().into_os_string())];
    git.patience = Duration::from_secs(5);
    let text = git.answer(vec!["log".into()]).await.unwrap();
    let (kept, last) = text.rsplit_once('\n').unwrap();
    assert!(kept.len() < LIMIT);
    assert!(kept.lines().all(|line| line == "a line of output"));
    assert!(last.starts_with("[cut] at least "), "{last}");
}

#[tokio::test]
async fn a_failing_command_gives_git_message() {
    let scene = Scene::repository();
    match scene.run(&["log", "nowhere"]).await {
        Err(Refusal::Failed(message)) => {
            assert!(
                message.contains("ambiguous argument 'nowhere'"),
                "{message}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn output_past_the_limit_is_cut_at_a_line_and_counted() {
    let scene = Scene::empty();
    scene.setup(&["init", "-q", "-b", "main"]);
    let big: String = (0..20_000).map(|n| format!("line number {n}\n")).collect();
    scene.write("big.txt", &big);
    scene.setup(&["add", "."]);
    scene.setup(&["commit", "-q", "-m", "big"]);
    let whole = scene.setup(&["show", "HEAD"]);

    let text = scene.run(&["show", "HEAD"]).await.unwrap();
    let (kept, last) = text.rsplit_once('\n').unwrap();
    let kept = format!("{kept}\n");
    assert!(kept.len() <= LIMIT, "{}", kept.len());
    assert!(whole.starts_with(&kept));
    let cut = &whole[kept.len()..];
    assert_eq!(
        last,
        format!(
            "[cut] {} more lines ({} bytes) past the 64 KiB limit were left out. Narrow the \
             command: name a path, use --stat or --name-only, or give a smaller range or -n.",
            cut.lines().count(),
            cut.len()
        )
    );
}

#[test]
fn a_capture_keeps_whole_lines_and_counts_the_rest() {
    let mut capture = Capture {
        limit: 7,
        ..Capture::default()
    };
    capture.take(b"ab\ncd");
    capture.take(b"\nef\ngh");
    capture.whole = true;
    assert!(capture.cut());
    assert_eq!(
        capture.text(),
        "ab\ncd\n[cut] 2 more lines (5 bytes) past the 0 KiB limit were left out. Narrow the \
         command: name a path, use --stat or --name-only, or give a smaller range or -n."
    );
}

#[test]
fn a_capture_under_its_limit_is_the_whole_text() {
    let mut capture = Capture {
        limit: 7,
        ..Capture::default()
    };
    capture.take(b"ab\ncd\n");
    capture.whole = true;
    assert!(!capture.cut());
    assert_eq!(capture.text(), "ab\ncd\n");
}

#[test]
fn a_capture_stopped_early_says_at_least() {
    let mut capture = Capture {
        limit: 3,
        ..Capture::default()
    };
    capture.take(b"ab\ncd\n");
    assert!(
        capture
            .text()
            .starts_with("ab\n[cut] at least 1 more line (at least 3 bytes)")
    );
}

#[tokio::test]
async fn no_command_prints_what_a_secret_holds() {
    const TOKEN: &str = "s3cr3t";
    let scene = Scene::empty();
    scene.setup(&["init", "-q", "-b", "main"]);
    fs::create_dir(scene.root.join("app")).unwrap();
    scene.write("a.txt", "one\n");
    scene.write("app/.env", &format!("KEY={TOKEN}\n"));
    scene.setup(&["add", "."]);
    scene.setup(&["commit", "-q", "-m", "first"]);
    scene.write("a.txt", "one\ntwo\n");
    scene.write("app/.env", &format!("KEY={TOKEN}\nOTHER={TOKEN}\n"));
    scene.setup(&["commit", "-q", "-a", "-m", "second"]);
    scene.write("a.txt", "one\ntwo\nthree\n");
    scene.write("app/.env", &format!("KEY={TOKEN}x\n"));
    scene.setup(&["stash", "push", "-q"]);
    scene.write("app/.env", &format!("KEY={TOKEN}y\n"));
    let blob = scene.setup(&["rev-parse", "HEAD:app/.env"]);
    let older = scene.setup(&["rev-parse", "HEAD~1:app/.env"]);
    let (blob, older) = (blob.trim(), older.trim());
    let range = format!("{older}..{blob}");
    // Without the secrets in force each of these does print it, so the test is of something.
    let bare = scene.bare();
    for args in [
        &["log", "-p"][..],
        &["log", "-p", "--all"],
        &["log", "-p", "--", "app"],
        &["log", "-L1,1:app/.env"],
        &["log", "-p", "--follow", "--", "app/.env"],
        &["show", "HEAD"],
        &["show", "HEAD", "--", "app"],
        &["show", "HEAD:app/.env"],
        &["show", blob],
        &["show", &blob[..8]],
        &["show", "stash@{0}"],
        &["diff"],
        &["diff", "HEAD~1", "HEAD"],
        &["diff", "HEAD~1", "HEAD", "--", "app/.env"],
        &["diff", older, blob],
        &["diff", &range],
        &["cat-file", "-p", blob],
        &["cat-file", "-p", "HEAD:app/.env"],
        &["blame", "app/.env"],
        &["grep", TOKEN],
        &["grep", "-e", TOKEN, "HEAD"],
        &["grep", TOKEN, "HEAD:app/.env"],
        &["grep", TOKEN, blob],
        &["stash", "show", "-p"],
        &["stash", "list", "-p"],
        &["reflog", "-p"],
    ] {
        let args = owned(args);
        let printed = bare.answer(args.clone()).await.unwrap();
        assert!(printed.contains(TOKEN), "{args:?} printed {printed}");
        match scene.git().answer(args.clone()).await {
            Ok(printed) => assert!(!printed.contains(TOKEN), "{args:?} printed {printed}"),
            Err(refusal) => assert!(matches!(refusal, Refusal::NotAllowed(_)), "{refusal:?}"),
        }
    }
    // The rest of a change is still shown.
    let shown = scene.run(&["show", "HEAD"]).await.unwrap();
    assert!(shown.contains("+two"), "{shown}");
}
