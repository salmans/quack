//! The tools the agent reads the code with, in place of its own: same names, same arguments and
//! answers of the same shape, but every path goes through the host, which asks the owner about
//! those they have not let the agent have.

use kit::tool;
use kit::tools::{self, Manner};
use kit::types::{Failure, Span};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::bindings::quack::workspace::search::{self, Hits, Query};
use crate::code::Code;

/// The lines of a file read when no limit is given.
const LINES: u32 = 2_000;
/// The most characters of a line, and bytes of an answer, given.
const WIDTH: usize = 2_000;
const ANSWER: usize = 100 * 1024;
/// The lines, files or counts a search answers with when no limit is given, and the paths a
/// listing does.
const FOUND: usize = 250;

/// Reads a text file and returns its lines, each after its number. Up to 2,000 lines are read
/// from the start of the file unless you say where to start and how many to read. When you know
/// which part of the file you need, read only that. A file outside the workspace, such as a
/// dependency's source, can be read too, by its absolute path: the owner is asked first, so the
/// answer may take a while, and a no is final for that file. Reading is for you: the owner does
/// not see what it returns.
#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct Read {
    /// The file: relative to the workspace root, or an absolute path.
    file_path: String,
    /// The line to start from, counting from 1.
    #[serde(default)]
    #[schemars(range(min = 1))]
    offset: Option<u32>,
    /// How many lines to read.
    #[serde(default)]
    #[schemars(range(min = 1))]
    limit: Option<u32>,
}

/// Searches the contents of files for a regular expression, in the syntax of ripgrep. Files git
/// ignores are left out, and so are the files the owner keeps from you. Use it for every search
/// of the code. A directory outside the workspace can be searched by its absolute path, once the
/// owner, who is asked, agrees.
#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct Grep {
    /// The regular expression, such as "fn \w+_open". A brace meant as itself is escaped.
    pattern: String,
    /// The file or directory to search; the whole workspace when it is left out.
    #[serde(default)]
    path: Option<String>,
    /// Only files whose path matches this glob, such as "*.rs" or "src/**/*.ts".
    #[serde(default)]
    glob: Option<String>,
    /// Only files of this kind, as ripgrep names it, such as "rust", "py" or "js".
    #[serde(default, rename = "type")]
    kind: Option<String>,
    /// "content" gives the lines that match, "files_with_matches" the paths of their files, and
    /// "count" how many lines match in each. The paths are given when it is left out.
    #[serde(default)]
    output_mode: Mode,
    /// Whether to ignore case.
    #[serde(default, rename = "-i")]
    ignore_case: bool,
    /// Whether content comes with line numbers, which it does unless this is false.
    #[serde(default = "yes", rename = "-n")]
    numbered: bool,
    /// How many lines to give after each match; for content.
    #[serde(default, rename = "-A")]
    after: Option<u32>,
    /// How many lines to give before each match; for content.
    #[serde(default, rename = "-B")]
    before: Option<u32>,
    /// How many lines to give before and after each match; for content.
    #[serde(default, rename = "-C", alias = "context")]
    around: Option<u32>,
    /// The most lines, paths or counts to give: 250 when it is left out.
    #[serde(default)]
    head_limit: Option<u32>,
    /// How many lines, paths or counts to pass over first.
    #[serde(default)]
    offset: Option<u32>,
    /// Whether a match may span lines, with a dot matching a line's end too.
    #[serde(default)]
    multiline: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Content,
    #[default]
    FilesWithMatches,
    Count,
}

/// Lists the files whose paths match a glob, the latest changed first. Files git ignores are
/// left out, and so are the files the owner keeps from you. A directory outside the workspace
/// can be listed by its absolute path, once the owner, who is asked, agrees.
#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct Glob {
    /// The glob, such as "**/*.rs" or "src/*.toml". Without a slash it matches names at any
    /// depth.
    pattern: String,
    /// The directory to look in; the whole workspace when it is left out.
    #[serde(default)]
    path: Option<String>,
}

fn yes() -> bool {
    true
}

/// A tool of this box. The type is its arguments, as `kit::tool` has it.
trait Tool: DeserializeOwned + JsonSchema {
    const NAME: &'static str;

    fn manner() -> Manner {
        Manner::StandsIn(Self::NAME.into())
    }

    fn describe() -> tools::Tool {
        tool::describe::<Self>(Self::NAME, Self::manner())
    }

    /// Decodes a call's arguments and runs it.
    async fn answer(code: &impl Code, args: &str) -> Result<String, String> {
        let tool: Self = tool::decode(Self::NAME, args).map_err(|misfit| misfit.to_string())?;
        tool.run(code).await
    }

    async fn run(self, code: &impl Code) -> Result<String, String>;
}

/// The tools of the box, as a manifest lists them.
pub(crate) fn tools() -> Vec<tools::Tool> {
    vec![
        Read::describe(),
        Grep::describe(),
        Glob::describe(),
        Git::describe(),
    ]
}

pub(crate) async fn call(code: &impl Code, name: &str, args: &str) -> Result<String, String> {
    match name {
        Read::NAME => Read::answer(code, args).await,
        Grep::NAME => Grep::answer(code, args).await,
        Glob::NAME => Glob::answer(code, args).await,
        Git::NAME => Git::answer(code, args).await,
        _ => Err(format!("There is no reading tool named \"{name}\".")),
    }
}

impl Tool for Read {
    const NAME: &'static str = "Read";

    async fn run(self, code: &impl Code) -> Result<String, String> {
        let unread = |failure| unread(&self.file_path, failure);
        let count = code.lines(&self.file_path).await.map_err(unread)?;
        if count == 0 {
            return Ok(format!("The file {} is empty.", self.file_path));
        }
        let first = self.offset.unwrap_or(1).max(1);
        let limit = self.limit.unwrap_or(LINES).max(1);
        let span = Span {
            path: self.file_path.clone(),
            first,
            last: first.saturating_add(limit - 1).min(count).max(first),
        };
        let lines = code.text(span).await.map_err(unread)?;
        let numbered = (first..).zip(&lines);
        let mut page = Page::default();
        let last = numbered
            .take_while(|(n, line)| page.add(&format!("{n:>6}\t{}", short(line))))
            .last()
            .map_or(first, |(n, _)| n);
        if last < count {
            page.close(&format!(
                "The file has {count} lines; read on with offset {}.",
                last + 1
            ));
        }
        Ok(page.text)
    }
}

impl Tool for Grep {
    const NAME: &'static str = "Grep";

    async fn run(self, code: &impl Code) -> Result<String, String> {
        let around = |own: Option<u32>| match self.output_mode {
            Mode::Content => own.or(self.around).unwrap_or(0),
            Mode::FilesWithMatches | Mode::Count => 0,
        };
        let query = Query {
            pattern: self.pattern.clone(),
            within: self.path.clone(),
            glob: self.glob.clone(),
            kind: self.kind.clone(),
            ignore_case: self.ignore_case,
            multiline: self.multiline,
            before: around(self.before),
            after: around(self.after),
        };
        let within = self.path.clone().unwrap_or_else(|| ".".into());
        let hits = code
            .grep(query)
            .await
            .map_err(|refusal| unsearched(&within, refusal))?;
        let found = match self.output_mode {
            Mode::Content => content(&hits, self.numbered),
            Mode::FilesWithMatches => hits.files.iter().map(|hit| hit.path.clone()).collect(),
            Mode::Count => counts(&hits),
        };
        let skipped = self.offset.map_or(0, |n| n as usize);
        let most = self.head_limit.map_or(FOUND, |n| n as usize).max(1);
        Ok(given("Nothing matches.", &found, skipped, most, hits.cut))
    }
}

impl Tool for Glob {
    const NAME: &'static str = "Glob";

    async fn run(self, code: &impl Code) -> Result<String, String> {
        let within = self.path.clone().unwrap_or_else(|| ".".into());
        let listing = code
            .glob(self.pattern, self.path)
            .await
            .map_err(|refusal| unsearched(&within, refusal))?;
        Ok(given(
            "No file matches.",
            &listing.paths,
            0,
            FOUND,
            listing.cut,
        ))
    }
}

/// Runs one git command that only reads, in the workspace's repository, and returns what it
/// printed. Use it to find what a change touches and what it says, to build the plan from a
/// branch, a commit, a range or uncommitted work, and to answer when and why code changed. It
/// changes nothing: only commands that read run (status, diff, log, show, blame, grep, ls-files,
/// rev-parse, merge-base and the like, and the listing forms of branch, tag, stash and remote),
/// options are written in full, and anything that would write is refused. Output past 64 KiB
/// is cut at a line. Examples: the files changed against a base, ["diff", "--name-status",
/// "main...HEAD"]; one file's diff in a range, ["diff", "main...HEAD", "--", "src/lib.rs"]; a
/// path's history, ["log", "--oneline", "-n", "20", "--", "src/lib.rs"]; who last changed some
/// lines, ["blame", "-L", "10,30", "src/lib.rs"]. The files the owner keeps from you are left out
/// of what it prints.
#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct Git {
    /// The command's arguments without the leading git, one per item, such as ["log",
    /// "--oneline", "-n", "5"].
    args: Vec<String>,
}

impl Tool for Git {
    const NAME: &'static str = "git";

    fn manner() -> Manner {
        Manner::Reads
    }

    async fn run(self, code: &impl Code) -> Result<String, String> {
        let output = code.git(self.args).await.map_err(kit::explain::history)?;
        Ok(match output.is_empty() {
            true => "git printed nothing.".to_owned(),
            false => output,
        })
    }
}

/// The lines that match and those around them, as ripgrep prints them: a colon after the path
/// and number of one that matches, a dash after another's, and `--` where lines are passed over.
fn content(hits: &Hits, numbered: bool) -> Vec<String> {
    let around = hits
        .files
        .iter()
        .any(|hit| hit.lines.iter().any(|line| !line.matches));
    let mut found = Vec::new();
    for hit in &hits.files {
        let mut last = None;
        for line in &hit.lines {
            let follows = last.is_some_and(|last: u32| line.number == last + 1);
            if around && !found.is_empty() && !follows {
                found.push("--".to_owned());
            }
            last = Some(line.number);
            let mark = if line.matches { ':' } else { '-' };
            found.push(match numbered {
                true => format!("{}{mark}{}{mark}{}", hit.path, line.number, line.text),
                false => format!("{}{mark}{}", hit.path, line.text),
            });
        }
    }
    found
}

fn counts(hits: &Hits) -> Vec<String> {
    hits.files
        .iter()
        .map(|hit| format!("{}:{}", hit.path, hit.lines.len()))
        .collect()
}

/// What a reading tool says of a path it could not have, once the owner was asked if they were
/// to be.
fn unread(path: &str, failed: Failure) -> String {
    match failed {
        Failure::Missing => format!("There is nothing at {path}. Look for it with Glob."),
        Failure::OutsideWorkspace => format!(
            "{path} is outside the workspace, where the owner lets you read nothing. Say so if \
             the review needs it, and go on."
        ),
        Failure::Kept => format!(
            "The owner keeps {path} from you, by its name. Do not look for what it holds \
             another way; if the review needs it, ask them."
        ),
        Failure::Refused => format!(
            "The owner did not let you have {path}. Go on without it, and do not ask for it \
             again unless they bring it up."
        ),
        Failure::OutOfRange(lines) => {
            format!("The file {path} has {lines} lines; read from a line in it.")
        }
        Failure::Unreadable => {
            format!("{path} could not be read. If it is a directory, list it with Glob.")
        }
        Failure::NotText => format!("The file {path} is not a text file."),
    }
}

fn unsearched(path: &str, refusal: search::Refusal) -> String {
    match refusal {
        search::Refusal::Unreachable(failed) => unread(path, failed),
        search::Refusal::Malformed(why) => why,
        search::Refusal::TooSlow(seconds) => format!(
            "The search ran longer than {seconds} seconds and was stopped. Narrow it with a \
             path, a glob or a type."
        ),
    }
}

/// What a search found, from after those `skipped` and at most this many, saying what is left.
fn given(nothing: &str, found: &[String], skipped: usize, most: usize, cut: bool) -> String {
    if found.is_empty() {
        return nothing.to_owned();
    }
    let mut page = Page::default();
    let shown = found
        .iter()
        .skip(skipped)
        .take(most)
        .take_while(|line| page.add(line))
        .count();
    let end = skipped.min(found.len()) + shown;
    match (found.len() - end, cut) {
        (0, false) => {}
        (_, true) => page.close(
            "There is more than a search gives; narrow it with path, glob, type or a closer \
             pattern.",
        ),
        (left, false) => page.close(&format!(
            "{left} more not shown; narrow the search to see them."
        )),
    }
    page.text
}

/// An answer, a line at a time, for as long as there is room.
#[derive(Default)]
struct Page {
    text: String,
}

impl Page {
    /// Adds a line unless there is no room for it; the first always fits.
    fn add(&mut self, line: &str) -> bool {
        let fits = self.text.is_empty() || self.text.len() + line.len() < ANSWER;
        if fits {
            self.text.push_str(line);
            self.text.push('\n');
        }
        fits
    }

    /// Ends with a remark of the tool's own.
    fn close(&mut self, remark: &str) {
        self.text.push_str(&format!("\n({remark})"));
    }
}

fn short(line: &str) -> String {
    match line.char_indices().nth(WIDTH) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::bindings::quack::workspace::search::{Hit, Line, Listing};
    use crate::fake::{Fake, ready};

    fn answer(fake: &Fake, tool: &str, args: &Value) -> Result<String, String> {
        ready(call(fake, tool, &args.to_string()))
    }

    fn line(number: u32, text: &str, matches: bool) -> Line {
        Line {
            number,
            text: text.into(),
            matches,
        }
    }

    fn found() -> Hits {
        Hits {
            files: vec![
                Hit {
                    path: "a.rs".into(),
                    lines: vec![
                        line(3, "fn one() {", true),
                        line(4, "}", false),
                        line(9, "one();", true),
                    ],
                },
                Hit {
                    path: "b.rs".into(),
                    lines: vec![line(1, "// one", true)],
                },
            ],
            cut: false,
        }
    }

    #[test]
    fn a_read_numbers_its_lines_and_says_where_to_go_on() {
        let fake = Fake::default();
        assert_eq!(
            answer(&fake, "Read", &json!({"file_path": "c.rs", "offset": 9})),
            Ok("     9\tline 9\n    10\tline 10\n".into())
        );
        assert_eq!(
            answer(
                &fake,
                "Read",
                &json!({"file_path": "c.rs", "offset": 2, "limit": 2})
            ),
            Ok(
                "     2\tline 2\n     3\tline 3\n\n(The file has 10 lines; read on with offset 4.)"
                    .into()
            )
        );
        assert_eq!(
            answer(&fake, "Read", &json!({"file_path": "c.rs", "offset": 11})),
            Err("The file c.rs has 10 lines; read from a line in it.".into())
        );
    }

    #[test]
    fn a_read_that_does_not_fit_stops_at_a_line_and_says_which_is_next() {
        let mut page = Page::default();
        assert!(page.add(&"a".repeat(ANSWER * 2)));
        assert!(!page.add("b"));
        assert_eq!(short(&"é".repeat(WIDTH + 1)).chars().count(), WIDTH + 1);
    }

    #[test]
    fn what_cannot_be_read_says_what_to_do() {
        let fake = Fake::default();
        for (failure, said) in [
            (Failure::Kept, "The owner keeps"),
            (Failure::Refused, "The owner did not let you"),
            (Failure::OutsideWorkspace, "outside the workspace"),
            (Failure::NotText, "not a text file"),
        ] {
            fake.answers(Err(failure));
            let refused = answer(&fake, "Read", &json!({"file_path": "x"})).unwrap_err();
            assert!(refused.contains(said), "{refused}");
        }
    }

    #[test]
    fn a_grep_gives_paths_counts_or_lines() {
        let grep = |args: Value| {
            let fake = Fake::default();
            fake.finds(Ok(found()));
            answer(&fake, "Grep", &args).unwrap()
        };
        assert_eq!(grep(json!({"pattern": "one"})), "a.rs\nb.rs\n");
        assert_eq!(
            grep(json!({"pattern": "one", "output_mode": "content", "-A": 1})),
            "a.rs:3:fn one() {\na.rs-4-}\n--\na.rs:9:one();\n--\nb.rs:1:// one\n"
        );
        assert_eq!(
            grep(
                json!({"pattern": "one", "output_mode": "content", "-n": false,
                        "head_limit": 1})
            ),
            "a.rs:fn one() {\n\n(5 more not shown; narrow the search to see them.)"
        );
        assert_eq!(grep(json!({"pattern": "one", "offset": 1})), "b.rs\n");
    }

    #[test]
    fn a_count_is_of_the_lines_that_match() {
        let fake = Fake::default();
        let mut hits = found();
        hits.files[0].lines.retain(|line| line.matches);
        fake.finds(Ok(hits));
        let args = json!({"pattern": "one", "output_mode": "count", "-C": 3});
        assert_eq!(answer(&fake, "Grep", &args), Ok("a.rs:2\nb.rs:1\n".into()));
        // Lines around a match would be counted, so none are asked for.
        assert_eq!(fake.sought().after, 0);
    }

    #[test]
    fn a_grep_passes_on_what_narrows_it() {
        let fake = Fake::default();
        fake.finds(Ok(Hits {
            files: Vec::new(),
            cut: false,
        }));
        let args = json!({"pattern": "x", "path": "src", "glob": "*.rs", "type": "rust",
                          "output_mode": "content", "-i": true, "-C": 2, "-B": 5,
                          "multiline": true});
        assert_eq!(answer(&fake, "Grep", &args), Ok("Nothing matches.".into()));
        assert_eq!(
            fake.sought(),
            Query {
                pattern: "x".into(),
                within: Some("src".into()),
                glob: Some("*.rs".into()),
                kind: Some("rust".into()),
                ignore_case: true,
                multiline: true,
                before: 5,
                after: 2,
            }
        );
    }

    #[test]
    fn a_search_that_was_cut_or_refused_says_so() {
        let fake = Fake::default();
        fake.finds(Ok(Hits {
            cut: true,
            ..found()
        }));
        let args = json!({"pattern": "one"});
        assert!(
            answer(&fake, "Grep", &args)
                .unwrap()
                .contains("narrow it with")
        );
        for (refusal, said) in [
            (search::Refusal::Malformed("No.".into()), "No."),
            (search::Refusal::TooSlow(30), "30 seconds"),
            (
                search::Refusal::Unreachable(Failure::Refused),
                "did not let you",
            ),
        ] {
            fake.finds(Err(refusal));
            let refused = answer(&fake, "Grep", &args).unwrap_err();
            assert!(refused.contains(said), "{refused}");
        }
    }

    #[test]
    fn a_glob_lists_paths_up_to_its_limit() {
        let fake = Fake::default();
        assert_eq!(
            answer(&fake, "Glob", &json!({"pattern": "*.zig"})),
            Ok("No file matches.".into())
        );
        fake.lists(Listing {
            paths: (0..=FOUND).map(|n| format!("{n}.rs")).collect(),
            cut: false,
        });
        let listed = answer(&fake, "Glob", &json!({"pattern": "*.rs"})).unwrap();
        assert!(listed.ends_with("(1 more not shown; narrow the search to see them.)"));
    }

    #[test]
    fn every_tool_and_field_is_described_and_none_changes_anything() {
        let names: Vec<String> = tools().into_iter().map(|tool| tool.name).collect();
        assert_eq!(names, ["Read", "Grep", "Glob", "git"]);
        for tool in tools() {
            assert_ne!(tool.manner, Manner::Acts, "{}", tool.name);
            assert!(!tool.description.is_empty(), "{}", tool.name);
            let schema: Value = serde_json::from_str(&tool.schema).unwrap();
            for (field, property) in schema["properties"].as_object().unwrap() {
                let said = property["description"].as_str().unwrap_or_default();
                assert!(!said.is_empty(), "{}.{field}", tool.name);
            }
        }
    }

    #[test]
    fn git_schema_is_a_list_of_strings() {
        let schema = serde_json::from_str::<Value>(&Git::describe().schema).unwrap();
        assert_eq!(schema["required"], json!(["args"]));
        assert_eq!(schema["properties"]["args"]["type"], "array");
        assert_eq!(schema["properties"]["args"]["items"]["type"], "string");
    }

    #[test]
    fn git_description_says_it_only_reads_and_gives_examples() {
        let spec = Git::describe();
        assert!(spec.description.contains("changes nothing"));
        for example in [
            r#"["diff", "--name-status", "main...HEAD"]"#,
            r#"["diff", "main...HEAD", "--", "src/lib.rs"]"#,
            r#"["log", "--oneline", "-n", "20", "--", "src/lib.rs"]"#,
            r#"["blame", "-L", "10,30", "src/lib.rs"]"#,
        ] {
            assert!(spec.description.contains(example), "{example}");
        }
    }

    #[test]
    fn git_args_must_be_strings() {
        let refused = answer(&Fake::default(), "git", &json!({"args": ["log", 5]})).unwrap_err();
        assert!(refused.contains("args[1]: invalid type: integer `5`, expected a string"));
    }

    #[test]
    fn git_with_no_output_says_so() {
        let fake = Fake::default();
        fake.says(Ok(String::new()));
        assert_eq!(
            answer(&fake, "git", &json!({"args": ["grep", "nothing"]})),
            Ok("git printed nothing.".into())
        );
    }
}
