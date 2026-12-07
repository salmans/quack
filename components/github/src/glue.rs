use std::cell::RefCell;

use crate::bindings::exports::quack::change::pulls::{Guest, Pull, Refusal};
use crate::bindings::quack::workspace::forge::{self, Failure, Source};
use crate::pull::{self, Forge};

// Reached only through `with_borrow*`, whose closures are sync, so no borrow outlives an await.
thread_local! {
    static OPENED: RefCell<Option<Pull>> = const { RefCell::new(None) };
}

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

impl Guest for Component {
    async fn open(reference: String) -> Result<Pull, Refusal> {
        let pull = pull::open(&Imports, &reference).await?;
        OPENED.with_borrow_mut(|opened| *opened = Some(pull.clone()));
        Ok(pull)
    }

    fn opened() -> Option<Pull> {
        OPENED.with_borrow(Clone::clone)
    }
}

struct Imports;

impl Forge for Imports {
    async fn get(&self, path: String) -> Result<String, Failure> {
        forge::get(path).await
    }

    async fn checkout(&self, source: Source) -> Result<String, Failure> {
        forge::checkout(source).await
    }
}
