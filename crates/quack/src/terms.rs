use std::path::Path;

use agent::{Builtin, Launch, Model, Session, Tool};
use host::Manifest;

use crate::notes::Notes;

/// What a skill's manifest grants the agent, checked once: its tools, its built-ins, its prompt.
pub(crate) struct Terms {
    pub(crate) tools: Vec<Tool>,
    builtins: Vec<Builtin>,
    prompt: String,
    /// What the skill grants an aide, when it has one.
    pub(crate) aide: Option<Errands>,
}

/// What a skill's manifest grants its aide: the tools that are its alone, its built-ins, its
/// prompt.
pub(crate) struct Errands {
    pub(crate) tools: Vec<Tool>,
    builtins: Vec<Builtin>,
    prompt: String,
}

impl Errands {
    /// How to start the aide in `repo` on this model, in a conversation of its own that is not
    /// resumed, with the interface's keys and commands after the skill's prompt.
    pub(crate) fn launch(
        &self,
        repo: &Path,
        id: agent::SessionId,
        model: Model,
        help: &str,
    ) -> Launch {
        Launch {
            repo: repo.to_owned(),
            session: Session::New(id),
            model: Some(model),
            prompt: format!(
                "{}\n\n## The keys and commands of quack\n\n{help}",
                self.prompt
            ),
            builtins: self.builtins.clone(),
        }
    }
}

impl Terms {
    pub(crate) fn read(manifest: &Manifest) -> Result<Self, agent::Error> {
        let builtins = |names: &[String]| {
            let read = names.iter().map(|name| name.parse());
            read.collect::<Result<Vec<Builtin>, agent::Error>>()
        };
        // A tool the aide is given is the aide's alone.
        let tools = |aides: bool| {
            let given = |name: &String| {
                manifest
                    .aide
                    .as_ref()
                    .is_some_and(|a| a.tools.contains(name))
            };
            let own = manifest
                .tools
                .iter()
                .filter(|tool| given(&tool.name) == aides);
            own.map(|tool| Tool::new(&tool.name, &tool.description, &tool.schema))
                .collect::<Result<Vec<Tool>, agent::Error>>()
        };
        let aide = match &manifest.aide {
            Some(aide) => Some(Errands {
                tools: tools(true)?,
                builtins: builtins(&aide.builtins)?,
                prompt: aide.prompt.clone(),
            }),
            None => None,
        };
        Ok(Self {
            tools: tools(false)?,
            builtins: builtins(&manifest.builtins)?,
            prompt: manifest.prompt.clone(),
            aide,
        })
    }

    /// How to start the agent in `repo` for this session, with the owner's notes after the
    /// skill's prompt.
    pub(crate) fn launch(
        &self,
        repo: &Path,
        session: Session,
        model: Option<Model>,
        notes: &Notes,
    ) -> Launch {
        Launch {
            repo: repo.to_owned(),
            session,
            model,
            prompt: notes.after(&self.prompt),
            builtins: self.builtins.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Places, Scope};

    #[tokio::test]
    async fn the_launch_carries_the_prompt_with_the_notes_after_it() {
        let manifest = Manifest {
            name: "review".into(),
            prompt: "Walk the owner through the code.".into(),
            tools: Vec::new(),
            commands: Vec::new(),
            builtins: vec!["Read".into()],
            aide: None,
        };
        let terms = Terms::read(&manifest).unwrap();
        let (config, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let places = Places::at(config.path().to_owned(), project.path(), "review").unwrap();
        let session = || Session::New(agent::SessionId::random());
        let none = places.read().await.unwrap();
        let bare = terms.launch(project.path(), session(), None, &none);
        assert_eq!(bare.prompt, "Walk the owner through the code.");
        std::fs::write(places.path(Scope::General), "Always ask about tests.").unwrap();
        let notes = places.read().await.unwrap();
        let noted = terms.launch(project.path(), session(), None, &notes);
        assert_eq!(
            noted.prompt,
            notes.after("Walk the owner through the code.")
        );
        assert!(
            noted.prompt.ends_with("\n\nAlways ask about tests.\n"),
            "{}",
            noted.prompt
        );
    }
}
