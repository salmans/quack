use crate::bindings::exports::quack::batch::findings::{Draft, Refusal};

/// The fields whose text may not be blank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Rule,
    Design,
    Comment,
    Premise,
    Question,
    Answer,
    Reason,
}

impl Field {
    fn name(self) -> &'static str {
        match self {
            Field::Name => "name",
            Field::Rule => "rule",
            Field::Design => "design",
            Field::Comment => "comment",
            Field::Premise => "premise",
            Field::Question => "question",
            Field::Answer => "answer",
            Field::Reason => "reason",
        }
    }
}

/// Trimmed text that is not empty.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Text(String);

impl Text {
    pub(crate) fn new(raw: String, field: Field) -> Result<Self, Refusal> {
        match raw.trim() {
            "" => Err(Refusal::Blank(field.name().into())),
            trimmed => Ok(Self(trimmed.into())),
        }
    }
}

impl From<Text> for String {
    fn from(text: Text) -> Self {
        text.0
    }
}

/// A draft whose every text is trimmed and not blank.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Valid(Draft);

impl Valid {
    pub(crate) fn new(draft: Draft) -> Result<Self, Refusal> {
        Ok(Self(Draft {
            name: Text::new(draft.name, Field::Name)?.into(),
            site: draft.site,
            rule: Text::new(draft.rule, Field::Rule)?.into(),
            design: Text::new(draft.design, Field::Design)?.into(),
            comment: draft
                .comment
                .map(|text| Text::new(text, Field::Comment).map(String::from))
                .transpose()?,
            premises: every(draft.premises, Field::Premise)?,
            questions: every(draft.questions, Field::Question)?,
            judged: draft.judged,
        }))
    }

    pub(crate) fn into_inner(self) -> Draft {
        self.0
    }
}

fn every(raw: Vec<String>, field: Field) -> Result<Vec<String>, Refusal> {
    raw.into_iter()
        .map(|text| Text::new(text, field).map(String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::draft;

    fn blank(field: &str) -> Refusal {
        Refusal::Blank(field.into())
    }

    #[test]
    fn text_is_trimmed() {
        let text = Text::new("  adopt it \n".into(), Field::Answer).unwrap();
        assert_eq!(String::from(text), "adopt it");
    }

    #[test]
    fn blank_text_names_its_field() {
        assert_eq!(Text::new(" \t".into(), Field::Answer), Err(blank("answer")));
        assert_eq!(
            Text::new(String::new(), Field::Reason),
            Err(blank("reason"))
        );
    }

    #[test]
    fn blank_name_is_refused() {
        assert_eq!(Valid::new(draft("  ").raw()), Err(blank("name")));
    }

    #[test]
    fn blank_rule_is_refused() {
        assert_eq!(Valid::new(draft("a").rule(" ").raw()), Err(blank("rule")));
    }

    #[test]
    fn blank_design_is_refused() {
        assert_eq!(
            Valid::new(draft("a").design("").raw()),
            Err(blank("design"))
        );
    }

    #[test]
    fn a_comment_may_be_missing_but_not_blank() {
        assert!(Valid::new(draft("a").raw()).is_ok());
        assert_eq!(
            Valid::new(draft("a").comment(" ").raw()),
            Err(blank("comment"))
        );
    }

    #[test]
    fn blank_premise_is_refused() {
        let raw = draft("a").premise("holds").premise(" ").raw();
        assert_eq!(Valid::new(raw), Err(blank("premise")));
    }

    #[test]
    fn blank_question_is_refused() {
        assert_eq!(
            Valid::new(draft("a").question("\n").raw()),
            Err(blank("question"))
        );
    }

    #[test]
    fn every_text_of_a_draft_is_trimmed() {
        let raw = draft(" a ")
            .rule(" r ")
            .design(" d ")
            .comment(" c ")
            .premise(" p ")
            .question(" q ")
            .raw();
        assert_eq!(
            Valid::new(raw).unwrap().into_inner(),
            draft("a")
                .rule("r")
                .design("d")
                .comment("c")
                .premise("p")
                .question("q")
                .raw()
        );
    }
}
