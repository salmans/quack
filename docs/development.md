# Building and testing quack

## Building

The [README](../README.md) lists what a build needs. Some details:

- The `clang` that targets `wasm32` is found under Homebrew (`llvm` or a versioned `llvm@N`) or on `PATH`,
  or is the one named in `CC_wasm32_unknown_unknown`. The syntax component needs it, as its parser is C.
- `wasm-tools` and `wac` must be recent enough for the component-model async ABI.
- `just install` puts `quack` into `~/.cargo/bin` and the skill into `~/.local/share/quack/review.wasm`.
  `CARGO_INSTALL_ROOT` moves the binary (into its `bin/`) and `XDG_DATA_HOME` moves the skill.
- quack runs `claude` on your subscription and never sets `ANTHROPIC_API_KEY`.

## Testing

`just gate` runs everything that needs no network. The live end-to-end test drives the real agent with
`--model haiku` over `crates/quack/fixture` and spends a little subscription quota:

```
just components
cargo test -p quack live -- --ignored --nocapture
```

## Recipes

| recipe | does |
|---|---|
| `just install` | `components`, then installs `quack` with `cargo install` and copies the skill to `$XDG_DATA_HOME/quack/review.wasm` |
| `just components` | builds `batch`, `walker`, `feedback`, `github`, `reading`, `web`, `syntax`, `review`, wraps them as components, composes them into `target/quack/review.wasm`, validates |
| `just probe` | builds the test-only skill `crates/host/tests/probe` into `target/quack/fixtures/probe.wasm` |
| `just test` | `components` and `probe`, then `cargo test --workspace` |
| `just validate` | `wasm-tools validate` on each component and on the composed skill |
| `just capabilities` | asserts each component's imports and exports are exactly its world's, with no `wasi:*` |
| `just gate` | `cargo fmt --check`, `cargo clippy -D warnings`, `test`, `validate`, `capabilities` |

## How components are built

Each crate under `components/` is compiled for `wasm32-unknown-unknown` as a core module carrying its
`wit-bindgen` type information, then wrapped with `wasm-tools component new`. That target has no WASI, so the
component imports only what its world names. Building for `wasm32-wasip2` instead pulls in about fifteen
`wasi:cli`, `wasi:io` and `wasi:clocks` imports through the standard library, which would break capability
by import. `wac plug` then plugs `batch`, `walker`, `feedback`, `github`, `reading`, `web` and `syntax` into `review`. The
result reaches the host only through `quack:workspace`'s `files`, `search`, `history`, `forge` and `web`, and
exports only `quack:skill/session`. Everything that is GitHub's lives in the `github` component, which alone calls
`forge`: the host only makes the GET it is asked for, of a repository's path, and the fetch and checkout.

The review component itself imports none of `files`, `search`, `forge` and `web`: the agent's reading tools are the
`reading` component's. It exports a toolbox, the tools as a manifest lists them and a `call`, and knows nothing of
reviews, so another skill can plug it in as it is. Interfaces that hold only types (`quack:workspace/types` and
`forge-types`, `quack:skill/tools` and `quack:skill/view`) show as imports too, but give a component nothing to call.

To give a skill another toolbox, write a component that exports an interface of the same two functions, on
`components/kit`: a tool is a type, whose doc comment and fields are the description and schema the agent gets. Add
the component to `plugs` in the `justfile`, its imports and exports to `just capabilities`, and its interface to
`wit/review.wit`.

Several contract functions are `async func` (the component-model async ABI, WASI Preview 3). They need no
`wasi:*` import on this route: guests enable `wit-bindgen`'s `async` feature and the host runs every export
through wasmtime's `component-model-async` on tokio. [`async.md`](async.md) holds the rules a component must respect.

Wrapped parts are in `target/quack/parts/`, the composed skill is `target/quack/review.wasm`.
