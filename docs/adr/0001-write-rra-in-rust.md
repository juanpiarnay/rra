# ADR 0001: Write rra in Rust

- Status: accepted
- Date: 2026-11-09

## Context
`rra` helps people move code to Rust. It needs fast repo walking, robust parsing of many languages, and a single binary that's easy to install.

## Decision
Implement `rra` in Rust (edition 2024, `unsafe_code = forbid`).

## Consequences
- Credibility: the tool lives by the standards it measures (we can run `rra verify`'s own checks on ourselves).
- Direct access to tree-sitter, ast-grep-core and rmcp as native crates.
- Single static binary; `cargo install` / `cargo binstall`.
- Slower early iteration than Python/TS; mitigated by small, agent-sized tasks.
