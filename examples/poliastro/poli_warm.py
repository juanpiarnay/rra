import os, time, runpy
WORKLOAD = os.path.join(os.path.dirname(os.path.abspath(__file__)), "poli_workload.py")
t=time.perf_counter(); runpy.run_path(WORKLOAD); t1=time.perf_counter()
runpy.run_path(WORKLOAD); t2=time.perf_counter()
print(f"first run {t1-t:.2f}s (includes numba JIT), second run in the same process {t2-t1:.2f}s")
