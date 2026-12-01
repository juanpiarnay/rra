default: ci

# What CI runs
ci: fmt-check clippy test

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all --check

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

# Usage: just run -- -C fixtures/polyglot-mini map
run *ARGS:
    cargo run -q -p rra-cli -- {{ARGS}}
