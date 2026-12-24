//! Where a name is defined, found with no agent by searching the repository's text and, where that
//! finds several places, by the code's structure: a dig this settles is on screen at once, and the
//! agent is asked only for the rest.

use crate::ahead::Ahead;
use crate::bindings::quack::walk::walker::Reference;
use crate::inner::{History, Syntax};
use kit::types::Span;

/// The words that open a definition of a name, in the languages the search knows.
const OPENERS: &str = "fn|struct|enum|trait|type|const|static|mod|union|macro_rules!|def|class|\
                       func|function|interface|module|object|record|variant|resource|flags|world|\
                       typedef|#define";

/// The most lines of a definition that are laid over the screen.
const LONGEST: u32 = 60;

/// The most places of several that the agent is given to choose from.
const MOST: usize = 8;

/// A line a definition of the name opens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) path: String,
    pub(crate) line: u32,
}

/// What was found for an action before the review's own state is taken up.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Found {
    /// Nothing: no line defines the name, or what was asked for is not a name.
    #[default]
    Nothing,
    /// One definition, with the lines it takes.
    One(Reference),
    /// More definitions than one, for whoever knows the code to choose among.
    Several(Vec<Hit>),
    /// The next planned stop, opened because the owner moved on.
    Ahead(Ahead),
}

/// The name a search can look for: an identifier, or the last one of a path such as
/// `Ledger::apply` or `ledger.apply`. None for anything else, which is a question for the agent.
pub(crate) fn word(asked: &str) -> Option<&str> {
    let plain = |part: &str| {
        let mut chars = part.chars();
        chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && chars.all(|c| c.is_alphanumeric() || c == '_')
    };
    let parts: Vec<&str> = asked.split("::").flat_map(|part| part.split('.')).collect();
    parts
        .iter()
        .all(|part| plain(part))
        .then(|| parts.last().copied())
        .flatten()
}

pub(crate) async fn find(code: &(impl History + Syntax), asked: &str) -> Found {
    let Some(name) = word(asked) else {
        return Found::Nothing;
    };
    let edge = "[^A-Za-z0-9_]";
    let method = format!(r"func[[:space:]]*\([^)]*\)[[:space:]]*{name}\(");
    let pattern = format!("(^|{edge})(({OPENERS})[[:space:]]+{name}({edge}|$)|{method})");
    let search = |more: &[&str]| {
        let fixed = ["grep", "-n", "-z", "-I", "-E", "--untracked"];
        let args = fixed.iter().chain(more).map(|arg| arg.to_string());
        args.chain(["-e".to_owned(), pattern.clone()])
            .collect::<Vec<String>>()
    };
    let Ok(hits) = code.git(search(&[])).await else {
        return Found::Nothing;
    };
    let mut hits: Vec<Hit> = records(&hits)
        .map(|(path, line, _)| Hit { path, line })
        .collect();
    let hit = match hits.len() {
        0 => return Found::Nothing,
        1 => hits.remove(0),
        _ => {
            if let Some(span) = meant(code, asked, &hits).await {
                return Found::One(Reference {
                    span,
                    title: asked.to_owned(),
                });
            }
            hits.truncate(MOST);
            return Found::Several(hits);
        }
    };
    // The lines after it say where the definition ends.
    let room = LONGEST.to_string();
    let mut body = search(&["-A", &room]);
    body.extend(["--".to_owned(), hit.path.clone()]);
    let body = code.git(body).await.unwrap_or_default();
    let lines: Vec<String> = records(&body)
        .skip_while(|(_, line, _)| *line != hit.line)
        .map(|(_, _, text)| text)
        .collect();
    let last = hit.line + extent(&lines);
    Found::One(Reference {
        span: Span {
            path: hit.path,
            first: hit.line,
            last,
        },
        title: asked.to_owned(),
    })
}

/// The one of several places that defines the name asked for, when the code's structure tells. It
/// knows no other language than Rust, so a place in another leaves the choice open.
async fn meant(code: &impl Syntax, asked: &str, hits: &[Hit]) -> Option<Span> {
    if !hits.iter().all(|hit| hit.path.ends_with(".rs")) {
        return None;
    }
    let mut paths: Vec<String> = hits.iter().map(|hit| hit.path.clone()).collect();
    paths.dedup();
    let asked = asked.replace('.', "::");
    let [span] = <[Span; 1]>::try_from(code.among(&asked, paths).await).ok()?;
    let last = span.last.min(span.first.saturating_add(LONGEST));
    Some(Span { last, ..span })
}

/// The lines git wrote, each as its path, its number and its text.
fn records(output: &str) -> impl Iterator<Item = (String, u32, String)> + '_ {
    output.lines().filter_map(|line| {
        let mut fields = line.splitn(3, '\0');
        let (path, number, text) = (fields.next()?, fields.next()?, fields.next()?);
        Some((path.to_owned(), number.parse().ok()?, text.to_owned()))
    })
}

/// How many lines after its first a definition takes: to the line that closes it at its own
/// indent, or to the line before the next thing at that indent when nothing closes it.
fn extent(lines: &[String]) -> u32 {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let Some((first, rest)) = lines.split_first() else {
        return 0;
    };
    let own = indent(first);
    let mut last = 0;
    for (n, line) in rest.iter().enumerate() {
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        if indent(line) > own {
            last = n + 1;
            continue;
        }
        let closes = text.starts_with(['}', ')', ']']) || text == "end";
        let goes_on = text.ends_with(['{', '(', '[', ',']);
        match (closes, goes_on) {
            (true, true) => last = n + 1,
            (true, false) => return count(n + 1),
            (false, _) => return count(last),
        }
    }
    count(last)
}

fn count(lines: usize) -> u32 {
    u32::try_from(lines).unwrap_or(LONGEST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, ready};

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn a_name_is_an_identifier_or_the_last_of_a_path_and_a_question_is_not() {
        assert_eq!(word("apply"), Some("apply"));
        assert_eq!(word("Ledger::apply"), Some("apply"));
        assert_eq!(word("ledger.apply"), Some("apply"));
        assert_eq!(word("how apply is called"), None);
        assert_eq!(word("apply()"), None);
        assert_eq!(word(""), None);
    }

    #[test]
    fn a_definition_ends_where_it_closes_or_where_the_next_thing_begins() {
        let braced = lines(&[
            "fn a(",
            "    x: u8,",
            ") -> u8 {",
            "    x",
            "}",
            "",
            "fn b() {}",
        ]);
        assert_eq!(extent(&braced), 4);
        let offside = lines(&["def a(x):", "    y = x", "", "    return y", "", "def b():"]);
        assert_eq!(extent(&offside), 3);
        assert_eq!(extent(&lines(&["type A = u8;", "type B = u8;"])), 0);
        assert_eq!(
            extent(&lines(&["    fn a() {", "        1", "    }", "}"])),
            2
        );
        assert_eq!(extent(&[]), 0);
    }

    #[test]
    fn one_definition_is_found_with_its_lines_and_several_are_listed() {
        let body = "src/a.rs\x007\x00pub fn apply(x: u8) -> u8 {\n\
                    src/a.rs\x008\x00    x + 1\n\
                    src/a.rs\x009\x00}\n\
                    src/a.rs\x0010\x00\n";
        let fake = Fake::walking()
            .answering(Ok("src/a.rs\x007\x00pub fn apply(x: u8) -> u8 {\n".into()))
            .answering(Ok(body.into()));
        let found = ready(find(&fake, "Ledger::apply"));
        let reference = Reference {
            span: Span {
                path: "src/a.rs".into(),
                first: 7,
                last: 9,
            },
            title: "Ledger::apply".into(),
        };
        assert_eq!(found, Found::One(reference));
        let asked = fake.asked();
        assert_eq!(
            asked[..8],
            ["grep", "-n", "-z", "-I", "-E", "--untracked", "-A", "60"]
        );
        assert_eq!(asked[asked.len() - 2..], ["--", "src/a.rs"]);

        let two = "a.rs\x003\x00fn apply() {}\nb.rs\x009\x00fn apply() {}\n";
        let fake = Fake::walking().answering(Ok(two.into()));
        let hit = |path: &str, line| Hit {
            path: path.into(),
            line,
        };
        assert_eq!(
            ready(find(&fake, "apply")),
            Found::Several(vec![hit("a.rs", 3), hit("b.rs", 9)])
        );
        let span = |last| Span {
            path: "b.rs".into(),
            first: 9,
            last,
        };
        let settled = |text: &str, defined: Vec<Span>| {
            let fake = Fake::walking().answering(Ok(text.into())).defining(defined);
            ready(find(&fake, "Ledger::apply"))
        };
        for (last, shown) in [(12, 12), (900, 69)] {
            let one = Reference {
                span: span(shown),
                title: "Ledger::apply".into(),
            };
            assert_eq!(settled(two, vec![span(last)]), Found::One(one));
        }
        let several = settled(two, vec![span(12), span(20)]);
        assert!(matches!(several, Found::Several(_)));
        let mixed = two.replace("a.rs", "a.go");
        assert!(matches!(settled(&mixed, vec![span(12)]), Found::Several(_)));
        assert_eq!(ready(find(&Fake::walking(), "apply")), Found::Nothing);
        assert_eq!(
            ready(find(&Fake::walking(), "what calls apply")),
            Found::Nothing
        );
    }
}
