---
name: rust-rewrite-anything
description: Port or rewrite code from JavaScript/TypeScript, Python, Go, C/C++, Ruby or PHP (or any program you can drive, including HTTP servers) to Rust, and prove the port behaves like the original with rra - map and assess the codebase, plan waves, record the original's behavior, verify the port call by call, fuzz both side by side, plant mutants to find untested behavior, and gate. Use when asked to rewrite, port, migrate or translate code to Rust, to plan such a migration, to check or audit an existing Rust port against its original, or to move traffic to a Rust version safely.
---

# Rewrite anything in Rust, and prove it

rra does not write Rust. You do. rra tells you what to port and in what order, records what the
original actually does, and checks your port against it until the evidence says it is the same
program. Every step goes into a hash-chained ledger (`.rra/ledger.jsonl`) under your name.

Use the MCP tools (`rra_*`) when they are available; otherwise run the same commands with the `rra`
CLI (`rra <command> --help`). They are the same code path. If neither exists, install it:
`npm i -g rust-rewrite-anything` (or `cargo install --git https://github.com/juanpiarnay/rra rra-cli`), then `rra setup claude-code`.

## The rule

**A port is done when `rra_gate` passes, not when it compiles or when the tests you wrote pass.**
Tests you write share your blind spots. rra compares against the original, which has none of them.
Never weaken a check to make it pass: no `lenient_errors`, no tolerances, no `ignore` rules unless
the difference is one the user would agree is not behavior (random ids, timestamps, float noise
the original itself has). When you add one, say so and say why.

## The loop

1. **Map and assess** the codebase: `rra_map`, then `rra_assess`. Read `.rra/assessment.md`. Each
   module gets `port`, `keep`, `defer` or `skip`, with reasons. If you disagree (the heuristics
   can't see purpose), record your own verdict with `rra_assess_submit`, with reasons. With a
   profile (`profile`: a CSV `file,function,seconds` or a shim recording), assess also says where
   the time goes, which is the most a port can speed up. Tell the user this before porting
   anything big for speed.
2. **Plan**: `rra_plan`, then read `.rra/plan.md`. Waves go leaves first; a dependency cycle moves
   as one unit. Each wave lists its **API** (what code that stays still calls, which is what must
   cross the boundary and what to record) and its **callbacks** (calls from ported code back into
   code that stays: the expensive kind).
3. **Port one wave**: `rra_port` with `wave` (or `module`). Read the `CONTEXT.md` it returns:
   API, callers, risks, third-party packages and their Rust counterparts, and generated drivers
   for the original. Finish those drivers first.
4. **Record the original**: write inputs (JSONL, one call per line, see
   [drivers.md](drivers.md)), then `rra_capture` with the original's driver. Record the project's
   own test inputs, real usage (shim `record` mode), and edge cases: empty, huge, unicode,
   negative zero, NaN, wrong types if the language allows them.
5. **Write the Rust**, and a Rust driver for it that speaks the same protocol.
6. **Verify**: `rra_verify` with the port's driver, until 100%. Read each mismatch: is it the
   port, the port's driver, or the original being nondeterministic? See
   [verification.md](verification.md).
7. **Look for what the recorded calls miss**: `rra_fuzz` with the port as `candidate`, then
   `rra_shrink` on its suite: one simplest call per bug, the fastest way to see what is wrong.
   Fix those, then replay everything fuzzing found with `rra_verify` on the new suite. Then `rra_mutants`: every surviving mutant is
   behavior nothing checks; add inputs that kill it.
8. **Gate**: write `rra.toml` ([verification.md](verification.md#rratoml)), run `rra_gate`, then
   `rra_report`. Show the user the report.
9. Next wave.

For an app that keeps running during the migration (route some functions or endpoints to Rust,
shadow them, fall back automatically), see [migrate.md](migrate.md).

## Rules

- **Never run `rra approve`, and never pass an actor starting with `human:`.** An approval is a
  person's signature on the evidence. Tell the user when the evidence is ready for their review;
  they run `rra approve` themselves.
- **Never edit anything under `.rra/` by hand.** The ledger is hash-chained; edits are detected.
  To fix a suite, re-capture it.
- **Same inputs, same rejections.** The original's driver and the port's driver must decode
  arguments the same way and reject the same inputs. See
  [drivers.md](drivers.md#the-input-contract).
- **Exact numbers.** Drivers print floats with shortest round-trip formatting, and non-finite
  floats as the strings `"NaN"`, `"Infinity"`, `"-Infinity"`.
- **Never drop recorded inputs because the port fails them.** If the port can't support some
  inputs (integers beyond 128 bits, an encoding, a platform quirk), keep them in their own suite
  (for example `known-gaps`), leave that suite out of the gate, and tell the user what it holds
  and why. Then the gap is in the evidence instead of missing from it.
- **Errors are behavior.** If the original raises `TypeError: Invalid Version: x`, the port's
  driver must answer exactly that, class and message. Match messages unless the user agrees
  they don't matter; then use an `error_pattern` rule for that function only.
- **Reproduce quirks unless told otherwise.** A port reproduces the original's bugs, caches and
  odd outputs. If you think a quirk should be fixed instead, ask the user. Never change behavior
  silently.
- **Report honestly.** "100% of N recorded calls" is not "proven equal". Say how many calls,
  where they came from, what fuzzing and mutants found, and what isn't covered.

## When something doesn't fit

- **The original is nondeterministic** (clock, random, hash order, a cache, a file watcher):
  record it twice and compare. Fix the seed or the clock in its driver if you can; otherwise
  normalise that field with a `pattern` rule and say so.
- **Hidden state**: rra replays calls in recorded order in one process, so history-dependent
  behavior is recorded faithfully. `rra_fuzz` reports how many calls changed in replay order.
- **Numeric code** (numba, numpy, C math): compare with `ulps` or `rel` only where the original
  itself varies (compiler flags, fused multiply-add), and report the worst error `verify` printed.
- **No good Rust equivalent for a dependency** (astropy, Rails, React…): keep that module, and
  port around it. `rra_assess` already says so.
