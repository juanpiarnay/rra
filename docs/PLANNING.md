# Planning a migration: `map`, `assess`, `plan`, `port`

Verifying a port (`capture`, `verify`, `fuzz`, `mutants`, `gate`) answers "is this Rust code the same program?". These four commands answer the questions before that: what is there, what is worth moving, in what order, and what each step has to expose to the code that stays.

```bash
rra map                              # tree-sitter: functions, imports, dependency graph, risks
rra assess [--profile prof.csv]      # port / keep / defer per module, with reasons
rra assess submit verdicts.json      # an agent or a person overrides, with reasons
rra plan                             # waves, the API each wave exposes, callbacks, boundary mechanism
rra port --wave 1                    # context pack + generated drivers for the original
```

`rra` never calls a model (ADR 0002). Verdicts are heuristics over facts, written down with their reasons so an agent or a person can disagree. When they do, `rra assess submit` records the decision and who made it in the ledger.

## What each step does

**`rra map`** parses every JavaScript/TypeScript, Python, Go, C/C++, Ruby and PHP file with tree-sitter:

- functions with their cyclomatic complexity;
- imports, resolved to files of the repo or to external packages (Python package roots and relative imports, `package.json` `main`, Go modules, C headers paired with their `.c`, `require_relative`, PSR-4);
- the symbols each dependency actually uses;
- entry points, and what each file is for (source, test, bench, example, build, generated, vendored);
- porting risks: `eval`/`exec`, metaprogramming, reflection, FFI, numeric kernels (numba, Cython), GUI and ML frameworks, threads, manual memory, `goto`, inline asm.

From the dependencies it builds the graph between source files, its cycles (files that must move together) and a level per file.

**`rra assess`** gives each source module a verdict:

| verdict | when |
|---|---|
| `keep` | built on a library with no good Rust equivalent (astropy, pygame, matplotlib, Rails, React…), bound to a GUI or ML framework, heavily dynamic, thin I/O glue, or glue that re-exports modules that stay |
| `port` | logic Rust can own; numeric kernels too, with the warning that numba and Cython already compile to machine code |
| `defer` | hot but risky, or in a dependency cycle with modules that stay |
| `skip` | tests, benchmarks, examples, build scripts, generated and vendored code (tests become capture material) |

With `--profile` (an `rra` shim recording, or a CSV exported from any profiler) it also says where the time goes: in code to port, in code that stays, or outside the repo. That is the most a port can speed up (Amdahl), before anyone writes Rust.

**`rra plan`** orders the `port` modules into waves (leaves first, a cycle as one unit). For each wave it gives:

- the **API**: functions and types that code still in the original uses after the wave. That is exactly what has to cross the boundary, and exactly what to record with `rra capture`.
- the **callbacks**: calls from ported code back into code that stays, which are the expensive kind;
- the **mechanism**: `rra bridge` in process for Python and Node callers, the driver protocol for the rest;
- the tests to record behavior from.

**`rra port --wave N`** writes `.rra/port/wave-N/`: a `CONTEXT.md` with the API, callers, callbacks, risks, third-party packages with their Rust counterparts, the sources and the steps to prove the port, plus a generated driver for each module of the original (Python, JavaScript/TypeScript, Ruby and PHP dispatch by name; Go gets a `switch` to fill in).

## Six real repositories

Mapped, assessed and planned as they are, with no configuration:

| repo | language | source files | lines of code | dependencies | cycles | port | stay | waves | callbacks | `rra map` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| [node-semver](https://github.com/npm/node-semver) `b37b033` | JavaScript | 51 | 2,199 | 130 | 1 | 100% | 0% | 12 | 0 | 73 ms |
| [poliastro](https://github.com/poliastro/poliastro) `21fd771` | Python + numba | 122 | 9,780 | 249 | 1 | 29% | 71% | 4 | 2 | 168 ms |
| [zlib](https://github.com/madler/zlib) `99623ef` | C | 26 | 17,475 | 49 | 1 | 100% | 0% | 6 | 0 | 322 ms |
| [BurntSushi/toml](https://github.com/BurntSushi/toml) `d733fc5` | Go | 21 | 4,574 | 68 | 1 | 69% | 31% | 3 | 8 | 62 ms |
| [rack](https://github.com/rack/rack) `da90464` | Ruby | 51 | 5,605 | 128 | 0 | 98% | 2% | 9 | 1 | 184 ms |
| [FastRoute](https://github.com/nikic/FastRoute) `1c96139` | PHP | 31 | 1,235 | 33 | 2 | 100% | 0% | 4 | 0 | 27 ms |

What the verdicts say, and why:

- **node-semver**: everything ports, in 12 waves (`internal/re.js` → `classes/semver.js` → the functions → `comparator.js` + `range.js`, which form a real cycle and move together). That is the port the case study did by hand.
- **zlib**: pure C, all portable; the risks are the expected ones (pointers, macros, `goto`, manual memory, one inline asm). zlib-rs exists, which agrees.
- **toml (Go)**: `decode.go` and `encode.go` stay: they are built on `reflect`. Two more modules are deferred because they are in a cycle with them. Reflection-driven (de)serialisation is exactly what becomes `serde` derives in Rust, so a person might well override this verdict. `rra assess submit` exists for that.
- **rack**: almost all of it is portable logic. That says nothing about whether porting it makes sense: rack *is* a Ruby interface. The plan's mechanism line ("a Rust process") shows the cost per call. Heuristics can't see purpose; that's what `submit` is for.

## The physics question: poliastro

A common question is how a Rust rewrite helps a large Python physics codebase whose hot code is already compiled with numba. poliastro (astrodynamics, numba kernels, built on astropy) is a real case of that shape.

**Assess.** 29% of the code moves: the numba/numpy core (`poliastro.core`, `_math`). 70% stays: everything built on astropy (units, times, frames) and the plotting. That split is real: `poliastro.core.elements` imports and runs with astropy not installed.

**Plan.** 4 waves; the only callbacks left are two calls from the core back into helpers that stay. 84 dependencies cross from the astropy layer into the Rust core afterwards, in process through the PyO3 bridge.

**Port.** `rra port --wave 2` writes the drivers. The generated driver for `poliastro.core.elements` recorded real calls on the first run: arrays in (JSON lists decoded to numpy), arrays out, and the kernel's own `ZeroDivisionError` captured as behavior.

**Profile, before writing any Rust.** One workload: 300 orbits, each propagated three times.

| | time |
|---|---:|
| first run (numba compiles the kernels) | 4.8–5.2 s |
| the same work again, same process | 0.32 s |

Where the steady-state time goes (`rra assess --profile`, from cProfile):

| | share |
|---|---:|
| astropy (units, times), code that stays | 68.8% |
| Python runtime built-ins | 19.1% |
| poliastro's own Python | 6.4% |
| numpy | 1.9% |

The honest answer for a numba-heavy physics codebase:

1. **Throughput won't come from the rewrite.** The kernels are already machine code, and here most of the steady-state time isn't even in them; it's in the unit-handling layer that stays. A Rust core can be at most as fast as numba's, and Amdahl caps the rest.
2. **Startup will.** Over 90% of a short run is numba compiling. A Rust core starts instantly (so does numba with `cache=True`, which is worth trying first).
3. **What a port buys is ownership.** One binary, no JIT, determinism across machines (bit-exact verification is possible, see the n-body in [case-studies/polyglot](../case-studies/polyglot/)), and a core other languages can call. `rra` tells you which 29% that is, in what order to move it, and proves each step against the original.

Caveat: numba-compiled kernels are invisible to Python profilers (their time lands in their callers). `rra assess` says so; to time them directly, wrap them with the shim in `record` mode.

Reproduce with [`examples/poliastro/`](../examples/poliastro/). `rra assess --profile` reads any profile exported as `file,function,seconds`; for cProfile:

```bash
python -c "import pstats,sys; s=pstats.Stats(sys.argv[1]); print('file,function,seconds'); [print(f'{f},{n},{v[2]}') for (f,l,n),v in s.stats.items()]" out.prof > prof.csv
```
