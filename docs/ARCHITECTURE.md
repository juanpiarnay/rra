# Architecture

## Design rules

1. **`rra` never calls a model.** It produces facts, context packs and evidence; the agent or
   person produces the judgement and the code ([ADR 0002](adr/0002-no-embedded-llm.md)).
2. **Library first.** Every command is a library function. The CLI and the MCP server only parse
   input, call it and print the result, so both surfaces behave the same.
3. **Everything leaves evidence.** Every command that records, verifies or decides appends an entry
   to the hash-chained ledger ([ADR 0003](adr/0003-hash-chained-ledger.md)).
4. **Language-agnostic core.** Only `rra-map/src/langs/` knows about source languages. Everything
   else talks to programs through the [driver protocol](PROTOCOL.md).
5. **External tools are optional.** When a tool `rra` can use is missing (clippy, `ssh-keygen`), the
   command says so and skips that check instead of failing.

## Crates

| Crate | Responsibility |
|---|---|
| `rra-core` | Types, the `.rra/` layout, the hash-chained ledger |
| `rra-map` | Tree-sitter language packs (JS/TS, Python, Go, C/C++, Ruby, PHP), import resolution, dependency graph, porting risks |
| `rra-assess` | Port / keep / defer / skip verdicts with reasons; time split from a profile; submitted verdicts |
| `rra-plan` | Waves, the API each wave exposes, callbacks, boundary mechanism, context packs |
| `rra-capture` | Runs drivers, records suites, isolates crashing calls by bisection |
| `rra-verify` | Replays suites; exact, tolerant and per-field comparison; parity reports |
| `rra-fuzz` | Outcome-guided and differential fuzzing, kinds of disagreement, hidden-state detection, shrinking each disagreement to its simplest call |
| `rra-mutants` | Mutation testing of the port; survivors hunted by differential fuzzing |
| `rra-gate` | The checks in `rra.toml`: parity, crashes, fuzzing, `unsafe`, panics, clippy, approvals |
| `rra-http` | HTTP servers as drivers, and the record / shadow / route proxy |
| `rra-report` | Markdown and self-contained HTML reports from the ledger |
| `rra-cli` | The `rra` binary: commands, MCP server, agent setup, bridges, shims, profile, approvals |

```mermaid
graph LR
    map[rra-map] --> core[rra-core]
    assess[rra-assess] --> map
    plan[rra-plan] --> assess
    capture[rra-capture] --> core
    verify[rra-verify] --> capture
    fuzz[rra-fuzz] --> verify
    mutants[rra-mutants] --> fuzz
    gate[rra-gate] --> fuzz
    report[rra-report] --> core
    http[rra-http]
    cli[rra-cli] --> plan & gate & mutants & report & http
```

No cycles; only `rra-cli` depends on everything.

## Files in `.rra/`

| File | Written by | Read by |
|---|---|---|
| `map.json` | `map` | `assess`, `plan` |
| `assessment.json`, `assessment.md` | `assess`, `assess submit` | `plan` |
| `plan.json`, `plan.md` | `plan` | `port` |
| `port/wave-N/` | `port` | the agent or person writing the Rust |
| `captures/<suite>.jsonl` | `capture`, `fuzz`, `shrink`, `promote` | `verify`, `fuzz`, `gate`, `mutants` |
| `verify/<suite>--<candidate>.json` | `verify` | people, `report` |
| `recordings/`, `shadow/` | shims, `proxy` | `capture`, `promote`, `profile` |
| `ledger.jsonl` | every step | `report`, `ledger verify`, `gate` |

Every JSON artifact carries a `schema` number; changing a schema means bumping it and writing an
ADR.

## The agent loop

```mermaid
sequenceDiagram
    participant P as Person
    participant A as Agent
    participant R as rra (MCP)
    A->>R: map, assess, plan
    R-->>A: verdicts with reasons, waves
    loop each wave
        A->>R: port
        R-->>A: context pack, drivers for the original
        A->>R: capture (original)
        A->>A: write the Rust and its driver
        A->>R: verify, fuzz, mutants
        R-->>A: every difference, kinds of disagreement, survivors
    end
    A->>R: gate, report
    P->>R: rra approve (signed; not available to agents)
```
