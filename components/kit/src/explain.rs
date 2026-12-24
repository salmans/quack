//! What the agent is told when the host turns a component's request down, where more than one
//! component makes it.

use crate::Closing;
use crate::history;
use crate::types::Failure;

/// Why git did not answer.
pub fn history(refusal: history::Refusal) -> String {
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

/// What a tool says of a path it could not have, once the owner was asked if they were
/// to be.
pub fn unread(path: &str, failed: Failure) -> String {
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
        Failure::NotText => format!("The file {path} is not a text file."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_that_did_not_answer_says_what_to_do_in_whole_sentences() {
        let failed = history::Refusal::Failed;
        let bad = "The git command failed, and git said: fatal: bad revision 'nope'. Check the \
                   revisions and paths in it and try again.";
        for (refusal, said) in [
            (
                history::Refusal::NotARepository,
                "The workspace is not in a git repository, so it has no history to read. Say so \
                 to the owner, and review the files they named directly with Read, Grep and Glob.",
            ),
            (
                history::Refusal::NotAllowed("git push writes".into()),
                "The git tool refused it: git push writes. The tool only reads; the owner makes \
                 any change to the repository themselves.",
            ),
            (failed("fatal: bad revision 'nope'".into()), bad),
            (failed("fatal: bad revision 'nope'.\n".into()), bad),
            (
                history::Refusal::NoGit,
                "No git program is installed where the review runs, so the history cannot be \
                 read. Say so to the owner, and review the files directly with Read, Grep and \
                 Glob.",
            ),
            (
                history::Refusal::TooSlow(30),
                "The git command ran longer than 30 seconds and was stopped. Narrow it: name a \
                 path, give a smaller range, or limit the count with -n.",
            ),
        ] {
            assert_eq!(history(refusal), said);
        }
    }
}
