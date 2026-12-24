use std::fmt;

/// Text someone else wrote that ends a sentence of ours: its own closing mark is kept, and a
/// full stop is added only when it has none, so the sentence ends once.
pub struct Closing<'a>(pub &'a str);

impl fmt::Display for Closing<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self
            .0
            .trim_end()
            .trim_end_matches([',', ';', ':'])
            .trim_end();
        f.write_str(text)?;
        let inner = text.trim_end_matches(['"', '\'', ')', ']', '`']);
        match inner.ends_with(['.', '!', '?']) {
            true => Ok(()),
            false => f.write_str("."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_text_ends_its_sentence_once() {
        let closed = |text| Closing(text).to_string();
        assert_eq!(closed("lib.rs:4 panics"), "lib.rs:4 panics.");
        assert_eq!(closed("lib.rs:4 panics."), "lib.rs:4 panics.");
        assert_eq!(closed("does it?  "), "does it?");
        assert_eq!(closed("see b.rs:9;"), "see b.rs:9.");
        assert_eq!(closed("it says \"no.\""), "it says \"no.\"");
        assert_eq!(closed("(lib.rs:4)"), "(lib.rs:4).");
    }
}
