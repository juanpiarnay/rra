#!/usr/bin/env python3
"""Pick the requests the nodejs-semver crate can answer: core functions, string args, no options."""
import json, sys
ARITY = {"valid": 1, "satisfies": 2, "compare": 2, "gt": 2, "lt": 2, "eq": 2, "neq": 2, "gte": 2, "lte": 2,
         "maxSatisfying": 2, "minSatisfying": 2, "minVersion": 1, "intersects": 2}
falsy = lambda v: v is None or v is False
for line in open(sys.argv[1]):
    r = json.loads(line)
    n = ARITY.get(r["fn"])
    if n is None:
        continue
    a = r["args"]
    if len(a) < n or not all(falsy(x) for x in a[n:]):
        continue
    req = a[:n]
    ok = all(isinstance(x, str) for x in req[1:]) and (
        isinstance(req[0], str) or (r["fn"].endswith("Satisfying") and all(isinstance(v, str) for v in req[0])))
    if ok:
        print(json.dumps({"id": r["id"], "fn": r["fn"], "args": req}, ensure_ascii=False))
