#[cfg(test)]
mod tests;

use std::path::Path;

use crate::bindings::quack::workspace::history::Refusal;
use crate::files::confined;
use crate::permit::Secrets;

/// A git command the table let through. Only `Allowed::check` builds one.
#[derive(Debug)]
pub(super) struct Allowed {
    rule: &'static Rule,
    args: Vec<String>,
    /// The pathspecs that leave the owner's secrets out.
    left_out: Vec<String>,
    objects: Vec<String>,
}

impl Allowed {
    /// Lets the agent's arguments through only if the table allows every one of them.
    pub(super) fn check(args: Vec<String>, secrets: &Secrets) -> Result<Self, Refusal> {
        let Some(first) = args.first() else {
            return Err(refused(
                "No git command was given; start with one, such as log.",
            ));
        };
        if first.starts_with('-') {
            return Err(refused(format!(
                "{first} is an option to git itself, and the host sets those; start with the \
                 command, such as log."
            )));
        }
        let rule = TABLE
            .iter()
            .filter(|rule| rule.opens(&args))
            .max_by_key(|rule| rule.words.len())
            .ok_or_else(|| unknown(first))?;
        let given = &args[rule.words.len()..];
        rule.check(given)?;
        let left_out = guard(rule, given, secrets)?;
        let objects = match secrets.patterns().is_empty() {
            true => Vec::new(),
            false => objects(rule, given),
        };
        Ok(Self {
            rule,
            args,
            left_out,
            objects,
        })
    }

    /// The names that may be a file's contents by its hash, which only git can tell.
    pub(super) fn objects(&self) -> &[String] {
        &self.objects
    }

    /// What git runs: the subcommand, the flags the host adds, then the agent's arguments.
    pub(super) fn argv(&self) -> impl Iterator<Item = &str> {
        let (words, rest) = self.args.split_at(self.rule.words.len());
        words
            .iter()
            .map(String::as_str)
            .chain(self.rule.forced.iter().copied())
            .chain(rest.iter().map(String::as_str))
            .chain(self.left_out.iter().map(String::as_str))
    }
}

/// Keeps a command from printing what the owner's secrets hold: refuses one that names such a
/// file, or that cannot be told to leave files out, and returns the pathspecs that tell the rest.
fn guard(rule: &Rule, args: &[String], secrets: &Secrets) -> Result<Vec<String>, Refusal> {
    if secrets.patterns().is_empty() {
        return Ok(Vec::new());
    }
    // A path is an argument by itself, or follows a colon, as in `HEAD:.env` and `-L1,5:.env`.
    let paths = |arg: &str| {
        let after = arg.match_indices(':').map(|(at, _)| at + 1);
        let mut starts = std::iter::once(0).chain(after);
        starts.any(|at| secrets.hold(Path::new(arg[at..].trim_start_matches("./"))))
    };
    // What grep searches for may well be a secret's name.
    let sought = match rule.names {
        Names::Pattern if !args.iter().any(|arg| arg.starts_with("-e")) => {
            args.iter().position(|arg| !arg.starts_with('-'))
        }
        _ => None,
    };
    let named = args
        .iter()
        .enumerate()
        .find(|(n, arg)| Some(*n) != sought && paths(arg));
    if let Some((_, named)) = named {
        return Err(refused(format!(
            "The owner keeps the file in {named} from you."
        )));
    }
    let starts = |options: &[&str]| {
        args.iter()
            .find(|arg| options.iter().any(|option| arg.starts_with(option)))
    };
    let patch = "Its patch cannot leave out the files the owner keeps from you";
    match rule.words {
        ["log" | "show" | "diff" | "grep"] => {}
        ["stash", ..] | ["reflog", ..] => {
            let names = |arg: &&String| {
                !arg.starts_with('-')
                    || arg[1..].chars().all(|c| c.is_ascii_digit())
                    || SUMMARIES.iter().any(|summary| arg.starts_with(summary))
            };
            return match args.iter().find(|arg| !names(arg)) {
                Some(option) => Err(refused(format!(
                    "{patch}, so {} runs only without {option}; use diff with the two commits, \
                     as in diff stash@{{0}}^ stash@{{0}}.",
                    rule.words.join(" ")
                ))),
                None => Ok(Vec::new()),
            };
        }
        _ => return Ok(Vec::new()),
    }
    if let Some(option) = starts(&["--submodule"]) {
        return Err(refused(format!("{patch}, so {option} is not allowed.")));
    }
    // These follow the one path they name, which was judged above, and take no other.
    if starts(&["-L", "--follow"]).is_some() && rule.words == ["log"] {
        if let Some(wild) = args.iter().find(|arg| arg.contains(['*', '?', '[', '('])) {
            return Err(refused(format!(
                "Name the one file to follow plainly, without the pattern in {wild}."
            )));
        }
        return Ok(Vec::new());
    }
    Ok(secrets.pathspecs())
}

/// The names among the arguments that a command would print the contents of, were they a file's.
fn objects(rule: &Rule, args: &[String]) -> Vec<String> {
    if !matches!(rule.words, ["show" | "diff" | "cat-file" | "grep"]) {
        return Vec::new();
    }
    args.iter()
        .take_while(|arg| *arg != "--")
        .filter(|arg| !arg.starts_with('-') && !arg.contains(':'))
        // Two may be given as a range.
        .flat_map(|arg| arg.split(".."))
        .map(|name| name.trim_start_matches('.').to_owned())
        .filter(|name| !name.is_empty() && !name.starts_with('-'))
        .collect()
}

/// The options of a command that walks stashes that print names and counts, never contents.
const SUMMARIES: &[&str] = &[
    "--stat",
    "--numstat",
    "--shortstat",
    "--name-only",
    "--name-status",
    "--summary",
    "--oneline",
    "--pretty",
    "--format",
    "--date",
    "--all",
    "--max-count",
    "-n",
    "--include-untracked",
    "--only-untracked",
];

fn refused(why: impl Into<String>) -> Refusal {
    Refusal::NotAllowed(why.into())
}

fn unknown(first: &str) -> Refusal {
    let forms: Vec<String> = TABLE
        .iter()
        .filter(|rule| rule.words.first().is_some_and(|word| *word == first))
        .map(|rule| rule.words.join(" "))
        .collect();
    if !forms.is_empty() {
        return refused(format!(
            "git {first} is allowed only as {}.",
            forms.join(", ")
        ));
    }
    let mut commands: Vec<&str> = TABLE
        .iter()
        .filter_map(|rule| rule.words.first().copied())
        .collect();
    commands.dedup();
    refused(format!(
        "git {first} is not a command that only reads, so it does not run here. The commands \
         that run are {}.",
        commands.join(", ")
    ))
}

/// What one subcommand allows.
#[derive(Debug)]
struct Rule {
    /// The subcommand as typed, such as `log` or `stash show`.
    words: &'static [&'static str],
    options: &'static [&'static [Opt]],
    names: Names,
    /// Flags the host puts right after the subcommand.
    forced: &'static [&'static str],
}

/// What the arguments that are not options may be.
#[derive(Debug)]
enum Names {
    /// None at all.
    Nothing,
    /// Revisions and paths, each under the workspace's path rule.
    Paths,
    /// A search pattern first, unless `-e` gave one, then revisions and paths.
    Pattern,
    /// Name patterns, only with one of these listing flags; without one a name would create.
    Listed(&'static [&'static str]),
}

#[derive(Debug)]
struct Opt {
    name: &'static str,
    takes: Takes,
}

/// How an option takes its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Takes {
    Nothing,
    /// An optional value, only joined to the option: `--stat=80`, `-M50%`.
    Glued,
    /// A required value, joined or as the next argument: `--author=x`, `-n 5`.
    Value,
    /// An optional format, only joined, that may not check signatures.
    Format,
}

impl Rule {
    /// Whether the arguments begin with this rule's subcommand.
    fn opens(&self, args: &[String]) -> bool {
        self.words.len() <= args.len() && self.words.iter().zip(args).all(|(word, arg)| word == arg)
    }

    fn check(&self, args: &[String]) -> Result<(), Refusal> {
        let mut seen = Vec::new();
        let mut names = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                names.extend(args.by_ref().map(String::as_str));
                break;
            }
            if !arg.starts_with('-') {
                names.push(arg.as_str());
                continue;
            }
            let (opt, value) = self.option(arg)?;
            match (opt.takes, value) {
                (Takes::Value, None) => {
                    let next = args
                        .next()
                        .ok_or_else(|| refused(format!("{} needs a value.", opt.name)))?;
                    separate(opt, next)?;
                }
                (Takes::Format, Some(format)) => signless(format)?,
                _ => {}
            }
            seen.push(opt.name);
        }
        self.names(&seen, &names)
    }

    /// The option an argument names, and the value joined to it.
    fn option<'a>(&self, arg: &'a str) -> Result<(&'static Opt, Option<&'a str>), Refusal> {
        if let Some(opt) = self.find(arg) {
            return Ok((opt, None));
        }
        let (name, value) = match arg.strip_prefix("--") {
            Some(_) => arg.split_once('=').unwrap_or((arg, "")),
            None => arg.split_at(arg.char_indices().nth(2).map_or(arg.len(), |(at, _)| at)),
        };
        if let Some(opt) = self.find(name).filter(|opt| opt.takes != Takes::Nothing) {
            return Ok((opt, Some(value)));
        }
        let number = arg.len() > 1 && arg[1..].chars().all(|c| c.is_ascii_digit());
        if let Some(opt) = self.find(NUMBER).filter(|_| number) {
            return Ok((opt, None));
        }
        Err(refused(format!(
            "git {} does not allow {name}: only options known to read are allowed, written in \
             full.",
            self.words.join(" ")
        )))
    }

    fn find(&self, name: &str) -> Option<&'static Opt> {
        self.options
            .iter()
            .flat_map(|group| group.iter())
            .find(|opt| opt.name == name)
    }

    fn names(&self, seen: &[&str], names: &[&str]) -> Result<(), Refusal> {
        match self.names {
            Names::Nothing => match names.first() {
                Some(_) => Err(refused(format!(
                    "git {} takes no names or paths here.",
                    self.words.join(" ")
                ))),
                None => Ok(()),
            },
            Names::Paths => names.iter().try_for_each(|name| path(name)),
            Names::Pattern => {
                let pattern = usize::from(!seen.contains(&"-e"));
                names.iter().skip(pattern).try_for_each(|name| path(name))
            }
            Names::Listed(flags) => {
                if names.is_empty() || flags.iter().any(|flag| seen.contains(flag)) {
                    return Ok(());
                }
                Err(refused(format!(
                    "git {} with a name would create one; to list those that match, add {}.",
                    self.words.join(" "),
                    flags.join(" or ")
                )))
            }
        }
    }
}

fn path(name: &str) -> Result<(), Refusal> {
    if confined(Path::new(name)) {
        return Ok(());
    }
    Err(refused(format!(
        "The path {name} leaves the workspace; give paths relative to the workspace root."
    )))
}

// A value given as the next argument must not be an option, nor a path out of the workspace.
fn separate(opt: &Opt, value: &str) -> Result<(), Refusal> {
    let joined = if opt.name.starts_with("--") {
        format!("{}={value}", opt.name)
    } else {
        format!("{}{value}", opt.name)
    };
    if value.starts_with('-') || !confined(Path::new(value)) {
        return Err(refused(format!(
            "Join the value to its option, as in {joined}: on its own, {value} reads as an \
             option or as a path outside the workspace."
        )));
    }
    Ok(())
}

// Signature placeholders run gpg; a name that is not built in may be an alias from the config.
fn signless(format: &str) -> Result<(), Refusal> {
    if format.contains("%G") || format.contains("%(signature") {
        return Err(refused(
            "Formats that check signatures (%G, %(signature)) run gpg, so they are not allowed.",
        ));
    }
    let string =
        format.contains('%') || format.starts_with("format:") || format.starts_with("tformat:");
    if string || format.is_empty() || BUILT_IN.contains(&format) {
        return Ok(());
    }
    Err(refused(format!(
        "{format} is not a built-in format; give a format string such as %h %s, or one of {}.",
        BUILT_IN.join(", ")
    )))
}

const BUILT_IN: &[&str] = &[
    "oneline",
    "short",
    "medium",
    "full",
    "fuller",
    "reference",
    "email",
    "raw",
];

/// The name `-<number>` stands for in the table: `-5`, a count or a context.
const NUMBER: &str = "-<number>";

const fn flag(name: &'static str) -> Opt {
    Opt {
        name,
        takes: Takes::Nothing,
    }
}

const fn glued(name: &'static str) -> Opt {
    Opt {
        name,
        takes: Takes::Glued,
    }
}

const fn value(name: &'static str) -> Opt {
    Opt {
        name,
        takes: Takes::Value,
    }
}

const fn format(name: &'static str) -> Opt {
    Opt {
        name,
        takes: Takes::Format,
    }
}

/// External diff and textconv programs stay off wherever a diff is made.
const DIFFING: &[&str] = &["--no-ext-diff", "--no-textconv"];

const COUNT: &[Opt] = &[value("-n"), flag(NUMBER), value("--max-count")];

/// Which commits a walk visits, and in what order.
const WALK: &[Opt] = &[
    value("--skip"),
    value("--since"),
    value("--after"),
    value("--until"),
    value("--before"),
    glued("--since-as-filter"),
    value("--author"),
    value("--grep"),
    glued("--grep-reflog"),
    flag("--all-match"),
    flag("--invert-grep"),
    flag("-i"),
    flag("--regexp-ignore-case"),
    flag("--basic-regexp"),
    flag("-E"),
    flag("--extended-regexp"),
    flag("-F"),
    flag("--fixed-strings"),
    flag("-P"),
    flag("--perl-regexp"),
    flag("--remove-empty"),
    flag("--merges"),
    flag("--no-merges"),
    glued("--min-parents"),
    glued("--max-parents"),
    flag("--no-min-parents"),
    flag("--no-max-parents"),
    flag("--first-parent"),
    flag("--exclude-first-parent-only"),
    flag("--not"),
    flag("--all"),
    glued("--branches"),
    glued("--tags"),
    glued("--remotes"),
    glued("--glob"),
    glued("--exclude"),
    flag("--reflog"),
    flag("--single-worktree"),
    flag("--ignore-missing"),
    flag("--bisect"),
    flag("--cherry-mark"),
    flag("--cherry-pick"),
    flag("--left-only"),
    flag("--right-only"),
    flag("--cherry"),
    flag("-g"),
    flag("--walk-reflogs"),
    flag("--merge"),
    flag("--boundary"),
    flag("--simplify-by-decoration"),
    flag("--show-pulls"),
    flag("--full-history"),
    flag("--dense"),
    flag("--sparse"),
    flag("--simplify-merges"),
    glued("--ancestry-path"),
    flag("--date-order"),
    flag("--author-date-order"),
    flag("--topo-order"),
    flag("--reverse"),
    glued("--no-walk"),
    flag("--do-walk"),
];

/// How each commit is printed.
const PRETTY: &[Opt] = &[
    format("--pretty"),
    format("--format"),
    flag("--oneline"),
    flag("--abbrev-commit"),
    flag("--no-abbrev-commit"),
    glued("--encoding"),
    glued("--expand-tabs"),
    flag("--no-expand-tabs"),
    glued("--notes"),
    flag("--no-notes"),
    glued("--show-notes"),
    flag("--standard-notes"),
    flag("--no-standard-notes"),
    flag("--relative-date"),
    value("--date"),
    flag("--parents"),
    flag("--children"),
    flag("--left-right"),
    flag("--graph"),
    glued("--show-linear-break"),
    glued("--decorate"),
    flag("--no-decorate"),
    glued("--decorate-refs"),
    glued("--decorate-refs-exclude"),
    flag("--clear-decorations"),
    flag("--source"),
    flag("--mailmap"),
    flag("--no-mailmap"),
    flag("--use-mailmap"),
    flag("--no-use-mailmap"),
    flag("--full-diff"),
    flag("--log-size"),
    flag("--follow"),
];

/// How a diff is computed and printed. `--output`, `--ext-diff`, `--textconv` and `-O` are not here.
const DIFF: &[Opt] = &[
    flag("-p"),
    flag("--patch"),
    flag("-s"),
    flag("--no-patch"),
    glued("-U"),
    glued("--unified"),
    flag("--raw"),
    flag("--patch-with-raw"),
    flag("-t"),
    flag("--indent-heuristic"),
    flag("--no-indent-heuristic"),
    flag("--minimal"),
    flag("--patience"),
    flag("--histogram"),
    glued("--anchored"),
    glued("--diff-algorithm"),
    glued("--stat"),
    flag("--compact-summary"),
    flag("--numstat"),
    flag("--shortstat"),
    glued("-X"),
    glued("--dirstat"),
    flag("--cumulative"),
    glued("--dirstat-by-file"),
    flag("--summary"),
    flag("--patch-with-stat"),
    flag("-z"),
    flag("--name-only"),
    flag("--name-status"),
    glued("--submodule"),
    glued("--word-diff"),
    glued("--word-diff-regex"),
    flag("--no-renames"),
    flag("--rename-empty"),
    flag("--no-rename-empty"),
    flag("--check"),
    flag("--full-index"),
    flag("--binary"),
    glued("--abbrev"),
    glued("-B"),
    glued("--break-rewrites"),
    glued("-M"),
    glued("--find-renames"),
    glued("-C"),
    glued("--find-copies"),
    flag("--find-copies-harder"),
    flag("-D"),
    flag("--irreversible-delete"),
    glued("-l"),
    glued("--diff-filter"),
    value("-S"),
    value("-G"),
    glued("--find-object"),
    flag("--pickaxe-all"),
    flag("--pickaxe-regex"),
    glued("--skip-to"),
    glued("--rotate-to"),
    flag("-R"),
    glued("--relative"),
    flag("--no-relative"),
    flag("-a"),
    flag("--text"),
    flag("--ignore-cr-at-eol"),
    flag("--ignore-space-at-eol"),
    flag("-b"),
    flag("--ignore-space-change"),
    flag("-w"),
    flag("--ignore-all-space"),
    flag("--ignore-blank-lines"),
    value("-I"),
    value("--ignore-matching-lines"),
    glued("--inter-hunk-context"),
    flag("-W"),
    flag("--function-context"),
    glued("--ignore-submodules"),
    glued("--src-prefix"),
    glued("--dst-prefix"),
    flag("--no-prefix"),
    flag("--default-prefix"),
    glued("--line-prefix"),
];

/// How a merge commit's diff is shown. `--remerge-diff` writes temporary objects, so it is not here.
const MERGES: &[Opt] = &[
    flag("-m"),
    flag("-c"),
    flag("--cc"),
    flag("--dd"),
    flag("--no-diff-merges"),
    flag("--combined-all-paths"),
];

const TABLE: &[Rule] = &[
    // No `-v`: its diff cannot be given --no-ext-diff; `diff --cached` shows the same.
    Rule {
        words: &["status"],
        options: &[&[
            flag("-s"),
            flag("--short"),
            flag("-b"),
            flag("--branch"),
            flag("--show-stash"),
            glued("--porcelain"),
            flag("--long"),
            glued("-u"),
            glued("--untracked-files"),
            glued("--ignore-submodules"),
            glued("--ignored"),
            flag("-z"),
            flag("--ahead-behind"),
            flag("--no-ahead-behind"),
            flag("--renames"),
            flag("--no-renames"),
            glued("--find-renames"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["diff"],
        options: &[
            DIFF,
            &[
                flag("--cached"),
                flag("--staged"),
                flag("--merge-base"),
                flag("--base"),
                flag("--ours"),
                flag("--theirs"),
            ],
        ],
        names: Names::Paths,
        forced: DIFFING,
    },
    Rule {
        words: &["log"],
        options: &[
            COUNT,
            WALK,
            PRETTY,
            DIFF,
            MERGES,
            &[value("--committer"), value("-L")],
        ],
        names: Names::Paths,
        forced: DIFFING,
    },
    Rule {
        words: &["show"],
        options: &[PRETTY, DIFF, MERGES],
        names: Names::Paths,
        forced: DIFFING,
    },
    Rule {
        words: &["blame"],
        options: &[&[
            value("-L"),
            flag("-b"),
            flag("--root"),
            flag("--show-stats"),
            flag("-l"),
            flag("-t"),
            flag("--reverse"),
            flag("--first-parent"),
            flag("-p"),
            flag("--porcelain"),
            flag("--line-porcelain"),
            flag("--incremental"),
            glued("--encoding"),
            value("--date"),
            glued("-M"),
            glued("-C"),
            value("--ignore-rev"),
            flag("-c"),
            flag("-f"),
            flag("--show-name"),
            flag("-n"),
            flag("--show-number"),
            flag("-s"),
            flag("-e"),
            flag("--show-email"),
            flag("-w"),
            glued("--abbrev"),
        ]],
        names: Names::Paths,
        forced: &["--no-textconv"],
    },
    Rule {
        words: &["ls-files"],
        options: &[&[
            flag("-c"),
            flag("--cached"),
            flag("-d"),
            flag("--deleted"),
            flag("-m"),
            flag("--modified"),
            flag("-o"),
            flag("--others"),
            flag("-i"),
            flag("--ignored"),
            flag("-s"),
            flag("--stage"),
            flag("--directory"),
            flag("--no-empty-directory"),
            flag("-u"),
            flag("--unmerged"),
            flag("-k"),
            flag("--killed"),
            flag("--resolve-undo"),
            flag("-z"),
            flag("--deduplicate"),
            value("-x"),
            value("--exclude"),
            flag("--exclude-standard"),
            flag("--error-unmatch"),
            glued("--with-tree"),
            flag("-t"),
            flag("-v"),
            flag("-f"),
            flag("--full-name"),
            flag("--recurse-submodules"),
            glued("--abbrev"),
            flag("--debug"),
            flag("--eol"),
            flag("--sparse"),
            format("--format"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["ls-tree"],
        options: &[&[
            flag("-d"),
            flag("-r"),
            flag("-t"),
            flag("-l"),
            flag("--long"),
            flag("-z"),
            flag("--name-only"),
            flag("--name-status"),
            flag("--object-only"),
            glued("--abbrev"),
            flag("--full-name"),
            flag("--full-tree"),
            format("--format"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["rev-parse"],
        options: &[&[
            flag("--verify"),
            flag("-q"),
            flag("--quiet"),
            glued("--short"),
            glued("--abbrev-ref"),
            flag("--symbolic"),
            flag("--symbolic-full-name"),
            flag("--all"),
            glued("--branches"),
            glued("--tags"),
            glued("--remotes"),
            glued("--glob"),
            glued("--exclude"),
            glued("--disambiguate"),
            flag("--not"),
            flag("--revs-only"),
            flag("--no-revs"),
            flag("--flags"),
            flag("--no-flags"),
            value("--default"),
            flag("--show-toplevel"),
            flag("--show-prefix"),
            flag("--show-cdup"),
            flag("--is-inside-work-tree"),
            flag("--is-inside-git-dir"),
            flag("--is-bare-repository"),
            flag("--is-shallow-repository"),
            flag("--git-dir"),
            flag("--absolute-git-dir"),
            flag("--git-common-dir"),
            glued("--show-object-format"),
            flag("--show-ref-format"),
            glued("--since"),
            glued("--after"),
            glued("--until"),
            glued("--before"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["rev-list"],
        options: &[
            COUNT,
            WALK,
            PRETTY,
            &[
                value("--committer"),
                flag("--count"),
                flag("--objects"),
                flag("--timestamp"),
                flag("--header"),
            ],
        ],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["merge-base"],
        options: &[&[
            flag("-a"),
            flag("--all"),
            flag("--octopus"),
            flag("--independent"),
            flag("--fork-point"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["describe"],
        options: &[&[
            flag("--all"),
            flag("--tags"),
            flag("--contains"),
            glued("--abbrev"),
            glued("--candidates"),
            flag("--exact-match"),
            flag("--debug"),
            flag("--long"),
            value("--match"),
            value("--exclude"),
            flag("--always"),
            flag("--first-parent"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["shortlog"],
        options: &[
            WALK,
            &[
                flag("-n"),
                flag("--numbered"),
                flag(NUMBER),
                value("--max-count"),
                flag("-s"),
                flag("--summary"),
                flag("-e"),
                flag("--email"),
                format("--format"),
                value("--date"),
                glued("--group"),
                flag("-c"),
                flag("--committer"),
                glued("-w"),
            ],
        ],
        names: Names::Paths,
        forced: &[],
    },
    // No `-e`, nor merge-base's `--is-ancestor`: their answer is only an exit status.
    Rule {
        words: &["cat-file"],
        options: &[&[
            flag("-t"),
            flag("-s"),
            flag("-p"),
            flag("--mailmap"),
            flag("--no-mailmap"),
            flag("--use-mailmap"),
            flag("--no-use-mailmap"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["grep"],
        options: &[&[
            flag("--cached"),
            flag("--untracked"),
            flag("--no-exclude-standard"),
            flag("--exclude-standard"),
            flag("--recurse-submodules"),
            flag("-a"),
            flag("--text"),
            flag("-i"),
            flag("--ignore-case"),
            flag("-I"),
            value("--max-depth"),
            flag("-r"),
            flag("--recursive"),
            flag("--no-recursive"),
            flag("-w"),
            flag("--word-regexp"),
            flag("-v"),
            flag("--invert-match"),
            flag("-h"),
            flag("-H"),
            flag("--full-name"),
            flag("-E"),
            flag("--extended-regexp"),
            flag("-G"),
            flag("--basic-regexp"),
            flag("-P"),
            flag("--perl-regexp"),
            flag("-F"),
            flag("--fixed-strings"),
            flag("-n"),
            flag("--line-number"),
            flag("--column"),
            flag("-l"),
            flag("--files-with-matches"),
            flag("--name-only"),
            flag("-L"),
            flag("--files-without-match"),
            flag("-z"),
            flag("--null"),
            flag("-o"),
            flag("--only-matching"),
            flag("-c"),
            flag("--count"),
            flag("--break"),
            flag("--heading"),
            flag("-p"),
            flag("--show-function"),
            flag(NUMBER),
            value("-C"),
            value("--context"),
            value("-A"),
            value("--after-context"),
            value("-B"),
            value("--before-context"),
            flag("-W"),
            flag("--function-context"),
            value("-m"),
            value("--max-count"),
            value("-e"),
            flag("--and"),
            flag("--or"),
            flag("--not"),
            flag("--all-match"),
            flag("-q"),
            flag("--quiet"),
        ]],
        names: Names::Pattern,
        forced: &["--no-textconv"],
    },
    Rule {
        words: &["name-rev"],
        options: &[&[
            flag("--tags"),
            glued("--refs"),
            glued("--exclude"),
            flag("--all"),
            flag("--name-only"),
            flag("--no-undefined"),
            flag("--always"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["for-each-ref"],
        options: &[&[
            glued("--count"),
            glued("--sort"),
            format("--format"),
            value("--points-at"),
            glued("--merged"),
            glued("--no-merged"),
            glued("--contains"),
            glued("--no-contains"),
            flag("--ignore-case"),
            flag("--omit-empty"),
            glued("--exclude"),
            flag("--include-root-refs"),
        ]],
        names: Names::Paths,
        forced: &[],
    },
    Rule {
        words: &["branch"],
        options: &[&[
            flag("--list"),
            flag("-l"),
            flag("-a"),
            flag("--all"),
            flag("-r"),
            flag("--remotes"),
            flag("--show-current"),
            flag("-v"),
            flag("-vv"),
            flag("--verbose"),
            glued("--abbrev"),
            flag("--no-abbrev"),
            flag("-i"),
            flag("--ignore-case"),
            flag("--omit-empty"),
            glued("--sort"),
            format("--format"),
            glued("--contains"),
            glued("--no-contains"),
            glued("--merged"),
            glued("--no-merged"),
            value("--points-at"),
        ]],
        names: Names::Listed(&["--list", "-l"]),
        forced: &[],
    },
    Rule {
        words: &["tag"],
        options: &[&[
            flag("--list"),
            flag("-l"),
            glued("-n"),
            glued("--sort"),
            flag("-i"),
            flag("--ignore-case"),
            flag("--omit-empty"),
            glued("--contains"),
            glued("--no-contains"),
            glued("--merged"),
            glued("--no-merged"),
            value("--points-at"),
            format("--format"),
        ]],
        names: Names::Listed(&["--list", "-l"]),
        forced: &[],
    },
    Rule {
        words: &["stash", "list"],
        options: &[COUNT, WALK, PRETTY, DIFF],
        names: Names::Nothing,
        forced: DIFFING,
    },
    Rule {
        words: &["stash", "show"],
        options: &[
            DIFF,
            &[
                flag("--include-untracked"),
                flag("--no-include-untracked"),
                flag("--only-untracked"),
                flag("-u"),
            ],
        ],
        names: Names::Paths,
        forced: DIFFING,
    },
    Rule {
        words: &["remote"],
        options: &[&[flag("-v"), flag("--verbose")]],
        names: Names::Nothing,
        forced: &[],
    },
    Rule {
        words: &["reflog"],
        options: &[COUNT, WALK, PRETTY, DIFF],
        names: Names::Nothing,
        forced: DIFFING,
    },
    Rule {
        words: &["reflog", "show"],
        options: &[COUNT, WALK, PRETTY, DIFF],
        names: Names::Paths,
        forced: DIFFING,
    },
    Rule {
        words: &["reflog", "list"],
        options: &[],
        names: Names::Nothing,
        forced: &[],
    },
];
