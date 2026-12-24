use kit::tools::Tool;
use kit::types::{Failure, Span};

use crate::bindings::exports::quack::syntax::{definitions, toolbox};
use crate::bindings::quack::workspace::files;
use crate::bindings::quack::workspace::search::{self, Hits, Query, Refusal};
use crate::code::Code;
use crate::{find, tools};

struct Component;

crate::bindings::export!(Component with_types_in crate::bindings);

impl toolbox::Guest for Component {
    fn tools() -> Vec<Tool> {
        tools::tools()
    }

    async fn call(tool: String, args: String) -> Result<String, String> {
        tools::call(&Imports, &tool, &args).await
    }
}

impl definitions::Guest for Component {
    async fn among(name: String, paths: Vec<String>) -> Vec<Span> {
        find::among(&Imports, &name, &paths)
            .await
            .into_iter()
            .map(|found| found.span())
            .collect()
    }
}

struct Imports;

impl Code for Imports {
    async fn text(&self, path: &str) -> Result<String, Failure> {
        let path = path.to_owned();
        let last = files::line_count(path.clone()).await?;
        if last == 0 {
            return Ok(String::new());
        }
        let first = 1;
        let lines = files::read(Span { path, first, last }).await?;
        Ok(lines.join("\n"))
    }

    async fn grep(&self, query: Query) -> Result<Hits, Refusal> {
        search::grep(query).await
    }
}
