"""Per-call cost: colorsys in Python vs the Rust port through the generated bridge."""
import colorsys, json, sys, time
sys.path.insert(0, __file__.rsplit("/", 1)[0])
import colorsys_rra

def per_call(f, n=50000):
    best = None
    for _ in range(3):
        t = time.perf_counter_ns()
        for _ in range(n):
            f()
        dt = (time.perf_counter_ns() - t) / n
        best = dt if best is None else min(best, dt)
    return best

print(f"python colorsys:            {per_call(lambda: colorsys.rgb_to_hsv(0.2, 0.4, 0.6)):6.0f} ns")
print(f"bridge, call only:          {per_call(lambda: colorsys_rra.call('rgb_to_hsv', '[0.2,0.4,0.6]')):6.0f} ns")
print(f"bridge, with JSON both ways:{per_call(lambda: json.loads(colorsys_rra.call('rgb_to_hsv', json.dumps([0.2, 0.4, 0.6])))):6.0f} ns")
