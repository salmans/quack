use std::path::Path;

use agent::{Builtin, Launch, Model, Session, Tool};
use host::Manifest;

use crate::notes::Notes;

/// What a skill's manifest grants the agent, checked once: its tools, its built-ins, its prompt.
pub(crate) struct Terms {
    pub(crate) tools: Vec<Tool>,
    builtins: Vec<Builtin>,
    prompt: String,
}

impl Terms {
    pub(crate) fn read(manifest: &Manifest) -> Result<Self, agent::Error> {
        let tools = manifest
            .tools
            .iter()
            .map(|tool| Tool::new(&tool.name, &tool.description, &tool.schema))
            .collect::<Result<_, _>>()?;
        let builtins = manifest
            .builtins
            .iter()
            .map(|name| name.parse())
            .collect::<Result<_, _>>()?;
        Ok(Self {
            tools,
            builtins,
            prompt: manifest.prompt.clone(),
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
