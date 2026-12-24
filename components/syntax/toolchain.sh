# Sourced before the components are built: the syntax component's parser is C, so it needs a clang
# that targets wasm32, which Apple's does not, and the C headers that come with tree-sitter.
if [ -z "${CC_wasm32_unknown_unknown:-}" ]; then
    for clang in /opt/homebrew/opt/llvm*/bin/clang /usr/local/opt/llvm*/bin/clang "$(command -v clang || true)"; do
        if [ -x "$clang" ] && grep -q wasm32 <<<"$("$clang" --print-targets 2>/dev/null)"; then
            export CC_wasm32_unknown_unknown=$clang
            if [ -x "$(dirname "$clang")/llvm-ar" ]; then
                export AR_wasm32_unknown_unknown=${AR_wasm32_unknown_unknown:-$(dirname "$clang")/llvm-ar}
            fi
            break
        fi
    done
fi
if [ -z "${CC_wasm32_unknown_unknown:-}" ]; then
    echo "No clang here targets wasm32. Install LLVM (brew install llvm), or name one in CC_wasm32_unknown_unknown." >&2
    exit 1
fi
language=$(cargo metadata --format-version 1 --locked | grep -o '"manifest_path":"[^"]*/tree-sitter-language-[^"/]*/Cargo.toml"' | head -1 | cut -d'"' -f4)
export CFLAGS_wasm32_unknown_unknown="${CFLAGS_wasm32_unknown_unknown:-} -I$(dirname "$language")/wasm/include"
