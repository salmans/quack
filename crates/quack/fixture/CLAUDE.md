# thermo

A small temperature library.

## Rules

- Invariants live in types, not in call order.
- No `unwrap` outside tests: a function that can fail returns a `Result`.
