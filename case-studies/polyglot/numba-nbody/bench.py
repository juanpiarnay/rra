"""Benchmark: numba-compiled simulate(), N bodies x S steps, best of 5 (after JIT warm-up)."""
import json, time
import numpy as np
t0 = time.perf_counter()
import nbody
p = np.random.default_rng(0).uniform(-1, 1, (4, 3)); nbody.simulate(p, p.copy(), np.ones(4), 1e-3, 1, 1e-3)
jit = time.perf_counter() - t0
res = {"jit_compile_s": round(jit, 3)}
rng = np.random.default_rng(42)
for n, steps in ((8, 2000), (64, 200), (256, 20)):
    pos0 = rng.uniform(-1, 1, (n, 3)); vel0 = rng.uniform(-0.3, 0.3, (n, 3)); mass = rng.uniform(0.1, 1.0, n)
    best = 1e9
    for _ in range(5):
        p, v = pos0.copy(), vel0.copy()
        t = time.perf_counter(); nbody.simulate(p, v, mass, 1e-3, steps, 1e-3); best = min(best, time.perf_counter() - t)
    res[f"{n}x{steps}"] = round(best, 6)
print(json.dumps(res))
