# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

quack is an interactive code review tool for the terminal. An AI agent (Claude Code, headless, on the owner's
subscription) walks the owner through code one piece at a time; findings collect in a batch; nothing in the
reviewed tree changes. The review rules live in a WebAssembly component that implements one skill. The host
is uniform plumbing that could run any skill. `README.md` says how to install and run it, and `docs/` has a page for each part of using it.

## Commands

```sh
just gate                      # fmt, clippy -D warnings, components, all tests, wasm validation, capability check
just components                # build batch, walker, feedback, github, reading, web, syntax, review; wrap; compose into target/quack/review.wasm
just test                      # components and the probe skill, then cargo test --workspace
cargo test -p walker           # one crate (component logic is tested natively)
cargo test -p host --test session a_trap    # tests whose name matches
cargo run -p tui --example demo             # the interface on a scripted fixture, no agent
cargo run -p quack -- <dir>                 # a real session (needs `just components`)
just install                   # release binary on PATH and the skill under ~/.local/share/quack
just eval                      # the real agent planning a seeded change at each depth, scored over runs; uses quota
cargo test -p quack live -- --ignored --nocapture   # live tests against the real CLI; they use subscription quota
```

Host and binary tests load `target/quack/review.wasm`, so run `just components` (or `just test`) first.

## Architecture

- `wit/` is the contract. `wit/deps/skill/` is what any skill is to the host. `session` has a manifest (prompt,
  tools, commands), `call` for the agent's tool calls, `act` for the owner's actions, `render` for the view
  (panes as data, and gauges, the status in measures that the interface draws in its place), and effects; what a
  tool is, what the view is made of and how much a thing matters are in `tools`, `view` and `score`, which hold only types. `wit/deps/workspace/` is
  what the host gives a skill: `files`, `search`, `history` (read-only git) and `forge` (a GET of the forge's API
  through the owner's `gh`, and a change's commit fetched and checked out under `.quack/changes/`); `web` is a page
  by `curl` and a search; `types` and `forge-types` have what they name. A type more than one interface names goes in a types-only interface, so that no component imports a
  capability for a name. `batch`, `walk`, `feedback`, `change` (a pull request opened for review), `reading`, `web` and `syntax`
  are what is plugged into the review skill.
- `components/` are built for `wasm32-unknown-unknown`, wrapped with `wasm-tools component new`, and composed
  with `wac plug`. They import no `wasi:*`; `just capabilities` asserts each one's exact imports and exports.
  `batch` stores findings, `walker` holds the plan and what has been seen, `feedback` keeps the agent's read of
  each piece shown, what reviewers wrote on the forge, and what the owner made of each observation (a recommendation reaches the batch only once the
  owner confirms it), `github` knows GitHub (a pull request's reference, its API paths and answers, the ref
  its head is kept under) and is the only component that imports `forge`, `reading` is the agent's tools for the code (`Read`, `Grep`,
  `Glob`, `git`), a toolbox any skill can plug in, and the only one that searches or reads a file's text, `web` is a toolbox too, the only one that reaches the web, and turns a page into text marked as strangers' words, `syntax` is a toolbox and the only one that parses code (Rust, by tree-sitter, which is C: `toolchain.sh` finds a clang that targets wasm32 for it), and tells the review which of several places defines a name dug into, `review` is the skill: it maps tools, commands and verbs onto the others and renders
  the view. Its `depth.rs` is the one table of the depths (a plan's room, the share a change of depth leaves the files
  left), `stops.rs` the places a plan picked with their weights, `ahead.rs` the preview of the next stop when the owner moves on (a reference, so the walk and the agent's choices are untouched), `blind.rs` the hiding of the agent's read until the owner gives theirs, `look.rs` the second look at an earlier batch with its pane, `bookmarks.rs` the lines the owner bookmarked and their pane, `trail.rs` the pane of what was dug through, `score.rs` the one table of the scores (their words, their order, what the agent must give with a loud one; the interface draws them as a quacking duck in `style.rs`), `define.rs` the search that finds a name's definition with no agent (`syntax` picks among several in Rust; what it cannot settle goes to the aide as an `ask` effect), and `pace.rs` how the owner leaves each piece,
  from which the review offers another depth; all three are rebuilt by replay. Its `change.rs` reads the diff of the file on screen, through `history`, from the base the plan or the
  pull request gives; the agent never marks a change. Each has `bindings.rs` (the only declaration of
  contract types), logic modules that take imports as traits, and a thin `glue.rs`. `kit` is no component but the
  library those with tools for an agent share: a tool as a type (its description, schema and decoding), and the
  bindings of `skill/tools`, `workspace/types` and `workspace/history`, which they take with `with`. Its world must
  import nothing that one of its users may not.
- `crates/host` runs a skill with wasmtime. A `Session` is an event log: every `call` and `act` is written
  with its outcome AND every read the skill made from the host during it. Opening a session replays the log
  into a fresh instance and serves those reads back, so replay never touches the repository. A trap is
  recovered by replaying without the trapping event.
  `Session::check` replays without opening the log for writing; `quack check` uses it.
  A tool's `manner` in the manifest says how it runs: one that `acts` is an event; one that `reads`, or
  `stands-in` for the agent's own tool, runs through `reader.rs` in a fresh instance beside the session, is no
  event, and may wait for the owner. `permit.rs` is the one authority on what the agent may reach: every import's
  answer passes its `Gate`. An event cannot wait, so what would be asked is refused there.
- `crates/agent` runs `claude -p` with stream-json both ways and serves a skill's tools to it over an
  in-process MCP server. By default the agent has none of its built-in tools (the skill's stand in for
  them); `reads = "claude"` gives it Read, Grep, Glob; the flag set and what each
  flag does are in `docs/transport.md`.
- `crates/tui` is a screen model, a pure `draw`, and key handling that returns intents. `keymap.rs` has one
  table of keys for each style (`Keys`: Emacs's, and Vim's, which borrows the rows of the contexts where both
  are the same), and the table of the style in use
  serves the handler, the hint line and the help pane (`help.rs`, the screen's own pane and command). Nothing else spells a key: code in the crate asks `keymap::bound`, and text from outside it (the skill, the core) writes `{key <command>}`, which `keymap::spell` fills in when the screen takes the text. `search.rs` is the search of whichever place has focus. `call.rs` is the one table of which command does what a key's `Op` does, or that none can; a new `Op` needs its row. `cue.rs` is the one table of the marks a line opens with, and
  `message.rs` draws the agent's text with them and its folds; `skill/review.md` tells the agent of the same
  marks, so change them together. `diagram.rs` is the only place that knows the crate that draws Mermaid.
  `asking.rs` is the question of an agent that waits for the owner's leave, which takes no key that types.
  `motion.rs` is what moves for a moment after the view changes, counted in ticks.
  `sheet.rs` lays a file's lines and the lines a change removed out as rows: the pane scrolls by row, the
  cursor and a marked range stay lines of the file.
- `crates/quack` wires them. `core.rs` is the single owner of the session, the screen and the agent's turns;
  everything reaches it as one ordered stream of inputs. `notes.rs` alone knows where the owner's notes live
  (`.quack/<skill>.md`, self-ignoring, and `<config>/quack/<skill>.md`) and appends them to the skill's prompt.
  `settings.rs` is the one order of precedence for the standing settings (flag, session, `QUACK_`
  variable, `config.rs`'s `<config>/quack/config.toml`, default); `highlight.rs` is the highlight. `standing.rs` holds the settings
  while a session runs, fills the settings box (`crates/tui/src/tuning.rs`, which knows no setting by name) and keeps what the owner turns there through `config::keep`. A setting that is a command of the skill (`depth`, `blind`) reaches a new
  session through `Opening::at`; what an ended session kept is carried to `.quack/` by `notes.rs`.
- `follow.rs` in `crates/quack` is the editor that follows the code: `Emacs` (all its elisp is in
  `follow/emacs.rs`, including the `quack-piece` face it defines for the `highlight` setting unless
  the owner defined it, and the overlays that mark a change under the piece), `Neovim` (asked through `nvim --server --remote-expr`; all its Lua is in `follow/neovim.lua`, sent whole with each question, whose arguments travel as JSON and never as code), a command `Template`, or a test `Script`, run on a task of its own. The core decides
  when to send (in `refresh`, by comparing the view's code and its changes with what was last sent) and takes the
  editor's answers as `Input::Follow`; the screen learns only a `Reading` (pane, editor, or both).
- `skill/review.md` is the agent's prompt and `skill/aide.md` the aide's, embedded in the review component at
  build time. After changing either, rebuild the components.
- The aide is a second `claude -p` the manifest may ask for: its own prompt, built-ins and the tools that are
  its alone (`lay`). `terms.rs` splits the tools, `app.rs` starts it on the `aide` setting's model with the
  interface's help after its prompt, and `core.rs` sends it only `ask` effects and `/help` questions, never
  what the owner says; its tool calls reach the session as the agent's do, and the skill tells the agent of
  them with the owner's next remark.

## Rules that are easy to break

- Async (`docs/async.md`): no borrow of component state across an `.await`; a sync export (`render`) cannot
  wait on an async import; a trap poisons the whole composed instance.
- Every host import goes through `crates/host/src/read.rs` so that it is recorded and replayed. A new import
  needs an `Import` type, a `Read` variant and an adapter method that calls `ask`, nothing else.
- Nothing goes to the web before `Gate::visit` or `Gate::seek` has let it, the lookup of a name included, and what
  the owner is shown is exactly what is sent (`web.rs`): an address as it is serialized, a query with no unseen
  character. A search runs through the `Finder` the binary gives, which is `agent::search`.
- A path from the skill reaches the disk only through `Workspace::resolve`; `Workspace::lines` is for the owner's
  own screen. A git subcommand that prints contents must be told to leave the owner's secrets out, or be refused
  (`guard` in `rule.rs`).
- Read-only git is an allowlist (`crates/host/src/history/rule.rs`): an option not listed for a subcommand is
  refused. Adding one means reading that option's documentation for anything that writes or runs a program.
- Changing the text of a tool reply or a `[tool]` line changes replay outcomes: sessions recorded before it
  diverge on resume.

## Code shape

Design the type before the code. Every change and review is held to these:

- Invariants live in types, not call order. A parameter whose valid values are a subset of its type is a
  missing newtype or enum. A role is an enum, never an `Option`/`bool` pair.
- One authority per rule: extend the existing table, trait or path; do not add a second mechanism beside it.
  A tool, a command and a verb are each one type or one table entry that gives name, description, parsing
  and action together.
- Generated binding types are the vocabulary; no mirror copies of contract types.
- Names carry the concept: short verb or noun, no `get_`/`lookup_` prefixes, no `_for_`/`_by_` chains.
- A crate's surface is a small named set in `lib.rs`; no dependency's types in it.
- Comments are held to "Comments in the code" in `skill/review.md`: delete what restates the code or a signature,
  and keep only what a reader who sees nothing but the item would understand. Say what the code does now.
- No `unwrap`/`expect` outside tests; no `unsafe`.
- Everything the owner or the agent reads is a plain complete sentence.
- Commit subjects are imperative, subject only, and never mention AI or assistants.
