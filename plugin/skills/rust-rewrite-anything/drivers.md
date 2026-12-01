# Drivers

Everything rra does goes through **drivers**: small programs that read one JSON request per line
on stdin and write one JSON response per line on stdout. You need one for the original and one
for the port. `rra_port` generates the original's for Python, JavaScript/TypeScript, Ruby and PHP
(Go gets a `switch` to fill in).

```text
in:   {"id": 7, "fn": "satisfies", "args": ["1.2.3", "^1.0.0", {"loose": true}]}
out:  {"id": 7, "ok": true}
out:  {"id": 7, "error": "TypeError: Invalid Version: abc"}
```

- `fn` is any name the driver understands, usually the function's. `args` is a JSON array;
  missing trailing arguments mean "not passed".
- `ok` carries the return value (`null` included). `error` is `"<Class>: <message>"` for anything
  the original raised.
- One line per request, nothing else on stdout (log to stderr). Flush when no input is waiting.
- Turn values into plain JSON the same way on both sides (a `SemVer` object becomes its
  `.format()` string in both drivers; a `bytes` value becomes hex in both).

## Inputs

A suite's inputs are a JSONL file of requests (`{"id", "fn", "args"}`), ids unique. Good sources,
in order:

1. The project's own tests: turn their calls into requests (a script that walks the test
   fixtures, or the shim's `record` mode while the tests run).
2. Real usage: shim `record` mode in the running app (`rra_shim`), or `rra proxy --mode record`
   in front of a server.
3. Edge cases you write: empty and huge values, unicode (accents, emoji, lone surrogates),
   `-0`, `NaN`, `Infinity`, integers past 2^53, wrong types if the language accepts them.
4. Then `rra_fuzz` grows the suite from these.

Inputs are JSON, and rra keeps every number exactly as written: a 40-digit integer reaches both
drivers as those 40 digits. JSON has no `Infinity` or `NaN`; write `1e999` / `-1e999` where the
original's JSON parser reads them as infinities (Python's and JavaScript's do), or pass the
strings `"Infinity"` / `"NaN"` and decode them in both drivers. Strings with lone surrogates
(`"\ud800"`) can't go through rra; test those directly and tell the user.

## The input contract

The original's driver and the port's driver must accept and reject the same inputs. Decoding
arguments is the driver's job: if the original's driver would crash on input it doesn't
understand, make it answer `{"error": "ValueError: ..."}` instead, and make the port's driver
answer the same.

For a statically typed original (Go, C, Java), passing `true` where a string goes is not a
behavior of the original, only of its driver. Fuzz with `keep_types: true`. Dynamically typed
originals (Python, JavaScript, Ruby, PHP) do have behavior for wrong types: fuzz without it.

## Minimal drivers

Python (original):

```python
import json, math, sys, mylib

def plain(v):  # JSON has no NaN or Infinity: send them as strings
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
        out = {"id": r["id"], "ok": plain(getattr(mylib, r["fn"])(*r["args"]))}
    except Exception as e:
        out = {"id": r["id"], "error": f"{type(e).__name__}: {e}"}
    print(json.dumps(out, allow_nan=False), flush=True)
```

JavaScript (original):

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

Rust (port). In `Cargo.toml`, enable exact floats:
`serde_json = { version = "1", features = ["float_roundtrip"] }`.

```rust
use serde_json::{json, Value};
use std::io::{BufRead, BufWriter, Write};

/// A float as the protocol wants it: `json!(f64::INFINITY)` would be `null`.
fn num(x: f64) -> Value {
    if x.is_nan() {
        json!("NaN")
    } else if x.is_infinite() {
        json!(if x > 0.0 { "Infinity" } else { "-Infinity" })
    } else {
        json!(x)
    }
}

fn call(name: &str, args: &[Value]) -> Result<Value, String> {
    match name {
        "add" => {
            let a = args.first().and_then(Value::as_f64).ok_or("TypeError: a is not a number")?;
            let b = args.get(1).and_then(Value::as_f64).ok_or("TypeError: b is not a number")?;
            Ok(num(mylib::add(a, b)))
        }
        other => Err(format!("rra: unknown function {other}")),
    }
}

fn main() {
    let mut input = std::io::BufReader::new(std::io::stdin());
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut line = String::new();
    while input.read_line(&mut line).unwrap_or(0) > 0 {
        let r: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        let id = r["id"].clone();
        let args = r["args"].as_array().cloned().unwrap_or_default();
        let resp = match call(r["fn"].as_str().unwrap_or(""), &args) {
            Ok(v) => json!({"id": id, "ok": v}),
            Err(e) => json!({"id": id, "error": e}),
        };
        let _ = writeln!(out, "{resp}");
        if input.buffer().is_empty() {
            let _ = out.flush();
        }
        line.clear();
    }
    let _ = out.flush();
}
```

Catch panics in `call` (`std::panic::catch_unwind`) if the port can panic on bad input; a driver
that dies is reported as a crash on that call.

## HTTP servers

No driver to write: `rra http-driver --base http://127.0.0.1:3000` speaks the protocol for any
server. Pass it as the `driver` (original) or `candidate` (port), each pointing at its own server.

```text
{"id": 1, "fn": "GET", "args": ["/posts?_sort=-views"]}
{"id": 2, "fn": "POST", "args": ["/posts", {"title": "x"}]}                       JSON body
{"id": 3, "fn": "POST", "args": ["/posts", "{bad", "application/json"]}           raw body + content type
→ {"id": 1, "ok": {"status": 200, "type": "application/json", "body": [...]}}
```

The response compares status, media type and body (JSON bodies parsed, so whitespace and key order
don't count); other headers are not compared. Servers keep state: start both from the same fresh
data before each capture and each verify, and keep the order.
