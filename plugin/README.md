# rra plugin for coding agents

This plugin teaches Claude Code and Codex to rewrite code in Rust **and prove the port behaves
like the original**, with [rra](https://github.com/juanpiarnay/rra).

The agent writes the Rust. rra does the rest:

- **Before porting:** maps the codebase (JavaScript/TypeScript, Python, Go, C/C++, Ruby, PHP),
  says which modules to port and which to keep (with reasons), and plans waves.
- **While porting:** records what the original actually does and checks the port against it,
  call by call, with exact numbers and exact error messages.
- **After it passes:** fuzzes original and port side by side, plants mutants in the port to find
  behavior nothing checks, and gates on all of it.
- **Every step** goes into a hash-chained ledger. Approvals stay with you: the agent can't sign
  them.

## Install

Claude Code:

```text
/plugin marketplace add juanpiarnay/rra
/plugin install rra@rra
```

Codex: add the repository as a plugin marketplace and install `rra`.

The plugin starts `rra mcp` with `npx`, so it needs Node.js 18+ and downloads a prebuilt `rra`
binary from npm on first use (Linux and macOS on x64 and arm64, Windows on x64). Nothing else to install.

## Use

Ask for what you want: "port `src/parser.py` to Rust", "plan a migration of this repo to Rust",
"check this Rust port against the original", "route `/search` to the Rust server safely". The
skill tells the agent the order (map → assess → plan → port → capture → verify → fuzz → mutants
→ gate) and the rules (exact errors, no silent behavior changes, no self-approval).

What it contains: the skill `rust-rewrite-anything` (with pages on drivers, verification and
migrating live traffic) and the MCP server `rra` (18 tools).
