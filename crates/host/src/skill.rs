use std::path::{Path, PathBuf};

use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};

use crate::bindings;
use crate::bindings::exports::quack::skill::session::{Action, Effect, Manifest};
use crate::bindings::quack::skill::view::View;
use crate::bindings::quack::workspace::{files, forge, history, search, web};
use crate::error::Error;
use crate::read::{Imports, Reads};

/// The engine and linker every skill is loaded with.
#[derive(Clone)]
pub struct Runtime {
    engine: Engine,
    linker: Linker<Reads>,
}

impl Runtime {
    pub fn new() -> Result<Self, Error> {
        let engine = Engine::new(&Config::new()).map_err(Error::setup)?;
        let mut linker = Linker::new(&engine);
        files::add_to_linker::<_, Imports>(&mut linker, |reads| reads).map_err(Error::setup)?;
        search::add_to_linker::<_, Imports>(&mut linker, |reads| reads).map_err(Error::setup)?;
        history::add_to_linker::<_, Imports>(&mut linker, |reads| reads).map_err(Error::setup)?;
        forge::add_to_linker::<_, Imports>(&mut linker, |reads| reads).map_err(Error::setup)?;
        web::add_to_linker::<_, Imports>(&mut linker, |reads| reads).map_err(Error::setup)?;
        Ok(Self { engine, linker })
    }

    pub(crate) fn compile(&self, path: &Path) -> Result<Program, Error> {
        let path = path
            .canonicalize()
            .map_err(|e| Error::load(path, e.into()))?;
        let component =
            Component::from_file(&self.engine, &path).map_err(|e| Error::load(&path, e))?;
        Ok(Program {
            runtime: self.clone(),
            component,
            path,
        })
    }
}

/// A compiled component, from which any number of fresh instances start.
#[derive(Clone)]
pub(crate) struct Program {
    runtime: Runtime,
    component: Component,
    path: PathBuf,
}

impl Program {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) async fn start(&self) -> Result<Skill, Error> {
        let mut store = Store::new(&self.runtime.engine, Reads::Closed);
        let instance =
            bindings::Skill::instantiate_async(&mut store, &self.component, &self.runtime.linker)
                .await
                .map_err(|e| Error::load(&self.path, e))?;
        Ok(Skill { store, instance })
    }
}

/// One instantiated skill component; its reads come from what its store holds.
pub(crate) struct Skill {
    store: Store<Reads>,
    instance: bindings::Skill,
}

impl Skill {
    /// Runs `work` with the component's reads served from `reads`, and hands them back after.
    pub(crate) async fn reading<T>(
        &mut self,
        reads: Reads,
        work: impl AsyncFnOnce(&mut Self) -> T,
    ) -> (T, Reads) {
        *self.store.data_mut() = reads;
        let done = work(self).await;
        let reads = std::mem::replace(self.store.data_mut(), Reads::Closed);
        (done, reads)
    }

    pub(crate) async fn describe(&mut self) -> Result<Manifest, Error> {
        let session = self.instance.quack_skill_session();
        self.store
            .run_concurrent(async |a| session.call_describe(a).await)
            .await
            .and_then(|outcome| outcome)
            .map_err(Error::trapped)
    }

    pub(crate) async fn call(
        &mut self,
        tool: &str,
        args: &str,
    ) -> Result<Result<String, String>, Error> {
        let session = self.instance.quack_skill_session();
        self.store
            .run_concurrent(async |a| session.call_call(a, tool.into(), args.into()).await)
            .await
            .and_then(|outcome| outcome)
            .map_err(Error::trapped)
    }

    /// One call with the component's reads served from `reads`, and what became of them.
    pub(crate) async fn call_reading(
        &mut self,
        tool: &str,
        args: &str,
        reads: Reads,
    ) -> (Result<Result<String, String>, Error>, Reads) {
        *self.store.data_mut() = reads;
        let done = self.call(tool, args).await;
        let reads = std::mem::replace(self.store.data_mut(), Reads::Closed);
        (done, reads)
    }

    pub(crate) async fn act(
        &mut self,
        action: Action,
    ) -> Result<Result<Vec<Effect>, String>, Error> {
        let session = self.instance.quack_skill_session();
        self.store
            .run_concurrent(async |a| session.call_act(a, action).await)
            .await
            .and_then(|outcome| outcome)
            .map_err(Error::trapped)
    }

    pub(crate) async fn render(&mut self) -> Result<View, Error> {
        let session = self.instance.quack_skill_session();
        self.store
            .run_concurrent(async |a| session.call_render(a).await)
            .await
            .and_then(|outcome| outcome)
            .map_err(Error::trapped)
    }
}
