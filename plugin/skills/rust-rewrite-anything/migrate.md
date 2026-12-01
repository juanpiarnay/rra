# Migrating a running app

A port verified offline still has to meet real traffic. rra moves traffic in three steps, per
function or per endpoint, and each step feeds evidence back into the suites.

| step | inside the app (shim) | in front of a server (`rra proxy`) | what you get |
|---|---|---|---|
| record | `mode: record` | `--mode record` | real calls, as suite inputs |
| shadow | `mode: shadow` | `--mode shadow` | the original answers; the port runs on the same call and every difference is logged as a ready-made case |
| route | `mode: rust` / `route: {fn: "rust"}` | `--mode route` with `METHOD /prefix` rules | the port answers; on a failure the original does, and it's logged |

## Shims (Python, JavaScript)

`rra_shim` writes `rra_shim.py` or `rra.js` into the project. Wrap the original module where the
app imports it:

```python
import mylib, rra_shim
mylib = rra_shim.wrap(mylib, name="mylib",
                      driver=["./port/target/release/mylib-driver"],
                      mode="shadow",                  # original | record | shadow | rust
                      route={"parse": "rust"})        # per-function override
```

```js
const rra = require('./rra')
const mylib = rra.wrap(require('mylib'), {
  name: 'mylib',
  driver: ['./port/target/release/mylib-driver'],
  mode: process.env.RRA_MODE,                       // original | record | shadow | rust
  route: { parse: 'rust' },
})
```

- `record` appends calls to `.rra/recordings/<name>.jsonl`: capture them with `rra_capture`
  (inputs = that file) to get a suite of real usage, and `rra_profile` on it says where the time
  goes.
- `shadow` logs differences to `.rra/shadow/<name>.jsonl`; `rra_promote` turns them into cases of
  a suite, so each one becomes a permanent check.
- `rust` returns the port's answer and falls back to the original if the port fails.

A call through the driver crosses a pipe to another process, tens of microseconds. For hot functions, `rra_bridge` generates an
in-process module (PyO3 for Python, napi-rs for Node) with the same answers as the driver; pass it
to the shim as `bridge=` instead of `driver=`. Verify the bridge as a driver too.

## Servers

`rra proxy --listen 127.0.0.1:8080 --original http://127.0.0.1:3000 --candidate http://127.0.0.1:3001
--mode shadow` (see `rra proxy --help`). Recordings are suite inputs for `rra http-driver`.

## Order of a safe rollout

1. Port verified, fuzzed and gated offline.
2. Shadow in real use until `.rra/shadow/` stays empty; promote anything it logs, fix, re-gate.
3. Route one function or endpoint at a time; keep shadowing the rest.
4. The user reviews the report and signs with `rra approve`. Not you.
