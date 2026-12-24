//! The tools the agent finds its way in the code's structure with.

use kit::tool;
use kit::tools::{Manner, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::bindings::quack::workspace::search::Refusal;
use crate::code::Code;
use crate::find::{self, Search};
use crate::items::{self, Item};

/// The most items of an outline, and definitions of a name, given.
const ITEMS: usize = 800;
const FOUND: usize = 60;

/// Outlines a Rust file: each function, type, trait, impl, module, constant and macro it defines,
/// with its first and last line and how it is declared, those inside another indented under it.
/// Use it before you read a long file, and then read only the lines you need. It is taken from
/// the parsed code, so what is only in a comment or a string is not in it. For a file in another
/// language, search with Grep.
#[derive(Debug, Deserialize, JsonSchema)]
struct OutlineFile {
    /// The file: relative to the workspace root, or an absolute path.
    path: String,
}

/// Finds where a name is defined in the Rust code: its file, its first and last line, what it
/// belongs to and how it is declared. Use it rather than Grep to go from a use to the definition;
/// it leaves out uses, comments and strings. A definition made by a macro, a field, an enum's
/// variant and a local variable are not found, nor is anything in another language: search for
/// those with Grep.
#[derive(Debug, Deserialize, JsonSchema)]
struct FindDefinition {
    /// The name, such as "apply", or qualified by its type, trait or module, such as
    /// "Ledger::apply", which tells apart those that share it.
    name: String,
    /// The file or directory to look in; the whole workspace when it is left out. A directory
    /// outside it, such as a dependency's source, is asked of the owner first.
    #[serde(default)]
    path: Option<String>,
}

const OUTLINE: &str = "outline_file";
const FIND: &str = "find_definition";

/// The tools of the box, as a manifest lists them.
pub(crate) fn tools() -> Vec<Tool> {
    vec![
        tool::describe::<OutlineFile>(OUTLINE, Manner::Reads),
        tool::describe::<FindDefinition>(FIND, Manner::Reads),
    ]
}

pub(crate) async fn call(code: &impl Code, name: &str, args: &str) -> Result<String, String> {
    match name {
        OUTLINE => outline(code, decode(OUTLINE, args)?).await,
        FIND => definition(code, decode(FIND, args)?).await,
        _ => Err(format!("There is no syntax tool named \"{name}\".")),
    }
}

fn decode<T: DeserializeOwned>(name: &'static str, args: &str) -> Result<T, String> {
    tool::decode(name, args).map_err(|misfit| misfit.to_string())
}

async fn outline(code: &impl Code, asked: OutlineFile) -> Result<String, String> {
    let OutlineFile { path } = asked;
    if !items::known(&path) {
        return Err(format!(
            "Only Rust files can be outlined, and {path} is not one by its name. Search it with \
             Grep or read it."
        ));
    }
    let text = code.text(&path).await;
    let text = text.map_err(|failed| kit::explain::unread(&path, failed))?;
    let items = items::parse(&text)
        .ok_or_else(|| format!("The file {path} could not be parsed. Read it instead."))?;
    let rows = items.all.iter().map(|item| {
        let indent = "  ".repeat(item.depth);
        format!("{:>11}  {indent}{}", lines(item), item.heading)
    });
    let mut said = match items.all.is_empty() {
        true => format!("The file {path} defines nothing."),
        false => given(rows, items.all.len(), ITEMS),
    };
    if items.broken {
        said.push_str("\n(Part of the file could not be parsed, so something may be missing.)");
    }
    Ok(said)
}

async fn definition(code: &impl Code, asked: FindDefinition) -> Result<String, String> {
    let FindDefinition { name, path } = asked;
    let place = path.clone().unwrap_or_else(|| ".".into());
    let searched = find::within(code, &name, path).await;
    let (found, cut) = match searched.map_err(|refusal| unsearched(&place, refusal))? {
        Search::Done { found, cut } => (found, cut),
        Search::NoName => {
            return Err(format!(
                "\"{name}\" is not a name. Give one such as apply or Ledger::apply."
            ));
        }
    };
    let mut said = match found.is_empty() {
        true => format!(
            "No Rust code there defines {name}. It may come from a macro, a dependency or another \
             language, or belong to something else than you named: search for it with Grep."
        ),
        false => {
            let rows = found.iter().map(|found| {
                let within = found.item.owner.iter().map(|owner| format!("in {owner}: "));
                let within: String = within.collect();
                let place = format!("{}:{}", found.path, lines(&found.item));
                format!("{place}  {within}{}", found.item.heading)
            });
            given(rows, found.len(), FOUND)
        }
    };
    if cut {
        said.push_str("\n(Not every file was looked at; narrow the search with path.)");
    }
    Ok(said)
}

fn lines(item: &Item) -> String {
    match item.first == item.last {
        true => item.first.to_string(),
        false => format!("{}-{}", item.first, item.last),
    }
}

/// The first rows of so many, saying how many are left out.
fn given(rows: impl Iterator<Item = String>, all: usize, most: usize) -> String {
    let mut said = rows.take(most).collect::<Vec<_>>().join("\n");
    if all > most {
        said.push_str(&format!("\n({} more are not shown.)", all - most));
    }
    said
}

fn unsearched(path: &str, refusal: Refusal) -> String {
    match refusal {
        Refusal::Unreachable(failed) => kit::explain::unread(path, failed),
        Refusal::Malformed(why) => why,
        Refusal::TooSlow(seconds) => format!(
            "The search ran longer than {seconds} seconds and was stopped. Narrow it with a path."
        ),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::fake::{Fake, ready};

    const CODE: &str = "pub struct Ledger;\n\nimpl Ledger {\n    pub fn apply(&self) {\n    }\n}\n";

    fn fake() -> Fake {
        Fake::default()
            .file("src/a.rs", CODE)
            .file("src/b.rs", "fn apply() {}\n")
    }

    fn answer(fake: &Fake, tool: &str, args: &Value) -> Result<String, String> {
        ready(call(fake, tool, &args.to_string()))
    }

    #[test]
    fn an_outline_has_each_item_with_its_lines_and_what_it_is_in() {
        let said = answer(&fake(), OUTLINE, &json!({"path": "src/a.rs"}));
        let rows = [
            "          1  pub struct Ledger",
            "        3-6  impl Ledger",
            "        4-5    pub fn apply(&self)",
        ];
        assert_eq!(said, Ok(rows.join("\n")));
        let other = Fake::default()
            .file("a.rs", "")
            .file("b.rs", "fn a( {")
            .file("c.rs", &"fn a() {}\n".repeat(ITEMS + 2));
        let outline = |path| answer(&other, OUTLINE, &json!({"path": path}));
        assert_eq!(outline("a.rs").unwrap(), "The file a.rs defines nothing.");
        assert!(outline("b.rs").unwrap().contains("could not be parsed"));
        assert!(
            outline("c.rs")
                .unwrap()
                .ends_with("(2 more are not shown.)")
        );
        assert!(outline("a.py").unwrap_err().contains("Only Rust files"));
        assert!(
            outline("gone.rs")
                .unwrap_err()
                .contains("nothing at gone.rs")
        );
    }

    #[test]
    fn a_definition_has_its_place_what_it_is_in_and_how_it_is_declared() {
        let find = |name| answer(&fake(), FIND, &json!({"name": name}));
        let own = "src/a.rs:4-5  in Ledger: pub fn apply(&self)";
        assert_eq!(find("Ledger::apply"), Ok(own.into()));
        assert_eq!(find("apply"), Ok(format!("{own}\nsrc/b.rs:1  fn apply()")));
        assert!(
            find("gone")
                .unwrap()
                .starts_with("No Rust code there defines gone.")
        );
        assert!(find("a b").unwrap_err().contains("is not a name"));
        for (refusal, said) in [
            (
                Refusal::Unreachable(kit::types::Failure::Refused),
                "did not let you have .",
            ),
            (Refusal::Malformed("Bad.".into()), "Bad."),
            (Refusal::TooSlow(20), "20 seconds"),
        ] {
            let refused = Fake {
                refusal: Some(refusal),
                ..fake()
            };
            let refused = answer(&refused, FIND, &json!({"name": "apply"})).unwrap_err();
            assert!(refused.contains(said), "{refused}");
        }
    }

    #[test]
    fn both_tools_only_read() {
        let tools = tools();
        assert_eq!([&*tools[0].name, &*tools[1].name], [OUTLINE, FIND]);
        assert!(tools.iter().all(|tool| tool.manner == Manner::Reads));
        let misfit = answer(&fake(), FIND, &json!({})).unwrap_err();
        assert!(misfit.contains("missing field `name`"), "{misfit}");
    }
}
