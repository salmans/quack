# Async rules (WASI Preview 3)

wasmtime 51.0.0, wit-bindgen 0.63.0, wasm-tools 1.263.0, wac-cli 0.12.0. All of this was observed in a run.

## Route

Components stay on `wasm32-unknown-unknown` + `wasm-tools component new` + `wac plug`. Async functions,
`stream<T>` and `future<T>` work there with no `wasi:*` import. The `wasm32-wasip3` target is not used: it adds
fourteen `wasi:cli` / `wasi:clocks` imports, resets `thread_local!` state between export calls, and traps on
`std::fs` in a synchronous export.

- Guest: `wit-bindgen` features `macros`, `realloc`, `async`, `std` (`async-spawn` only where a task is spawned).
  A WIT `async func` is an `async fn` in the bindings with no macro option. Imported async functions take owned
  arguments.
- Host: `wasmtime` feature `component-model-async`, tokio. In `bindgen!`, `exports: { default: async | store }`
  so that every export, sync ones too, is called through an `Accessor` inside `store.run_concurrent`. Without
  it a sync export fails at run time once any async import is linked. An async import is a `HostWithStore`
  trait method taking `&Accessor`.

## What a component must respect

1. **Exports are not serialized.** A call into an instance that is suspended in an `.await` runs at once.
   The host therefore runs one `call` or `act` at a time; `render` may arrive at any moment.
2. **No borrow of state across an `.await`.** A `RefCell` borrow held over an await panics when `render`
   arrives, and that is a trap. Read what is needed, drop the borrow, await, borrow again.
3. **A synchronous export cannot wait.** `render` and the other sync functions may call only sync imports.
   Blocking on an async import traps with "cannot block a synchronous task before returning".
4. **A trap poisons the whole composed instance.** Every later call fails with "cannot enter component
   instance". The host recovers by instantiating again and replaying the session log.
5. **There is no cancelling one call.** Dropping the host-side future leaves the guest task running. Only
   dropping the store stops it.

## Not tested

A stream with a slow host consumer; guest-side task cancellation; a sync export calling an async import that
completes immediately.
