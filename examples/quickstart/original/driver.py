"""rra driver for textkit.py: one JSON call per line in, one answer per line out."""
import json, math, sys
import textkit


def plain(v):
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if v != v else ("Infinity" if v > 0 else "-Infinity")
    return v


for line in sys.stdin:
    r = json.loads(line)
    try:
        out = {"id": r["id"], "ok": plain(getattr(textkit, r["fn"])(*r["args"]))}
    except Exception as e:
        out = {"id": r["id"], "error": f"{type(e).__name__}: {e}"}
    print(json.dumps(out, allow_nan=False), flush=True)
