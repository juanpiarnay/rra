# Contributing

Thanks for your interest in `rra`. Bug reports, ports you checked with it, and pull requests are all
welcome.

## Reporting a problem

Open an issue with the smallest inputs that show it: a few JSONL lines and the two drivers are
usually enough. Say which version and platform you used, and whether you ran `rra` from the command
line or through an agent.

## Pull requests

1. Fork, then create a branch from `main`.
2. Make the change with a test (see `AGENTS.md` for the project's rules; they apply to people too).
3. Run `just ci` (or the three cargo commands in `AGENTS.md`). CI runs the same checks on Linux,
   macOS and Windows, plus the quickstart demo and the case studies.
4. Open the PR: what changed, why, and how you tested it.

Changes to a public type, an artifact schema or a design rule need a short ADR in `docs/adr/`
(copy the latest one and bump the number).

## Using coding agents

Agents are welcome to work on `rra`; `AGENTS.md` is written for them (Claude Code reads it through
`CLAUDE.md`). A person reviews every pull request before it's merged.

## Other contributions

- A real project you ported or checked with `rra`, and what it found.
- Languages or constructs that make ports hard: an issue describing the trap is a great start.
