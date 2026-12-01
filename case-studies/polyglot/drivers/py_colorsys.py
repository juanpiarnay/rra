"""Batch-oracle driver for Python's standard library colorsys."""
import colorsys, json, math, sys

def enc(v):  # JSON can't carry NaN/Infinity: send them as strings
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if v != v else ("Infinity" if v > 0 else "-Infinity")
    if isinstance(v, (list, tuple)):
        return [enc(x) for x in v]
    return v

out = sys.stdout
for line in sys.stdin:
    r = json.loads(line)
    try:
        res = {"id": r["id"], "ok": enc(getattr(colorsys, r["fn"])(*r["args"]))}
    except Exception as e:
        res = {"id": r["id"], "error": f"{type(e).__name__}: {e}"}
    out.write(json.dumps(res) + "\n")
