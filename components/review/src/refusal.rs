use crate::bindings::quack::batch::findings;
use crate::bindings::quack::change::pulls;
use crate::bindings::quack::feedback::reads::{self, Kind, Observation, State};
use crate::bindings::quack::walk::walker::{self, Stage};
use crate::bindings::quack::workspace::files::Failure;
use crate::bindings::quack::workspace::forge;
use crate::bindings::quack::workspace::history;
use crate::bindings::quack::workspace::search;
use crate::change::Baseless;
use crate::command::{self, Spec};
use crate::depth::Depth;
use crate::kind;
use crate::text::{Asked, Closing, Known, Ordinal, Reference};
use crate::view;

/// Why a tool call or an owner action was turned away.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Walk(walker::Refusal),
    Batch(findings::Refusal),
    Feedback(reads::Refusal),
    History(history::Refusal),
    Pull(pulls::Refusal),
    /// The file at this path could not be read for the agent.
    Unread(String, Failure),
    /// The file or directory at this path could not be searched.
    Unsearched(String, search::Refusal),
    UnknownTool {
        name: String,
        known: Vec<&'static str>,
    },
    /// The arguments are not JSON.
    Malformed {
        tool: &'static str,
        problem: String,
    },
    /// The arguments are JSON that does not fit the tool's schema.
    Arguments {
        tool: &'static str,
        problem: String,
    },
    NoFinding(Reference),
    /// `feedback` while no piece of the walk is on screen, in this stage.
    NoPiece(Stage),
    /// `delegate` without a number while no section is current.
    NoCurrentSection,
    UnknownCommand {
        name: String,
        known: Vec<&'static str>,
    },
    Usage(&'static Spec),
    EmptyRemark,
    /// This observation rewrites a comment but does not give the new comment.
    Unworded(Ordinal),
    /// This observation gives a new comment but is not a rewrite.
    Misworded(Ordinal),
    /// The owner asked for a bookmark and has none.
    NoBookmarks,
    /// The owner bookmarked what is on screen, and no code is.
    NothingOnScreen,
    NoPane(String),
    NoItem {
        pane: &'static str,
        item: String,
    },
    NotOffered {
        verb: String,
        offered: Vec<&'static str>,
    },
    /// The answer command could not tell which question to answer, or with what.
    Unplaced(Unplaced),
    /// The kind of review was asked to change after the walk started; carries the kind it is.
    KindFixed(kind::Kind),
    /// A plan that counts more places than the review's depth has room for.
    OverDepth {
        depth: Depth,
        counted: u32,
    },
    /// A plan that neither names nor counts the places of the file at this path.
    NoPlaces(String),
    /// A plan held to a depth that only counts the places of the file at this path.
    Unpicked {
        depth: Depth,
        path: String,
    },
    /// The plan's change is compared with something it cannot be.
    Base(Baseless),
    /// A finding of a PR review without the comment its author is to read.
    NoComment,
}

/// What kept the answer command from recording an answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unplaced {
    /// No answer was typed; carries the questions it could be for.
    NoAnswer(Vec<Asked>),
    /// More than one question waits where the command looked; carries them.
    Several(Among, Vec<Asked>),
    /// No question waits where the command looked.
    Nothing(Among),
}

/// Where the answer command looked for the question: across the batch or in one finding.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Among {
    Batch,
    Finding(Box<Known>),
}

/// Who reads the refusal: the agent gets tool results, the owner gets action errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reader {
    Agent,
    Owner,
}

impl From<walker::Refusal> for Refusal {
    fn from(refusal: walker::Refusal) -> Self {
        Self::Walk(refusal)
    }
}

impl From<findings::Refusal> for Refusal {
    fn from(refusal: findings::Refusal) -> Self {
        Self::Batch(refusal)
    }
}

impl From<reads::Refusal> for Refusal {
    fn from(refusal: reads::Refusal) -> Self {
        Self::Feedback(refusal)
    }
}

impl From<history::Refusal> for Refusal {
    fn from(refusal: history::Refusal) -> Self {
        Self::History(refusal)
    }
}

impl From<Baseless> for Refusal {
    fn from(baseless: Baseless) -> Self {
        Self::Base(baseless)
    }
}

impl From<pulls::Refusal> for Refusal {
    fn from(refusal: pulls::Refusal) -> Self {
        Self::Pull(refusal)
    }
}

impl Refusal {
    pub(crate) fn explain(self, reader: Reader) -> String {
        match self {
            Self::Walk(refusal) => walk(refusal, reader),
            Self::Batch(refusal) => batch(refusal, reader),
            Self::Feedback(refusal) => feedback(refusal, reader),
            Self::History(refusal) => git(refusal),
            Self::Pull(refusal) => pull(refusal),
            Self::Unread(path, failure) => unread(&path, failure),
            Self::Unsearched(path, refusal) => unsearched(&path, refusal),
            Self::Base(baseless) => base(baseless),
            Self::UnknownTool { name, known } => format!(
                "There is no review tool named \"{name}\". The review tools are {}.",
                known.join(", ")
            ),
            Self::Malformed { tool, problem } => format!(
                "The arguments to {tool} are not valid JSON ({problem}). \
                 Send one JSON object that matches the tool's schema."
            ),
            Self::Arguments { tool, problem } => format!(
                "The arguments to {tool} do not fit its schema: {} \
                 Call {tool} again with each field as its schema describes it.",
                Closing(&problem)
            ),
            Self::NoFinding(reference) => no_finding(reference, reader),
            Self::NoPiece(Stage::Planning) => "The walk has not begun, so no piece is on screen \
                                               to give a read of. Give your read of each piece \
                                               once the owner accepts the plan and you show it."
                .into(),
            Self::NoPiece(Stage::Walking) => "No piece of the walk is on screen yet. Call show \
                                              to put the piece in front of the owner first, \
                                              then give your read of it with feedback."
                .into(),
            Self::NoPiece(Stage::Finished) => "The walk has finished, so no piece is on screen \
                                               to give a read of. A reference is not a piece of \
                                               the walk and gets no read."
                .into(),
            Self::NoCurrentSection => "No section is current, so name what to delegate: a \
                                       section by its number, as in delegate 2, or a part, as \
                                       in delegate part 1."
                .into(),
            Self::UnknownCommand { name, known } if name.is_empty() => {
                format!("Type a command. The commands are {}.", known.join(", "))
            }
            Self::UnknownCommand { name, known } => format!(
                "There is no command \"{name}\". The commands are {}.",
                known.join(", ")
            ),
            Self::Usage(spec) => format!("Usage: {}. {}", spec.synopsis(), spec.about),
            Self::EmptyRemark => "There is nothing to send: the remark is empty.".into(),
            Self::Unworded(ordinal) => format!(
                "Observation {ordinal} of your read is a rewrite without the new comment. Write \
                 the comment as it should read in \"reword\", and call feedback again."
            ),
            Self::Misworded(ordinal) => format!(
                "Observation {ordinal} of your read gives \"reword\", which only a rewrite has. \
                 Make its kind rewrite or leave \"reword\" out, and call feedback again."
            ),
            Self::NothingOnScreen => {
                "No code is on screen to bookmark: name the lines, as /bookmark src/a.rs:12.".into()
            }
            Self::NoBookmarks => {
                "You have no bookmarks yet: C-x ' on a line of code sets one.".into()
            }
            Self::KindFixed(kind) => format!(
                "This is {} and stays one: the kind is settled once the walk starts.",
                kind.a()
            ),
            Self::OverDepth { depth, counted } => format!(
                "This is {}, whose plan has room for {} places in all, and this one counts \
                 {counted}. Keep the places that decide the rest, name what you drop in left_out \
                 with the reason, and propose the plan again. Only the owner makes the review \
                 deeper.",
                depth.a(),
                depth.cap().unwrap_or(counted)
            ),
            Self::NoPlaces(path) => format!(
                "The plan names no place in {path}. Give in places each place of it you picked \
                 for the owner, or name the file in left_out with the reason."
            ),
            Self::Unpicked { depth, path } => format!(
                "This is {}, so the plan names the places it stops at and why each deserves \
                 the owner's attention, and it only counts those of {path}. Give them in \
                 places, each with its lines, what is there, why, and its weight.",
                depth.a()
            ),
            Self::NoComment => {
                "This is a PR review, so the finding needs a comment: the words the \
                                change's author will read on these lines. Give it in comment and \
                                send the finding again."
                    .into()
            }
            Self::NoPane(pane) => format!("There is no pane \"{pane}\" with items to pick."),
            Self::NoItem { pane, item } => {
                format!("The {pane} pane has no item \"{item}\".")
            }
            Self::NotOffered { verb, offered } if offered.is_empty() => {
                format!("That item does not offer \"{verb}\"; it offers nothing now.")
            }
            Self::NotOffered { verb, offered } => format!(
                "That item does not offer \"{verb}\" now; it offers {}.",
                offered.join(", ")
            ),
            Self::Unplaced(unplaced) => unplaced.explain(),
        }
    }
}

impl Unplaced {
    fn explain(self) -> String {
        match self {
            Self::NoAnswer(waiting) => match waiting.as_slice() {
                [asked] => format!(
                    "Type the answer after the question: {}followed by your answer.",
                    command::line(asked)
                ),
                _ => format!(
                    "Type the answer too. These questions are waiting for one; type the line for \
                     one of them followed by your answer.\n{}",
                    candidates(&waiting)
                ),
            },
            Self::Several(Among::Batch, waiting) => format!(
                "More than one question is waiting for an answer, so say which one this answers: \
                 type the line for it followed by your answer.\n{}",
                candidates(&waiting)
            ),
            Self::Several(Among::Finding(known), waiting) => format!(
                "{} has more than one question waiting for an answer, so say which one this \
                 answers: type the line for it followed by your answer.\n{}",
                titled(&known),
                candidates(&waiting)
            ),
            Self::Nothing(Among::Batch) => "No question in the batch is waiting for an answer. \
                                            To change an answer, name the finding and the \
                                            question, as in answer 1 2 followed by the new answer."
                .into(),
            Self::Nothing(Among::Finding(known)) if known.finding().questions.is_empty() => {
                format!("{} has no questions.", titled(&known))
            }
            Self::Nothing(Among::Finding(known)) => format!(
                "{} has no question waiting for an answer. To change an answer, name the \
                 question too, as in {}followed by the new answer.",
                titled(&known),
                known.asked().first().map(command::line).unwrap_or_default()
            ),
        }
    }
}

/// A finding as a sentence names it: "Finding 1, \"the fold\",".
fn titled(known: &Known) -> String {
    format!("Finding {}, \"{}\",", known.number(), known.name())
}

/// Each question with the line that answers it, one per line.
fn candidates(waiting: &[Asked]) -> String {
    waiting
        .iter()
        .map(|asked| {
            format!(
                "{} asks \"{}\": type {}followed by your answer.",
                titled(asked.known()),
                asked.ask(),
                command::line(asked)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn walk(refusal: walker::Refusal, reader: Reader) -> String {
    use walker::Refusal as R;
    match (refusal, reader) {
        (R::WrongStage(Stage::Planning), _) => {
            "The walk has not begun: the owner has not accepted a plan. If you have not \
             proposed one, call propose_plan; otherwise stop and wait for the owner to accept it."
                .into()
        }
        (R::WrongStage(Stage::Walking), Reader::Agent) => {
            "The owner has accepted the plan and the walk is under way, so the plan can no \
             longer change. Carry on with the current section."
                .into()
        }
        (R::WrongStage(Stage::Walking), Reader::Owner) => {
            "The plan is already accepted and the walk is under way.".into()
        }
        (R::WrongStage(Stage::Finished), Reader::Agent) => {
            "The walk has finished: every section is walked or delegated, so nothing is left \
             to show, skip or close. Record any findings still to record, or answer the owner."
                .into()
        }
        (R::WrongStage(Stage::Finished), Reader::Owner) => {
            "The walk has finished: every section is walked or delegated.".into()
        }
        (R::EmptyPlan, Reader::Agent) => {
            "The plan has no parts. Call propose_plan with at least one part, each with at least \
             one file in its sections."
                .into()
        }
        (R::EmptyPlan, Reader::Owner) => {
            "There is no plan yet. Wait for the agent to propose one.".into()
        }
        (R::BlankSynopsis, _) => {
            "The plan has no synopsis. Write in synopsis the big picture a reader needs before \
             the parts: the main things and what each is for, how they fit together, the terms \
             the walk will use, and where each part sits in that picture; then propose the plan \
             again."
                .into()
        }
        (R::Untitled(index), _) => format!(
            "Part {} of the plan has no title. Give every part a short title of a few words and \
             propose the plan again.",
            Ordinal::of(index)
        ),
        (R::Unexplained(title), _) => format!(
            "The part \"{title}\" does not say what it is about. Give it one sentence in about \
             and propose the plan again."
        ),
        (R::EmptyPart(title), _) => format!(
            "The part \"{title}\" has no files. Give it the files that carry it, or fold it into \
             another part, and propose the plan again."
        ),
        (R::RepeatedTitle(title), _) => format!(
            "Two parts are titled \"{title}\". Give each part its own title and propose the plan \
             again."
        ),
        (R::Repeated(path), _) => format!(
            "The plan names {path} twice. List each file once, in the one part that carries it, \
             and propose the plan again."
        ),
        (R::UnnamedOmission(index), _) => format!(
            "Entry {} of left_out names nothing. Say in what which file or group of files is \
             left out, and propose the plan again.",
            Ordinal::of(index)
        ),
        (R::UnexplainedOmission(what), _) => format!(
            "The left-out entry \"{what}\" gives no reason. Say in why, in a few words, why the \
             walk leaves it out, and propose the plan again."
        ),
        (R::Unreadable(obstacle), _) => format!(
            "{} Check the path with Glob and propose the plan again; paths are relative to \
             the workspace root.",
            failure(&obstacle.path, obstacle.failure)
        ),
        (R::UnreadableReference(obstacle), _) => match obstacle.failure {
            Failure::OutOfRange(0) => format!(
                "The file {} is empty, so it has no lines to show.",
                obstacle.path
            ),
            failed => format!(
                "{} Check the path with Glob and refer to it again; paths are relative to the \
                 workspace root.",
                failure(&obstacle.path, failed)
            ),
        },
        (R::OffSection(current), _) => format!(
            "Those lines are not in the current section, which is {current}. Show or skip \
             lines of {current}, or finish it with next_section first. To show these lines \
             without walking them, use refer."
        ),
        (R::OutOfRange(0), _) => {
            "A file in the plan is empty. Leave empty files out of the plan and propose it again."
                .into()
        }
        (R::OutOfRange(lines), _) => format!(
            "Those lines are not in the file, which has {lines} lines. Give first and last \
             between 1 and {lines}, with first not after last."
        ),
        (R::TooLong(most), _) => format!(
            "That piece is too long: a piece may span at most {most} lines. Show one function \
             or one type, and name plumbing with skip."
        ),
        (R::NoSuchSection(index), _) => format!(
            "Section {} is not in the plan or is already walked or delegated. Pick a section \
             that is pending or current.",
            Ordinal::of(index)
        ),
        (R::NoSuchPart(index), _) => format!(
            "Part {} is not in the plan or has no file left to walk. Pick a part with a file \
             that is pending or current.",
            Ordinal::of(index)
        ),
        (R::NothingDug, Reader::Owner) => {
            "There is nothing to go back from: the code pane shows the walk's own piece.".into()
        }
        (R::NothingDug, Reader::Agent) => {
            "No reference is on screen, so there is nothing to go back from.".into()
        }
        (R::NothingShown, _) => {
            "Nothing in this section has been shown or skipped yet. Show its first piece, or \
             skip its lines as plumbing, before calling next_section."
                .into()
        }
    }
}

fn failure(path: &str, failure: Failure) -> String {
    match failure {
        Failure::Missing => format!("The file {path} does not exist in the workspace."),
        Failure::OutsideWorkspace => format!("The file {path} lies outside the workspace."),
        Failure::Kept => format!("The owner keeps the file {path} from you."),
        Failure::Refused => {
            format!("The owner has not let you have {path}; a call of Read on it asks them to.")
        }
        Failure::NotText => format!("The file {path} is not a text file."),
        Failure::Unreadable => format!("The file {path} could not be read."),
        Failure::OutOfRange(lines) => {
            format!("The file {path} could not be measured; it has {lines} lines.")
        }
    }
}

/// What a reading tool says of a path it could not have, once the owner was asked if they were
/// to be.
fn unread(path: &str, failed: Failure) -> String {
    match failed {
        Failure::Missing => format!("There is nothing at {path}. Look for it with Glob."),
        Failure::OutsideWorkspace => format!(
            "{path} is outside the workspace, where the owner lets you read nothing. Say so if \
             the review needs it, and go on."
        ),
        Failure::Kept => format!(
            "The owner keeps {path} from you, by its name. Do not look for what it holds \
             another way; if the review needs it, ask them."
        ),
        Failure::Refused => format!(
            "The owner did not let you have {path}. Go on without it, and do not ask for it \
             again unless they bring it up."
        ),
        Failure::OutOfRange(lines) => {
            format!("The file {path} has {lines} lines; read from a line in it.")
        }
        Failure::Unreadable => {
            format!("{path} could not be read. If it is a directory, list it with Glob.")
        }
        Failure::NotText => failure(path, failed),
    }
}

fn unsearched(path: &str, refusal: search::Refusal) -> String {
    match refusal {
        search::Refusal::Unreachable(failed) => unread(path, failed),
        search::Refusal::Malformed(why) => why,
        search::Refusal::TooSlow(seconds) => format!(
            "The search ran longer than {seconds} seconds and was stopped. Narrow it with a \
             path, a glob or a type."
        ),
    }
}

fn git(refusal: history::Refusal) -> String {
    use history::Refusal as R;
    match refusal {
        R::NotARepository => "The workspace is not in a git repository, so it has no history to \
                              read. Say so to the owner, and review the files they named \
                              directly with Read, Grep and Glob."
            .into(),
        R::NotAllowed(why) => format!(
            "The git tool refused it: {} The tool only reads; the owner makes any change to \
             the repository themselves.",
            Closing(&why)
        ),
        R::Failed(message) => format!(
            "The git command failed, and git said: {} Check the revisions and paths in it \
             and try again.",
            Closing(&message)
        ),
        R::NoGit => "No git program is installed where the review runs, so the history cannot \
                     be read. Say so to the owner, and review the files directly with Read, Grep \
                     and Glob."
            .into(),
        R::TooSlow(seconds) => format!(
            "The git command ran longer than {seconds} seconds and was stopped. Narrow it: name \
             a path, give a smaller range, or limit the count with -n."
        ),
    }
}

fn base(baseless: Baseless) -> String {
    match baseless {
        Baseless::NotOne(name) => format!(
            "compared_with takes one branch, tag or commit, the one the change started from, and \
             \"{name}\" is not one. For main...HEAD give main, for a single commit that is \
             checked out give HEAD~1, and for uncommitted work give HEAD; then propose the plan \
             again."
        ),
        Baseless::Unrelated(name) => format!(
            "{name} and what is checked out share no history, so the change cannot be compared \
             with it. Give the branch, tag or commit the change started from, or leave \
             compared_with out, and propose the plan again."
        ),
    }
}

fn pull(refusal: pulls::Refusal) -> String {
    use forge::Failure as F;
    use pulls::Refusal as R;
    match refusal {
        R::Unreadable(reference) => format!(
            "\"{reference}\" does not name a pull request. Give its number, as 12 or #12, its \
             repository and number, as owner/name#12, or its address on GitHub; when the owner \
             did not say which pull request, ask them."
        ),
        R::Unexpected(what) => format!(
            "{} Say so to the owner; the pull request was not opened.",
            Closing(&what)
        ),
        R::Forge(F::NotARepository) => "The workspace is not in a git repository, so a pull \
                                        request's code cannot be brought into it. Say so to the \
                                        owner: a pull request is reviewed from a clone of its \
                                        repository."
            .into(),
        R::Forge(F::NoClient(program)) => format!(
            "The program {program}, which reaches GitHub with the owner's sign-in, is not \
             installed where the review runs. Say so to the owner: they install GitHub's \
             command-line client and sign in with gh auth login."
        ),
        R::Forge(F::NotAllowed(why)) => format!(
            "The host refused to open the pull request: {} Say so to the owner.",
            Closing(&why)
        ),
        R::Forge(F::Failed(message)) => format!(
            "The pull request could not be opened; GitHub or git said: {} When it says the pull \
             request was not found, check its number and repository with the owner; when it \
             speaks of signing in, the owner runs gh auth login.",
            Closing(&message)
        ),
        R::Forge(F::TooSlow(seconds)) => format!(
            "Opening the pull request took longer than {seconds} seconds and was stopped. Try \
             once more, and say so to the owner if it is stopped again."
        ),
    }
}

fn batch(refusal: findings::Refusal, reader: Reader) -> String {
    use findings::Refusal as R;
    match refusal {
        R::Unknown(number) => no_finding(Reference::Number(number), reader),
        R::NameTaken(number) => format!(
            "Finding {number} already has this name. Choose another name, or call \
             amend_finding to change that finding instead."
        ),
        R::Blank(field) => format!("The {field} is blank. Write it out in full."),
        R::NoSuchPremise(index) => format!(
            "That finding has no premise {}. Premises are counted from 1 in the order they \
             were listed.",
            Ordinal::of(index)
        ),
        R::NoSuchQuestion(index) => format!(
            "That finding has no question {}. Questions are counted from 1 in the order they \
             were listed.",
            Ordinal::of(index)
        ),
        R::Undecided(asks) => {
            let how = match (reader, asks.len()) {
                (Reader::Owner, 1) => {
                    "Select the question under the finding in the batch box and press RET to \
                     answer it, or use the answer command."
                }
                (Reader::Owner, _) => {
                    "Select each question under the finding in the batch box and press RET to \
                     answer it, or use the answer command."
                }
                (Reader::Agent, _) => {
                    "The owner answers each question on its own row in the batch box."
                }
            };
            let unanswered = match asks.len() {
                1 => "a question is",
                _ => "questions are",
            };
            format!(
                "It cannot be adopted while {unanswered} unanswered: {}. {how}",
                quoted(&asks)
            )
        }
        R::PremiseFails(claims) => format!(
            "It cannot be adopted while a premise fails: {}. Ask the agent to amend the \
             finding, or set it aside.",
            quoted(&claims)
        ),
    }
}

fn feedback(refusal: reads::Refusal, reader: Reader) -> String {
    use reads::Refusal as R;
    match refusal {
        R::Unknown(number) => match reader {
            Reader::Agent => format!(
                "There is no observation {number}. Call where_we_are to see your reads and the \
                 numbers of their observations."
            ),
            Reader::Owner => format!(
                "There is no observation {number}. Name an observation by the number it has in \
                 the feedback box."
            ),
        },
        R::BlankOverall => "The overall read is blank. Say in one plain sentence what you make \
                            of the piece as a whole, and call feedback again."
            .into(),
        R::BlankPoint(index) => format!(
            "Observation {} of your read is blank. Say each observation in one plain sentence, \
             and call feedback again.",
            Ordinal::of(index)
        ),
        R::Stray(stray) => format!(
            "Observation {} of your read is about lines that are not in the file, which has {} \
             lines. Give first and last between 1 and {}, with first not after last, and call \
             feedback again.",
            Ordinal::of(stray.point),
            stray.lines,
            stray.lines
        ),
        R::Unconfirmable(observation) => match (&observation.kind, &observation.state) {
            (Kind::Recommendation | Kind::CommentFix, State::Dismissed(_)) => format!(
                "{} Restore it first, and then confirm it.",
                stands(&observation)
            ),
            (Kind::Recommendation | Kind::CommentFix, _) => format!(
                "{} Only a standing {} can be confirmed.",
                stands(&observation),
                view::kind(observation.kind)
            ),
            (kind, _) => format!(
                "Observation {} is {}, not a recommendation, so it cannot go to the batch.",
                observation.number,
                view::a(*kind)
            ),
        },
        R::Undismissable(observation) => match observation.state {
            State::Recorded(finding) => format!(
                "Observation {} is recorded as finding {finding}, so it cannot be dismissed. Set \
                 the finding aside in the batch box instead.",
                observation.number
            ),
            _ => format!("{} There is nothing to dismiss.", stands(&observation)),
        },
        R::Unrestorable(observation) => format!(
            "{} Only a dismissed observation can be restored.",
            stands(&observation)
        ),
        R::Unconfirmed(observation) => match (&observation.kind, &observation.state) {
            (Kind::Recommendation | Kind::CommentFix, State::Standing) => format!(
                "Observation {} is {} the owner has not confirmed, so no finding \
                 comes from it yet. Leave it in your read; you will be told if the owner \
                 confirms it.",
                observation.number,
                view::a(observation.kind)
            ),
            (Kind::Recommendation | Kind::CommentFix, State::Recorded(finding)) => format!(
                "Observation {} is already recorded as finding {finding}. To change that \
                 finding, call amend_finding.",
                observation.number
            ),
            (Kind::Recommendation | Kind::CommentFix, State::Dismissed(_)) => format!(
                "The owner dismissed observation {}, so no finding comes from it. Take the \
                 dismissal as guidance and go on.",
                observation.number
            ),
            (Kind::Recommendation | Kind::CommentFix, State::Confirmed) => stands(&observation),
            (kind, _) => format!(
                "Observation {} is {}, not a recommendation, so no finding comes from it. A \
                 suggestion of the owner's is recorded without naming an observation.",
                observation.number,
                view::a(*kind)
            ),
        },
    }
}

/// Where an observation stands, as one sentence: "Observation 4, a nit, is dismissed."
fn stands(observation: &Observation) -> String {
    format!(
        "Observation {}, {}, {}.",
        observation.number,
        view::a(observation.kind),
        view::state(&observation.state)
    )
}

fn no_finding(reference: Reference, reader: Reader) -> String {
    let missing = match reference {
        Reference::Number(number) => format!("There is no finding {number}."),
        Reference::Name(name) => format!("No finding is named \"{name}\"."),
    };
    match reader {
        Reader::Agent => format!("{missing} Call where_we_are to see the names in the batch."),
        Reader::Owner => {
            format!("{missing} Name a finding by its number or by its name in quotes.")
        }
    }
}

fn quoted(texts: &[String]) -> String {
    texts
        .iter()
        .map(|text| format!("\"{text}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::quack::walk::walker::Obstacle;
    use crate::fake::{Fake, sketch};

    /// One of every refusal either inner contract can give, and of the review's own.
    fn every() -> Vec<Refusal> {
        let walk = [
            walker::Refusal::WrongStage(Stage::Planning),
            walker::Refusal::WrongStage(Stage::Walking),
            walker::Refusal::WrongStage(Stage::Finished),
            walker::Refusal::EmptyPlan,
            walker::Refusal::BlankSynopsis,
            walker::Refusal::Untitled(1),
            walker::Refusal::Unexplained("the contract".into()),
            walker::Refusal::EmptyPart("the contract".into()),
            walker::Refusal::RepeatedTitle("the contract".into()),
            walker::Refusal::Repeated("a.rs".into()),
            walker::Refusal::UnnamedOmission(0),
            walker::Refusal::UnexplainedOmission("Cargo.lock".into()),
            walker::Refusal::NoSuchPart(2),
            walker::Refusal::OffSection("a.rs".into()),
            walker::Refusal::OutOfRange(0),
            walker::Refusal::OutOfRange(100),
            walker::Refusal::TooLong(80),
            walker::Refusal::NoSuchSection(2),
            walker::Refusal::NothingShown,
            walker::Refusal::NothingDug,
        ]
        .into_iter()
        .chain(
            [
                Failure::Missing,
                Failure::OutsideWorkspace,
                Failure::Kept,
                Failure::Refused,
                Failure::NotText,
                Failure::Unreadable,
                Failure::OutOfRange(3),
            ]
            .into_iter()
            .chain([Failure::OutOfRange(0)])
            .flat_map(|failure| {
                let obstacle = Obstacle {
                    path: "z.rs".into(),
                    failure,
                };
                [
                    walker::Refusal::Unreadable(obstacle.clone()),
                    walker::Refusal::UnreadableReference(obstacle),
                ]
            }),
        )
        .map(Refusal::Walk);
        let batch = [
            findings::Refusal::Unknown(4),
            findings::Refusal::NameTaken(1),
            findings::Refusal::Blank("rule".into()),
            findings::Refusal::NoSuchPremise(2),
            findings::Refusal::NoSuchQuestion(2),
            findings::Refusal::Undecided(vec!["a trait?".into()]),
            findings::Refusal::Undecided(vec!["a trait?".into(), "rename it?".into()]),
            findings::Refusal::PremiseFails(vec!["ten callers".into()]),
        ]
        .map(Refusal::Batch);
        let fake = Fake::walking()
            .with(
                sketch(1, "the fold")
                    .question("a trait?", None)
                    .question("rename?", None),
            )
            .with(sketch(2, "echo"));
        let (fold, echo) = (
            Reference::Number(1).resolve(&fake).unwrap(),
            Reference::Number(2).resolve(&fake).unwrap(),
        );
        let unplaced = [
            Unplaced::NoAnswer(fold.asked()[..1].to_vec()),
            Unplaced::NoAnswer(fold.asked()),
            Unplaced::Several(Among::Batch, fold.asked()),
            Unplaced::Several(Among::Finding(Box::new(fold.clone())), fold.asked()),
            Unplaced::Nothing(Among::Batch),
            Unplaced::Nothing(Among::Finding(Box::new(fold))),
            Unplaced::Nothing(Among::Finding(Box::new(echo))),
        ]
        .map(Refusal::Unplaced);
        let history = [
            history::Refusal::NotARepository,
            history::Refusal::NotAllowed("git checkout is not a command that only reads.".into()),
            history::Refusal::Failed("fatal: bad revision 'nope'".into()),
            history::Refusal::Failed("fatal: bad revision 'nope'.\n".into()),
            history::Refusal::NotAllowed("git push writes".into()),
            history::Refusal::NoGit,
            history::Refusal::TooSlow(30),
        ]
        .map(Refusal::History);
        let own = [
            Refusal::UnknownTool {
                name: "adopt".into(),
                known: vec!["show"],
            },
            Refusal::Malformed {
                tool: "show",
                problem: "EOF while parsing a value".into(),
            },
            Refusal::Arguments {
                tool: "show",
                problem: "missing field `title`".into(),
            },
            Refusal::Arguments {
                tool: "show",
                problem: "title: it is blank.".into(),
            },
            Refusal::Unworded(Ordinal::of(1)),
            Refusal::Misworded(Ordinal::of(1)),
            Refusal::NoFinding(Reference::Name("fold".into())),
            Refusal::NoFinding(Reference::Number(4)),
            Refusal::NoCurrentSection,
            Refusal::UnknownCommand {
                name: "go".into(),
                known: vec!["begin"],
            },
            Refusal::UnknownCommand {
                name: String::new(),
                known: vec!["begin"],
            },
            Refusal::EmptyRemark,
            Refusal::KindFixed(kind::Kind::Pr),
            Refusal::OverDepth {
                depth: Depth::Skim,
                counted: 20,
            },
            Refusal::NoPlaces("a.rs".into()),
            Refusal::Unpicked {
                depth: Depth::Skim,
                path: "a.rs".into(),
            },
            Refusal::NoComment,
            Refusal::NoPane("code".into()),
            Refusal::NoItem {
                pane: "batch",
                item: "9".into(),
            },
            Refusal::NotOffered {
                verb: "adopt".into(),
                offered: vec!["reopen", "open"],
            },
            Refusal::NotOffered {
                verb: "delegate".into(),
                offered: Vec::new(),
            },
        ];
        let observation = |kind, state| Observation {
            number: 4,
            site: crate::fake::span("a.rs", 2, 3),
            kind,
            text: "It ignores errors.".into(),
            state,
            author: reads::Author::Agent,
        };
        let every_state = [
            State::Standing,
            State::Confirmed,
            State::Recorded(2),
            State::Dismissed(None),
            State::Dismissed(Some("we log them".into())),
        ];
        let observations: Vec<Observation> =
            [Kind::Concern, Kind::Recommendation, Kind::CommentFix]
                .into_iter()
                .flat_map(|kind| every_state.clone().map(|state| observation(kind, state)))
                .collect();
        let feedback = [
            reads::Refusal::Unknown(9),
            reads::Refusal::BlankOverall,
            reads::Refusal::BlankPoint(1),
            reads::Refusal::Stray(reads::Stray {
                point: 0,
                lines: 100,
            }),
        ]
        .into_iter()
        .chain(observations.into_iter().flat_map(|o| {
            [
                reads::Refusal::Unconfirmable(o.clone()),
                reads::Refusal::Undismissable(o.clone()),
                reads::Refusal::Unrestorable(o.clone()),
                reads::Refusal::Unconfirmed(o),
            ]
        }))
        .map(Refusal::Feedback)
        .chain([Stage::Planning, Stage::Walking, Stage::Finished].map(Refusal::NoPiece));
        walk.chain(batch)
            .chain(history)
            .chain(own)
            .chain(unplaced)
            .chain(feedback)
            .collect()
    }

    fn feedback(refusal: reads::Refusal) -> String {
        Refusal::Feedback(refusal).explain(Reader::Owner)
    }

    fn recommendation(state: State) -> Observation {
        Observation {
            number: 4,
            site: crate::fake::span("a.rs", 5, 5),
            kind: Kind::Recommendation,
            text: "Return a Result.".into(),
            state,
            author: reads::Author::Agent,
        }
    }

    #[test]
    fn a_change_refused_to_an_observation_says_where_it_stands_and_what_to_do() {
        assert_eq!(
            feedback(reads::Refusal::Unconfirmable(recommendation(
                State::Confirmed
            ))),
            "Observation 4, a recommendation, is confirmed for the batch and waits to be \
             recorded as a finding. Only a standing recommendation can be confirmed."
        );
        assert_eq!(
            feedback(reads::Refusal::Unconfirmable(recommendation(
                State::Dismissed(None)
            ))),
            "Observation 4, a recommendation, is dismissed. Restore it first, and then confirm \
             it."
        );
        assert_eq!(
            feedback(reads::Refusal::Undismissable(recommendation(
                State::Recorded(2)
            ))),
            "Observation 4 is recorded as finding 2, so it cannot be dismissed. Set the finding \
             aside in the batch box instead."
        );
        assert_eq!(
            feedback(reads::Refusal::Unrestorable(recommendation(
                State::Standing
            ))),
            "Observation 4, a recommendation, is standing: the owner has not confirmed or \
             dismissed it. Only a dismissed observation can be restored."
        );
    }

    #[test]
    fn an_unanswered_question_points_the_owner_at_its_row_and_the_agent_at_the_owner() {
        let undecided = || Refusal::Batch(findings::Refusal::Undecided(vec!["a trait?".into()]));
        assert_eq!(
            undecided().explain(Reader::Owner),
            "It cannot be adopted while a question is unanswered: \"a trait?\". Select the \
             question under the finding in the batch box and press RET to answer it, or use the \
             answer command."
        );
        assert_eq!(
            undecided().explain(Reader::Agent),
            "It cannot be adopted while a question is unanswered: \"a trait?\". The owner \
             answers each question on its own row in the batch box."
        );
    }

    #[test]
    fn every_refusal_is_plain_sentences_for_both_readers() {
        for reader in [Reader::Agent, Reader::Owner] {
            for refusal in every() {
                let shown = format!("{refusal:?}");
                let text = refusal.explain(reader);
                assert!(text.ends_with('.'), "{shown}: {text}");
                assert!(!text.contains(".."), "{shown}: {text}");
                assert!(text.starts_with(char::is_uppercase), "{shown}: {text}");
                for jargon in ["Refusal", "Stage", "Some(", "None", "{", "index"] {
                    assert!(!text.contains(jargon), "{shown}: {text}");
                }
            }
        }
    }

    #[test]
    fn the_outline_refusals_say_what_to_fix_and_to_propose_again() {
        let explain = |refusal| Refusal::Walk(refusal).explain(Reader::Agent);
        assert_eq!(
            explain(walker::Refusal::Untitled(1)),
            "Part 2 of the plan has no title. Give every part a short title of a few words and \
             propose the plan again."
        );
        assert_eq!(
            explain(walker::Refusal::Unexplained("the contract".into())),
            "The part \"the contract\" does not say what it is about. Give it one sentence in \
             about and propose the plan again."
        );
        assert_eq!(
            explain(walker::Refusal::EmptyPart("the contract".into())),
            "The part \"the contract\" has no files. Give it the files that carry it, or fold it \
             into another part, and propose the plan again."
        );
        assert_eq!(
            explain(walker::Refusal::RepeatedTitle("the contract".into())),
            "Two parts are titled \"the contract\". Give each part its own title and propose the \
             plan again."
        );
        assert_eq!(
            explain(walker::Refusal::UnnamedOmission(0)),
            "Entry 1 of left_out names nothing. Say in what which file or group of files is left \
             out, and propose the plan again."
        );
        assert_eq!(
            explain(walker::Refusal::UnexplainedOmission("Cargo.lock".into())),
            "The left-out entry \"Cargo.lock\" gives no reason. Say in why, in a few words, why \
             the walk leaves it out, and propose the plan again."
        );
    }

    #[test]
    fn a_reference_that_cannot_be_read_says_so_and_does_not_mention_the_plan() {
        let explain = |failure| {
            Refusal::Walk(walker::Refusal::UnreadableReference(Obstacle {
                path: "z.rs".into(),
                failure,
            }))
            .explain(Reader::Agent)
        };
        assert_eq!(
            explain(Failure::Missing),
            "The file z.rs does not exist in the workspace. Check the path with Glob and refer \
             to it again; paths are relative to the workspace root."
        );
        assert_eq!(
            explain(Failure::OutOfRange(0)),
            "The file z.rs is empty, so it has no lines to show."
        );
    }

    #[test]
    fn a_blank_synopsis_says_what_belongs_in_one() {
        assert_eq!(
            Refusal::Walk(walker::Refusal::BlankSynopsis).explain(Reader::Agent),
            "The plan has no synopsis. Write in synopsis the big picture a reader needs before \
             the parts: the main things and what each is for, how they fit together, the terms \
             the walk will use, and where each part sits in that picture; then propose the plan \
             again."
        );
    }

    #[test]
    fn places_are_counted_from_one() {
        assert!(
            Refusal::Walk(walker::Refusal::NoSuchSection(2))
                .explain(Reader::Owner)
                .starts_with("Section 3 ")
        );
        assert!(
            Refusal::Walk(walker::Refusal::NoSuchPart(0))
                .explain(Reader::Owner)
                .starts_with("Part 1 ")
        );
        assert!(
            Refusal::Batch(findings::Refusal::NoSuchPremise(0))
                .explain(Reader::Agent)
                .starts_with("That finding has no premise 1.")
        );
    }

    #[test]
    fn the_owner_is_not_told_to_call_tools() {
        for refusal in [
            walker::Refusal::WrongStage(Stage::Walking),
            walker::Refusal::WrongStage(Stage::Finished),
            walker::Refusal::EmptyPlan,
        ] {
            let text = Refusal::Walk(refusal).explain(Reader::Owner);
            assert!(!text.contains("call"), "{text}");
        }
        let text = Refusal::NoFinding(Reference::Number(4)).explain(Reader::Owner);
        assert!(!text.contains("where_we_are"), "{text}");
    }
}
