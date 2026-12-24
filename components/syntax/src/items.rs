//! What a Rust file defines, read from its syntax tree. A file that does not parse whole still gives
//! what could be made out.

use tree_sitter::{Node, Parser};

/// The longest heading given, in characters.
const HEADING: usize = 160;

/// Something a file defines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    /// Its name; of an `impl`, the name of the type.
    pub(crate) name: String,
    /// What it is a part of: a type, a trait or a module of the same file.
    pub(crate) owner: Option<String>,
    /// How it is declared, on one line and without its body.
    pub(crate) heading: String,
    /// Its lines, counting from 1, without the comments and attributes before it.
    pub(crate) first: u32,
    pub(crate) last: u32,
    /// How many items it is inside of.
    pub(crate) depth: usize,
    /// Whether it defines the name. An `impl` adds to a type defined elsewhere.
    pub(crate) defines: bool,
}

/// The items of a file in the order they come.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Items {
    pub(crate) all: Vec<Item>,
    /// Whether part of the file is no Rust the parser knows.
    pub(crate) broken: bool,
}

/// Whether the file is in a language this component knows, by its name.
pub(crate) fn known(path: &str) -> bool {
    path.ends_with(".rs")
}

/// The items of a Rust file, or none when the parser gives up on it.
pub(crate) fn parse(text: &str) -> Option<Items> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(text, None)?;
    let root = tree.root_node();
    let mut items = Items {
        all: Vec::new(),
        broken: root.has_error(),
    };
    gather(root, text, None, 0, &mut items.all);
    Some(items)
}

fn gather(within: Node<'_>, text: &str, owner: Option<&str>, depth: usize, all: &mut Vec<Item>) {
    let mut cursor = within.walk();
    for node in within.named_children(&mut cursor) {
        let Some(item) = item(node, text, owner, depth) else {
            // What is inside `extern "C" { … }`, or where the parser lost its way.
            if matches!(
                node.kind(),
                "foreign_mod_item" | "declaration_list" | "ERROR"
            ) {
                gather(node, text, owner, depth, all);
            }
            continue;
        };
        let name = item.name.clone();
        all.push(item);
        let holds = matches!(node.kind(), "impl_item" | "trait_item" | "mod_item");
        if let Some(body) = node.child_by_field_name("body").filter(|_| holds) {
            gather(body, text, Some(&name), depth + 1, all);
        }
    }
}

fn item(node: Node<'_>, text: &str, owner: Option<&str>, depth: usize) -> Option<Item> {
    let said = |node: Node<'_>| text.get(node.byte_range()).unwrap_or_default();
    let (name, ends) = match node.kind() {
        "function_item"
        | "function_signature_item"
        | "struct_item"
        | "enum_item"
        | "union_item"
        | "trait_item"
        | "mod_item" => ("name", "body"),
        "const_item" | "static_item" => ("name", "value"),
        "type_item" | "associated_type" | "macro_definition" => ("name", ""),
        "impl_item" => ("type", "body"),
        _ => return None,
    };
    let named = node.child_by_field_name(name)?;
    let end = match node.kind() {
        "macro_definition" => named.end_byte(),
        _ => node
            .child_by_field_name(ends)
            .map_or(node.end_byte(), |part| part.start_byte()),
    };
    let heading = text.get(node.start_byte()..end).unwrap_or_default();
    let line = |row: usize| u32::try_from(row + 1).unwrap_or(u32::MAX);
    Some(Item {
        name: said(base(named)).to_owned(),
        owner: owner.map(str::to_owned),
        heading: flat(heading),
        first: line(node.start_position().row),
        last: line(node.end_position().row),
        depth,
        defines: node.kind() != "impl_item",
    })
}

/// The name in a type, without its path, its arguments or a reference to it.
fn base(node: Node<'_>) -> Node<'_> {
    let inner = match node.kind() {
        "generic_type" | "reference_type" => node.child_by_field_name("type"),
        "scoped_type_identifier" => node.child_by_field_name("name"),
        _ => None,
    };
    inner.map_or(node, base)
}

/// A declaration on one line, without what only led to its body.
fn flat(heading: &str) -> String {
    let line = heading.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_end_matches([';', '=', ',', ' ']);
    match line.char_indices().nth(HEADING) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headings(text: &str) -> Vec<(usize, String, u32, u32)> {
        let items = parse(text).unwrap();
        let row = |item: Item| (item.depth, item.heading, item.first, item.last);
        items.all.into_iter().map(row).collect()
    }

    #[test]
    fn each_item_is_given_by_its_declaration_and_lines() {
        let text = r##"//! fn not_this() {}
/// A ledger.
#[derive(Debug)]
pub struct Ledger<T> {
    rows: Vec<T>,
}
struct Id(u32);
enum Kind { A, B }
const MOST: usize = 3;
static NAME: &str = "fn nor_this() {}";
type Row = Vec<Id>;
macro_rules! row { () => { fn hidden() {} } }
pub(crate) async fn open<T>(
    path: &str,
    of: T,
) -> Result<Ledger<T>, Error>
where
    T: Clone,
{
    fn inner() {}
}
"##;
        let expected = [
            (0, "pub struct Ledger<T>", 4, 6),
            (0, "struct Id", 7, 7),
            (0, "enum Kind", 8, 8),
            (0, "const MOST: usize", 9, 9),
            (0, "static NAME: &str", 10, 10),
            (0, "type Row = Vec<Id>", 11, 11),
            (0, "macro_rules! row", 12, 12),
            (
                0,
                "pub(crate) async fn open<T>( path: &str, of: T, ) -> Result<Ledger<T>, Error> where T: Clone",
                13,
                21,
            ),
        ];
        assert_eq!(
            headings(text),
            expected.map(|(depth, heading, first, last)| (depth, heading.to_owned(), first, last))
        );
    }

    #[test]
    fn what_is_in_an_impl_a_trait_or_a_module_belongs_to_it() {
        let text = "impl<T> fmt::Display for store::Ledger<T> {\n    fn fmt(&self) {}\n}\n\
                    trait Walk {\n    type Step;\n    fn go(&self);\n}\n\
                    mod tests {\n    mod deep {\n        fn it() {}\n    }\n}\n\
                    extern \"C\" {\n    fn puts();\n}\nmod other;\n";
        let items = parse(text).unwrap();
        assert!(!items.broken);
        let of = |item: &Item| {
            let owner = item.owner.clone().unwrap_or_default();
            format!("{}{owner}/{}", " ".repeat(item.depth), item.name)
        };
        let owned: Vec<String> = items.all.iter().map(of).collect();
        assert_eq!(
            owned,
            [
                "/Ledger",
                " Ledger/fmt",
                "/Walk",
                " Walk/Step",
                " Walk/go",
                "/tests",
                " tests/deep",
                "  deep/it",
                "/puts",
                "/other"
            ]
        );
        assert!(!items.all[0].defines && items.all[1].defines);
        assert_eq!(
            items.all[0].heading,
            "impl<T> fmt::Display for store::Ledger<T>"
        );
    }

    #[test]
    fn a_file_that_does_not_parse_gives_what_can_be_made_out() {
        let items = parse("fn a() {}\nfn b( {\n\nstruct C;\nfn d() {}\n").unwrap();
        assert!(items.broken);
        assert!(items.all.iter().any(|item| item.name == "a"));
        assert_eq!(parse(""), Some(Items::default()));
    }

    #[test]
    fn a_long_declaration_is_cut_at_a_character() {
        let text = format!("fn a(x: {}) {{}}", "é".repeat(300));
        let heading = parse(&text).unwrap().all.remove(0).heading;
        assert_eq!(heading.chars().count(), HEADING + 1);
    }
}
