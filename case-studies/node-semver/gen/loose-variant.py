#!/usr/bin/env python3
"""Same requests, but asking node-semver for loose mode (`true` in the options/loose slot)."""
import json, sys
ARITY = {"valid": 1, "satisfies": 2, "compare": 2, "gt": 2, "lt": 2, "eq": 2, "neq": 2, "gte": 2, "lte": 2,
         "maxSatisfying": 2, "minSatisfying": 2, "minVersion": 1, "intersects": 2}
for line in open(sys.argv[1]):
    r = json.loads(line)
    r["args"] = r["args"][:ARITY[r["fn"]]] + [True]
    print(json.dumps(r, ensure_ascii=False))
