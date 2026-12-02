# rra polyglot examples

Small, real pieces of code from six languages, rewritten in Rust and checked against the original with [`rra`](../../). Each one is a few hundred lines at most, on purpose: the goal is to show that the same method works whatever the source language is, and what goes wrong when it doesn't.

Run everything with `./run.sh` (needs `rra` on your PATH or built at the repo root with `cargo build --release`, Rust, Go, Ruby, PHP, Python 3 with numpy and numba). Output of the last run: [`run.log`](run.log). Every step is in `.rra/ledger.jsonl` (34 entries, chain intact), and `rra report` renders it as `.rra/report.html`.

## Results

| Original | Language | Calls recorded | Rust port matches |
|---|---|---:|---|
| `path.Clean/Base/Dir/Ext/Split/Join/Match` (standard library) | Go | 62,485 | 62,485 (100%), bit for bit |
| `Shellwords.shellsplit/shellescape/shelljoin` (standard library) | Ruby | 36,881 | 36,881 (100%), error messages included |
| `similar_text`, `levenshtein`, `soundex` | PHP | 61,989 | 61,989 (100%) |
| `colorsys` (standard library, floats) | Python | 119,793 | 119,793 (100%), bit for bit |
| `crc32`, `adler32` (zlib, called through its C ABI) | C | 17,661 | 17,661 (100%) |
| N-body simulation kernels compiled with **numba** | Python + numba | 780 runs of up to 1,000 steps | 780 (100%), bit for bit |

Plus the larger [node-semver case study](../node-semver/) (JavaScript, 206,086 calls, 100%).

## What each one taught us

These are the useful part. Each one is a mismatch `rra verify` reported, with the fix.

- **Go: strings are bytes.** `path.Match` advances one *byte* at a time and can stop in the middle of a multi-byte character. A Rust port that slices `&str` would panic; this one works on `&[u8]` and decodes runes exactly like `utf8.DecodeRuneInString` (invalid → U+FFFD, width 1).
- **Ruby: the error message depends on the machine.** `Shellwords` raises `Unmatched quote: "…"` using `String#inspect`, and `inspect` escapes every non-ASCII character (`🦀` → `\u{1F980}`) when the default encoding is US-ASCII, as in a C locale. The recorded behavior includes the environment; the port reproduces the one recorded.
- **PHP: quirks are behavior.** `similar_text` only recurses on the left part when an internal counter is above 1, which makes `similar_text($a, $b)` and `similar_text($b, $a)` differ. `soundex` ignores the standard H/W rule (`Ashcraft` → `A226`, not `A261`). Ported as is.
- **Python: our own tool was rounding numbers.** The first run of `colorsys` showed 461 results off by one unit in the last place. The port was right: the JSON library under `rra` (serde_json) parses floats with a fast method that is not always correctly rounded, so `rra` was changing the inputs it forwarded. Fixed in `rra` (numbers are now kept exactly as written); after that, 100% bit for bit.
- **C: what counts is the library actually installed.** For an empty buffer, Ubuntu 24.04's `zlib1g` 1.3 returned the initial Adler-32 value untouched, even an unreduced one like `0xFFFFFFFF`; Ubuntu 26.04's `zlib1g` 1.3.1 reduces it like upstream zlib (`917518`). CI caught the change as one mismatch in 17,661 calls once its runners moved to 26.04. The port follows the binary that is recorded now, and the comment in the code says why.
- **numba: bit-identical is possible, and that's only half the story.** See below.

## After 100%: what fuzzing and mutants found

Every port above passed its recorded calls at 100%. Then `rra fuzz` ran each original against its port on calls nobody recorded. It found five real bugs, all now fixed and all invisible to the recorded calls:

- **Python `colorsys`, infinities.** When a result overflows to ±infinity, the port's driver printed `null`; the protocol (and the Python driver) say `"Infinity"`. No recorded call overflowed.
- **Python `colorsys`, big integers.** `hsv_to_rgb` computes `int(h*6.0) % 6`. Python's `int` has no size limit; the port truncated to a 64-bit integer, so for `h = 1e21` it picked the wrong color sector. A comment in the port even said "exact for these magnitudes". It now takes the remainder of the exact float, which is the same number Python uses.
- **Python `colorsys`, overflow.** `int(±inf)` raises `OverflowError` in Python; the port returned `NaN`.
- **Python `colorsys`, int division.** When `max()` and `min()` pick integer arguments, `rangec / maxc` is integer division, and CPython's message is `division by zero`, not `float division by zero`.
- **C `zlib`, 32 bits.** The installed zlib truncates the initial Adler-32 value to 32 bits (`adler32(2^32 + 1, "")` is `1`); the port returned it unchanged. The recorded calls never used an initial value of 2^32 or more.

It also found problems in the *drivers*. The zlib driver crashed on invalid hex instead of reporting an error (protocol rule 6). Both zlib drivers now share an input contract: an integer in [0, 2^64) and an even-length hex string, anything else is a `ValueError`.

Most raw differences were something else: **type confusion**. The fuzzer also tries `true`, `null`, `[]` or `{}` where a string or a number is expected. A dynamically typed original has *some* behavior there (Python returns a `True` argument unchanged; Go's driver decodes a bool into `""`). These ports implement the typed APIs, so `rra fuzz --keep-types` mutates values only within their JSON type. With it, all five ports show **0 divergences in 20,000 fuzzed calls each** (step 2c of `run.sh`). For `colorsys`, CPython's `TypeError` wording depends on which operation first touches the bad argument; a `[[compare]]` rule in [`rra.toml`](rra.toml) compares the error class only.

`rra mutants` (step 5 of `run.sh`) then plants bugs in the ports, one at a time, and replays the suites. On a sample of 200 of 624 sites, the suites catch **171 of 198** viable mutants (86.4%). By file:

| Port | caught | survived | |
|---|---:|---:|---|
| C `zlib` | 17 / 18 | 1 | 94% |
| Go `path` | 70 / 75 | 5 | 93% |
| Ruby `Shellwords` | 21 / 24 | 3 | 88% |
| Python `colorsys` | 20 / 23 | 3 | 87% |
| dispatch code (`lib.rs`) | 25 / 31 | 6 | 81% |
| PHP `similar_text`, `levenshtein`, `soundex` | 18 / 27 | 9 | **67%** |

The PHP suite is the weakest: changing a boundary in `similar_char` or the length cap in `soundex` goes unnoticed by 61,989 recorded calls. That is where the next calls should go. The 27 survivors are listed with file and line at the end of [`run.log`](run.log).

## In process: the `colorsys` port as a Python extension

`rra bridge python` generated `bridges/python/` (PyO3, one generic `call(fn, argsJson)`); built, it's an `import colorsys_rra`. Verified through the bridge: **119,793 / 119,793**, bit for bit.

It is also a good example of what *not* to port alone. Per call, on the same machine:

| | per call |
|---|---:|
| `colorsys.rgb_to_hsv` in Python | ~0.3 µs |
| the Rust port through the bridge, call only | ~0.6 µs |
| the same, with JSON encoding/decoding on the Python side | ~4.4 µs |

(`python3 bridges/python/bench.py`, best of 3.) The function is smaller than the boundary. A Rust rewrite pays off when the boundary is crossed rarely: port the loop that calls `colorsys`, not `colorsys`. `rra profile` flags functions like this ("too small to cross a boundary") from a recording of real use.

## numba → Rust: exact, fast, or both?

`numba-nbody/nbody.py` is a small gravity simulation written the way such code usually is: in-place loops, `r2 ** -1.5`, kick-drift-kick leapfrog, compiled with `@njit`.

**1. A faithful port is bit-identical, and about as fast as numba.** Same loops, same operations, same order (`** -1.5` → `powf(-1.5)`, both call glibc's `pow`). 780 simulations, up to 1,000 steps, every coordinate identical to the last bit.

| N bodies × steps | numba | Rust (faithful) | Rust ("fast") |
|---|---:|---:|---:|
| 8 × 2000 | 0.745 ms | 0.684 ms | 0.179 ms |
| 64 × 200 | 5.06 ms | 4.35 ms | 1.02 ms |
| 256 × 20 | 8.55 ms | 7.75 ms | 2.25 ms |

numba also needs about 0.3 s at start-up to import and JIT-compile the kernels; a Rust binary starts instantly.

So rewriting numba kernels in Rust **does not make them faster by itself**: numba already compiles to machine code through LLVM. The "fast" column is about 3–4× faster because it changes the *math*: it visits each pair of bodies once (Newton's third law) and replaces `pow(r2, -1.5)` with `1 / (r2 * sqrt(r2))`. The same change in the Python code would speed numba up too.

**2. The faster version is mathematically equal and numerically different, and the difference grows.**

| Steps simulated | Bit-identical to numba | Within relative error 1e-9 | Worst error accepted |
|---:|---:|---:|---|
| 1 | 53% | 100% | 256 ULPs |
| 10 | 30% | 100% | 848 ULPs |
| 100 | 10% | 89% | rel 9.8e-10 |
| 1000 | 0% | 55% | rel 8.5e-10 |

Gravity with many bodies is chaotic: a difference in the last bit grows step after step. That's the honest answer for anyone porting a large physics simulation:

- If you need the **same trajectories** (replays, lockstep multiplayer, regression tests), port faithfully and verify bit for bit. That's achievable.
- If you want **speed**, change the algorithm knowingly and compare with a tolerance over short horizons, and compare **physical invariants** (total energy) over long ones instead of positions.

**3. Comparing the physics instead of the trajectories.** Per-field rules say exactly that: [`numba-nbody/invariants.toml`](numba-nbody/invariants.toml) ignores `pos` and `vel` and compares `energy` with a relative tolerance of 1e-9 (`rra verify --rules numba-nbody/invariants.toml`).

| Steps simulated | Energy matches (rel 1e-9) | Runs where the *original* conserves energy (error < 1e-4) | …of which the fast port's energy differs |
|---:|---:|---:|---:|
| 100 | 225 / 240 | 108 | **0** |
| 1000 | 37 / 60 | 19 | 2 |

The interesting part is which runs fail. At 100 steps, every one of the 15 is a run where the original itself lost at least 5% of its energy: close encounters, where the integrator (with this time step and softening) doesn't conserve energy, so energy becomes as chaotic as the positions. Where the physics is well resolved, the faster port agrees on the invariant. So the honest verdict for the fast port is: *same physics where the simulation is physically meaningful, at 100 steps; mostly, at 1,000.* (`numba-nbody/energy_check.py` makes the split.)

## Layout

```
drivers/        one driver per original: Go, Ruby, PHP, Python (colorsys), Python+ctypes (zlib)
gen/            deterministic request generators
ports/          the Rust ports + ports-driver
bridges/python/ in-process bridge generated by `rra bridge python` + its driver
numba-nbody/    the numba original, its driver, the Rust port (faithful + "fast"), benchmarks
run.sh          reproduces everything; run.log is its output
.rra/           recordings, verification reports, ledger
```

## Licenses of the originals

Go `path`: BSD-3-Clause, © The Go Authors. Ruby `shellwords.rb`: BSD-2-Clause / Ruby license. PHP `ext/standard`: PHP License 3.01, © The PHP Group. CPython `colorsys`: PSF License. zlib: zlib License, © Jean-loup Gailly and Mark Adler. Each port keeps the original's license notice in its module header. `nbody.py` and everything else here: MIT OR Apache-2.0.
