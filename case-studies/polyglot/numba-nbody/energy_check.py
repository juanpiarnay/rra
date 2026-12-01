"""For each long-run case: did the ORIGINAL conserve energy (|E_end - E_start| / |E_start|)?
Prints how the energy-only comparison splits between cases where the original conserves energy
and cases where it doesn't (close encounters). Usage: energy_check.py <suite> <verify-report>"""
import json, subprocess, sys
suite, report = sys.argv[1], sys.argv[2]
cases = [json.loads(l) for l in open(f".rra/captures/{suite}.jsonl") if l.strip()]
bad = {m["id"] for m in json.load(open(report))["mismatches"]}
reqs = "".join(json.dumps({"id": c["id"], "fn": "simulate", "args": c["args"][:4] + [0] + c["args"][5:]}) + "\n" for c in cases)
out = subprocess.run(["python3", "numba-nbody/driver.py"], input=reqs, capture_output=True, text=True, check=True).stdout
e0 = {r["id"]: r["ok"]["energy"] for r in map(json.loads, out.splitlines())}
def err(c): return abs(c["expect"]["ok"]["energy"] - e0[c["id"]]) / abs(e0[c["id"]])
kept = [c for c in cases if err(c) < 1e-4]
lost = [c for c in cases if err(c) >= 1e-4]
print(f"{suite}: original conserves energy (error < 1e-4) in {len(kept)} runs, of which {sum(c['id'] in bad for c in kept)} differ in energy; "
      f"original loses it in {len(lost)} runs, of which {sum(c['id'] in bad for c in lost)} differ")
