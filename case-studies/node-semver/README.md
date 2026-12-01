# node-semver → Rust, verified by `rra`

The first case study of [`rra` (rust-rewrite-anything)](../../): npm's [node-semver](https://github.com/npm/node-semver) ported to Rust by an AI agent (Claude) driving `rra`, then checked against **206,086 recorded behaviors** of the original.

> Not a crate to use, and not published to crates.io. This repo is **evidence**: every number below can be re-checked from `.rra/ledger.jsonl`.

## Results

| | |
|---|---|
| Behaviors recorded from node-semver v7.8.6 (`b37b033`) | **206,086** (20,409 of them errors) across 33 functions |
| Parity of the Rust port | **206,086 / 206,086 (100.00%)**, errors and their messages included |
| `unsafe` in the port | **0** (`unsafe_code = "forbid"`) |
| Ported | 33 functions: everything except `subset` and `simplifyRange` (not yet) |
| Gate (`rra.toml`) | PASS: parity, 0 crashes, differential fuzzing including functions the fixtures never call (0 divergences), 0 `unsafe`, 0 unjustified panics, clippy clean |
| Mutation testing (`rra mutants`) | the suites catch **126 of 154** viable planted bugs (81.8%, sample of 155 of 1,003 sites); differential fuzzing kills 4 of the 28 survivors, one of which hangs forever |
| In process (`rra bridge node`) | 206,086 / 206,086 through the generated napi-rs bridge; the resolver app runs 1.2–1.4× faster than on node-semver, same output |
| HTTP | a Node API and its Rust twin: 1,500 / 1,500 recorded requests, 0 divergences in 10,000 fuzzed requests, 0 shadow differences |
| Ledger | 37 hash-chained entries (actor `claude`), `rra ledger verify` → chain intact; `rra report` renders it as `.rra/report.html` |

### Speed (same requests, in-process, best of 3, 2-core VM)

| function | calls | node-semver | Rust port | |
|---|---:|---:|---:|---:|
| `sort` | 303 | 37.2 µs | 9.2 µs | **4.0×** |
| `inc` | 8,496 | 1.8 µs | 0.63 µs | **2.9×** |
| `valid` | 1,689 | 0.91 µs | 0.42 µs | **2.1×** |
| `validRange` | 2,509 | 7.0 µs | 3.8 µs | **1.9×** |
| `maxSatisfying` | 1,500 | 15.3 µs | 8.9 µs | **1.7×** |
| `satisfies` | 24,629 | 6.0 µs | 3.5 µs | **1.7×** |
| `compare` | 6,941 | 0.94 µs | 0.69 µs | **1.4×** |
| `coerce` | 1,353 | 0.69 µs | 0.78 µs | 0.9× (slower) |

Honest reading: a faithful port of regex-heavy code is not automatically much faster. V8's regex engine is very good, and node-semver already memoises range parsing. The first version of the port was *slower* on `satisfies`; parity checks are what made it safe to optimise (hand-written parsers for the hot regexes, each fuzz-tested against the regex it replaces, plus the same LRU cache node-semver uses). After every change the full suite stayed at 100%.

## What the suite catches: "obvious" Rust that would have been wrong

We deliberately broke the port in five ways a careful human might not notice. `rra verify` catches every one of them:

| Mutant (what a natural Rust port might do) | Parity | Example caught |
|---|---:|---|
| `str::trim()` instead of JS `trim()` (Rust doesn't trim U+FEFF, but does trim U+0085) | 99.55% | `valid("﻿1.2.3")` should be `"1.2.3"`, got `null` |
| Rust regex `\d` (Unicode digits) instead of JS `\d` (ASCII) | 99.77% | `valid("１.２.３", loose)` should be `null`, got `"0.0.0"` |
| Rust regex `\s` instead of JS `\s` (different whitespace sets) | 99.96% | `valid("\u00851.2.3", loose)` should be `null` |
| Dropping node-semver's bounded "safe" regexes | 99.92% | long prerelease ranges: wrong error |
| Rust float printing instead of JS `String(number)` | 99.99% | `coerce(1e21)` should be `"1.0.0"` |

That's the point of `rra`: "it compiles and the tests I thought of pass" isn't evidence. 99.9% parity is the bug report.

## What fuzzing found after 206,086 cases had passed

`rra fuzz` starts from node-semver's own test fixtures (2,074 calls), mutates their arguments, and runs the port alongside the original. On the first run it reported thousands of differences in `validRange`. All came from two real bugs in the port:

1. **`{loose: {}}`.** node-semver's `Comparator` parses its version with `new SemVer(v, this.options.loose)`, so the *value* of `loose` becomes the options. With `{loose: {}}`, the range is parsed loosely and the versions inside it strictly. The port treated `loose` as a boolean.
2. **History-dependent answers in node-semver itself.** Its range cache key only records whether `loose` is *truthy*. A range parsed with `{loose: true}` and then with `{loose: {}}` gets the first result back:

   ```js
   semver.validRange('1.2.3-01', {loose: {}})   // null        (fresh process)
   semver.validRange('1.2.3-01', {loose: true}) // '1.2.3-1'
   semver.validRange('1.2.3-01', {loose: {}})   // '1.2.3-1'   (same call, different answer)
   ```

   The port now reproduces node-semver's LRU cache exactly. This is an obscure input (a non-boolean `loose`), but it's a real inconsistency, and worth a polite note upstream.

After the fix: 0 divergences across 5 different seeds (270,000 generated calls).

## Your tests are not enough, and how much fuzzing adds

The same five planted bugs, against three suites:

| Suite | Calls | Planted bugs caught |
|---|---:|---:|
| node-semver's own test fixtures, replayed | 2,074 | **0 / 5** |
| Differential fuzzing seeded with those same fixtures (30,000 generated) | 2,074 + kept | **4 / 5** |
| The same, plus calls synthesised for functions the fixtures never call (`--fns`) | 2,074 + kept | **5 / 5** |
| Hand-built generator with edge cases (`gen/gen-cases.js`) | 206,086 | 5 / 5 |

Without `--fns`, fuzzing missed the number-printing bug because it lives in `coerce(number)`, and the fixtures never call `coerce`: it explores around the calls it's given. With `--fns`, `rra fuzz` builds calls to those functions from argument shapes seen elsewhere (versions, ranges, options, numbers, `null`, objects), and catches it.

Run against the real port, `--fns` also found three things the 206,086 cases hadn't: JavaScript's own type-error messages when a function gets the wrong kind of argument. `cmp(a, {}, b)` says `Invalid operator: [object Object]`, `parse(x, opts, true)` throws instead of returning `null`, and `sort(null)` / `intersects(null, …)` say `Cannot read properties of null (reading 'sort')`. The port now reproduces each one, and a 60,000-call run with every function finds 0 divergences.

## Are the suites good enough? `rra mutants`

Parity says the port matches on the recorded calls. Mutation testing asks the opposite question: would those calls notice a bug? `rra mutants` plants one bug at a time in the port, rebuilds it, and replays `fixtures`, then `lib`. It found 1,003 places to do that: boundary and logic flips (`<` → `<=`, `&&` → `||`), off-by-one literals, flipped booleans, dropped `!`, porting traps (`is_ascii_digit` → `is_numeric`, `trim` → `trim_start`, `find` → `rfind`…), plus the five planted bugs above, written as `[[mutants.replace]]` rules in [`rra.toml`](rra.toml).

On a sample of 155 (the 5 rules + 150 operator mutants, seed 1):

| | |
|---|---:|
| killed by `fixtures` (2,074 calls) | 76 |
| killed by `lib` (206,086 calls) | 50 |
| hung (killed by timeout) | 4 |
| **survived both suites** | **28** |
| didn't compile | 1 |

So the suites see **81.8%** of plausible bugs. Then `rra` attacks each survivor with differential fuzzing (node-semver against the mutant, 10,000 calls seeded from `lib`, including functions `lib` calls rarely). That kills 4 more:

- `+` → `-` in the hand-written scanner that replaces node-semver's whitespace-trimming regex makes it **loop forever** on some fuzzed ranges that node-semver answers instantly. None of the 206,086 recorded calls triggers it.
- `&&` → `||` in the fast version parser stops validating build metadata; `1` → `2` in the same scanner; `&&` → `||` in the port of JavaScript truthiness.

The 13 distinct calls that kill them are now the suite `lib-mutants`, recorded from node-semver (the real port passes 13/13).

**24 are still alive, and that list is the to-do list.** Some are equivalent mutants, changes that can't alter behavior: `String::with_capacity(16)` → `17`, or a cache-key flag shifted by 2 instead of 1 (keys stay unique). Five are in the port of JavaScript's `Number()`, whose decimal and exponent handling node-semver only reaches through the truthiness of `inc`'s `identifierBase`. Nine are in that whitespace scanner and still need a closer look: either more equivalent mutants, or inputs nobody has recorded yet. All 24, with file and line, are in `.rra/mutants.json`.

## A real app through the shim

`app/resolve.js` is a small dependency resolver (477 ranges against a fake registry, 1,986 semver calls). It runs node-semver through [`rra`'s JavaScript shim](app/rra.js) (written by `rra shim js --out app`) in four modes:

| Mode | What happens | Output digest | Time |
|---|---|---|---:|
| `original` | node-semver only | `45e46f9e492e36fc` | ~165–200 ms |
| `record` | node-semver + every call appended to `.rra/recordings/` | same | ~225 ms |
| `shadow` | node-semver's answer is used; the Rust port answers in the background; 0 differences | same | ~230 ms |
| `rust` | the Rust port answers through a pipe, with fallback to node-semver | same | ~165–200 ms |
| `rust` + `bridge` | the Rust port answers in process, through the bridge `rra bridge node` generated | same | **~120–145 ms** |

The recording becomes a suite in one command (`rra capture --suite real-app --inputs .rra/recordings/semver.jsonl`), and the port matches it 100%. Shadow-mode differences, if any, become permanent cases with `rra promote`.

The bridge (`bridges/node/`) is generated, not hand-written: one function, `call(fn, argsJson)`, with the driver's exact semantics. It's verified like any driver (`node bridges/node/driver.js`: 206,086 / 206,086).

### What to port first: `rra profile`

In `record` mode the shim also stores how long node-semver took for each call. `rra profile --from .rra/recordings/semver.jsonl`:

```
function             calls   total ms   mean µs   share  verdict
maxSatisfying          477     164.45    344.76   88.7%  port first
validRange             477      18.49     38.75   10.0%  worth porting
sort                     1       1.29   1286.03    0.7%  low impact
valid                  477       0.52      1.09    0.3%  too small to cross a boundary per call: port its callers, or batch
prerelease             477       0.39      0.83    0.2%  too small to cross a boundary per call: port its callers, or batch
```

One function is 88.7% of the library's time in this app. Porting `valid` alone would make the app slower: crossing into Rust costs more than the function does.

## The same, over HTTP

`app/server.js` is a small Node API on node-semver (`GET /valid`, `/coerce`, `/satisfies`, `POST /resolve`, JSON errors, 404s). `port/src/bin/semver-server.rs` is its Rust twin on the port. Nothing in `rra` knows it's HTTP: `rra http-driver --base URL` is just another driver.

| Step | Command | Result |
|---|---|---|
| Record real traffic | `rra proxy --mode record` in front of Node, 1,500 requests from `app/traffic.js` | `.rra/recordings/http.jsonl` |
| Capture + verify | `rra capture … -- rra http-driver --base :3000`, then `verify` against `:3001` | **1,500 / 1,500** (status, media type, JSON body) |
| Fuzz over HTTP | `rra fuzz --candidate "rra http-driver --base :3001"` | 10,000 requests, **0 divergences** |
| Shadow | `rra proxy --mode shadow` | 1,500 requests, **0 differences** |
| Route | `rra proxy --mode route --route "GET /satisfies" --route "POST /resolve"` | 1,500 requests, 0 fallbacks |
| Kill the Rust server mid-run | same proxy | 300 requests, 0 failed: **126 routed requests served by Node instead** |

Fuzzed paths are encoded the way `fetch` would encode them. The first HTTP fuzz run "found" raw bytes that Node rejects with 400 and tiny_http drops, which no real client can send; that was a bug in `rra`, now fixed.

## Third-party audit: the `nodejs-semver` crate

[`nodejs-semver`](https://crates.io/crates/nodejs-semver) (Apache-2.0) is an existing pure-Rust implementation that aims to be compatible with node-semver. Same recorded behavior, 13 functions it exposes (`valid`, `satisfies`, `compare`/`gt`/`lt`/…, `maxSatisfying`, `minSatisfying`, `minVersion`, `intersects`), called without options, error messages ignored (`--lenient-errors`):

| compared against node-semver… | parity |
|---|---:|
| default (strict) mode | 92.70% (36,779 / 39,674) |
| loose mode | 93.09% (36,935 / 39,674) |

Patterns in the divergences (`run.sh` writes every example to `.rra/verify/core--nodejs-semver-7.0.0.json`):

- **More permissive than npm's parser**: accepts `01.2.3`, `1.2.3beta`, `V1.2.3`, `1.2.3.4`, and silently truncates invalid suffixes (`1.2.3-ß` → `1.2.3`, `1.2.3-a..b` → `1.2.3-a`).
- **Stricter in other places**: rejects leading whitespace (`" v1.2.3"`) and `9007199254740991.0.0`, both valid for npm.
- **Range semantics**: e.g. `maxSatisfying(…, ">=1.0.0 <1.0.0-0")` returns a version where npm returns `null`; `satisfies("2.3.9", "1.0.0 - x")` is `false` where npm says `true`; empty `||` alternatives are handled differently.

These are **divergences from node-semver's behavior, not necessarily bugs**: the crate may intend some of them.

## Reproduce

```bash
# 1. the original (pinned)
git clone https://github.com/npm/node-semver /tmp/node-semver && git -C /tmp/node-semver checkout b37b033
export SEMVER_PATH=/tmp/node-semver

# 2. the requests (deterministic, from node-semver's own fixtures + edge cases)
node gen/gen-cases.js > gen/cases.jsonl

# 3. record, port, verify
rra init
rra capture --suite lib --inputs gen/cases.jsonl -- node drivers/node/driver.js
cargo build --release --manifest-path port/Cargo.toml
rra verify --suite lib --candidate rust-port -- ./port/target/release/semver-driver
rra ledger verify
```

Or everything at once, as in [`evidence/run.log`](evidence/run.log): `SEMVER_PATH=/tmp/node-semver ./run.sh`.

Benchmarks: `node bench/bench.js gen/cases.jsonl` and `./port/target/release/semver-bench gen/cases.jsonl`.

## Layout

```
drivers/node/            batch-oracle driver for node-semver (~30 lines of JS)
drivers/nodejs-semver/   driver for the third-party crate
mutants/build.sh         builds the five planted-bug versions of the port (the same five are `[[mutants.replace]]` rules in rra.toml)
app/resolve.js           small real app used with the shim
app/server.js            the same library as an HTTP API (Node); app/traffic.js sends it traffic
bridges/node/            in-process bridge generated by `rra bridge node` + its driver
rra.toml                 the gate, and the `rra mutants` configuration
gen/                     request generator + generated suites
port/                    the Rust port (lib + semver-driver + semver-bench + semver-server)
bench/                   benchmark scripts and results
evidence/run.log         console output of the recorded run
.rra/                    captures, verify reports, ledger.jsonl
```

## Credits and license

node-semver is © npm, Inc. and contributors, ISC license. This port follows its structure and behavior closely and is released under the same ISC license. `nodejs-semver` is © its authors, Apache-2.0; it is used here unmodified, as a dependency of the audit driver.
