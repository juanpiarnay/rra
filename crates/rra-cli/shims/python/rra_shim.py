"""rra shim for Python: record real calls, shadow a Rust port, or route calls to it.

Same JSONL protocol as `rra capture`/`verify`: one driver, three uses.

    import colorsys, rra_shim
    colorsys = rra_shim.wrap(colorsys, name="colorsys",
                             driver=["./ports/target/release/ports-driver", "py-colorsys"],
                             # or bridge="colorsys_rra": in-process module from `rra bridge python`
                             mode="shadow",                 # original | record | shadow | rust
                             route={"rgb_to_hsv": "rust"})  # per-function override

record : calls the original, appends each call to .rra/recordings/<name>.jsonl
shadow : returns the original's result, compares with the Rust driver (synchronously), logs
         every difference to .rra/shadow/<name>.jsonl as a ready-made case
rust   : returns the Rust driver's result; on a driver failure falls back to the original
"""
import importlib, json, math, os, subprocess, threading, time, types


def _plain(v):
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if v != v else ("Infinity" if v > 0 else "-Infinity")
    if isinstance(v, (list, tuple)):
        return [_plain(x) for x in v]
    return v


def _append(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")


class _Bridge:
    def __init__(self, module):
        self.m = importlib.import_module(module)

    def call(self, rid, fn, args):
        r = json.loads(self.m.call(fn, json.dumps(args)))
        if "error" in r and r["error"].startswith("rra: "):
            raise RuntimeError(r["error"])
        return r


class _Driver:
    def __init__(self, cmd):
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        self.lock = threading.Lock()

    def call(self, rid, fn, args):
        with self.lock:
            self.p.stdin.write(json.dumps({"id": rid, "fn": fn, "args": args}) + "\n")
            self.p.stdin.flush()
            line = self.p.stdout.readline()
        if not line:
            raise RuntimeError("rra: driver closed")
        return json.loads(line)


def wrap(mod, name=None, driver=None, mode="original", route=None, directory=".rra", bridge=None):
    name = name or mod.__name__
    route = route or {}
    stats = {"calls": 0, "recorded": 0, "shadowed": 0, "divergences": 0, "rust": 0, "fallbacks": 0, "skipped": 0}
    rec = os.path.join(directory, "recordings", f"{name}.jsonl")
    sha = os.path.join(directory, "shadow", f"{name}.jsonl")
    state = {"seq": 0, "drv": None}

    def drv():
        if state["drv"] is None:
            state["drv"] = _Bridge(bridge) if bridge else _Driver(driver)
        return state["drv"]

    proxy = types.SimpleNamespace(__rra_stats__=stats)
    for key in dir(mod):
        f = getattr(mod, key)
        if key.startswith("_") or not callable(f) or isinstance(f, type):
            setattr(proxy, key, f)
            continue

        def make(key, f):
            def call(*args):
                stats["calls"] += 1
                m = route.get(key, mode)
                if m == "original":
                    return f(*args)
                try:
                    jargs = json.loads(json.dumps(list(args)))
                except (TypeError, ValueError):
                    stats["skipped"] += 1
                    return f(*args)
                state["seq"] += 1
                rid = state["seq"]
                if m == "rust":
                    try:
                        r = drv().call(rid, key, jargs)
                    except Exception as e:  # driver down: never take the app with it
                        stats["fallbacks"] += 1
                        _append(sha, {"id": rid, "fn": key, "args": jargs, "fallback": str(e)})
                        return f(*args)
                    stats["rust"] += 1
                    if "error" in r:
                        raise RuntimeError(r["error"])
                    return r["ok"]
                t0 = time.perf_counter_ns()
                try:
                    res = f(*args)
                    exc = None
                except Exception as e:
                    res, exc = None, e
                ns = time.perf_counter_ns() - t0
                expect = {"error": f"{type(exc).__name__}: {exc}"} if exc is not None else {"ok": _plain(res)}
                if m == "record":
                    stats["recorded"] += 1
                    _append(rec, {"id": rid, "fn": key, "args": jargs, "ns": ns})
                elif m == "shadow":
                    stats["shadowed"] += 1
                    r = drv().call(rid, key, jargs)
                    actual = {"error": r["error"]} if "error" in r else {"ok": r["ok"]}
                    if json.loads(json.dumps(expect)) != actual:
                        stats["divergences"] += 1
                        _append(sha, {"id": rid, "fn": key, "args": jargs, "expect": expect, "actual": actual})
                if exc is not None:
                    raise exc
                return res
            return call

        setattr(proxy, key, make(key, f))
    return proxy
