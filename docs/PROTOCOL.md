# The driver protocol

Everything in `rra` (capture, verify, fuzz, gate, the record/shadow/rust shims, MCP) talks to programs through one tiny protocol. Supporting a new language means writing one driver in it; nothing in `rra` changes.

## Messages

A driver reads **one JSON request per line** on stdin and writes **one JSON response per line** on stdout.

```json
{"id": 7, "fn": "satisfies", "args": ["1.2.3", "^1.0.0", {"loose": true}]}
```

```json
{"id": 7, "ok": true}
{"id": 7, "error": "TypeError: Invalid Version: abc"}
```

- `id` is echoed back. Responses may come in any order.
- `fn` is whatever name the driver understands. Usually the original function's name.
- `args` is a JSON array. Missing trailing arguments mean "not passed".
- `ok` carries the return value, `null` included. `error` carries `"<Class>: <message>"` for anything the original raised or threw.
- Stderr is passed through and ignored.

## Rules a driver must follow

1. **Answer every request, one line each**, and never print anything else on stdout.
2. **Flush when idle.** Write responses through a buffer, but flush whenever there's no more input waiting. Batches stay fast, and shims that send one call at a time get their answer immediately. The Rust drivers in the examples do this with `BufReader::buffer().is_empty()`.
3. **Keep numbers exact.** Parse and print floats with a correctly rounded, shortest round-trip algorithm. In Rust that means `serde_json` with `float_roundtrip` (or `arbitrary_precision`); the default is not exact. `rra` itself keeps numbers exactly as written.
4. **Encode non-finite floats as strings**: `"NaN"`, `"Infinity"`, `"-Infinity"`. JSON has no other way to carry them.
5. **Turn values into plain JSON** the same way on both sides. For example, node-semver's `SemVer` objects become their `.format()` string in both the JavaScript and the Rust driver.
6. **Don't crash on bad input if the original doesn't.** If the original raises, report `error`. A driver that dies is reported by `verify` and `fuzz` as a crash on that specific call (the batch is bisected until the culprit is isolated).

## The input contract

The original's driver and the port's driver must accept the same inputs and reject the same ones. Decoding the arguments is the driver's job, so a driver that crashes on input it doesn't understand (invalid hex, a string where a number goes) breaks rule 6: say `{"error": "ValueError: …"}` instead, and make the port's driver say the same.

For a statically typed API (Go, C, Java, Rust…), passing `true` where the function takes a string isn't a behavior of the original. It is whatever its driver happens to do when decoding. Use `rra fuzz --keep-types` (or `keep_types = true` in `[fuzz]` / `[mutants.hunt]`): values are mutated only within their JSON type. Dynamically typed originals (Python, JavaScript, Ruby) do have behavior for wrong types; fuzz them without it, and decide case by case what the port must reproduce (a `[[compare]]` rule can compare error classes only).

## Determinism and hidden state

`rra` replays calls in the order they were recorded, in one process. If the original has hidden state (a cache, a global, the clock, a random seed), the same call can answer differently depending on what ran before it.

- `rra fuzz` re-records its final suite in replay order and reports how many calls changed (`history_dependent`).
- The node-semver case study has a real example. Its range cache is keyed on whether `loose` is *truthy*, but comparators are built from the *value* of `loose`. So `validRange('1.2.3-01', {loose: {}})` returns `null` in a fresh process and `'1.2.3-1'` right after `validRange('1.2.3-01', {loose: true})`. The Rust port reproduces the cache to match.

## In process: `rra bridge`

The same protocol works without a process boundary. `rra bridge python|node --port <crate> --package <name> --call '<crate>::call(name, args)' --module <m> --out <dir>` generates a small crate exposing one function, `call(fn, argsJson) -> responseJson`, whose answer is exactly what the driver would print for that request (minus `id`). Panics are caught and returned as `{"error": "rra: panic in port"}`. Because it is the same `call`, you can verify the bridge itself as a driver (a 10-line host-language loop around it) and everything verified through the pipe stays verified.

## HTTP

`rra http-driver --base http://host:port` is a driver for any HTTP server:

- request: `{"id": 1, "fn": "GET", "args": ["/satisfies?v=1.2.3&r=%5E1"]}`; for a body, `args[1]` is a JSON value (sent as `application/json`) or a string (sent as `text/plain`). To send exact bytes with any content type, give it as the third argument: `["/posts", "{bad", "application/json"]` (`null` sends no content type)
- response: `{"id": 1, "ok": {"status": 200, "type": "application/json", "body": true}}`. `type` is the media type without parameters; a JSON body is parsed, so key order and whitespace don't count; headers are ignored
- the path is encoded the way a WHATWG client (`fetch`, browsers) would encode it before sending: controls, space, `"<>\`{}` and non-ASCII bytes become `%XX`. Fuzzed paths are therefore requests a real client could send
- a connection failure is `{"error": "rra: http: …"}`

`rra proxy --mode record` writes requests in exactly this format, so a recording is a suite's input file.

## Minimal drivers

JavaScript:

```js
const lib = require('./lib')
require('readline').createInterface({ input: process.stdin }).on('line', (l) => {
  const { id, fn, args } = JSON.parse(l)
  let out
  try { out = { id, ok: lib[fn](...args) ?? null } } catch (e) { out = { id, error: `${e.name}: ${e.message}` } }
  // JSON.stringify turns NaN and Infinity into null; send them as strings instead
  process.stdout.write(JSON.stringify(out, (k, v) => typeof v === 'number' && !Number.isFinite(v) ? String(v) : v) + '\n')
})
```

Python:

```python
import json, math, sys, lib

def plain(v):  # JSON has no NaN or Infinity: send them as strings (rule 4)
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if v != v else ("Infinity" if v > 0 else "-Infinity")
    if isinstance(v, (list, tuple)):
        return [plain(x) for x in v]
    if isinstance(v, dict):
        return {k: plain(x) for k, x in v.items()}
    return v

for line in sys.stdin:
    r = json.loads(line)
    try:
        out = {"id": r["id"], "ok": plain(getattr(lib, r["fn"])(*r["args"]))}
    except Exception as e:
        out = {"id": r["id"], "error": f"{type(e).__name__}: {e}"}
    print(json.dumps(out, allow_nan=False), flush=True)
```

More examples: Go, Ruby, PHP, and C through ctypes in [case-studies/polyglot](../case-studies/polyglot/); a Rust driver in [`semver-driver.rs`](../case-studies/node-semver/port/src/bin/semver-driver.rs).
