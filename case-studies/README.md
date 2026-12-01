# Case studies

Real code ported to Rust and checked with `rra`. Each folder has the original's drivers, the Rust
port, the evidence (`.rra/ledger.jsonl` and `.rra/report.html`) and a `run.sh` that reproduces
every number from scratch.

| Case study | Original | Result |
|---|---|---|
| [node-semver](node-semver/) | npm's version parser (JavaScript) | 206,086 / 206,086 calls, error messages included; mutants, fuzzing, bridges, HTTP |
| [polyglot](polyglot/) | Go `path`, Ruby `Shellwords`, PHP text functions, Python `colorsys`, zlib through its C ABI, a numba N-body simulation | 100% on every suite, and the bugs fuzzing found after that |

`rra` must be on your `PATH`, or built at the repository root with `cargo build --release`.
