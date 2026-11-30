use std::path::Path;

use agent::Builtin;
use serde_json::{Map, Value};

/// Strings longer than this are left out of a field list, and cut short as a title.
const SHORT: usize = 40;

/// A command line longer than this is cut short.
const COMMAND: usize = 72;

/// One quiet line for a tool call. A built-in reads as its own command line (`Read src/lib.rs`,
/// `Grep "fn new" in src/`, `Glob **/*.rs`), with paths under `root` relative to it. The review
/// skill's `git`, `propose_plan`, `feedback`, `check_premise` and `amend_finding` read as what
/// they do; any
/// other skill tool is its name and the gist of its arguments: a span (`path`, `first`, `last`)
/// and a `title` or `name` stand for the call; without them, each short field is listed.
/// Arguments of an unknown shape leave the name.
pub(crate) fn gist(tool: &str, args: &str, root: &Path) -> String {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(args) else {
        return tool.to_owned();
    };
    match tool.parse::<Builtin>() {
        Ok(builtin) => command(builtin, &fields, root).unwrap_or_else(|| tool.to_owned()),
        Err(_) => skill(tool, &fields),
    }
}

fn command(builtin: Builtin, fields: &Map<String, Value>, root: &Path) -> Option<String> {
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    let within = |line: String| match text("path").map(|path| relative(path, root)) {
        Some(dir) if !dir.is_empty() => format!("{line} in {dir}"),
        _ => line,
    };
    Some(match builtin {
        Builtin::Read => {
            let path = relative(text("file_path")?, root);
            let line = |key: &str| fields.get(key).and_then(Value::as_u64);
            match (line("offset"), line("limit")) {
                (Some(first), Some(count)) if count > 0 => {
                    format!("Read {path}:{first}-{}", first + count - 1)
                }
                (Some(first), _) => format!("Read {path}:{first}-"),
                _ => format!("Read {path}"),
            }
        }
        Builtin::Grep => within(format!("Grep {}", quoted(text("pattern")?))),
        Builtin::Glob => within(format!("Glob {}", text("pattern")?)),
    })
}

/// The path as the owner reads it: relative to the workspace when it lies inside, else whole.
fn relative(path: &str, root: &Path) -> String {
    match Path::new(path).strip_prefix(root) {
        Ok(inside) => inside.display().to_string(),
        Err(_) => path.to_owned(),
    }
}

fn skill(tool: &str, fields: &Map<String, Value>) -> String {
    let known = match tool {
        "git" => git(fields),
        "propose_plan" => plan(fields),
        "feedback" => read(fields),
        "check_premise" => premise(fields),
        "amend_finding" => amendment(fields),
        _ => None,
    };
    known.unwrap_or_else(|| generic(tool, fields))
}

/// `git diff --stat main...HEAD`, as typed, cut short when long.
fn git(fields: &Map<String, Value>) -> Option<String> {
    let args = fields.get("args")?.as_array()?;
    let words: Vec<String> = args
        .iter()
        .map(|arg| arg.as_str().map(word))
        .collect::<Option<_>>()?;
    let line = std::iter::once("git".to_owned())
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ");
    Some(cut(&line, COMMAND))
}

/// An argument as a shell would need it typed: quoted when it is empty or holds a space.
fn word(arg: &str) -> String {
    match arg.is_empty() || arg.contains(char::is_whitespace) {
        true => format!("\"{arg}\""),
        false => arg.to_owned(),
    }
}

/// `propose_plan 3 parts, 14 files, 2 left out`.
fn plan(fields: &Map<String, Value>) -> Option<String> {
    let parts = fields.get("parts")?.as_array()?;
    let files: usize = parts
        .iter()
        .map(|part| {
            part.get("sections")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum();
    let mut line = format!(
        "propose_plan {}, {}",
        count(parts.len(), "part", "parts"),
        count(files, "file", "files")
    );
    match fields
        .get("left_out")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
    {
        0 => {}
        left => line.push_str(&format!(", {left} left out")),
    }
    Some(line)
}

/// `feedback 2 concerns, 1 recommendation`, its observations counted by kind in the order of
/// their first appearance, or `feedback no observations`.
fn read(fields: &Map<String, Value>) -> Option<String> {
    fields.get("overall")?.as_str()?;
    let observations = match fields.get("observations") {
        Some(observations) => observations.as_array()?.as_slice(),
        None => &[],
    };
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for observation in observations {
        let kind = observation.get("kind")?.as_str()?;
        match kinds.iter_mut().find(|(seen, _)| *seen == kind) {
            Some((_, n)) => *n += 1,
            None => kinds.push((kind, 1)),
        }
    }
    let counts: Vec<String> = kinds
        .into_iter()
        .map(|(kind, n)| match n {
            1 => format!("1 {kind}"),
            n => format!("{n} {kind}s"),
        })
        .collect();
    Some(match counts.is_empty() {
        true => "feedback no observations".into(),
        false => format!("feedback {}", counts.join(", ")),
    })
}

/// `check_premise "the fold" premise 2 holds`.
fn premise(fields: &Map<String, Value>) -> Option<String> {
    let finding = fields.get("finding")?.as_str()?;
    let premise = fields.get("premise")?.as_u64()?;
    let outcome = fields.get("outcome")?.as_str()?;
    Some(format!(
        "check_premise {} premise {premise} {outcome}",
        quoted(finding)
    ))
}

/// `amend_finding "the fold" lib.rs:4-9`, with its new name when it is renamed.
fn amendment(fields: &Map<String, Value>) -> Option<String> {
    let finding = fields.get("finding")?.as_str()?;
    let mut line = format!("amend_finding {}", quoted(finding));
    if let Some(place) = place(fields) {
        line.push_str(&format!(" {place}"));
    }
    match fields.get("name").and_then(Value::as_str) {
        Some(name) if name.trim() != finding.trim() => {
            line.push_str(&format!(" renamed {}", quoted(name)));
        }
        _ => {}
    }
    Some(line)
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn generic(tool: &str, fields: &Map<String, Value>) -> String {
    let mut parts: Vec<String> = place(fields).into_iter().collect();
    if let Some(title) = ["title", "name"]
        .iter()
        .find_map(|key| fields.get(*key)?.as_str())
    {
        parts.push(quoted(title));
    }
    let rest = if parts.is_empty() {
        fields
            .iter()
            .filter_map(|(key, value)| field(key, value))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        parts.join(" ")
    };
    match rest.as_str() {
        "" => tool.to_owned(),
        rest => format!("{tool} {rest}"),
    }
}

fn place(fields: &Map<String, Value>) -> Option<String> {
    let path = fields.get("path")?.as_str()?;
    let line = |key: &str| fields.get(key).and_then(Value::as_u64);
    Some(match (line("first"), line("last")) {
        (Some(first), Some(last)) if first == last => format!("{path}:{first}"),
        (Some(first), Some(last)) => format!("{path}:{first}-{last}"),
        _ => path.to_owned(),
    })
}

fn field(key: &str, value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => Some(format!("{} {key}", items.len())),
        Value::Number(number) => Some(format!("{key} {number}")),
        Value::Bool(flag) => Some(format!("{key} {flag}")),
        Value::String(text) if text.chars().count() <= SHORT => {
            Some(format!("{key} {}", quoted(text)))
        }
        Value::String(_) | Value::Object(_) | Value::Null => None,
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", cut(text, SHORT))
}

/// The text, or its first `length` characters and an ellipsis when it is longer.
fn cut(text: &str, length: usize) -> String {
    match text.char_indices().nth(length) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new("/ws")
    }

    #[test]
    fn a_read_is_its_path_relative_to_the_workspace() {
        assert_eq!(
            gist("Read", r#"{"file_path": "/ws/src/lib.rs"}"#, root()),
            "Read src/lib.rs"
        );
        let args = r#"{"file_path": "/ws/src/lib.rs", "offset": 10, "limit": 31}"#;
        assert_eq!(gist("Read", args, root()), "Read src/lib.rs:10-40");
        assert_eq!(
            gist("Read", r#"{"file_path": "/elsewhere/a.rs"}"#, root()),
            "Read /elsewhere/a.rs"
        );
    }

    #[test]
    fn a_grep_is_its_pattern_and_where_it_looked() {
        let args = r#"{"pattern": "fn new", "path": "/ws/src/", "output_mode": "content"}"#;
        assert_eq!(gist("Grep", args, root()), r#"Grep "fn new" in src"#);
        assert_eq!(
            gist("Grep", r#"{"pattern": "unwrap", "path": "/ws"}"#, root()),
            r#"Grep "unwrap""#
        );
    }

    #[test]
    fn a_glob_is_its_pattern() {
        assert_eq!(
            gist("Glob", r#"{"pattern": "**/*.rs"}"#, root()),
            "Glob **/*.rs"
        );
        assert_eq!(
            gist("Glob", r#"{"pattern": "*.md", "path": "docs"}"#, root()),
            "Glob *.md in docs"
        );
    }

    #[test]
    fn a_built_in_of_an_unknown_shape_is_its_name() {
        assert_eq!(gist("Read", r#"{"path": "a.rs"}"#, root()), "Read");
        assert_eq!(gist("Glob", "[]", root()), "Glob");
    }

    #[test]
    fn a_span_and_a_title_stand_for_the_call() {
        let args = r#"{"path": "lib.rs", "first": 1, "last": 8, "title": "the Celsius newtype"}"#;
        assert_eq!(
            gist("show", args, root()),
            r#"show lib.rs:1-8 "the Celsius newtype""#
        );
        assert_eq!(
            gist(
                "skip",
                r#"{"path": "lib.rs", "first": 10, "last": 10}"#,
                root()
            ),
            "skip lib.rs:10"
        );
    }

    #[test]
    fn without_them_each_short_field_is_listed() {
        assert_eq!(
            gist("sketch", r#"{"sections": [{}, {}]}"#, root()),
            "sketch 2 sections"
        );
        let args = r#"{"finding": "the celsius newtype", "level": 1, "verdict": "holds",
                       "evidence": "lib.rs:5 is the only constructor outside the From impl"}"#;
        assert_eq!(
            gist("weigh", args, root()),
            r#"weigh finding "the celsius newtype", level 1, verdict "holds""#
        );
    }

    #[test]
    fn git_is_the_command_as_typed() {
        let args = r#"{"args": ["diff", "--stat", "main...HEAD"]}"#;
        assert_eq!(gist("git", args, root()), "git diff --stat main...HEAD");
        let args = r#"{"args": ["log", "--format=%h %s", "-n", "5"]}"#;
        assert_eq!(
            gist("git", args, root()),
            r#"git log "--format=%h %s" -n 5"#
        );
    }

    #[test]
    fn a_long_git_command_is_cut() {
        let paths: Vec<String> = (0..20).map(|n| format!("\"src/file{n}.rs\"")).collect();
        let args = format!(r#"{{"args": ["diff", "--", {}]}}"#, paths.join(", "));
        let line = gist("git", &args, root());
        assert_eq!(line.chars().count(), COMMAND + 1, "{line}");
        assert!(
            line.starts_with("git diff -- src/file0.rs src/file1.rs"),
            "{line}"
        );
        assert!(line.ends_with('…'), "{line}");
    }

    #[test]
    fn a_reference_is_its_span_and_its_title() {
        let args = r#"{"path": "main.rs", "first": 12, "last": 30, "title": "the caller"}"#;
        assert_eq!(
            gist("refer", args, root()),
            r#"refer main.rs:12-30 "the caller""#
        );
    }

    #[test]
    fn a_plan_leaves_its_synopsis_out_of_the_line() {
        let args = r#"{"synopsis": "The walker holds the plan, and the host runs the walker over the workspace it opened.",
            "parts": [{"title": "a", "about": "x", "sections": [{"path": "a.rs"}]}]}"#;
        assert_eq!(
            gist("propose_plan", args, root()),
            "propose_plan 1 part, 1 file"
        );
    }

    #[test]
    fn a_plan_is_its_parts_its_files_and_what_it_leaves_out() {
        let args = r#"{"parts": [
            {"title": "a", "about": "x", "sections": [{"path": "a.rs"}, {"path": "b.rs"}]},
            {"title": "b", "about": "y", "sections": [{"path": "c.rs"}]}],
            "left_out": [{"what": "Cargo.lock", "why": "generated"}, {"what": "x", "why": "y"}]}"#;
        assert_eq!(
            gist("propose_plan", args, root()),
            "propose_plan 2 parts, 3 files, 2 left out"
        );
        let args = r#"{"parts": [{"title": "a", "about": "x", "sections": [{"path": "a.rs"}]}]}"#;
        assert_eq!(
            gist("propose_plan", args, root()),
            "propose_plan 1 part, 1 file"
        );
    }

    #[test]
    fn a_read_counts_its_observations_by_kind() {
        let args = r#"{"overall": "Sound, with doubts.", "observations": [
            {"first": 1, "last": 2, "kind": "concern", "text": "a"},
            {"first": 3, "last": 3, "kind": "recommendation", "text": "b"},
            {"first": 4, "last": 4, "kind": "concern", "text": "c"}]}"#;
        assert_eq!(
            gist("feedback", args, root()),
            "feedback 2 concerns, 1 recommendation"
        );
        let args = r#"{"overall": "Sound; nothing to flag."}"#;
        assert_eq!(gist("feedback", args, root()), "feedback no observations");
        assert_eq!(
            gist("feedback", r#"{"observations": 2}"#, root()),
            "feedback observations 2"
        );
    }

    #[test]
    fn a_premise_check_names_the_finding_the_premise_and_the_outcome() {
        let args = r#"{"finding": "the celsius newtype", "premise": 1, "outcome": "holds",
                       "evidence": "lib.rs:5 is the only constructor outside the From impl"}"#;
        assert_eq!(
            gist("check_premise", args, root()),
            r#"check_premise "the celsius newtype" premise 1 holds"#
        );
    }

    #[test]
    fn an_amendment_names_the_finding_its_site_and_a_new_name() {
        let args = r#"{"finding": "the fold", "name": "the fold", "path": "lib.rs",
                       "first": 4, "last": 9, "rule": "r", "design": "d"}"#;
        assert_eq!(
            gist("amend_finding", args, root()),
            r#"amend_finding "the fold" lib.rs:4-9"#
        );
        let args = r#"{"finding": "the fold", "name": "the trait", "path": "lib.rs",
                       "first": 4, "last": 9, "rule": "r", "design": "d"}"#;
        assert_eq!(
            gist("amend_finding", args, root()),
            r#"amend_finding "the fold" lib.rs:4-9 renamed "the trait""#
        );
    }

    #[test]
    fn the_review_tools_of_an_unknown_shape_fall_back_to_their_fields() {
        assert_eq!(
            gist("git", r#"{"args": "log"}"#, root()),
            r#"git args "log""#
        );
        assert_eq!(gist("propose_plan", "{}", root()), "propose_plan");
    }

    #[test]
    fn a_finding_is_its_site_and_its_name() {
        let args = r#"{"name": "the fold", "path": "lib.rs", "first": 4, "last": 9,
                       "rule": "r", "design": "d", "premises": ["p"], "questions": []}"#;
        assert_eq!(
            gist("record_finding", args, root()),
            r#"record_finding lib.rs:4-9 "the fold""#
        );
    }

    #[test]
    fn no_arguments_or_no_json_leave_the_name() {
        assert_eq!(gist("next_section", "{}", root()), "next_section");
        assert_eq!(gist("where_we_are", "not json", root()), "where_we_are");
    }

    #[test]
    fn a_long_title_is_cut() {
        let title = "a".repeat(50);
        let line = gist(
            "record_finding",
            &format!(r#"{{"name": "{title}"}}"#),
            root(),
        );
        assert_eq!(line, format!("record_finding \"{}…\"", "a".repeat(40)));
    }
}
