# Changelog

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
