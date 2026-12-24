//! Where a name is defined.

use kit::types::Span;

use crate::bindings::quack::workspace::search::{Query, Refusal};
use crate::code::Code;
use crate::items::{self, Item};

/// The most files read for one name.
const FILES: usize = 200;

/// The words that come before a name where it is defined.
const OPENERS: &str = "fn|struct|enum|union|trait|type|const|static|mod|macro_rules!";

/// A definition and the file it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) path: String,
    pub(crate) item: Item,
}

impl Found {
    pub(crate) fn span(self) -> Span {
        Span {
            path: self.path,
            first: self.item.first,
            last: self.item.last,
        }
    }
}

/// A name and what it is said to belong to, such as `Ledger::apply` or `apply`.
struct Name<'a> {
    owner: Option<&'a str>,
    own: &'a str,
}

impl<'a> Name<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let mut parts = text
            .trim()
            .rsplit("::")
            .map(|part| part.trim_start_matches("r#"));
        let own = parts.next().filter(|own| {
            let mut chars = own.chars();
            chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
                && chars.all(|c| c.is_alphanumeric() || c == '_')
        })?;
        // These say where a path starts and not what the name belongs to.
        let owner = parts
            .next()
            .filter(|owner| !matches!(*owner, "" | "Self" | "self" | "super" | "crate"));
        Some(Self { owner, own })
    }

    /// Whether the item in this file is what is named. Something at the top of a file belongs to
    /// the module the file is.
    fn means(&self, path: &str, item: &Item) -> bool {
        if !item.defines || item.name.trim_start_matches("r#") != self.own {
            return false;
        }
        match (self.owner, &item.owner) {
            (None, _) => true,
            (Some(owner), Some(own)) => owner == own,
            (Some(owner), None) => module(path) == Some(owner),
        }
    }
}

/// The module a file is, by its name.
fn module(path: &str) -> Option<&str> {
    let mut parts = path.rsplit('/');
    match parts.next()?.strip_suffix(".rs")? {
        "mod" => parts.next(),
        stem => Some(stem),
    }
}

/// What a search for a name comes to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Search {
    /// It is not a name.
    NoName,
    Done {
        found: Vec<Found>,
        /// Whether there were more places to look at than are looked at.
        cut: bool,
    },
}

/// Looks for the name in the Rust files under `within`, or in the workspace.
pub(crate) async fn within(
    code: &impl Code,
    name: &str,
    within: Option<String>,
) -> Result<Search, Refusal> {
    let Some(own) = Name::parse(name).map(|name| name.own) else {
        return Ok(Search::NoName);
    };
    let hits = code
        .grep(Query {
            pattern: format!(r"\b(?:{OPENERS})\s+(?:mut\s+)?(?:r#)?{own}\b"),
            within,
            glob: None,
            kind: Some("rust".into()),
            ignore_case: false,
            multiline: false,
            before: 0,
            after: 0,
        })
        .await?;
    let paths: Vec<String> = hits.files.into_iter().map(|hit| hit.path).collect();
    Ok(Search::Done {
        cut: hits.cut || paths.len() > FILES,
        found: among(code, name, &paths).await,
    })
}

/// The definitions of the name in these files.
pub(crate) async fn among(code: &impl Code, name: &str, paths: &[String]) -> Vec<Found> {
    let mut found = Vec::new();
    let Some(name) = Name::parse(name) else {
        return found;
    };
    for path in paths.iter().filter(|path| items::known(path)).take(FILES) {
        let Ok(text) = code.text(path).await else {
            continue;
        };
        let items = items::parse(&text).unwrap_or_default().all;
        let meant = items.into_iter().filter(|item| name.means(path, item));
        found.extend(meant.map(|item| Found {
            path: path.clone(),
            item,
        }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Fake, ready};

    const LEDGER: &str = "pub struct Ledger;\nimpl Ledger {\n    fn apply(&self) {}\n}\n\
                          // fn apply() {}\nimpl Walk for Batch {\n    fn apply(&self) {}\n}\n";

    fn fake() -> Fake {
        Fake::default()
            .file("src/ledger.rs", LEDGER)
            .file("src/walk/mod.rs", "pub fn apply() {\n}\n")
            .file("a.py", "def apply(): pass\n")
    }

    fn places(name: &str) -> Vec<(String, u32)> {
        let paths = ["src/ledger.rs", "src/walk/mod.rs", "a.py", "gone.rs"].map(String::from);
        let found = ready(among(&fake(), name, &paths));
        found
            .into_iter()
            .map(|found| (found.path, found.item.first))
            .collect()
    }

    #[test]
    fn a_name_is_found_where_it_is_defined_and_nowhere_it_is_only_said() {
        let (ledger, walk) = (
            |line| ("src/ledger.rs".to_owned(), line),
            ("src/walk/mod.rs".to_owned(), 1),
        );
        assert_eq!(places("apply"), [ledger(3), ledger(7), walk.clone()]);
        assert_eq!(places("Ledger::apply"), [ledger(3)]);
        assert_eq!(places("Batch::apply"), [ledger(7)]);
        assert_eq!(places("walk::apply"), [walk]);
        assert_eq!(places("Self::apply").len(), 3);
        assert_eq!(places("Ledger"), [ledger(1)]);
        assert_eq!(places("Nobody::apply"), []);
        assert_eq!(places("what calls apply"), []);
    }

    #[test]
    fn the_whole_workspace_is_searched_for_where_the_name_may_be_defined() {
        let fake = fake();
        let searched = ready(within(&fake, "r#apply", Some("src".into()))).unwrap();
        let Search::Done { found, cut } = searched else {
            panic!("{searched:?}");
        };
        assert_eq!((found.len(), cut), (3, false));
        let query = fake.asked.take().unwrap();
        assert_eq!(
            (query.within.as_deref(), query.kind.as_deref()),
            (Some("src"), Some("rust"))
        );
        assert!(
            query.pattern.ends_with(r"(?:r#)?apply\b"),
            "{}",
            query.pattern
        );
        assert_eq!(ready(within(&fake, "a b", None)), Ok(Search::NoName));
    }
}
