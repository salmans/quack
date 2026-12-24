use std::{
    collections::HashSet, fmt, future::Future, net::Ipv4Addr, str::FromStr, sync::Arc,
    time::Duration,
};

use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, JsonObject,
        ListToolsResult, MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::Error;

/// The MCP server name; the agent sees each tool as `mcp__skill__<tool>`.
const SERVER: &str = "skill";

/// How long the agent waits for a tool to answer. A tool may wait for the owner, who may be away.
const PATIENCE: Duration = Duration::from_secs(24 * 60 * 60);

/// The longest answer the agent is given as it is, in characters. A longer one it is told to read
/// from a file, which is outside the review and so would be asked of the owner.
const LONGEST: usize = 200_000;

/// A tool name: 1 to 64 ASCII letters, digits, `_` or `-`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ToolName(Arc<str>);

impl ToolName {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name the agent calls the tool by.
    pub(crate) fn qualified(&self) -> String {
        format!("mcp__{SERVER}__{}", self.0)
    }
}

impl FromStr for ToolName {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Error> {
        let legal = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if (1..=64).contains(&name.len()) && name.chars().all(legal) {
            Ok(ToolName(name.into()))
        } else {
            Err(Error::ToolName(name.to_owned()))
        }
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A tool the agent may call: a legal name, a description, and a JSON Schema object.
#[derive(Clone, Debug)]
pub struct Tool {
    name: ToolName,
    description: String,
    schema: Arc<JsonObject>,
}

impl Tool {
    pub fn new(name: &str, description: &str, schema: &str) -> Result<Tool, Error> {
        let name: ToolName = name.parse()?;
        let invalid = |reason: String| Error::Schema {
            tool: name.to_string(),
            reason,
        };
        let schema = match serde_json::from_str(schema) {
            Ok(Value::Object(schema)) => schema,
            Ok(other) => return Err(invalid(format!("found {other}"))),
            Err(e) => return Err(invalid(e.to_string())),
        };
        Ok(Tool {
            name,
            description: description.to_owned(),
            schema: Arc::new(schema),
        })
    }

    pub fn name(&self) -> &ToolName {
        &self.name
    }

    fn mcp(&self) -> rmcp::model::Tool {
        let mut meta = MetaObject::new();
        meta.insert("anthropic/maxResultSizeChars".into(), json!(LONGEST));
        rmcp::model::Tool::new(
            self.name.to_string(),
            self.description.clone(),
            self.schema.clone(),
        )
        .with_meta(meta)
    }
}

/// Answers the agent's tool calls: the tool's name and its arguments as JSON, in;
/// text for the agent, out. An `Err` reaches the agent as a failed tool call.
pub trait Handler: Send + Sync + 'static {
    fn call(
        &self,
        tool: ToolName,
        args: String,
    ) -> impl Future<Output = Result<String, String>> + Send;
}

impl<F, Fut> Handler for F
where
    F: Fn(ToolName, String) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<String, String>> + Send,
{
    fn call(
        &self,
        tool: ToolName,
        args: String,
    ) -> impl Future<Output = Result<String, String>> + Send {
        self(tool, args)
    }
}

/// An MCP server on 127.0.0.1 serving a fixed set of tools. It stops when the
/// last clone is dropped; an agent holds one while it runs.
#[derive(Clone)]
pub struct ToolServer(Arc<Served>);

struct Served {
    url: String,
    names: Vec<ToolName>,
    stop: CancellationToken,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl ToolServer {
    pub async fn start(tools: Vec<Tool>, handler: impl Handler) -> Result<ToolServer, Error> {
        let mut seen = HashSet::new();
        if let Some(twice) = tools.iter().find(|tool| !seen.insert(tool.name.clone())) {
            return Err(Error::DuplicateTool(twice.name.to_string()));
        }
        let names = tools.iter().map(|tool| tool.name.clone()).collect();
        let dispatch = Dispatch {
            tools: tools.into(),
            handler: Arc::new(handler),
        };
        let stop = CancellationToken::new();
        let config =
            StreamableHttpServerConfig::default().with_cancellation_token(stop.child_token());
        let service: StreamableHttpService<_, LocalSessionManager> =
            StreamableHttpService::new(move || Ok(dispatch.clone()), Default::default(), config);
        let router = axum::Router::new().nest_service("/mcp", service);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(Error::Listen)?;
        let port = listener.local_addr().map_err(Error::Listen)?.port();
        let serve =
            axum::serve(listener, router).with_graceful_shutdown(stop.clone().cancelled_owned());
        tokio::spawn(async move { serve.await });
        Ok(ToolServer(Arc::new(Served {
            url: format!("http://127.0.0.1:{port}/mcp"),
            names,
            stop,
        })))
    }

    /// The `--mcp-config` value that attaches this server.
    pub(crate) fn config(&self) -> String {
        let server =
            json!({"type": "http", "url": self.0.url, "timeout": PATIENCE.as_millis() as u64});
        json!({"mcpServers": {SERVER: server}}).to_string()
    }

    /// The names to permit with `--allowedTools`.
    pub(crate) fn allowed(&self) -> Vec<String> {
        self.0.names.iter().map(ToolName::qualified).collect()
    }
}

struct Dispatch<H> {
    tools: Arc<[Tool]>,
    handler: Arc<H>,
}

impl<H> Clone for Dispatch<H> {
    fn clone(&self) -> Self {
        Dispatch {
            tools: self.tools.clone(),
            handler: self.handler.clone(),
        }
    }
}

impl<H> Dispatch<H> {
    fn find(&self, name: &str) -> Option<&Tool> {
        self.tools.iter().find(|tool| tool.name.as_str() == name)
    }
}

impl<H: Handler> ServerHandler for Dispatch<H> {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    fn get_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
        self.find(name).map(Tool::mcp)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            self.tools.iter().map(Tool::mcp).collect(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(tool) = self.find(&request.name) else {
            let text = format!("no tool named {}", request.name);
            return Ok(CallToolResult::error(vec![ContentBlock::text(text)]).into());
        };
        let args = Value::Object(request.arguments.unwrap_or_default()).to_string();
        let result = match self.handler.call(tool.name.clone(), args).await {
            Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Err(text) => CallToolResult::error(vec![ContentBlock::text(text)]),
        };
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn tool(name: &str) -> Tool {
        Tool::new(name, "A tool.", r#"{"type":"object"}"#).unwrap()
    }

    async fn echo(tools: Vec<Tool>) -> ToolServer {
        ToolServer::start(tools, |tool: ToolName, args: String| async move {
            match tool.as_str() {
                "fail" => Err(format!("refused {args}")),
                _ => Ok(format!("{tool} got {args}")),
            }
        })
        .await
        .unwrap()
    }

    /// Posts one JSON-RPC request the way Claude Code does and returns its result.
    async fn rpc(server: &ToolServer, method: &str, params: Value) -> Value {
        let mut params = params;
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
        });
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let authority = server
            .0
            .url
            .trim_start_matches("http://")
            .trim_end_matches("/mcp");
        let mut stream = tokio::net::TcpStream::connect(authority).await.unwrap();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nConnection: close\r\n\
             MCP-Protocol-Version: 2026-07-28\r\nMcp-Method: {method}\r\n{name}\
             Content-Length: {}\r\n\r\n{body}",
            body.len(),
            name = match params["name"].as_str() {
                Some(name) => format!("Mcp-Name: {name}\r\n"),
                None => String::new(),
            },
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        let data = response
            .split("data: ")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap();
        serde_json::from_str::<Value>(data).unwrap()["result"].clone()
    }

    async fn call(server: &ToolServer, name: &str, args: Value) -> (String, bool) {
        let result = rpc(
            server,
            "tools/call",
            json!({"name": name, "arguments": args}),
        )
        .await;
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (text, result["isError"] == true)
    }

    #[test]
    fn names_of_letters_digits_underscores_and_dashes_are_legal() {
        for name in ["show", "record_finding", "a-1", &"x".repeat(64)] {
            assert!(name.parse::<ToolName>().is_ok(), "{name}");
        }
    }

    #[test]
    fn names_empty_long_or_with_other_characters_are_refused() {
        for name in ["", "a b", "a.b", "mcp/x", "é", &"x".repeat(65)] {
            assert!(
                matches!(name.parse::<ToolName>(), Err(Error::ToolName(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn a_schema_that_is_not_a_json_object_is_refused() {
        for schema in ["[]", "\"object\"", "null", "{", ""] {
            let refused = Tool::new("show", "Show.", schema);
            assert!(matches!(refused, Err(Error::Schema { .. })), "{schema:?}");
        }
    }

    #[tokio::test]
    async fn two_tools_with_one_name_are_refused() {
        let refused = ToolServer::start(
            vec![tool("show"), tool("show")],
            |_: ToolName, _: String| async { Ok(String::new()) },
        )
        .await;
        assert!(matches!(refused, Err(Error::DuplicateTool(name)) if name == "show"));
    }

    #[tokio::test]
    async fn the_list_names_each_tool_with_its_schema() {
        let schema = r#"{"type":"object","properties":{"n":{"type":"integer"}}}"#;
        let tools = vec![tool("echo"), Tool::new("count", "Count.", schema).unwrap()];
        let server = echo(tools).await;
        let listed = rpc(&server, "tools/list", json!({})).await;
        let names: Vec<_> = listed["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].clone())
            .collect();
        assert_eq!(names, [json!("echo"), json!("count")]);
        let longest = &listed["tools"][0]["_meta"]["anthropic/maxResultSizeChars"];
        assert_eq!(*longest, json!(LONGEST));
        assert_eq!(
            listed["tools"][1]["inputSchema"],
            serde_json::from_str::<Value>(schema).unwrap()
        );
    }

    #[tokio::test]
    async fn a_call_reaches_the_handler_with_its_arguments() {
        let server = echo(vec![tool("echo")]).await;
        assert_eq!(
            call(&server, "echo", json!({"a": 1})).await,
            (r#"echo got {"a":1}"#.into(), false)
        );
    }

    #[tokio::test]
    async fn a_handler_error_is_a_failed_tool_result() {
        let server = echo(vec![tool("fail")]).await;
        assert_eq!(
            call(&server, "fail", json!({})).await,
            ("refused {}".into(), true)
        );
    }

    #[tokio::test]
    async fn an_unknown_tool_is_a_failed_tool_result() {
        let server = echo(vec![tool("echo")]).await;
        assert_eq!(
            call(&server, "nope", json!({})).await,
            ("no tool named nope".into(), true)
        );
    }

    #[tokio::test]
    async fn the_agent_is_told_the_qualified_names_and_the_url() {
        let server = echo(vec![tool("echo"), tool("fail")]).await;
        assert_eq!(server.allowed(), ["mcp__skill__echo", "mcp__skill__fail"]);
        let config: Value = serde_json::from_str(&server.config()).unwrap();
        assert_eq!(config["mcpServers"]["skill"]["url"], json!(server.0.url));
        assert_eq!(config["mcpServers"]["skill"]["timeout"], json!(86_400_000));
    }

    #[tokio::test]
    async fn the_last_dropped_clone_stops_the_server() {
        let server = echo(vec![tool("echo")]).await;
        let authority = server
            .0
            .url
            .trim_start_matches("http://")
            .trim_end_matches("/mcp")
            .to_owned();
        let clone = server.clone();
        drop(server);
        assert!(tokio::net::TcpStream::connect(&authority).await.is_ok());
        drop(clone);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(tokio::net::TcpStream::connect(&authority).await.is_err());
    }
}
