use std::path::Path;

use agent::{Builtin, Launch, Model, Session, Tool};
use host::{Manifest, Manner, Secrets};

use crate::notes::Notes;
use crate::settings::Reads;

/// What a skill's manifest grants the agent, checked once: its tools and its prompt.
pub(crate) struct Terms {
    pub(crate) kit: Kit,
    prompt: String,
    /// What the skill grants an aide, when it has one.
    pub(crate) aide: Option<Errands>,
}

/// What a skill's manifest grants its aide: its tools, some of them its alone, and its prompt.
pub(crate) struct Errands {
    pub(crate) kit: Kit,
    prompt: String,
}

/// The tools one agent is given.
pub(crate) struct Kit {
    /// The skill's.
    pub(crate) tools: Vec<Tool>,
    /// The names of those that only read, which run beside the session.
    pub(crate) reading: Vec<String>,
    /// The agent's own.
    builtins: Vec<Builtin>,
    /// Globs of the files its own are not to read.
    denied: Vec<String>,
}

impl Kit {
    /// The skill's tools that `given` picks, and the built-ins named, each with the skill's tool
    /// that stands in for it when `reads` says so.
    fn new(
        manifest: &Manifest,
        builtins: &[String],
        reads: Reads,
        never: &Secrets,
        given: impl Fn(&str) -> bool,
    ) -> Result<Self, agent::Error> {
        let mut kit = Self {
            tools: Vec::new(),
            reading: Vec::new(),
            builtins: Vec::new(),
            denied: Vec::new(),
        };
        let mut left = builtins.to_vec();
        for tool in &manifest.tools {
            let reading = match &tool.manner {
                Manner::Acts if given(&tool.name) => false,
                Manner::Reads if given(&tool.name) => true,
                Manner::StandsIn(own) if reads == Reads::Quack && left.contains(own) => {
                    left.retain(|name| name != own);
                    true
                }
                Manner::Acts | Manner::Reads | Manner::StandsIn(_) => continue,
            };
            let named = Tool::new(&tool.name, &tool.description, &tool.schema)?;
            kit.tools.push(named);
            if reading {
                kit.reading.push(tool.name.clone());
            }
        }
        kit.builtins = left
            .iter()
            .map(|name| name.parse())
            .collect::<Result<_, _>>()?;
        if !kit.builtins.is_empty() {
            let patterns = never.patterns().iter();
            kit.denied = patterns.map(|pattern| format!("**/{pattern}")).collect();
        }
        Ok(kit)
    }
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
            builtins: self.kit.builtins.clone(),
            denied: self.kit.denied.clone(),
        }
    }
}

impl Terms {
    /// What the manifest grants when the code is read with the tools of `reads` and these files
    /// are never given.
    pub(crate) fn read(
        manifest: &Manifest,
        reads: Reads,
        never: &Secrets,
    ) -> Result<Self, agent::Error> {
        // A tool the aide is given is the aide's alone.
        let aides = |name: &str| {
            let aide = manifest.aide.as_ref();
            aide.is_some_and(|aide| aide.tools.iter().any(|tool| tool == name))
        };
        let aide = match &manifest.aide {
            Some(aide) => Some(Errands {
                kit: Kit::new(manifest, &aide.builtins, reads, never, aides)?,
                prompt: aide.prompt.clone(),
            }),
            None => None,
        };
        let own = |name: &str| !aides(name);
        Ok(Self {
            kit: Kit::new(manifest, &manifest.builtins, reads, never, own)?,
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
            builtins: self.kit.builtins.clone(),
            denied: self.kit.denied.clone(),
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
        let terms = Terms::read(&manifest, Reads::Quack, &Secrets::default()).unwrap();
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

    fn manifest() -> Manifest {
        let tool = |name: &str, manner| host::Tool {
            name: name.into(),
            description: "A tool.".into(),
            schema: "{}".into(),
            manner,
        };
        Manifest {
            name: "review".into(),
            prompt: String::new(),
            tools: vec![
                tool("show", Manner::Acts),
                tool("git", Manner::Reads),
                tool("Read", Manner::StandsIn("Read".into())),
                tool("Grep", Manner::StandsIn("Grep".into())),
                tool("lay", Manner::Acts),
            ],
            commands: Vec::new(),
            builtins: vec!["Read".into(), "Grep".into(), "Glob".into()],
            aide: Some(host::Aide {
                prompt: String::new(),
                tools: vec!["lay".into()],
                builtins: vec!["Read".into()],
            }),
        }
    }

    fn names(kit: &Kit) -> Vec<&str> {
        kit.tools.iter().map(|tool| tool.name().as_str()).collect()
    }

    #[test]
    fn a_tool_that_stands_in_takes_the_place_of_the_agents_own() {
        let never = Secrets::default();
        let terms = Terms::read(&manifest(), Reads::Quack, &never).unwrap();
        assert_eq!(names(&terms.kit), ["show", "git", "Read", "Grep"]);
        assert_eq!(terms.kit.reading, ["git", "Read", "Grep"]);
        // Nothing stands in for Glob here, so the agent keeps its own.
        assert_eq!(terms.kit.builtins, [Builtin::Glob]);
        let aide = terms.aide.unwrap().kit;
        assert_eq!(names(&aide), ["Read", "lay"]);
        assert_eq!(aide.reading, ["Read"]);
        assert!(aide.builtins.is_empty() && aide.denied.is_empty());
    }

    #[test]
    fn claudes_own_tools_are_told_what_is_never_read() {
        let never = Secrets::new(vec![".env".into()]).unwrap();
        let terms = Terms::read(&manifest(), Reads::Claude, &never).unwrap();
        assert_eq!(names(&terms.kit), ["show", "git"]);
        assert_eq!(
            terms.kit.builtins,
            [Builtin::Read, Builtin::Grep, Builtin::Glob]
        );
        assert_eq!(terms.kit.denied, ["**/.env"]);
        let aide = terms.aide.unwrap().kit;
        assert_eq!(names(&aide), ["lay"]);
        assert_eq!(aide.builtins, [Builtin::Read]);
    }
}
