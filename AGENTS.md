# AGENTS.md

Instructions for coding agents (Claude Code, Codex, Cursor, Gemini CLI…) working on this
repository.

## The project

`rra` (rust-rewrite-anything) plans the migration of a codebase to Rust and verifies the port
against the original program, recording every step in a hash-chained ledger. `README.md` explains
what it does, `docs/ARCHITECTURE.md` how it's built, and `docs/PROTOCOL.md` how it talks to
programs (read it before touching a driver).

## Commands

```bash
just ci          # what CI runs: fmt check, clippy -D warnings, tests
just test        # cargo test --workspace
just run -- map  # run the CLI, e.g. just run -- -C fixtures/polyglot-mini map
```

Without `just`: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.

## Rules

- **Tests with every behavior change.** Use the fixtures in `fixtures/`; add a fixture rather than
  building a repository inside a test when the structure matters.
- **No `unsafe`** (forbidden workspace-wide) and no `unwrap()` / `expect()` outside tests.
- **Library first.** Logic lives in the library crates; `rra-cli` parses arguments, calls them and
  prints the result.
- **Schemas are public.** Changing a public type in `rra-core` or any JSON artifact's schema needs
  an ADR in `docs/adr/` and a `schema` bump.
- **Language-agnostic core.** Only `rra-map/src/langs/` may branch on the source language.
- **Optional tools stay optional.** When an external tool is missing, say so and skip that check.
- **New dependencies** go in `[workspace.dependencies]` and are used with `.workspace = true`.
- **Public items are documented** (`missing_docs` is on).
- `rra` never calls a model (ADR 0002).
- Never edit a `.rra/ledger.jsonl` by hand; regenerate the evidence instead.
- Never run `rra approve` and never use a `human:` actor. Approvals are a person's signature; ask
  the person to run it.
