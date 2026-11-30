use std::fmt;

/// Outside text, such as an error or the agent's reason, that ends one of our sentences: its
/// own closing mark is kept, and a full stop is added only when it has none.
pub(crate) struct Closing<T>(pub(crate) T);

impl<T: fmt::Display> fmt::Display for Closing<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = self.0.to_string();
        let text = whole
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
    fn outside_text_ends_its_sentence_once() {
        let closed = |text: &str| Closing(text).to_string();
        assert_eq!(
            closed("the model is overloaded"),
            "the model is overloaded."
        );
        assert_eq!(
            closed("the model is overloaded."),
            "the model is overloaded."
        );
        assert_eq!(closed("why not?\n"), "why not?");
        assert_eq!(closed("see the log:"), "see the log.");
        assert_eq!(closed("it said \"no.\""), "it said \"no.\"");
        assert_eq!(
            Closing(std::io::Error::other("disk full")).to_string(),
            "disk full."
        );
    }
}
