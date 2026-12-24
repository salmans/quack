# Agent transport

How `crates/agent` runs Claude Code headless and serves it tools. Claude Code 2.1.332, `rmcp` 3.12.0,
`axum` 0.8. Everything here was observed in a run unless marked (inferred) or (untested).

## Command line

Run from the root of the repo under review, with the parent-session variables removed (below).

```
claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages \
  --tools "" \                  # Read,Grep,Glob when reads = "claude"
  --allowedTools mcp__<server>__<tool>,...        # or the whole server: mcp__<server>
  --permission-mode dontAsk --permission-prompts none \
  --strict-mcp-config --setting-sources project --settings '{"autoMemoryEnabled":false}' \
  --disable-slash-commands --append-system-prompt '<skill prompt>' \
  --mcp-config '{"mcpServers":{"<server>":{"type":"http","url":"http://127.0.0.1:<port>/mcp"}}}' \
  --session-id <uuid>          # a later process resumes with: --resume <uuid>
```

- `--tools` is what makes the agent read-only. It replaces the default set of 26 tools. It is empty when the
  skill's own `Read`, `Grep` and `Glob` stand in for the agent's, which is the `reads` setting's default. Glob
  and Grep exist only when named there. `dontAsk` alone is not enough: with the default tools it auto-approved `Bash ls`.
- MCP tools must be listed in `--allowedTools`, or `dontAsk` denies every call.
- `--setting-sources project` drops the user's skills and plugins. It does NOT drop instruction files: the
  agent still loads the reviewed repo's `CLAUDE.md` and `.claude/CLAUDE.md`, the owner's `~/.claude/CLAUDE.md`,
  and any `CLAUDE.md` in a parent directory. `CLAUDE.local.md` is not loaded. So the project's rules reach the
  agent, along with the owner's global ones.
- `--strict-mcp-config` drops the claude.ai connectors. Auto-memory needs the `--settings` entry. With the
  agent's own reading tools that entry also has a `permissions.deny` rule for each pattern of `never`. Pass
  `--permission-mode` always; the user's settings default it to `auto`.
- `--system-prompt-snapshot off` is passed on every launch, so a resumed session runs under the skill's current
  prompt. Without it a changed `--append-system-prompt` is ignored on `--resume`.
- `--bare` cannot be used: it requires an API key.
- Environment to strip from the child: `CLAUDECODE`, `CLAUDE_PID`, `CLAUDE_EFFORT`, every `CLAUDE_CODE_*`.
  Never set `ANTHROPIC_API_KEY`.

## Wire

- One line on stdin per owner turn: `{"type":"user","message":{"role":"user","content":"…"}}`
- Nothing arrives on stdout until the first line is written. `system/init` is sent at the start of every turn.
- stdout event types: `system` (`init`, `status`, `thinking_tokens`, `permission_denied`), `stream_event`
  (`message_start`, `content_block_start`, `content_block_delta` with `text_delta` / `input_json_delta`,
  `content_block_stop`, `message_delta`, `message_stop`), `assistant`, `user` (tool results),
  `rate_limit_event`, `result` (`success` | `error_during_execution`).
- A turn ends at `result`. The process stays alive between turns. Closing stdin ends it in about half a second.
- A running turn is interrupted, without killing the process, by writing
  `{"type":"control_request","request_id":"<uuid>","request":{"subtype":"interrupt"}}`. The turn ends with
  `result/error_during_execution` and `terminal_reason: "aborted_streaming"`, and the process takes the next turn.
- A turn written before the previous `result` is unpredictable: it may be folded into the running turn (one
  result for two writes) or run as its own. The `agent` crate makes this unrepresentable: a turn borrows the
  agent until it ends.
- Per-turn usage and cost are in the result's `model_usage_since_last_result`.

## MCP inside the host

- `StreamableHttpService<_, LocalSessionManager>` mounted at `/mcp`, bound to `127.0.0.1:0`.
- The agent sees tools as `mcp__<server>__<tool>`.
- Claude Code gives up on a request to an HTTP server after 60 s, and on an idle call after 5 minutes. A tool
  may wait for the owner's leave, so the server's entry in `--mcp-config` has a `timeout` of a day, in
  milliseconds, which raises both.
- An answer longer than 50,000 characters is saved to a file under `~/.claude/projects/` and the agent is told its
  path, which it would then have to ask the owner to read. Each tool in `tools/list` therefore carries
  `_meta["anthropic/maxResultSizeChars"]`, which raises that to more than any tool gives.
- Each `tools/call` carries `_meta["claudecode/toolUseId"]`, equal to the `tool_use` id on stdout.
- The handler runs 2 to 5 ms after the `tool_use` block completes on stdout, always after the `assistant` event.
- Tools are declared at run time from a skill's manifest (name, description, JSON Schema), so the server
  implements `ServerHandler::list_tools` and `call_tool` directly, not rmcp's `#[tool]` macros.

## Sessions

- Transcripts live in `~/.claude/projects/<cwd, / and . as ->/<session-id>.jsonl`.
- `--resume <uuid>` finds the session from any cwd, but tools then run in the new cwd. Resume from the repo root.
- The MCP config is not stored: a resumed process can be given a new port.
- An unknown id gives `result/error_during_execution` and a message on stderr.

## Timing (haiku)

A model round trip is 0.8 to 1.2 s; a turn with two or three tool calls is 3 to 5 s. `result.total_cost_usd`
is cumulative for the session and notional on a subscription.

## Open

- Under the session scratch directory (`/private/tmp/claude-501/...`) no `CLAUDE.md` loads at all, not even the
  owner's. The cause is unknown. Tests that depend on instruction files must run elsewhere.
- Four built-in plugins still load. They add no tools.
