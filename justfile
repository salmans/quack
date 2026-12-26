# The components plugged into the review skill, each under `components/`.
plugs := "batch walker feedback github reading web syntax"
wasm_target := "wasm32-unknown-unknown"
out := "target/quack"
probe := "crates/host/tests/probe"

default: gate

# Build the components (cdylib only for wasm; natively they are rlibs), wrap them, compose them into target/quack/review.wasm.
components:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p {{out}}/parts
    source components/syntax/toolchain.sh
    plugs=()
    for c in {{plugs}} review; do
        cargo rustc --quiet --release --target {{wasm_target}} -p $c --crate-type cdylib
        wasm-tools component new target/{{wasm_target}}/release/$c.wasm -o {{out}}/parts/$c.wasm
        [ $c = review ] || plugs+=(--plug {{out}}/parts/$c.wasm)
    done
    wac plug {{out}}/parts/review.wasm "${plugs[@]}" -o {{out}}/review.wasm
    just validate

# Build in release mode, install the quack binary with cargo (into $CARGO_INSTALL_ROOT, by default ~/.cargo/bin) and the skill where it finds it, $XDG_DATA_HOME/quack (by default ~/.local/share/quack).
install: components
    cargo install --quiet --locked --path crates/quack --target-dir target
    mkdir -p "${XDG_DATA_HOME:-$HOME/.local/share}/quack"
    cp {{out}}/review.wasm "${XDG_DATA_HOME:-$HOME/.local/share}/quack/review.wasm"

validate:
    for c in {{plugs}} review; do wasm-tools validate {{out}}/parts/$c.wasm; done
    wasm-tools validate {{out}}/review.wasm

# Build the test-only probe skill the host's session tests drive, into target/quack/fixtures/probe.wasm.
probe:
    mkdir -p {{out}}/fixtures
    cargo build --quiet --release --target {{wasm_target}} --manifest-path {{probe}}/Cargo.toml --target-dir target
    wasm-tools component new target/{{wasm_target}}/release/probe.wasm -o {{out}}/fixtures/probe.wasm
    wasm-tools validate {{out}}/fixtures/probe.wasm

test: components probe
    cargo test --workspace

# Runs the real agent over seeded changes at each depth and prints how often it planned within
# the depth and picked the seeded bug as a key place; it uses subscription quota. `runs` is how
# many times each depth is tried.
eval runs="3": components
    QUACK_EVAL_RUNS={{runs}} cargo test -p quack evals -- --ignored --nocapture --test-threads=1

# Each component imports and exports exactly what its world allows, and no wasi. `workspace/types`,
# `workspace/forge-types`, `skill/tools`, `skill/score` and `skill/view` hold only types, so importing them reaches nothing.
capabilities:
    just world {{out}}/parts/batch.wasm "import quack:skill/score@0.1.0" "import quack:workspace/types@0.1.0" "export quack:batch/findings@0.1.0"
    just world {{out}}/parts/walker.wasm "import quack:workspace/types@0.1.0" "import quack:workspace/files@0.1.0" "export quack:walk/walker@0.1.0"
    just world {{out}}/parts/feedback.wasm "import quack:skill/score@0.1.0" "import quack:workspace/types@0.1.0" "export quack:feedback/reads@0.1.0"
    just world {{out}}/parts/github.wasm "import quack:workspace/forge-types@0.1.0" "import quack:workspace/forge@0.1.0" "export quack:change/pulls@0.1.0"
    just world {{out}}/parts/reading.wasm "import quack:skill/tools@0.1.0" "import quack:workspace/types@0.1.0" "import quack:workspace/files@0.1.0" "import quack:workspace/search@0.1.0" "import quack:workspace/history@0.1.0" "export quack:reading/toolbox@0.1.0"
    just world {{out}}/parts/web.wasm "import quack:skill/tools@0.1.0" "import quack:workspace/web@0.1.0" "export quack:web/toolbox@0.1.0"
    just world {{out}}/parts/syntax.wasm "import quack:skill/tools@0.1.0" "import quack:workspace/types@0.1.0" "import quack:workspace/files@0.1.0" "import quack:workspace/search@0.1.0" "export quack:syntax/toolbox@0.1.0" "export quack:syntax/definitions@0.1.0"
    just world {{out}}/parts/review.wasm "import quack:batch/findings@0.1.0" "import quack:walk/walker@0.1.0" "import quack:feedback/reads@0.1.0" "import quack:change/pulls@0.1.0" "import quack:reading/toolbox@0.1.0" "import quack:web/toolbox@0.1.0" "import quack:syntax/toolbox@0.1.0" "import quack:syntax/definitions@0.1.0" "import quack:skill/tools@0.1.0" "import quack:skill/score@0.1.0" "import quack:skill/view@0.1.0" "import quack:workspace/types@0.1.0" "import quack:workspace/forge-types@0.1.0" "import quack:workspace/history@0.1.0" "export quack:skill/session@0.1.0"
    just world {{out}}/review.wasm "import quack:skill/tools@0.1.0" "import quack:skill/score@0.1.0" "import quack:skill/view@0.1.0" "import quack:workspace/types@0.1.0" "import quack:workspace/files@0.1.0" "import quack:workspace/search@0.1.0" "import quack:workspace/forge-types@0.1.0" "import quack:workspace/forge@0.1.0" "import quack:workspace/history@0.1.0" "import quack:workspace/web@0.1.0" "export quack:skill/session@0.1.0"

[private]
[positional-arguments]
world file +expected:
    #!/usr/bin/env bash
    set -euo pipefail
    file=$1; shift
    actual=$(wasm-tools component wit "$file" \
        | awk '/^world root/ {w=1; next} w && /^}/ {exit} w && NF {sub(/;$/, ""); print $1, $2}' | sort)
    expected=$(printf '%s\n' "$@" | sort)
    if [ "$actual" != "$expected" ]; then
        printf '%s: world mismatch\n--- expected\n%s\n--- actual\n%s\n' "$file" "$expected" "$actual" >&2
        exit 1
    fi
    echo "$file: ok"

gate:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo fmt --manifest-path {{probe}}/Cargo.toml -- --check
    cargo clippy --manifest-path {{probe}}/Cargo.toml --target {{wasm_target}} --target-dir target -- -D warnings
    just test
    just validate
    just capabilities
