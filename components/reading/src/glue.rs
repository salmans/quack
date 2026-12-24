use kit::history;
use kit::tools::Tool;
use kit::types::{Failure, Span};

use crate::bindings::exports::quack::reading::toolbox::Guest;
use crate::bindings::quack::workspace::files;
use crate::bindings::quack::workspace::search::{self, Hits, Listing, Query};
use crate::code::Code;
use crate::tools;

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

impl Guest for Component {
    fn tools() -> Vec<Tool> {
        tools::tools()
    }

    async fn call(tool: String, args: String) -> Result<String, String> {
        tools::call(&Imports, &tool, &args).await
    }
}

struct Imports;

impl Code for Imports {
    async fn lines(&self, path: &str) -> Result<u32, Failure> {
        files::line_count(path.to_owned()).await
    }

    async fn text(&self, span: Span) -> Result<Vec<String>, Failure> {
        files::read(span).await
    }

    async fn grep(&self, query: Query) -> Result<Hits, search::Refusal> {
        search::grep(query).await
    }

    async fn glob(
        &self,
        pattern: String,
        within: Option<String>,
    ) -> Result<Listing, search::Refusal> {
        search::glob(pattern, within).await
    }

    async fn git(&self, args: Vec<String>) -> Result<String, history::Refusal> {
        history::git(args).await
    }
}
