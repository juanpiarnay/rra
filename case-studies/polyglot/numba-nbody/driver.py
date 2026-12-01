"""Batch-oracle driver for nbody.py (numba). fn: simulate(pos, vel, mass, dt, steps, eps2) -> {pos, vel, energy}."""
import json, sys
import numpy as np
import nbody

for line in sys.stdin:
    r = json.loads(line)
    pos, vel, mass, dt, steps, eps2 = r["args"]
    p = np.array(pos, dtype=np.float64)
    v = np.array(vel, dtype=np.float64)
    m = np.array(mass, dtype=np.float64)
    p, v = nbody.simulate(p, v, m, float(dt), int(steps), float(eps2))
    e = nbody.energy(p, v, m, float(eps2))
    sys.stdout.write(json.dumps({"id": r["id"], "ok": {"pos": p.tolist(), "vel": v.tolist(), "energy": float(e)}}) + "\n")
