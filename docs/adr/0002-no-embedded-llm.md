# ADR 0002: rra does not call LLMs by default

- Status: accepted
- Date: 2026-11-09

## Context
`rra` is AI-first, but agents (Claude Code, Codex, Cursor…) already have models, credentials, budgets and UIs. Embedding an LLM client would duplicate that, add secrets handling and tie us to vendors.

## Decision
`rra` produces facts and context packs and validates agent output against JSON schemas. It never needs an API key. An optional `--llm` mode may be added later behind a feature flag, and nothing may depend on it.

## Consequences
- Works with any agent through CLI or MCP.
- Deterministic and testable: same input, same facts.
- Judgement steps (assess verdicts, porting) require an agent in the loop.
