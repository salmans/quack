use kit::tools::Tool;

use crate::bindings::exports::quack::web::toolbox::Guest;
use crate::bindings::quack::workspace::web::{self, Found, Page, Refusal};
use crate::tools::{self, Web};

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

impl Web for Imports {
    async fn fetch(&self, address: String) -> Result<Page, Refusal> {
        web::fetch(address).await
    }

    async fn search(&self, query: String) -> Result<Found, Refusal> {
        web::search(query).await
    }
}
