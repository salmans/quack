/// A pull request as the owner names it: its number, and its repository when the reference
/// says which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reference {
    repository: Repository,
    pub(crate) number: u32,
}

/// The repository a reference means.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Repository {
    /// The one the workspace was cloned from, which the forge's client works out.
    Workspace,
    Named {
        owner: String,
        name: String,
    },
}

impl Reference {
    /// `12`, `#12`, `owner/name#12`, or the pull request's address on github.com.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let address = ["https://", "http://"]
            .iter()
            .find_map(|scheme| text.strip_prefix(scheme))
            .map(|rest| rest.strip_prefix("www.").unwrap_or(rest))
            .and_then(|rest| rest.strip_prefix("github.com/"));
        if let Some(path) = address {
            let mut parts = path.split(['/', '?', '#']);
            let (owner, name) = (parts.next()?, parts.next()?);
            let number = parts
                .next()
                .filter(|word| *word == "pull")
                .and(parts.next())?;
            return Self::named(owner, name, number);
        }
        match text.split_once('#') {
            Some(("", number)) => Self::local(number),
            Some((repository, number)) => {
                let (owner, name) = repository.split_once('/')?;
                Self::named(owner, name, number)
            }
            None => Self::local(text),
        }
    }

    fn local(number: &str) -> Option<Self> {
        Some(Self {
            repository: Repository::Workspace,
            number: positive(number)?,
        })
    }

    fn named(owner: &str, name: &str, number: &str) -> Option<Self> {
        let plain = |word: &str| {
            !word.is_empty()
                && !word.starts_with(['-', '.'])
                && word
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        (plain(owner) && plain(name)).then_some(Self {
            repository: Repository::Named {
                owner: owner.into(),
                name: name.into(),
            },
            number: positive(number)?,
        })
    }

    /// The path of the pull request in GitHub's API, with `rest` after it.
    pub(crate) fn path(&self, rest: &str) -> String {
        format!("repos/{}/pulls/{}{rest}", self.repository(), self.number)
    }

    /// The path of the pull request as an issue, which is what holds its conversation.
    pub(crate) fn issue(&self, rest: &str) -> String {
        format!("repos/{}/issues/{}{rest}", self.repository(), self.number)
    }

    fn repository(&self) -> String {
        match &self.repository {
            // The client fills these two in from the workspace's remotes.
            Repository::Workspace => "{owner}/{repo}".to_owned(),
            Repository::Named { owner, name } => format!("{owner}/{name}"),
        }
    }
}

fn positive(digits: &str) -> Option<u32> {
    let plain = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    digits.parse().ok().filter(|number| plain && *number > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> Option<String> {
        Reference::parse(text).map(|reference| reference.path(""))
    }

    #[test]
    fn a_number_with_or_without_its_sign_is_a_pull_request_of_the_workspace() {
        for text in ["12", "#12", "  12 "] {
            assert_eq!(path(text).as_deref(), Some("repos/{owner}/{repo}/pulls/12"));
        }
    }

    #[test]
    fn a_repository_and_a_number_or_an_address_name_the_repository() {
        for text in [
            "salmans/quack#7",
            "https://github.com/salmans/quack/pull/7",
            "https://www.github.com/salmans/quack/pull/7/files",
            "http://github.com/salmans/quack/pull/7#discussion_r1",
            "https://github.com/salmans/quack/pull/7?diff=split",
        ] {
            assert_eq!(
                path(text).as_deref(),
                Some("repos/salmans/quack/pulls/7"),
                "{text}"
            );
        }
    }

    #[test]
    fn what_names_no_pull_request_is_no_reference() {
        for text in [
            "",
            "0",
            "+3",
            "twelve",
            "quack#7",
            "a/b/c#7",
            "-x/quack#7",
            "https://github.com/salmans/quack/issues/7",
            "https://github.com/salmans/quack",
            "https://gitlab.com/salmans/quack/pull/7",
            "{owner}/{repo}#7",
        ] {
            assert_eq!(path(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_rest_follows_the_pull_request_in_the_path() {
        let reference = Reference::parse("7").unwrap();
        assert_eq!(
            reference.path("/files?per_page=100"),
            "repos/{owner}/{repo}/pulls/7/files?per_page=100"
        );
        assert_eq!(
            reference.issue("/comments"),
            "repos/{owner}/{repo}/issues/7/comments"
        );
    }
}
