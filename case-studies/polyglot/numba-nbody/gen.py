"""Random but reproducible N-body systems."""
import json, random
rnd = random.Random(42)
i = 0
for n in (2, 3, 5, 8, 16, 32):
    for steps in (1, 10, 100, 1000):
        for _ in range(40 if steps < 1000 else 10):
            i += 1
            pos = [[rnd.uniform(-1, 1) for _ in range(3)] for _ in range(n)]
            vel = [[rnd.uniform(-0.3, 0.3) for _ in range(3)] for _ in range(n)]
            mass = [rnd.uniform(0.1, 1.0) for _ in range(n)]
            dt = rnd.choice([1e-3, 5e-3, 1e-2])
            eps2 = rnd.choice([1e-4, 1e-3, 1e-2])
            print(json.dumps({"id": i, "fn": "simulate", "args": [pos, vel, mass, dt, steps, eps2]}))
