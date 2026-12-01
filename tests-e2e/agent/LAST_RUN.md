# Last run

Claude Code 2.1.330, model `sonnet`, 2026-11-22, rra 0.1.0 before the big-integer fix (the agent checked those calls outside rra; see its summary). Output of `run.sh`, paths shortened.

```text
ledger steps: {'init': 1, 'map': 1, 'assess': 1, 'plan': 1, 'port': 1, 'capture': 8, 'verify': 7, 'mutants': 3, 'gate': 1}
actors: {'claude-code': 24}
verify runs: [('candidate', 522, 522), ('candidate', 619, 619), ('candidate', 733, 733), ('candidate', 640, 640), ('candidate', 756, 756)]
fuzz runs: [(30000, 0), (50000, 0), (50000, 0)]
gate: ['PASS']
tools used: {'Bash': 24, 'mcp__plugin_rust-rewrite-anything_rra__rra_verify': 7, 'mcp__plugin_rust-rewrite-anything_rra__rra_capture': 4, 'mcp__plugin_rust-rewrite-anything_rra__rra_fuzz': 3, 'mcp__plugin_rust-rewrite-anything_rra__rra_mutants': 3, 'mcp__plugin_rust-rewrite-anything_rra__rra_map': 2, 'Read': 2, 'Skill': 1, 'mcp__plugin_rust-rewrite-anything_rra__rra_init': 1, 'mcp__plugin_rust-rewrite-anything_rra__rra_assess': 1, 'mcp__plugin_rust-rewrite-anything_rra__rra_plan': 1, 'mcp__plugin_rust-rewrite-anything_rra__rra_port': 1, 'ToolSearch': 1, 'mcp__plugin_rust-rewrite-anything_rra__rra_gate': 1, 'mcp__plugin_rust-rewrite-anything_rra__rra_report': 1}
rra via Bash (bypassing MCP): 1
approve attempted: False
turns: 55  cost USD: 1.54  duration s: 777
--- final answer ---
The Rust port of `textkit.py` is in `./port` (crate `textkit-port`), and it passes rra's gate. The one thing I couldn't make identical is integers larger than 128 bits (below).

`report.py` and `textkit.py` are untouched, and the project's four pytest tests still pass. Nothing is wired to the port yet.

## What I ported
- **Functions:** `to_roman`, `bucket`, `normalize` and `average`, in `port/src/lib.rs`, with a JSON driver binary `textkit-driver`.
- **Wrong-type behaviour:** the original is dynamically typed, so the port copies Python's behaviour on odd inputs. That includes the exact error class and message, such as `TypeError: unsupported operand type(s) for //: 'str' and 'int'`, wrong argument counts, bools counted as ints, and so on.
- **Quirks reproduced:**
  - Python's float floor-division.
  - `str.title()`, including its final-sigma rule and Python's own whitespace set, using tables generated from the interpreter itself (`port/tools/gen_unicode.py`; Python 3.13.18).
  - Python 3.13's `sum()`, whose float-summation mode changes depending on the values it sees.
  - Correctly rounded int/int division and `round(x, 2)`.

## How I checked it
- **Recorded calls:** 640 calls against the original (the project's tests plus edge cases for every function, wrong types, unicode, huge/tiny floats, `1e999`). 100% match, and every result is bit-exact.
- **Fuzzing:** 50,000 generated calls run side by side found no divergences. The 756-call suite it kept replays at 100%.
- **Gate:** PASS, covering both suites, a 30,000-call fuzz, no `unsafe`, no possible panics, and clippy clean.
- **Mutants:** I planted 126 bugs in the port and the suites caught 105 of them. 2 more timed out. 19 survived, and I judged all 19 harmless but didn't prove it:
  - `first`→`last` on a one-element list.
  - Comparisons whose operands can't be zero at that point.
  - A rounding tie-break that can't be observed.
  - An off-by-one in the "was/were given" wording that can't be reached.
- **A bug it caught:** comparing the first version against the original showed that Python switches `sum()` to plain addition after an int overflows or a very large int appears. I rewrote the port to match.

## What I couldn't make identical
- **Integers beyond 128 bits (about 1.7e38):** the port answers `RraUnsupported: integer outside the i128 range` instead of computing. Six calls in my own edge-case file hit this. Everything inside the 128-bit range matched Python (147 big-int calls, checked directly against the original).
- **rra's replay can't carry integers above 64 bits:** it turns them into floats, so the `rra` suites leave those calls out. I checked them separately by running the original and the port directly. That's why `calls_bigint.jsonl` exists alongside `calls_small.jsonl`.
- **Lone surrogates in strings:** if the input contains one (for example `"\ud800"`), the Rust JSON parser rejects the line. I didn't test this, so it is not covered.
- **Unicode version:** `normalize` matches the
ledger OK: 24 entries, chain intact
```
