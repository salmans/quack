use super::*;

fn check(args: &[&str]) -> Result<Vec<String>, String> {
    let none = Secrets::new(Vec::new()).unwrap();
    checked(args, &none)
}

fn checked(args: &[&str], secrets: &Secrets) -> Result<Vec<String>, String> {
    match Allowed::check(strings(args), secrets) {
        Ok(allowed) => Ok(allowed.argv().map(String::from).collect()),
        Err(Refusal::NotAllowed(why)) => Err(why),
        Err(other) => panic!("{other:?}"),
    }
}

fn allowed(args: &[&str]) {
    assert!(check(args).is_ok(), "{args:?}: {:?}", check(args));
}

fn refused(args: &[&str]) -> String {
    match check(args) {
        Ok(argv) => panic!("{args:?} was allowed as {argv:?}"),
        Err(why) => why,
    }
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn host_flags_follow_the_subcommand_and_the_arguments_keep_their_order() {
    assert_eq!(
        check(&["log", "--oneline", "main..HEAD", "--", "src"]),
        Ok(strings(&[
            "log",
            "--no-ext-diff",
            "--no-textconv",
            "--oneline",
            "main..HEAD",
            "--",
            "src"
        ]))
    );
    assert_eq!(
        check(&["stash", "show", "-p"]),
        Ok(strings(&[
            "stash",
            "show",
            "--no-ext-diff",
            "--no-textconv",
            "-p"
        ]))
    );
    assert_eq!(
        check(&["blame", "a.rs"]),
        Ok(strings(&["blame", "--no-textconv", "a.rs"]))
    );
    assert_eq!(check(&["status"]), Ok(strings(&["status"])));
}

#[test]
fn ordinary_review_forms_are_allowed() {
    for args in [
        &["status", "--short"][..],
        &["status", "--porcelain=v2", "-uno"],
        &["diff", "--name-status", "main...HEAD"],
        &["diff", "--stat", "--cached"],
        &["diff", "-U10", "-M", "HEAD~3", "HEAD", "--", "src/lib.rs"],
        &["diff", "--find-renames=50%", "--diff-filter=AM", "HEAD~1"],
        &["log", "--oneline", "-n", "20", "--", "src/lib.rs"],
        &["log", "-n5", "--format=%h %an %s"],
        &["log", "-5", "--pretty=oneline"],
        &["log", "--max-count=5", "--pretty=format:%h"],
        &["log", "--follow", "--stat", "--", "a.rs"],
        &["log", "-L", "10,20:src/lib.rs"],
        &["log", "-L:main:src/main.rs"],
        &["log", "-S", "fn main", "--oneline"],
        &["log", "-Sfn main", "-G", "a.*b"],
        &[
            "log",
            "--since=2.weeks",
            "--until",
            "yesterday",
            "--author",
            "Ada",
        ],
        &["log", "--date", "iso", "--graph", "--decorate", "--all"],
        &["log", "-p", "-w", "--no-merges", "--first-parent", "main"],
        &["show", "--stat", "HEAD~2"],
        &["show", "HEAD:src/lib.rs"],
        &["blame", "-L", "10,30", "src/lib.rs"],
        &[
            "blame",
            "-w",
            "-M",
            "-C",
            "--porcelain",
            "HEAD~1",
            "--",
            "a.rs",
        ],
        &["ls-files", "--others", "--exclude-standard"],
        &["ls-tree", "-r", "--name-only", "HEAD"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        &["rev-parse", "--short", "HEAD"],
        &["rev-list", "--count", "main..HEAD"],
        &["rev-list", "--left-right", "--count", "main...HEAD"],
        &["merge-base", "main", "HEAD"],
        &["describe", "--tags", "--always"],
        &["shortlog", "-s", "-n", "HEAD"],
        &["cat-file", "-p", "HEAD:a.rs"],
        &["cat-file", "blob", "HEAD:a.rs"],
        &["grep", "-n", "fn main"],
        &[
            "grep", "-n", "-e", "one", "--or", "-e", "two", "HEAD", "--", "src",
        ],
        &["grep", "/api/v1"],
        &["grep", "-C", "3", "TODO", "--", "src"],
        &["grep", "-3", "TODO"],
        &["name-rev", "HEAD"],
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        &["branch"],
        &["branch", "-a", "-vv"],
        &["branch", "--list", "fea*"],
        &["branch", "--merged=main"],
        &["branch", "--show-current"],
        &["tag"],
        &["tag", "-l", "v1.*"],
        &["tag", "-n3", "--list"],
        &["stash", "list"],
        &["stash", "show", "-p", "stash@{0}"],
        &["remote", "-v"],
        &["remote"],
        &["reflog"],
        &["reflog", "-n", "5"],
        &["reflog", "show", "main"],
        &["reflog", "list"],
    ] {
        allowed(args);
    }
}

#[test]
fn nothing_before_the_subcommand() {
    for args in [
        &["-c", "alias.x=!touch m", "x"][..],
        &["-calias.x=!touch m", "x"],
        &["-C", "/tmp", "status"],
        &["--git-dir=/tmp", "log"],
        &["--work-tree", "/tmp", "status"],
        &["--exec-path=/tmp", "log"],
        &["-p", "log"],
        &["--paginate", "log"],
        &["--config-env=core.pager=X", "log"],
        &["--", "log"],
    ] {
        let why = refused(args);
        assert!(why.contains("option to git itself"), "{args:?}: {why}");
    }
    assert_eq!(
        refused(&[]),
        "No git command was given; start with one, such as log."
    );
}

#[test]
fn a_command_that_writes_is_named_and_the_reading_ones_listed() {
    let why = refused(&["checkout", "main"]);
    assert!(
        why.starts_with("git checkout is not a command that only reads"),
        "{why}"
    );
    assert!(why.contains("status, diff, log"), "{why}");
    assert!(why.ends_with("remote, reflog."), "{why}");
    assert_eq!(
        refused(&["stash", "pop"]),
        "git stash is allowed only as stash list, stash show."
    );
    assert_eq!(
        refused(&["stash"]),
        "git stash is allowed only as stash list, stash show."
    );
    refused(&["LOG"]);
    refused(&["config", "user.name"]);
}

#[test]
fn options_are_matched_whole_never_by_prefix() {
    for args in [
        &["diff", "--outp=x"][..],
        &["log", "--out=x"],
        &["log", "--o", "x"],
        &["grep", "--open", "x"],
        &["show", "--ext"],
        &["show", "--textc"],
        &["log", "--stat-w=1"],
        &["diff", "--no-ext"],
        &["log", "--show-sig"],
    ] {
        let why = refused(args);
        assert!(
            why.contains("only options known to read"),
            "{args:?}: {why}"
        );
    }
}

#[test]
fn short_options_do_not_bundle() {
    for args in [
        &["grep", "-nO", "x"][..],
        &["grep", "-iO", "x"],
        &["log", "-po", "out"],
        &["blame", "-wS", "revs", "a.rs"],
        &["status", "-sz"],
    ] {
        refused(args);
    }
}

#[test]
fn a_separate_value_is_neither_an_option_nor_a_path_out() {
    for args in [
        &["log", "-n", "--output=x"][..],
        &["log", "-S", "--output=x"],
        &["log", "--author", "-O"],
        &["grep", "-e", "--open-files-in-pager=x"],
        &["log", "-L", "/etc/passwd"],
        &["log", "-S", "../../x"],
    ] {
        let why = refused(args);
        assert!(
            why.starts_with("Join the value to its option"),
            "{args:?}: {why}"
        );
    }
    assert_eq!(refused(&["log", "-n"]), "-n needs a value.");
    allowed(&["log", "-S/usr/bin"]);
    allowed(&["log", "--author=-x"]);
}

#[test]
fn paths_stay_in_the_workspace() {
    for args in [
        &["log", "--", "../outside"][..],
        &["diff", "/etc/passwd", "a.rs"],
        &["diff", "../../x", "../../y"],
        &["show", "--", "/etc/hosts"],
        &["grep", "x", "--", "../y"],
        &["blame", "../a.rs"],
    ] {
        let why = refused(args);
        assert!(why.starts_with("The path "), "{args:?}: {why}");
    }
}

#[test]
fn after_the_separator_everything_is_a_path() {
    allowed(&["log", "--", "--output=x"]);
    allowed(&["diff", "--", "-O"]);
    refused(&["log", "--end-of-options", "--output=x"]);
}

#[test]
fn listing_forms_need_their_listing_flag_for_a_name() {
    for args in [
        &["branch", "new"][..],
        &["branch", "--contains", "HEAD", "new"],
        &["branch", "--points-at", "HEAD", "new"],
        &["branch", "--", "new"],
        &["tag", "v9"],
        &["tag", "-n", "v9"],
    ] {
        let why = refused(args);
        assert!(why.contains("add --list"), "{args:?}: {why}");
    }
    for args in [
        &["branch", "-D", "feature"][..],
        &["branch", "-d", "feature"],
        &["branch", "-m", "x"],
        &["branch", "-c", "x"],
        &["branch", "--list", "-D", "feature"],
        &["branch", "-u", "origin/main"],
        &["branch", "--set-upstream-to=origin/main"],
        &["branch", "--edit-description"],
        &["tag", "-a", "v9", "-m", "x"],
        &["tag", "-d", "v1"],
        &["tag", "-v", "v1"],
        &["tag", "-f", "v1"],
    ] {
        refused(args);
    }
}

#[test]
fn subcommands_that_take_nothing_refuse_names() {
    for args in [
        &["remote", "add", "x", "/tmp"][..],
        &["remote", "show", "origin"],
        &["remote", "-v", "update"],
        &["reflog", "expire", "--all"],
        &["reflog", "delete", "HEAD@{0}"],
        &["stash", "list", "x"],
    ] {
        refused(args);
    }
}

#[test]
fn formats_that_check_signatures_or_name_aliases_are_refused() {
    for args in [
        &["log", "--format=%G?"][..],
        &["log", "--pretty=format:%GS"],
        &["show", "--format=%GK"],
        &["for-each-ref", "--format=%(signature)"],
        &["log", "--pretty=mine"],
    ] {
        refused(args);
    }
    allowed(&["log", "--pretty=fuller"]);
    allowed(&["log", "--format=%h %gd %s"]);
}

#[test]
fn no_rule_names_an_option_twice() {
    for rule in TABLE {
        let mut names: Vec<&str> = rule
            .options
            .iter()
            .flat_map(|group| group.iter().map(|opt| opt.name))
            .collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "{:?}", rule.words);
    }
}

#[test]
fn no_rule_allows_an_option_that_writes_runs_a_program_or_reads_outside() {
    let everywhere = [
        "--output",
        "--ext-diff",
        "--textconv",
        "--filters",
        "-O",
        "--open-files-in-pager",
        "--orderfile",
        "--no-index",
        "--exec",
        "--upload-pack",
        "--receive-pack",
        "--stdin",
        "--annotate-stdin",
        "--end-of-options",
        "--paginate",
        "--show-signature",
        "--alternate-refs",
        "--remerge-diff",
        "--diff-merges",
        "--batch",
        "--batch-check",
        "--batch-command",
        "--contents",
        "--ignore-revs-file",
        "--exclude-from",
        "--exclude-per-directory",
        "--dirty",
        "--broken",
        "--resolve-git-dir",
        "--git-path",
        "--prefix",
        "--is-ancestor",
        "--color",
    ];
    let by_subcommand: &[(&str, &[&str])] = &[
        ("grep", &["-f"]),
        ("blame", &["-S"]),
        ("ls-files", &["-X"]),
        (
            "branch",
            &[
                "-d",
                "-D",
                "--delete",
                "-m",
                "-M",
                "--move",
                "-c",
                "-C",
                "--copy",
                "-f",
                "--force",
                "-u",
                "-t",
                "--track",
                "--set-upstream-to",
                "--unset-upstream",
                "--edit-description",
                "--create-reflog",
            ],
        ),
        (
            "tag",
            &[
                "-a", "-s", "-u", "-f", "-d", "-v", "-m", "-F", "-e", "--file", "--edit", "--sign",
                "--delete", "--verify",
            ],
        ),
    ];
    for rule in TABLE {
        let own = by_subcommand
            .iter()
            .filter(|(words, _)| rule.words.first() == Some(words))
            .flat_map(|(_, names)| names.iter());
        for name in everywhere.iter().chain(own) {
            assert!(rule.find(name).is_none(), "{:?} allows {name}", rule.words);
        }
    }
}

#[test]
fn a_command_that_prints_contents_is_told_to_leave_the_secrets_out() {
    let secrets = Secrets::new(vec![".env".into()]).unwrap();
    let left_out = [
        ":(top,exclude,glob,icase)**/.env",
        ":(top,exclude,glob,icase)**/.env/**",
    ];
    for args in [
        &["log", "-p"][..],
        &["show", "HEAD"],
        &["diff", "main...HEAD", "--", "src"],
        &["grep", ".env"],
        &["grep", "-e", "x", "HEAD"],
    ] {
        let argv = checked(args, &secrets).unwrap();
        assert!(argv.ends_with(&strings(&left_out)), "{argv:?}");
    }
    for args in [
        &["status"][..],
        &["ls-files"],
        &["log", "--follow", "--", "src/a.rs"],
        &["log", "-L1,5:src/a.rs"],
        &["stash", "list", "-5"],
        &["stash", "show", "--stat"],
    ] {
        let argv = checked(args, &secrets).unwrap();
        assert!(!argv.iter().any(|arg| arg.starts_with(":(")), "{argv:?}");
    }
}

#[test]
fn a_command_that_names_a_secret_or_cannot_leave_one_out_is_refused() {
    let secrets = Secrets::new(vec![".env".into()]).unwrap();
    for args in [
        &["show", "HEAD:.env"][..],
        &["show", "HEAD:./app/.ENV"],
        &["show", ":0:app/.env"],
        &["cat-file", "-p", "HEAD:app/.env"],
        &["diff", "HEAD", "--", "app/.env"],
        &["blame", ".env"],
        &["log", "-L1,5:.env"],
        &["log", "-p", "--follow", "--", ".env"],
        &["log", "-p", "--follow", "--", ".en?"],
        &["log", "-p", "--follow", "--", ":(icase).ENV"],
        &["grep", "x", "HEAD:.env"],
        &["stash", "show", "-p"],
        &["stash", "list", "-U3"],
        &["reflog", "-p"],
        &["diff", "--submodule=diff"],
    ] {
        assert!(checked(args, &secrets).is_err(), "{args:?} was allowed");
    }
}
