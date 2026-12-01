import cProfile, os, pstats, runpy, collections
WORKLOAD = os.path.join(os.path.dirname(os.path.abspath(__file__)), "poli_workload.py")
runpy.run_path(WORKLOAD)          # warm up: numba compiles here
p = cProfile.Profile(); p.enable()
for _ in range(5):
    runpy.run_path(WORKLOAD)
p.disable()
s = pstats.Stats(p); total = s.total_tt; by = collections.Counter()
with open("poli-warm.csv", "w") as o:
    o.write("file,function,seconds\n")
    for (f, l, n), v in s.stats.items():
        key = "poliastro" if "poliastro" in f else "astropy" if "astropy" in f else "numpy" if "numpy" in f else "numba" if "numba" in f else "python/builtins"
        by[key] += v[2]
        if v[2] > 0: o.write(f"{f},{n},{v[2]}\n")
print(f"steady state, 5 x 900 propagations: {total:.2f}s")
for k, v in by.most_common(): print(f"  {k:<16} {v:6.2f}s {100*v/total:5.1f}%")
