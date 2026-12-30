use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;

use agent::SessionId;
use host::Divergence;

use crate::notes::Scope;
use crate::settings::{Key, Values};

pub(crate) const USAGE: &str = "\
Usage:
  quack [review] [--skill <component>] [--kind <code|pr>] [<setting flags>] [<directory>]
  quack resume [<session id>] [<setting flags>] [--accept-divergence]
  quack list
  quack notes [--global]
  quack config
  quack check [<session id>] [--accept-divergence]

review   start a new review of the directory, the current one by default; --kind says what
         kind of review it is: code, of your own code, whose batch is what you will fix, or pr,
         of someone else's change, whose batch is feedback for its author (without it, the
         agent proposes the kind with the plan)
resume   reopen a session, by default the latest one over the current directory
list     the sessions over the current directory
notes    edit your standing review notes for the current directory, kept in .quack/review.md;
         with --global, your notes for every project
config   edit your settings file, ~/.config/quack/config.toml, made with each setting commented
check    replay a session against the skill as it is now, without the agent or the terminal, and
         say whether it replays as recorded and where the review stands; it writes nothing

Setting flags:
--model <name>        the model the agent runs: haiku, sonnet, opus, or a full name
--follow <editor>     where you read the code: emacs, emacs:<server name or socket>, nvim,
                      nvim:<address>, none, or a command template such as
                      \"code --goto {file}:{first}\" with {file}, {first}, {last} and {title}
--theme <dark|light>  the code pane's colours
--highlight <colour>  the highlight over the piece: #rrggbb, a colour name, or face: and an
                      Emacs face or a Neovim highlight group
--zoom <panes>        the panes that fill the screen while they have focus: pane ids separated
                      by commas, by default \"feedback, batch\", or none
--changes <on|off>    whether a review of a change marks what it changed in the code
--depth <depth>       how deep a new review goes: skim, standard or thorough; /skim, /standard
                      and /thorough change it while the review runs
--aide <model|off>    the model of the aide, the second agent that finds the code you dig into
                      and answers /help questions, by default haiku; off for no aide
--blind <on|off>      whether a new review hides the agent's read of each piece until you
                      have given yours; /blind on and /blind off change it while it runs
--accent <colour>     the colour of the interface's accent, as #rrggbb
--motion <on|off>     whether the screen moves for a moment when the view changes
--keys <emacs|vim>    whose habits the keys follow, by default emacs
--reads <whose>       whose tools the agent reads the code with: quack, whose every read passes
                      your permissions, or claude, Claude Code's own

Permission flags, which /permissions shows and changes while the review runs:
--code <leave>        whether the agent reads the code under review: allow, ask or deny
--outside <leave>     whether it reads files anywhere else: allow, ask or deny, by default ask
--folders <paths>     directories elsewhere it reads without asking, separated by commas
--never <patterns>    the names of files it is never given, such as \".env, *.pem\"
--git <on|off>        whether it reads the repository's history
--github <on|off>     whether it reads pull requests from GitHub
--web <ask|deny>      whether it asks you for pages and searches of the web, or has none
--sites <names>       sites whose pages it opens without asking, separated by commas

Each setting is taken from the first of these that gives it: the flag; what the session
remembers, on resume (the model and --follow, which are remembered when given); the variable
named QUACK_ and the flag's name in capitals, such as QUACK_MODEL; the config file; quack's
default.";

/// What the command line asks for, parsed once.
#[derive(Debug, PartialEq)]
pub(crate) enum Invocation {
    Review(Review),
    Resume(Resume),
    List,
    /// Edit the default skill's notes of this scope.
    Notes(Scope),
    /// Edit the config file.
    Config,
    /// Replay a session without a terminal or an agent and say how it went.
    Check(Check),
    Help,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Review {
    pub(crate) skill: Option<PathBuf>,
    /// The kind of review the owner named, given to the skill as its `kind` command.
    pub(crate) kind: Option<String>,
    /// The settings the flags give.
    pub(crate) flags: Values,
    pub(crate) dir: PathBuf,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Resume {
    pub(crate) target: Target,
    /// The settings the flags give.
    pub(crate) flags: Values,
    pub(crate) divergence: Divergence,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Check {
    pub(crate) target: Target,
    pub(crate) divergence: Divergence,
}

/// Which session to resume or check.
#[derive(Debug, PartialEq)]
pub(crate) enum Target {
    Latest,
    Session(SessionId),
}

/// A command line quack does not understand, and why.
#[derive(Debug, PartialEq)]
pub(crate) struct Usage(String);

impl Invocation {
    pub(crate) fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, Usage> {
        let mut words = Words(args.into_iter().collect());
        let verb = words.0.front().map(String::as_str);
        if matches!(verb, Some("-h" | "--help" | "help")) {
            return Ok(Self::Help);
        }
        if matches!(
            verb,
            Some("review" | "resume" | "list" | "notes" | "config" | "check")
        ) {
            match words.0.pop_front().as_deref() {
                Some("check") => return words.check().map(Self::Check),
                Some("list") => return words.end().map(|()| Self::List),
                Some("config") => return words.end().map(|()| Self::Config),
                Some("notes") => return words.notes().map(Self::Notes),
                Some("resume") => return words.resume().map(Self::Resume),
                _ => {}
            }
        }
        words.review().map(Self::Review)
    }
}

struct Words(VecDeque<String>);

impl Words {
    fn review(&mut self) -> Result<Review, Usage> {
        let mut review = Review {
            skill: None,
            kind: None,
            flags: Values::default(),
            dir: PathBuf::from("."),
        };
        let mut dir = None;
        while let Some(word) = self.0.pop_front() {
            match word.as_str() {
                "--skill" => review.skill = Some(self.value(&word)?.into()),
                "--kind" => review.kind = Some(self.value(&word)?),
                flag if flag.starts_with('-') => self.setting(flag, &mut review.flags)?,
                _ if dir.is_some() => return Err(extra(&word)),
                _ => dir = Some(PathBuf::from(word)),
            }
        }
        review.dir = dir.unwrap_or(review.dir);
        Ok(review)
    }

    fn resume(&mut self) -> Result<Resume, Usage> {
        let mut resume = Resume {
            target: Target::Latest,
            flags: Values::default(),
            divergence: Divergence::Refuse,
        };
        while let Some(word) = self.0.pop_front() {
            match word.as_str() {
                "--accept-divergence" => resume.divergence = Divergence::Accept,
                flag if flag.starts_with('-') => self.setting(flag, &mut resume.flags)?,
                _ if resume.target != Target::Latest => return Err(extra(&word)),
                _ => resume.target = Target::Session(session(&word)?),
            }
        }
        Ok(resume)
    }

    fn check(&mut self) -> Result<Check, Usage> {
        let mut check = Check {
            target: Target::Latest,
            divergence: Divergence::Refuse,
        };
        while let Some(word) = self.0.pop_front() {
            match word.as_str() {
                "--accept-divergence" => check.divergence = Divergence::Accept,
                flag if flag.starts_with('-') => return Err(unknown(flag)),
                _ if check.target != Target::Latest => return Err(extra(&word)),
                _ => check.target = Target::Session(session(&word)?),
            }
        }
        Ok(check)
    }

    fn notes(&mut self) -> Result<Scope, Usage> {
        let mut scope = Scope::Project;
        while let Some(word) = self.0.pop_front() {
            match word.as_str() {
                "--global" => scope = Scope::General,
                flag if flag.starts_with('-') => return Err(unknown(flag)),
                _ => return Err(extra(&word)),
            }
        }
        Ok(scope)
    }

    /// Reads the value of a setting's flag into `flags`.
    fn setting(&mut self, flag: &str, flags: &mut Values) -> Result<(), Usage> {
        let key = Key::find(flag)
            .filter(|_| flag.starts_with("--"))
            .ok_or_else(|| unknown(flag))?;
        let value = self.value(flag)?;
        flags.set(key, &value).map_err(Usage)
    }

    fn value(&mut self, flag: &str) -> Result<String, Usage> {
        self.0
            .pop_front()
            .ok_or_else(|| Usage(format!("{flag} needs a value.")))
    }

    fn end(&mut self) -> Result<(), Usage> {
        match self.0.pop_front() {
            Some(word) => Err(extra(&word)),
            None => Ok(()),
        }
    }
}

fn session(word: &str) -> Result<SessionId, Usage> {
    word.parse().map_err(|_| {
        Usage(format!(
            "{word} is not a session id; `quack list` shows them."
        ))
    })
}

fn unknown(flag: &str) -> Usage {
    Usage(format!("{flag} is not an option quack knows."))
}

fn extra(word: &str) -> Usage {
    Usage(format!("{word} is one argument too many."))
}

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\n\n{USAGE}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::follow::Choice;
    use agent::Model;
    use std::path::Path;

    fn parse(line: &str) -> Result<Invocation, Usage> {
        Invocation::parse(line.split_whitespace().map(str::to_owned))
    }

    const ID: &str = "5534565d-8141-425e-b48c-6819417a4dee";

    #[test]
    fn a_bare_quack_reviews_the_current_directory() {
        let expected = Invocation::Review(Review {
            skill: None,
            kind: None,
            flags: Values::default(),
            dir: ".".into(),
        });
        assert_eq!(parse(""), Ok(expected));
    }

    #[test]
    fn review_takes_a_skill_a_model_and_a_directory_in_any_order() {
        let expected = Invocation::Review(Review {
            skill: Some("r.wasm".into()),
            kind: Some("pr".into()),
            flags: Values {
                model: Some(Model::new("haiku")),
                ..Values::default()
            },
            dir: "src".into(),
        });
        assert_eq!(
            parse("review src --model haiku --kind pr --skill r.wasm"),
            Ok(expected)
        );
        assert!(
            matches!(parse("--model haiku src"), Ok(Invocation::Review(r)) if r.dir.as_path() == Path::new("src"))
        );
    }

    #[test]
    fn resume_takes_an_id_and_may_accept_divergence() {
        assert_eq!(
            parse(&format!("resume {ID} --accept-divergence")),
            Ok(Invocation::Resume(Resume {
                target: Target::Session(ID.parse().unwrap()),
                flags: Values::default(),
                divergence: Divergence::Accept,
            }))
        );
        assert_eq!(
            parse("resume"),
            Ok(Invocation::Resume(Resume {
                target: Target::Latest,
                flags: Values::default(),
                divergence: Divergence::Refuse,
            }))
        );
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(
            parse("review --skill"),
            Err(Usage("--skill needs a value.".into()))
        );
        assert_eq!(
            parse("--fast"),
            Err(Usage("--fast is not an option quack knows.".into()))
        );
        assert_eq!(
            parse("list now"),
            Err(Usage("now is one argument too many.".into()))
        );
        assert_eq!(
            parse("resume nope"),
            Err(Usage(
                "nope is not a session id; `quack list` shows them.".into()
            ))
        );
        assert_eq!(
            parse("a b"),
            Err(Usage("b is one argument too many.".into()))
        );
    }

    #[test]
    fn notes_are_the_projects_unless_global() {
        assert_eq!(parse("notes"), Ok(Invocation::Notes(Scope::Project)));
        assert_eq!(
            parse("notes --global"),
            Ok(Invocation::Notes(Scope::General))
        );
        assert_eq!(
            parse("notes src"),
            Err(Usage("src is one argument too many.".into()))
        );
    }

    #[test]
    fn the_theme_and_the_highlight_are_flags_too_and_a_wrong_value_says_why() {
        let Ok(Invocation::Resume(resume)) = parse("resume --theme light --highlight #2a3340")
        else {
            panic!("not a resume");
        };
        assert_eq!(resume.flags.theme, Some(tui::Theme::Light));
        assert!(resume.flags.highlight.is_some());
        assert_eq!(
            parse("--theme dim"),
            Err(Usage(
                "The theme must be dark or light, and \"dim\" is neither.".into()
            ))
        );
        assert_eq!(
            parse("-model haiku"),
            Err(Usage("-model is not an option quack knows.".into()))
        );
    }

    #[test]
    fn check_takes_an_id_and_may_accept_divergence() {
        assert_eq!(
            parse(&format!("check {ID} --accept-divergence")),
            Ok(Invocation::Check(Check {
                target: Target::Session(ID.parse().unwrap()),
                divergence: Divergence::Accept,
            }))
        );
        assert_eq!(
            parse("check"),
            Ok(Invocation::Check(Check {
                target: Target::Latest,
                divergence: Divergence::Refuse,
            }))
        );
        assert!(parse("check --model haiku").is_err());
    }

    #[test]
    fn config_takes_nothing_more() {
        assert_eq!(parse("config"), Ok(Invocation::Config));
        assert_eq!(
            parse("config x"),
            Err(Usage("x is one argument too many.".into()))
        );
    }

    #[test]
    fn help_is_asked_for() {
        assert_eq!(parse("--help"), Ok(Invocation::Help));
        assert_eq!(parse("list"), Ok(Invocation::List));
    }

    #[test]
    fn follow_takes_emacs_a_server_none_or_a_template() {
        use crate::follow::Server;
        let follow = |line: &str| match Invocation::parse(
            line.split(' ').map(str::to_owned).collect::<Vec<_>>(),
        ) {
            Ok(Invocation::Review(review)) => Ok(review.flags.follow),
            Ok(Invocation::Resume(resume)) => Ok(resume.flags.follow),
            Ok(other) => panic!("{other:?}"),
            Err(usage) => Err(usage),
        };
        assert_eq!(
            follow("--follow emacs"),
            Ok(Some(Choice::Emacs(Server::Usual)))
        );
        assert_eq!(
            follow("resume --follow emacs:work"),
            Ok(Some(Choice::Emacs(Server::Named("work".into()))))
        );
        assert_eq!(follow("--follow none"), Ok(Some(Choice::Off)));
        assert_eq!(
            Invocation::parse(["--follow".to_owned(), "subl {file}:{first}".to_owned()]).map(
                |i| matches!(
                    i,
                    Invocation::Review(Review {
                        flags: Values {
                            follow: Some(Choice::Template(_)),
                            ..
                        },
                        ..
                    })
                )
            ),
            Ok(true)
        );
        assert!(follow("--follow emac").is_err());
    }
}
