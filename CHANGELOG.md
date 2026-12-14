# Changelog

## Unreleased

- `rra shrink` (and the MCP tool `rra_shrink`): reduces every kind of disagreement in a suite to
  the simplest call that still shows it, and writes one case per bug. On the quickstart, 222
  fuzzed divergences become 41 calls such as `normalize("0a")` and `average([null,0])`. It needs
  only the two drivers, so it works whatever the original's language.

## 0.1.1 - 2026-12-09

- The npm package `rust-rewrite-anything` is published. The 0.1.0 release reached only the
  platform packages, so `npm i -g rust-rewrite-anything` and the plugin's MCP server could not
  install.

## 0.1.0 - 2026-12-01

First public release.

- Plan a migration: `map` (tree-sitter: JavaScript/TypeScript, Python, Go, C/C++, Ruby, PHP),
  `assess`, `plan`, `port`.
- Prove it: `capture`, `verify`, `fuzz` (differential, with kinds of disagreement),
  `mutants`, `gate`, `report`, hash-chained ledger, signed approvals (`approve`, people only).
- Move real traffic: shims for JavaScript and Python (`rra shim`), `bridge` (PyO3, napi-rs),
  `http-driver`, `proxy`, `profile`, `promote`.
- For agents: `rra mcp` (18 tools), a plugin with a skill for Claude Code and Codex, `setup`.
- Install with `npm i -g rust-rewrite-anything`, prebuilt for Linux, macOS and Windows.
