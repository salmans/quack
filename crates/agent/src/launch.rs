use std::{
    fmt, io,
    path::{Path, PathBuf},
    str::FromStr,
};

use uuid::Uuid;

use crate::{Error, ToolServer};

/// The id the agent keeps a conversation under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(Uuid);

impl SessionId {
    pub fn random() -> SessionId {
        SessionId(Uuid::new_v4())
    }

    /// Deletes what the agent kept of the conversation it ran in `cwd`: its transcript and the
    /// directory beside it. A conversation that kept nothing is already forgotten.
    pub fn forget(self, cwd: &Path) -> io::Result<()> {
        let Some(home) = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::home_dir()?.join(".claude")))
        else {
            return Ok(());
        };
        self.forget_under(&home, cwd)
    }

    fn forget_under(self, home: &Path, cwd: &Path) -> io::Result<()> {
        // The agent names a project's directory by its path, each other character a dash.
        let project: String = cwd
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let kept = home.join("projects").join(project).join(self.to_string());
        let missing = |done: io::Result<()>| match done {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        missing(std::fs::remove_file(kept.with_extension("jsonl")))?;
        missing(std::fs::remove_dir_all(kept))
    }
}

impl FromStr for SessionId {
    type Err = uuid::Error;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        id.parse().map(SessionId)
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    New(SessionId),
    Resume(SessionId),
}

impl Session {
    pub fn id(self) -> SessionId {
        match self {
            Session::New(id) | Session::Resume(id) => id,
        }
    }
}

/// A model name or alias as `claude --model` takes it, such as `haiku`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model(String);

impl Model {
    pub fn new(name: &str) -> Model {
        Model(name.to_owned())
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

/// The agent's own tools a skill may permit. All of them only read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Builtin {
    Read,
    Grep,
    Glob,
}

impl Builtin {
    fn name(self) -> &'static str {
        match self {
            Builtin::Read => "Read",
            Builtin::Grep => "Grep",
            Builtin::Glob => "Glob",
        }
    }
}

impl FromStr for Builtin {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Error> {
        match name {
            "Read" => Ok(Builtin::Read),
            "Grep" => Ok(Builtin::Grep),
            "Glob" => Ok(Builtin::Glob),
            _ => Err(Error::Builtin(name.to_owned())),
        }
    }
}

/// How to start the agent.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The repository under review; the agent runs and resumes there.
    pub repo: PathBuf,
    pub session: Session,
    pub model: Option<Model>,
    /// Appended to the agent's system prompt.
    pub prompt: String,
    pub builtins: Vec<Builtin>,
    /// Globs of the files the agent's own tools are not to read.
    pub denied: Vec<String>,
}

impl Launch {
    fn settings(&self) -> String {
        let mut settings = serde_json::json!({"autoMemoryEnabled": false});
        if !self.denied.is_empty() {
            let rule = |glob: &String| format!("Read({glob})");
            let rules: Vec<String> = self.denied.iter().map(rule).collect();
            settings["permissions"] = serde_json::json!({"deny": rules});
        }
        settings.to_string()
    }

    /// The arguments to `claude`.
    pub(crate) fn args(&self, tools: &ToolServer) -> Vec<String> {
        let mut builtins: Vec<_> = self.builtins.iter().map(|b| b.name()).collect();
        builtins.sort_unstable();
        builtins.dedup();
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            "dontAsk",
            "--permission-prompts",
            "none",
            "--strict-mcp-config",
            "--setting-sources",
            "project",
            "--settings",
            &self.settings(),
            "--disable-slash-commands",
            "--system-prompt-snapshot",
            "off",
            "--tools",
        ]
        .map(String::from)
        .into();
        args.push(builtins.join(","));
        let allowed = tools.allowed();
        if !allowed.is_empty() {
            args.push("--allowedTools".into());
            args.push(allowed.join(","));
        }
        args.extend(["--mcp-config".into(), tools.config()]);
        args.push(format!("--append-system-prompt={}", self.prompt));
        if let Some(Model(model)) = &self.model {
            args.extend(["--model".into(), model.clone()]);
        }
        match self.session {
            Session::New(id) => args.extend(["--session-id".into(), id.to_string()]),
            Session::Resume(id) => args.extend(["--resume".into(), id.to_string()]),
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tool, ToolName};

    const ID: &str = "5534565d-8141-425e-b48c-6819417a4dee";

    #[test]
    fn forgetting_deletes_the_transcript_and_what_lies_beside_it_and_no_other_conversation() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("projects").join("-code-my-repo");
        std::fs::create_dir_all(project.join(ID)).unwrap();
        std::fs::write(project.join(format!("{ID}.jsonl")), "{}").unwrap();
        std::fs::write(project.join("other.jsonl"), "{}").unwrap();
        let id: SessionId = ID.parse().unwrap();
        let cwd = Path::new("/code/my.repo");
        id.forget_under(home.path(), cwd).unwrap();
        id.forget_under(home.path(), cwd).unwrap();
        let left: Vec<_> = std::fs::read_dir(&project)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["other.jsonl"]);
    }

    fn launch(session: Session) -> Launch {
        Launch {
            repo: ".".into(),
            session,
            model: Some(Model::new("haiku")),
            prompt: "- Review.".into(),
            builtins: vec![Builtin::Read, Builtin::Grep, Builtin::Glob, Builtin::Read],
            denied: Vec::new(),
        }
    }

    async fn server(names: &[&str]) -> ToolServer {
        let tools = names
            .iter()
            .map(|name| Tool::new(name, "A tool.", "{}").unwrap())
            .collect();
        ToolServer::start(tools, |_: ToolName, _: String| async { Ok(String::new()) })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_new_session_runs_with_the_documented_flags() {
        let tools = server(&["show", "record"]).await;
        let args = launch(Session::New(ID.parse().unwrap())).args(&tools);
        let expected = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            "dontAsk",
            "--permission-prompts",
            "none",
            "--strict-mcp-config",
            "--setting-sources",
            "project",
            "--settings",
            r#"{"autoMemoryEnabled":false}"#,
            "--disable-slash-commands",
            "--system-prompt-snapshot",
            "off",
            "--tools",
            "Glob,Grep,Read",
            "--allowedTools",
            "mcp__skill__show,mcp__skill__record",
            "--mcp-config",
            &tools.config(),
            "--append-system-prompt=- Review.",
            "--model",
            "haiku",
            "--session-id",
            ID,
        ];
        assert_eq!(args, expected);
    }

    #[tokio::test]
    async fn a_resume_names_the_session_to_resume() {
        let args = launch(Session::Resume(ID.parse().unwrap())).args(&server(&["show"]).await);
        assert_eq!(args[args.len() - 2..], ["--resume", ID]);
        assert!(!args.iter().any(|arg| arg == "--session-id"));
    }

    #[tokio::test]
    async fn no_builtins_and_no_tools_give_an_empty_tool_list_and_no_permissions() {
        let mut bare = launch(Session::New(SessionId::random()));
        bare.builtins.clear();
        bare.model = None;
        let args = bare.args(&server(&[]).await);
        let tools = args.iter().position(|arg| arg == "--tools").unwrap();
        assert_eq!(args[tools + 1], "");
        assert!(
            !args
                .iter()
                .any(|arg| arg == "--allowedTools" || arg == "--model")
        );
    }

    #[test]
    fn a_file_kept_from_the_agent_is_a_rule_of_its_settings() {
        let launch = Launch {
            denied: vec!["**/.env".into()],
            ..launch(Session::New(SessionId::random()))
        };
        assert_eq!(
            launch.settings(),
            r#"{"autoMemoryEnabled":false,"permissions":{"deny":["Read(**/.env)"]}}"#
        );
    }

    #[test]
    fn only_the_reading_builtins_are_permitted() {
        assert_eq!("Grep".parse::<Builtin>().unwrap(), Builtin::Grep);
        for name in ["Bash", "Edit", "Write", "read"] {
            assert!(
                matches!(name.parse::<Builtin>(), Err(Error::Builtin(_))),
                "{name}"
            );
        }
    }
}
