"""Driver over the in-process bridge, so `rra verify` checks the bridge path itself."""
import json, sys
sys.path.insert(0, __file__.rsplit("/", 1)[0])
import colorsys_rra
out = sys.stdout
for line in sys.stdin:
    r = json.loads(line)
    out.write('{"id":%d,%s\n' % (r["id"], colorsys_rra.call(r["fn"], json.dumps(r["args"]))[1:]))
