use crate::bindings::exports::quack::batch::findings::Draft;
use crate::bindings::quack::skill::score::{Judgement, Score};
use crate::bindings::quack::workspace::types::Span;
use crate::text::Valid;

/// A draft with every text filled, to be changed one field at a time.
pub(crate) struct Sketch(Draft);

/// This score with a reason.
pub(crate) fn judgement(score: Score) -> Judgement {
    Judgement {
        score,
        why: Some("a write is lost".into()),
    }
}

pub(crate) fn draft(name: &str) -> Sketch {
    Sketch(Draft {
        name: name.into(),
        site: Span {
            path: "a.rs".into(),
            first: 1,
            last: 2,
        },
        rule: "rule".into(),
        design: "design".into(),
        comment: None,
        premises: Vec::new(),
        questions: Vec::new(),
        judged: None,
    })
}

impl Sketch {
    pub(crate) fn at(mut self, path: &str) -> Self {
        self.0.site.path = path.into();
        self
    }

    pub(crate) fn rule(mut self, rule: &str) -> Self {
        self.0.rule = rule.into();
        self
    }

    pub(crate) fn design(mut self, design: &str) -> Self {
        self.0.design = design.into();
        self
    }

    pub(crate) fn comment(mut self, comment: &str) -> Self {
        self.0.comment = Some(comment.into());
        self
    }

    pub(crate) fn premise(mut self, claim: &str) -> Self {
        self.0.premises.push(claim.into());
        self
    }

    pub(crate) fn question(mut self, ask: &str) -> Self {
        self.0.questions.push(ask.into());
        self
    }

    pub(crate) fn judged(mut self, score: Score) -> Self {
        self.0.judged = Some(judgement(score));
        self
    }

    pub(crate) fn raw(self) -> Draft {
        self.0
    }

    pub(crate) fn valid(self) -> Valid {
        Valid::new(self.0).unwrap()
    }
}
