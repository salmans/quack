use crate::bindings::exports::quack::skill::session::{self, Effect};
use crate::bindings::quack::batch::findings;
use crate::bindings::quack::feedback::reads;
use crate::bindings::quack::skill::score::Score;
use crate::blind::Switch;
use crate::depth::Depth;
use crate::inner::Inner;
use crate::kind::Kind;
use crate::pick::{self, Entry, FindingVerb, Findings, Handling, Line, Opinions, Treatment};
use crate::refusal::{Among, Refusal, Unplaced};
use crate::review::{Review, Target};
use crate::score;
use crate::text::{Asked, Known, Noted, Ordinal, Reference, Text};
use crate::view::Spot;
use kit::types::Span;

/// A command the owner gave, parsed and ready to run.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Begin,
    Kind(Kind),
    /// How deep the review goes from here on.
    Depth(Depth),
    Delegate(Target),
    /// A verb of the batch box, done to a finding named in the command.
    Verb(FindingVerb, Reference),
    Aside(Reference, Text),
    /// Gives a finding the owner's score.
    Score(Reference, Score),
    /// An answer, when one was typed, to the question the owner named or the only one that fits.
    Answer(Scope, Option<Text>),
    Batch,
    /// Closes the review and erases the session.
    End,
    /// A verb of the feedback box, done to the observation with this number.
    Treat(Treatment, reads::Number),
    /// Asks for the definition of a name, laid over what is on screen.
    Dig(Text),
    /// Goes back from what was dug into.
    Back(Steps),
    /// Bookmarks the lines named, or those on screen, or takes the bookmarks on them off.
    Bookmark(Option<Span>),
    /// Moves the walk on, as saying "next" does.
    Next,
    /// Shows the synopsis pane during the walk, or puts it away again.
    Synopsis,
    /// Hides the agent's read of each piece until the owner gives theirs, or stops hiding it.
    Blind(Switch),
    /// Shows the read that is hidden.
    Reveal,
    /// Asks for a second opinion on the agent's read of the piece on screen.
    Doubt,
    /// Asks the agent to check an earlier review's batch against the code as it is now.
    SecondLook,
}

/// Lines of a file as the owner types them: `<path>:<line>` or `<path>:<first>-<last>`.
fn lines(word: &str) -> Option<Span> {
    let (path, lines) = word.rsplit_once(':')?;
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    let (first, last): (u32, u32) = (first.parse().ok()?, last.parse().ok()?);
    (!path.is_empty() && 0 < first && first <= last).then(|| Span {
        path: path.into(),
        first,
        last,
    })
}

/// How far back the owner goes from what was dug into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Steps {
    One,
    /// This many steps.
    Some(u32),
    /// To the walk's own piece.
    All,
}

/// The question an answer is for, as far as the owner named it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Batch,
    Finding(Reference),
    Question(Reference, Ordinal),
}

/// The answer command's name, which the verb on a question's row also bears.
pub(crate) const ANSWER: &str = "answer";

/// The answer command for this question, up to where the answer goes. The finding is named by
/// its number, which a name holding a double quote could not be.
pub(crate) fn line(asked: &Asked) -> String {
    format!("{ANSWER} {} {} ", asked.known().number(), asked.ordinal())
}

/// One command as the owner types it: its name, its arguments, what it does, how it is read.
#[derive(Debug)]
pub(crate) struct Spec {
    pub(crate) name: &'static str,
    args: &'static str,
    pub(crate) about: &'static str,
    parse: fn(&mut Words<'_>) -> Option<Command>,
}

static SPECS: [Spec; 25] = [
    Spec {
        name: "begin",
        args: "",
        about: "Accepts the plan and starts the walk.",
        parse: |_| Some(Command::Begin),
    },
    Spec {
        name: "delegate",
        args: "[<section> | part <part>]",
        about: "Hands a section, by its number in the plan, or what is left of a part, by the \
                word part and its number, to the agent to review alone; without either, the \
                current section.",
        parse: |words| {
            let target = match words.word() {
                None => Target::Current,
                Some("part") => Target::Part(words.ordinal()?),
                Some(word) => Target::Section(Ordinal::parse(word)?),
            };
            Some(Command::Delegate(target))
        },
    },
    Spec {
        name: FindingVerb::Adopt.word(),
        args: "<finding>",
        about: "Adopts a finding whose questions are answered and whose premises hold; a \
                finding is its number or its name in double quotes.",
        parse: |words| Some(Command::Verb(FindingVerb::Adopt, words.finding()?)),
    },
    Spec {
        name: FindingVerb::Reopen.word(),
        args: "<finding>",
        about: "Returns an adopted or set-aside finding to open; a finding is its number or its \
                name in double quotes.",
        parse: |words| Some(Command::Verb(FindingVerb::Reopen, words.finding()?)),
    },
    Spec {
        name: FindingVerb::Remove.word(),
        args: "<finding>",
        about: "Takes a finding out of the batch for good, where setting it aside would keep \
                it; a finding is its number or its name in double quotes.",
        parse: |words| Some(Command::Verb(FindingVerb::Remove, words.finding()?)),
    },
    Spec {
        name: "aside",
        args: "<finding> <reason...>",
        about: "Sets a finding aside with the reason; a finding is its number or its name in \
                double quotes.",
        parse: |words| Some(Command::Aside(words.finding()?, words.rest()?)),
    },
    Spec {
        name: "score",
        args: "<finding> <1-5>",
        about: "Gives a finding your score, which stands over the agent's: 1 is a matter of \
                taste, 2 is small, 3 is worth fixing, 4 will cause trouble and 5 must be fixed \
                before the change goes out; a finding is its number or its name in double \
                quotes. In the batch box + and - do it one step at a time.",
        parse: |words| {
            let finding = words.finding()?;
            Some(Command::Score(finding, score::parse(words.word()?)?))
        },
    },
    Spec {
        name: ANSWER,
        args: "[<finding> [<question>]] <answer...>",
        about: "Answers one of a finding's questions, counted from 1; a finding is its number \
                or its name in double quotes. The question may be left out when the finding has \
                only one unanswered, and the finding too when only one question in the batch is \
                unanswered; without an answer, it lists the questions waiting for one.",
        parse: |words| Some(Command::Answer(words.scope(), words.answer())),
    },
    Spec {
        name: Treatment::Batch.word(),
        args: "[<observation>]",
        about: "Without an observation, keeps the batch with the session as a document; with \
                the number of a recommendation or a comment fix in the feedback box, confirms it for the batch, \
                and the agent records it as a finding.",
        parse: |words| match words.word() {
            None => Some(Command::Batch),
            Some(word) => Some(Command::Treat(Treatment::Batch, word.parse().ok()?)),
        },
    },
    Spec {
        name: Treatment::Dismiss(None).word(),
        args: "<observation> [<reason...>]",
        about: "Dismisses an observation in the feedback box, by its number, with the reason \
                when one is given; the agent takes it as guidance for the rest of the review.",
        parse: |words| {
            let number = words.number()?;
            Some(Command::Treat(Treatment::Dismiss(words.rest()), number))
        },
    },
    Spec {
        name: Treatment::Restore.word(),
        args: "<observation>",
        about: "Returns a dismissed observation in the feedback box, by its number, to standing.",
        parse: |words| Some(Command::Treat(Treatment::Restore, words.number()?)),
    },
    Spec {
        name: "kind",
        args: "<code | pr>",
        about: "Says what kind of review this is before the walk starts: code, when you review \
                your own code and the batch is what you will fix, or pr, when you review someone \
                else's change and the batch is feedback for its author.",
        parse: |words| Some(Command::Kind(Kind::find(words.word()?)?)),
    },
    Spec {
        name: Depth::Skim.word(),
        args: "",
        about: "Makes the review a skim from here on: the plan, or the files left of the walk, \
                keep about a quarter of the places a thorough review stops at, and the agent \
                writes a line or two of each.",
        parse: |_| Some(Command::Depth(Depth::Skim)),
    },
    Spec {
        name: Depth::Standard.word(),
        args: "",
        about: "Makes the review a standard one from here on: the plan, or the files left of \
                the walk, keep about half of the places a thorough review stops at.",
        parse: |_| Some(Command::Depth(Depth::Standard)),
    },
    Spec {
        name: Depth::Thorough.word(),
        args: "",
        about: "Makes the review thorough from here on: it stops wherever there is a decision \
                to look at, and the agent says what each piece assumes.",
        parse: |_| Some(Command::Depth(Depth::Thorough)),
    },
    Spec {
        name: "dig",
        args: "<name...>",
        about: "Digs into a name of the code, as /dig Ledger::apply: a name defined in one place \
                of the repository is laid over what the code pane shows at once, and the aide \
                finds any other. Digs into a question too, as /dig what calls apply, which the \
                aide answers by showing code. M-. on a line of code points at its names and \
                digs into the one you choose; {key back} goes back.",
        parse: |words| Some(Command::Dig(words.rest()?)),
    },
    Spec {
        name: "back",
        args: "[all]",
        about: "Goes back from what was dug into to what it was laid over, as {key back} does; with \
                the word all, straight back to the walk's own piece.",
        parse: |words| match words.word() {
            None => Some(Command::Back(Steps::One)),
            Some("all") => Some(Command::Back(Steps::All)),
            Some(_) => None,
        },
    },
    Spec {
        name: "bookmark",
        args: "[<path>:<line>[-<last>]]",
        about: "Bookmarks lines of the code, or takes the bookmarks on them off, as \
                {key bookmark} does on the cursor's line; without lines, those the code pane \
                shows. {key next-bookmark} and {key previous-bookmark} go through the bookmarks.",
        parse: |words| match words.word() {
            None => Some(Command::Bookmark(None)),
            Some(word) => Some(Command::Bookmark(Some(lines(word)?))),
        },
    },
    Spec {
        name: "next",
        args: "",
        about: "Moves the walk on to its next piece, as saying next to the agent does.",
        parse: |_| Some(Command::Next),
    },
    Spec {
        name: "synopsis",
        args: "",
        about: "Shows the synopsis pane, which is put away once the walk begins, or puts it \
                away again.",
        parse: |_| Some(Command::Synopsis),
    },
    Spec {
        name: "blind",
        args: "<on | off>",
        about: "With on, hides the agent's read of each piece until you have said what you make \
                of the piece, and then shows the two side by side; with off, shows each read at \
                once again.",
        parse: |words| match words.word()? {
            "on" => Some(Command::Blind(Switch::On)),
            "off" => Some(Command::Blind(Switch::Off)),
            _ => None,
        },
    },
    Spec {
        name: "reveal",
        args: "",
        about: "Shows the agent's read of the piece on screen that /blind on hides, without \
                your giving yours.",
        parse: |_| Some(Command::Reveal),
    },
    Spec {
        name: Treatment::Challenge.word(),
        args: "[<observation>]",
        about: "Asks the aide for a second opinion that argues the other side: of an \
                observation in the feedback box, by its number, or without one of the agent's \
                read of the piece on screen.",
        parse: |words| match words.word() {
            None => Some(Command::Doubt),
            Some(word) => Some(Command::Treat(Treatment::Challenge, word.parse().ok()?)),
        },
    },
    Spec {
        name: "second-look",
        args: "",
        about: "Has the agent check the batch of an earlier review against the code as it is \
                now, say of each finding whether it is fixed, partly fixed or untouched, and \
                walk you through the ones that are not fixed.",
        parse: |_| Some(Command::SecondLook),
    },
    Spec {
        name: "end",
        args: "",
        about: "Closes quack and erases this session for good: its log, the batch and every \
                other document it kept, the agent's transcript and every pull request checked \
                out for review. A batch with findings is first kept in .quack/batch.md, for a \
                second look; plain quitting saves the session instead.",
        parse: |_| Some(Command::End),
    },
];

// A command is known by its name.
impl PartialEq for Spec {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Spec {}

impl Spec {
    /// The usage line: the name and its arguments.
    pub(crate) fn synopsis(&self) -> String {
        match self.args {
            "" => self.name.into(),
            args => format!("{} {args}", self.name),
        }
    }
}

/// The commands the manifest offers the owner.
pub(crate) fn specs() -> Vec<session::Command> {
    SPECS
        .iter()
        .map(|spec| session::Command {
            name: spec.name.into(),
            description: format!("{} Usage: {}.", spec.about, spec.synopsis()),
        })
        .collect()
}

impl Command {
    pub(crate) fn parse(line: &str) -> Result<Self, Refusal> {
        let mut words = Words(line);
        let name = words.word().unwrap_or_default();
        let Some(spec) = SPECS.iter().find(|spec| spec.name == name) else {
            return Err(Refusal::UnknownCommand {
                name: name.into(),
                known: SPECS.iter().map(|spec| spec.name).collect(),
            });
        };
        (spec.parse)(&mut words)
            .filter(|_| words.is_empty())
            .ok_or(Refusal::Usage(spec))
    }

    /// Whether giving the command is the owner dwelling on the piece on screen, where one that
    /// only steers the review is not.
    pub(crate) fn dwells(&self) -> bool {
        !matches!(
            self,
            Self::Begin
                | Self::Kind(_)
                | Self::Depth(_)
                | Self::Batch
                | Self::End
                | Self::Back(_)
                | Self::Bookmark(_)
                | Self::Next
                | Self::Synopsis
                | Self::Blind(_)
                | Self::SecondLook
        )
    }

    pub(crate) fn run(
        self,
        review: &mut Review,
        inner: &impl Inner,
    ) -> Result<Vec<Effect>, Refusal> {
        match self {
            Self::Begin => review.begin(inner),
            Self::Kind(kind) => review.choose(inner, kind),
            Self::Depth(depth) => Ok(review.pace(inner, depth)),
            Self::Delegate(target) => review.delegate(inner, target),
            Self::Verb(verb, finding) => {
                let entry = Entry::Finding(finding.resolve(inner)?);
                pick::perform::<Findings>(review, inner, entry, verb.word())
            }
            Self::Aside(finding, reason) => {
                review.set_aside(inner, finding.resolve(inner)?, reason)
            }
            Self::Score(finding, score) => review.rate(inner, finding.resolve(inner)?, score),
            Self::Answer(scope, answer) => {
                let (asked, answer) = place(inner, scope, answer)?;
                review.answer(inner, asked, answer)
            }
            Self::Batch => Ok(review.keep(inner)),
            Self::End => Ok(review.end(inner)),
            Self::Dig(name) => review.dig(inner, name, None),
            Self::Back(steps) => review.back(inner, steps),
            Self::Bookmark(lines) => {
                let on_screen = || Spot::read(inner).on_screen().cloned();
                let lines = lines.or_else(on_screen).ok_or(Refusal::NothingOnScreen)?;
                Ok(review.bookmark(inner, lines))
            }
            Self::Next => Ok(review.next()),
            Self::Synopsis => Ok(review.synopsis()),
            Self::Blind(switch) => Ok(review.blind(inner, switch)),
            Self::Reveal => Ok(review.reveal(inner)),
            Self::Doubt => Ok(review.doubt(inner)),
            Self::SecondLook => Ok(review.second_look(inner)),
            Self::Treat(treatment, number) => {
                let noted = Noted::find(inner, number)?;
                let line = Line::Observation(noted.clone());
                pick::exert::<Opinions>(review, inner, line, Handling(treatment, noted))
            }
        }
    }
}

/// The one question an answer is for, and the answer, or what the command lacks to know them.
fn place(inner: &impl Inner, scope: Scope, answer: Option<Text>) -> Result<(Asked, Text), Refusal> {
    let (among, waiting) = match scope {
        // A question named in full may already have an answer, which this one replaces.
        Scope::Question(finding, ordinal) => {
            let known = finding.resolve(inner)?;
            let asked = known
                .question(ordinal)
                .ok_or(findings::Refusal::NoSuchQuestion(ordinal.index()))?;
            (Among::Finding(Box::new(known)), vec![asked])
        }
        Scope::Finding(finding) => {
            let known = finding.resolve(inner)?;
            let waiting = known.unanswered();
            (Among::Finding(Box::new(known)), waiting)
        }
        Scope::Batch => {
            let every = Known::every(inner);
            (
                Among::Batch,
                every.iter().flat_map(Known::unanswered).collect(),
            )
        }
    };
    let waiting = match <[Asked; 1]>::try_from(waiting) {
        Ok([asked]) => {
            return match answer {
                Some(answer) => Ok((asked, answer)),
                None => Err(Refusal::Unplaced(Unplaced::NoAnswer(vec![asked]))),
            };
        }
        Err(waiting) => waiting,
    };
    Err(Refusal::Unplaced(match (waiting.is_empty(), answer) {
        (true, _) => Unplaced::Nothing(among),
        (false, None) => Unplaced::NoAnswer(waiting),
        (false, Some(_)) => Unplaced::Several(among, waiting),
    }))
}

/// The rest of a command line, read a word at a time.
pub(crate) struct Words<'a>(&'a str);

impl<'a> Words<'a> {
    fn word(&mut self) -> Option<&'a str> {
        let rest = self.0.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, rest) = rest.split_at(end);
        self.0 = rest;
        Some(word).filter(|word| !word.is_empty())
    }

    /// A finding's number, or its name in double quotes.
    fn finding(&mut self) -> Option<Reference> {
        let rest = self.0.trim_start();
        match rest.strip_prefix('"') {
            Some(quoted) => {
                let (name, rest) = quoted.split_once('"')?;
                self.0 = rest;
                Text::new(name).map(|name| Reference::Name(name.into()))
            }
            None => self.word()?.parse().ok().map(Reference::Number),
        }
    }

    fn number(&mut self) -> Option<u32> {
        self.word()?.parse().ok()
    }

    fn ordinal(&mut self) -> Option<Ordinal> {
        Ordinal::parse(self.word()?)
    }

    /// What an answer is for: a finding, then a question's number, each read only when it is
    /// there. A quoted text with nothing after it is the answer, not a finding's name, since a
    /// finding named alone has no answer to record.
    fn scope(&mut self) -> Scope {
        let start = self.0;
        let finding = match self.finding() {
            Some(Reference::Name(_)) if self.is_empty() => None,
            found => found,
        };
        let Some(finding) = finding else {
            self.0 = start;
            return Scope::Batch;
        };
        let after = self.0;
        match self.ordinal() {
            Some(question) => Scope::Question(finding, question),
            None => {
                self.0 = after;
                Scope::Finding(finding)
            }
        }
    }

    /// The rest as an answer, without the double quotes around it.
    fn answer(&mut self) -> Option<Text> {
        let rest = self.rest()?;
        match rest
            .as_str()
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
        {
            Some(quoted) => Text::new(quoted),
            None => Some(rest),
        }
    }

    fn rest(&mut self) -> Option<Text> {
        let rest = Text::new(self.0);
        self.0 = "";
        rest
    }

    fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Command, String> {
        Command::parse(line).map_err(|refusal| refusal.explain(crate::refusal::Reader::Owner))
    }

    fn text(raw: &str) -> Text {
        Text::new(raw).unwrap()
    }

    fn ordinal(n: u32) -> Ordinal {
        Ordinal::parse(&n.to_string()).unwrap()
    }

    fn usage(name: &str) -> Result<Command, String> {
        let spec = SPECS.iter().find(|spec| spec.name == name).unwrap();
        Err(Refusal::Usage(spec).explain(crate::refusal::Reader::Owner))
    }

    #[test]
    fn begin_takes_no_arguments() {
        assert_eq!(parse(" begin "), Ok(Command::Begin));
        assert_eq!(parse("begin now"), usage("begin"));
    }

    #[test]
    fn delegate_takes_an_optional_section() {
        assert_eq!(parse("delegate"), Ok(Command::Delegate(Target::Current)));
        assert_eq!(
            parse("delegate 2"),
            Ok(Command::Delegate(Target::Section(ordinal(2))))
        );
    }

    #[test]
    fn delegate_takes_a_part_by_the_word_and_its_number() {
        assert_eq!(
            parse("delegate part 2"),
            Ok(Command::Delegate(Target::Part(ordinal(2))))
        );
        assert_eq!(parse("delegate part"), usage("delegate"));
        assert_eq!(parse("delegate part two"), usage("delegate"));
        assert_eq!(parse("delegate part 2 3"), usage("delegate"));
    }

    #[test]
    fn delegate_counts_from_one() {
        assert_eq!(parse("delegate 0"), usage("delegate"));
        assert_eq!(parse("delegate part 0"), usage("delegate"));
        assert_eq!(parse("delegate two"), usage("delegate"));
        assert_eq!(parse("delegate 2 3"), usage("delegate"));
    }

    #[test]
    fn aside_takes_a_quoted_name_and_the_rest_as_reason() {
        assert_eq!(
            parse("aside \"the dir trait\"  not   now "),
            Ok(Command::Aside(
                Reference::Name("the dir trait".into()),
                text("not   now")
            ))
        );
    }

    #[test]
    fn aside_takes_a_number() {
        assert_eq!(
            parse("aside 3 later"),
            Ok(Command::Aside(Reference::Number(3), text("later")))
        );
    }

    #[test]
    fn a_bare_name_is_not_a_finding() {
        assert_eq!(parse("aside fold later"), usage("aside"));
    }

    #[test]
    fn an_unclosed_quote_is_not_a_finding() {
        assert_eq!(parse("aside \"fold later"), usage("aside"));
    }

    #[test]
    fn an_empty_quoted_name_is_not_a_finding() {
        assert_eq!(parse("aside \"\" later"), usage("aside"));
    }

    fn answer(scope: Scope, answer: Option<&str>) -> Result<Command, String> {
        Ok(Command::Answer(scope, answer.map(text)))
    }

    #[test]
    fn answer_takes_a_finding_a_question_and_the_answer() {
        assert_eq!(
            parse("answer \"fold\" 2 use a trait"),
            answer(
                Scope::Question(Reference::Name("fold".into()), ordinal(2)),
                Some("use a trait")
            )
        );
        assert_eq!(
            parse("answer 1 1 Yes, keep it and check it"),
            answer(
                Scope::Question(Reference::Number(1), ordinal(1)),
                Some("Yes, keep it and check it")
            )
        );
    }

    #[test]
    fn answer_reads_the_question_and_the_finding_only_when_they_are_there() {
        assert_eq!(
            parse("answer 1 Yes, keep it"),
            answer(Scope::Finding(Reference::Number(1)), Some("Yes, keep it"))
        );
        assert_eq!(
            parse("answer \"fold\" yes"),
            answer(Scope::Finding(Reference::Name("fold".into())), Some("yes"))
        );
        assert_eq!(
            parse("answer I think the field should remain and checked"),
            answer(
                Scope::Batch,
                Some("I think the field should remain and checked")
            )
        );
    }

    #[test]
    fn a_quoted_answer_loses_its_quotes() {
        assert_eq!(
            parse("answer 1 \"I think the field should remain and checked\""),
            answer(
                Scope::Finding(Reference::Number(1)),
                Some("I think the field should remain and checked")
            )
        );
        assert_eq!(
            parse("answer \"fold\" 2 \"use a trait\""),
            answer(
                Scope::Question(Reference::Name("fold".into()), ordinal(2)),
                Some("use a trait")
            )
        );
    }

    #[test]
    fn a_quoted_text_alone_is_the_answer_not_a_finding() {
        assert_eq!(
            parse("answer \"keep it\""),
            answer(Scope::Batch, Some("keep it"))
        );
    }

    #[test]
    fn answer_without_an_answer_parses_for_the_refusal_to_list_the_questions() {
        assert_eq!(parse("answer"), answer(Scope::Batch, None));
        assert_eq!(
            parse("answer 1"),
            answer(Scope::Finding(Reference::Number(1)), None)
        );
        assert_eq!(
            parse("answer 1 2"),
            answer(Scope::Question(Reference::Number(1), ordinal(2)), None)
        );
        assert_eq!(parse("answer \"\""), answer(Scope::Batch, None));
    }

    #[test]
    fn the_drafted_line_names_the_finding_by_number_even_with_a_quote_in_its_name() {
        let known = crate::fake::Fake::walking().with(
            crate::fake::sketch(3, "the \"fold\"")
                .question("a", None)
                .question("b", None),
        );
        let asked = Reference::Number(3).resolve(&known).unwrap().asked();
        assert_eq!(line(&asked[1]), "answer 3 2 ");
        assert_eq!(
            parse(&format!("{}keep it", line(&asked[1]))),
            answer(
                Scope::Question(Reference::Number(3), ordinal(2)),
                Some("keep it")
            )
        );
    }

    #[test]
    fn usage_says_the_arguments_and_what_the_command_does() {
        assert_eq!(
            usage("aside"),
            Err(
                "Usage: aside <finding> <reason...>. Sets a finding aside with the reason; a \
                 finding is its number or its name in double quotes."
                    .into()
            )
        );
        assert!(
            specs()[7]
                .description
                .ends_with("Usage: answer [<finding> [<question>]] <answer...>.")
        );
    }

    #[test]
    fn an_empty_line_asks_for_a_command() {
        assert_eq!(
            parse("  "),
            Err(
                "Type a command. The commands are begin, delegate, adopt, reopen, remove, aside, score, answer, \
                 batch, dismiss, restore, kind, skim, standard, thorough, dig, back, \
                 bookmark, next, synopsis, blind, reveal, challenge, second-look, end."
                    .into()
            )
        );
    }

    #[test]
    fn adopt_and_reopen_take_a_finding_and_nothing_else() {
        assert_eq!(
            parse("adopt \"the fold\""),
            Ok(Command::Verb(
                FindingVerb::Adopt,
                Reference::Name("the fold".into())
            ))
        );
        assert_eq!(
            parse("reopen 2"),
            Ok(Command::Verb(FindingVerb::Reopen, Reference::Number(2)))
        );
        assert_eq!(parse("adopt"), usage("adopt"));
        assert_eq!(parse("adopt 1 now"), usage("adopt"));
        assert_eq!(parse("reopen fold"), usage("reopen"));
    }

    #[test]
    fn score_takes_a_finding_and_a_digit_from_one_to_five() {
        assert_eq!(
            parse("score 2 5"),
            Ok(Command::Score(Reference::Number(2), Score::MustFix))
        );
        assert_eq!(
            parse("score \"the fold\" 1"),
            Ok(Command::Score(
                Reference::Name("the fold".into()),
                Score::Optional
            ))
        );
        for wrong in [
            "score",
            "score 2",
            "score 2 0",
            "score 2 6",
            "score 2 5 now",
        ] {
            assert_eq!(parse(wrong), usage("score"), "{wrong}");
        }
    }

    #[test]
    fn manifest_describes_each_command_with_its_usage() {
        let described: Vec<(String, String)> = specs()
            .into_iter()
            .map(|command| (command.name, command.description))
            .collect();
        assert_eq!(
            described[0],
            (
                "begin".into(),
                "Accepts the plan and starts the walk. Usage: begin.".into()
            )
        );
        assert_eq!(
            described
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            [
                "begin",
                "delegate",
                "adopt",
                "reopen",
                "remove",
                "aside",
                "score",
                "answer",
                "batch",
                "dismiss",
                "restore",
                "kind",
                "skim",
                "standard",
                "thorough",
                "dig",
                "back",
                "bookmark",
                "next",
                "synopsis",
                "blind",
                "reveal",
                "challenge",
                "second-look",
                "end"
            ]
        );
        assert_eq!(
            described[2].1,
            "Adopts a finding whose questions are answered and whose premises hold; a finding is \
             its number or its name in double quotes. Usage: adopt <finding>."
        );
    }

    #[test]
    fn batch_alone_keeps_the_document_and_with_a_number_confirms_an_observation() {
        assert_eq!(parse("end"), Ok(Command::End));
        assert_eq!(parse("end now"), usage("end"));
        assert_eq!(parse("batch"), Ok(Command::Batch));
        assert_eq!(parse(" batch  "), Ok(Command::Batch));
        assert_eq!(parse("batch 3"), Ok(Command::Treat(Treatment::Batch, 3)));
        assert_eq!(parse("batch three"), usage("batch"));
        assert_eq!(parse("batch 3 4"), usage("batch"));
    }

    #[test]
    fn dismiss_takes_an_observation_and_an_optional_reason() {
        assert_eq!(
            parse("dismiss 4 we wrap at 100"),
            Ok(Command::Treat(
                Treatment::Dismiss(Some(text("we wrap at 100"))),
                4
            ))
        );
        assert_eq!(
            parse("dismiss 4"),
            Ok(Command::Treat(Treatment::Dismiss(None), 4))
        );
        assert_eq!(parse("dismiss"), usage("dismiss"));
        assert_eq!(parse("dismiss \"the fold\" no"), usage("dismiss"));
    }

    #[test]
    fn dig_takes_a_name_of_any_number_of_words() {
        assert_eq!(
            parse("dig Ledger::apply"),
            Ok(Command::Dig(text("Ledger::apply")))
        );
        assert_eq!(
            parse("dig the fold here"),
            Ok(Command::Dig(text("the fold here")))
        );
        assert_eq!(parse("dig"), usage("dig"));
    }

    #[test]
    fn bookmark_takes_a_line_or_lines_of_a_file_or_nothing() {
        let span = |first, last| {
            Some(Span {
                path: "src/a.rs".into(),
                first,
                last,
            })
        };
        assert_eq!(parse("bookmark"), Ok(Command::Bookmark(None)));
        assert_eq!(
            parse("bookmark src/a.rs:12"),
            Ok(Command::Bookmark(span(12, 12)))
        );
        assert_eq!(
            parse("bookmark src/a.rs:12-20"),
            Ok(Command::Bookmark(span(12, 20)))
        );
        assert_eq!(parse("bookmark src/a.rs"), usage("bookmark"));
        assert_eq!(parse("bookmark src/a.rs:9-3"), usage("bookmark"));
        assert_eq!(parse("next"), Ok(Command::Next));
        assert_eq!(parse("synopsis"), Ok(Command::Synopsis));
    }

    #[test]
    fn back_goes_one_step_or_all_the_way() {
        assert_eq!(parse("back"), Ok(Command::Back(Steps::One)));
        assert_eq!(parse("back all"), Ok(Command::Back(Steps::All)));
        assert_eq!(parse("back 2"), usage("back"));
    }

    #[test]
    fn restore_takes_an_observation_and_nothing_else() {
        assert_eq!(
            parse("restore 2"),
            Ok(Command::Treat(Treatment::Restore, 2))
        );
        assert_eq!(parse("restore"), usage("restore"));
        assert_eq!(parse("restore 2 now"), usage("restore"));
    }

    #[test]
    fn the_batch_command_says_both_of_its_uses() {
        assert_eq!(
            usage("batch"),
            Err(
                "Usage: batch [<observation>]. Without an observation, keeps the batch with the \
                 session as a document; with the number of a recommendation or a comment fix in the feedback box, \
                 confirms it for the batch, and the agent records it as a finding."
                    .into()
            )
        );
    }
}
