<h1 align="center">rra · rust-rewrite-anything</h1>

<p align="center"><b>Rewrite it in Rust. Prove it.</b></p>

<p align="center">
  <a href="https://github.com/juanpiarnay/rra/actions/workflows/ci.yml"><img src="https://github.com/juanpiarnay/rra/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://www.npmjs.com/package/rust-rewrite-anything"><img src="https://img.shields.io/npm/v/rust-rewrite-anything?color=f0883e" alt="npm"></a>
  <img src="https://img.shields.io/badge/rust-1.85%2B-orange" alt="Rust 1.85+">
  <img src="https://img.shields.io/badge/Claude%20Code%20%26%20Codex-plugin-8A63D2" alt="Claude Code and Codex plugin">
  <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue" alt="License: MIT OR Apache-2.0"></a>
</p>

`rra` checks that a Rust rewrite does exactly what the original program did. It records the
original's real behavior, replays it against the port call by call, fuzzes both side by side, and
plants bugs in the port to find what no test covers. It also plans the migration and moves live
traffic onto Rust safely. It works with ports written by hand, by a coding agent, or by any other
tool.

<p align="center"><img src="docs/media/quickstart.gif" alt="Terminal: a Rust port passes its 4 tests and rra verify 4/4. rra fuzz, starting from those 4 calls, finds 222 divergences in 772 ms. rra verify on the fuzzed suite lists them: bucket(-1,-10) expected 0 got 1; normalize expected 00Hello World got 00hello World; average([1,2,3,0.1]) expected 1.52 got 1.53; average with 1e+308 expected 2.5e+307 got null; average with null expected a TypeError got 2.33." width="900"></p>

The port above passes its four tests. Starting from those same four calls, `rra fuzz` finds five
real bugs in under a second: `div_euclid` is not Python's `//`, `str.title()` capitalizes after
digits, Python rounds half to even, `mean * 100` overflows, and a `null` that Python rejects is
silently skipped. ([Run it yourself](examples/quickstart/).)

<p align="center"><img src="docs/media/stats.svg" alt="206,086 calls checked on npm's node-semver port, 100% match. 7 originals in 6 languages, every Rust port at 100%. 5 of 5 planted porting bugs caught by fuzzing; the tests caught 0. Under 1 second to find 5 real bugs in a port whose tests all pass." width="840"></p>

## Quick start

### With your coding agent

Works with Claude Code and Codex. Needs Node.js 18+ and Rust.

1. Add the marketplace:

   ```text
   /plugin marketplace add juanpiarnay/rra
   ```

2. Install the plugin:

   ```text
   /plugin install rra@rra
   ```

3. Ask for a port:

   > Port `src/textkit.py` to Rust and prove it behaves the same.

The agent maps the code, writes the Rust, and runs `rra`'s checks until the gate passes. You read
the report and sign off with `rra approve`; agents can run every check, but they can't approve
their own work.

Using Cursor, Gemini CLI or another MCP client? Run `npx rust-rewrite-anything setup cursor`
(or `codex`, `gemini`, `claude-code`).

### From the command line

1. Install:

   ```bash
   npm install -g rust-rewrite-anything
   ```

2. Record what the original does:

   ```bash
   rra init
   rra capture --suite main --inputs calls.jsonl -- python3 driver.py
   ```

3. Check the port against it:

   ```bash
   rra verify --suite main --candidate port -- ./target/release/port-driver
   ```

4. Look for what the recorded calls miss:

   ```bash
   rra fuzz --from main --into main-fuzz --candidate ./target/release/port-driver -- python3 driver.py
   ```

A **driver** is a small program that reads one JSON call per line and prints the answer:
`{"id": 1, "fn": "parse", "args": ["1.2.3"]}` in, `{"id": 1, "ok": …}` out. You need one for the
original (`rra port` generates it) and one for the port; HTTP servers need none
(`rra http-driver --base http://localhost:3000`). See the [protocol](docs/PROTOCOL.md).

### Try it in a minute

```bash
git clone https://github.com/juanpiarnay/rra && cd rra
cargo install --path crates/rra-cli
examples/quickstart/demo.sh
```

## How it works

| Stage | What `rra` does | Commands |
|---|---|---|
| **Plan** | Maps the codebase (JavaScript/TypeScript, Python, Go, C/C++, Ruby, PHP), says what to port and what to keep with reasons, and where the time goes | `map`, `assess`, `plan` |
| **Port** | Writes a context pack per wave for you or your agent: the API to keep, callers, callbacks, risks, Rust counterparts of dependencies, and drivers for the original | `port` |
| **Prove** | Records the original, compares the port call by call, fuzzes both side by side, shrinks each bug to its simplest call, plants mutants in the port, and gates on all of it | `capture`, `verify`, `fuzz`, `shrink`, `mutants`, `gate` |
| **Connect** | Calls the port from the code that stays, in process (PyO3, napi-rs) or over a pipe | `bridge`, `shim` |
| **Roll out** | Records real traffic, shadows the port (every difference becomes a test), and routes functions or endpoints to Rust with automatic fallback | `shim`, `proxy`, `promote`, `profile` |
| **Sign off** | Keeps a hash-chained ledger of every step and who ran it, writes a report, and records a review signed by a person | `report`, `ledger verify`, `approve` |

What "verified" means here:

- **Exact by default.** Values, types and error messages are compared exactly, and numbers keep
  every digit: a 40-digit integer stays 40 digits, a float stays bit for bit. Tolerances and
  ignored fields are opt-in, per field, and listed in the report.
- **The original is the spec.** When the original is odd (a cache that changes answers, a rounding
  quirk), the port must be odd the same way, or the difference is reported.
- **Beyond the recorded calls.** Fuzzing mutates them with cross-language traps (Unicode
  whitespace, `-0`, 2^53 + 1, wrong types) and groups disagreements by kind; mutants show what no
  call notices.
- **Not a proof.** 100% means identical on the recorded calls. Fuzzing and mutants tell you how
  much those calls are worth.

## Results

| Original | Language | Calls recorded | The Rust port matches |
|---|---|---:|---|
| [node-semver](case-studies/node-semver/) (npm's version parser) | JavaScript | 206,086 | 100%, error messages included |
| Go `path` | Go | 62,485 | 100% |
| Ruby `Shellwords` | Ruby | 36,881 | 100% |
| PHP `similar_text`, `levenshtein`, `soundex` | PHP | 61,989 | 100% |
| Python `colorsys` | Python | 119,793 | 100%, bit for bit |
| zlib `crc32`, `adler32` | C | 17,661 | 100% |
| An N-body simulation compiled with numba | Python + numba | 780 runs × up to 1,000 steps | 100%, bit for bit |

<p align="center"><img src="docs/media/node-semver.gif" alt="Terminal: rra captures 206,086 calls from node-semver in 2.9 s, verifies the Rust port at 206,086/206,086 in 856 ms, runs the gate (parity, fuzz with 0 divergences, 0 unsafe, 0 unjustified panics, clippy clean: PASS) and verifies the ledger: 37 entries, chain intact." width="900"></p>

Each case study reproduces its numbers with one script, and CI re-checks the main ones on every
change ([case studies](case-studies/)). Along the way:

- **Passing tests isn't enough.** Five typical porting mistakes planted in the node-semver port
  all pass node-semver's own test fixtures. Differential fuzzing starting from those same fixtures
  catches all five once it also explores the functions the fixtures never call.
- **100% isn't the end.** Every small port was at 100% on its recorded calls, and fuzzing still
  found five real bugs in them, from Python's unbounded `int` to zlib truncating a value to 32
  bits ([details](case-studies/polyglot/#after-100-what-fuzzing-and-mutants-found)).
- **Mutants measure the suites.** On the node-semver port, the suites catch 126 of 154 planted
  bugs; differential fuzzing kills four of the survivors, one of which makes the port loop forever.
- **It tells you whether a port can pay off before you write it.** On a numba physics codebase,
  `rra assess --profile` shows most of the time is spent in code that stays, so the port buys
  startup time and a single binary, not throughput ([details](docs/PLANNING.md)).
- **Agents use it well.** Given only the plugin and one sentence, Claude Code ported a Python
  module full of traps to 640/640 recorded and 756/756 fuzzed calls, passed the gate, and reported
  the one gap it couldn't close instead of hiding it ([run](tests-e2e/agent/)).

## Commands

| Command | What it does |
|---|---|
| `map` | Parses the repository with tree-sitter: functions, imports, dependency graph, cycles, entry points, porting risks |
| `assess` | Port / keep / defer / skip per module with value, risk and reasons; with `--profile`, the share of time a port can touch |
| `plan` | Migration waves: the API each wave exposes, callbacks into the original, how callers reach Rust |
| `port` | Context pack for one wave, with generated drivers for the original |
| `capture` | Records the original's answers to a file of calls |
| `verify` | Replays a suite against the port and reports every difference |
| `fuzz` | Mutates recorded calls; with `--candidate`, runs both sides and keeps examples of each kind of disagreement |
| `shrink` | Reduces every kind of disagreement to the simplest call that still shows it (on the quickstart, a long fuzzed string becomes `normalize("0a")`), one case per bug |
| `mutants` | Plants bugs in the port one at a time and reports which ones the suites miss |
| `gate` | Runs every check in `rra.toml`: parity, crashes, fuzzing, `unsafe`, possible panics, clippy, approvals |
| `report` | Markdown and self-contained HTML report from the ledger |
| `approve` | Records a person's review, optionally signed with an SSH key; not available to agents |
| `ledger verify` | Checks that the record hasn't been edited and that every approval's signature is valid |
| `bridge` | Generates an in-process binding for the port (Python with PyO3, Node with napi-rs) |
| `shim` | Writes the JavaScript or Python shim: record, shadow or route calls per function |
| `http-driver`, `proxy` | Any HTTP server as a driver; a proxy that records, shadows or routes endpoints |
| `profile`, `promote` | Where real traffic spends its time; turn shadowed differences into tests |
| `mcp`, `setup` | MCP server for coding agents, and registration with Claude Code, Codex, Cursor, Gemini CLI |

Run `rra <command> --help` for every option.

## Limitations

- `rra` doesn't write Rust and never calls a model. The ports in the case studies were written by
  a coding agent and checked with `rra`.
- In-process bridges exist for Python and Node; other languages use the driver over a pipe.
- HTTP comparison covers status, media type and body, not other headers or streaming.
- A port isn't faster by itself: `rra profile` and `assess --profile` show where it can pay off.

## Documentation

- [Driver protocol](docs/PROTOCOL.md): writing drivers, the input contract, HTTP
- [Planning a migration](docs/PLANNING.md): `map`, `assess`, `plan`, `port` on six real repositories
- [Architecture](docs/ARCHITECTURE.md) and [design decisions](docs/adr/)
- [Case studies](case-studies/): node-semver, and six smaller ports in Go, Ruby, PHP, Python, C and numba
- [Agent plugin](plugin/): the skill and the MCP server

## Related projects

[rust-anything](https://github.com/erkamyaman/rust-anything) rewrites apps piece by piece in more
languages than `rra`; `rra`'s checks work on ports made with it like on any other.
[c2rust](https://github.com/immunant/c2rust) translates C mechanically.
[REA](https://github.com/morluto/rea) inspired keeping evidence.

## Contributing

Issues and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option.
