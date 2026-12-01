# ADR 0005: Map schema 2, assessment and plan artifacts

- Status: accepted
- Date: 2026-11-19

## Context
`map`, `assess`, `plan` and `port` were stubs. They decide what an agent spends its time on, so their output must be inspectable, reproducible and overridable, and `rra` still must not call a model (ADR 0002).

## Decision
- **`.rra/map.json`, schema 2.** Per file: language, kind, lines, functions (name, qualified name, line, size, cyclomatic complexity), types, imports with their resolution (`files`, `external`, `asset`, `unresolved`), risks (tag, line, detail, enclosing function), entry flag, parse errors. Per repo: dependency edges between source files with the symbols they use, test edges, graph facts per module (component, level, fan-in/out, tests), cycles, external packages. Only `rra-map/src/langs/` knows languages; everything downstream reads this schema.
- **`.rra/assessment.json`, schema 1.** A verdict per source module (`port`, `keep`, `defer`, `skip`) with value, risk, effort, reasons, and `source`: `heuristic` or the actor who submitted it. Submitted verdicts live in `.rra/verdicts.json`, need reasons, and are recorded in the ledger with their author.
- **`.rra/plan.json`, schema 1.** Waves with modules, API (symbols still used from outside after the wave), callers, callbacks, mechanism, tests to record from, suite name.
- **Ledger.** `assess` records the hashes of the map and the assessment; `plan` the hashes of the assessment and the plan; `port` the hash of the context pack. A plan can be traced to the exact facts it came from.
- **Heuristics, stated.** Verdict rules are deterministic and documented in `rra-assess`; the reasons are part of the output.

## Consequences
- A wrong verdict is fixed by `rra assess submit`, not by editing JSON; the override is attributable.
- File-level graphs are coarse: a module that is mostly portable but calls one GUI helper is `keep`. A function-level graph is the next step.
- Adding a language means a pack in `rra-map/src/langs/` (grammar, node kinds, import resolution, risk patterns, driver template), nothing else.
