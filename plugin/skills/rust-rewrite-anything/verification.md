# Verification

## Reading `verify`

`rra_verify` replays a recorded suite through the port's driver and lists every call whose answer
differs: arguments, what the original said, what the port said. For each one, decide which of
these it is before changing anything:

| it's… | sign | do |
|---|---|---|
| a port bug | the original's answer is plainly what the code says | fix the Rust |
| a driver bug | the two drivers encode the value differently (object vs string, float formatting, `null` vs missing) | fix the driver, on the side that's wrong |
| an input-contract gap | the port's driver crashes or rejects what the original's accepts | make both drivers decode the same way |
| nondeterminism in the original | the answer changes when you capture twice | fix the seed/clock in the original's driver, or a `pattern` rule for that field, and tell the user |
| a value the user agrees is not behavior | random ids, timestamps | a `[[compare]]` rule for that field only, and say so |

Fix the most common kind of mismatch first, rerun, repeat. Don't stop at 99.9%: the last calls
are usually the interesting bugs.

## Comparison rules

By default everything is compared exactly. Rules go in `rra.toml` (used by verify, fuzz, gate and
mutants) or a file passed as `rules`:

```toml
[[compare]]                  # random ids: compare their shape, not their value
path = "/body/**/id"         # JSON pointer; * = one segment, ** = any depth
pattern = "^[A-Za-z0-9_-]{8,}$"
replace = "<random-id>"

[[compare]]                  # float noise the original itself has, in one function
fn = "propagate"
path = "/r/*"
ulps = 4

[[compare]]                  # error messages that embed an address
fn = "parse"
error_pattern = "0x[0-9a-f]+"
error_replace = "0x…"
```

Also: `ignore = true` (don't compare that field), `abs`, `rel`. Prefer the narrowest rule that
works (one `fn`, one `path`), and list every rule in your report to the user.

## Fuzzing

`rra_fuzz` mutates recorded calls. Without a `candidate`, it keeps calls that make the original do
something new (a bigger suite). With `candidate`, it runs the port side by side and keeps the
calls where they disagree, a few per kind of disagreement (`keep_per_divergence`, default 3), so
one noisy bug doesn't hide the others.

- `from`: suite to start from; `into`: suite to write (seeds + kept calls, with the original's
  answers).
- `budget`: 10,000–50,000 is typical. `fns`: functions to explore that no seed calls yet.
- `keep_types: true` for statically typed originals.
- Then `rra_verify` on the `into` suite against the port. Divergences found while fuzzing
  that depended on calls fuzzing didn't keep won't replay. Only count what replays.

## Mutants

`rra_mutants` plants plausible bugs in the port, one at a time (flipped comparisons, off-by-ones,
swapped methods, your own `[[mutants.replace]]` rules for mistakes typical of this port), rebuilds
it, and replays the suites. A **survivor** is a change no recorded call notices: either behavior
the suites don't check (add inputs that kill it) or an equivalent change (say so, with why).

```toml
[mutants]
bin = "mylib-driver"          # the driver binary target of the port crate
suites = ["fixtures", "lib"]  # cheapest first
max = 150

[[mutants.replace]]           # a mistake natural in Rust that the original wouldn't make
name = "rust-trim"
find = "s.trim_matches(is_js_ws)"
with = "s.trim()"

[mutants.hunt]                # attack survivors with differential fuzzing
from = "lib"
original = ["node", "drivers/driver.js"]
budget = 10000
```

It is slow (a rebuild per mutant): run it when verify and fuzz are clean.

## `rra.toml`

```toml
[port]
path = "port"          # the Rust crate
clippy = true          # cargo clippy -D warnings
unsafe = "deny"        # or "report"
panics = "deny"        # unwrap/expect/panic!/indexing without a `// rra: why` comment nearby

[[suite]]
name = "lib"
candidate = ["./port/target/release/mylib-driver"]
min_parity = 100       # default

[fuzz]                 # must find no divergence
from = "lib"
original = ["python3", "drivers/original.py"]
candidate = ["./port/target/release/mylib-driver"]
budget = 30000

[approval]             # the user's signed review must be newer than the evidence
signed = true
```

`rra_gate` runs every check, records the verdict, and fails if any check fails. `rra_report`
writes `.rra/report.md` and `.rra/report.html` from the ledger. A justified panic needs a
`// rra: <reason>` comment on or above the line.
