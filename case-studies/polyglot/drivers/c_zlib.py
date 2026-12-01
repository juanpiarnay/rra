"""Batch-oracle driver for zlib's C checksums (crc32, adler32), called through the real C ABI.

Input contract (shared with the Rust port's driver): args = [init, data], init an integer in
[0, 2**64), data an even-length hex string. Anything else is reported as an error, never a crash
(docs/PROTOCOL.md, rule 6)."""
import ctypes, ctypes.util, json, sys

z = ctypes.CDLL(ctypes.util.find_library("z"))
for f in (z.crc32, z.adler32):
    f.restype = ctypes.c_ulong
    f.argtypes = [ctypes.c_ulong, ctypes.c_char_p, ctypes.c_uint]
HEX = set("0123456789abcdefABCDEF")

def call(r):
    args = r.get("args")
    if r.get("fn") not in ("crc32", "adler32"):
        raise ValueError(f"unknown fn: {r.get('fn')}")
    if not isinstance(args, list) or len(args) != 2:
        raise ValueError("expected [init, data]")
    init, data = args
    if type(init) is not int or not 0 <= init < 2**64:
        raise ValueError("init must be an integer in [0, 2^64)")
    if not isinstance(data, str) or len(data) % 2 or not set(data) <= HEX:
        raise ValueError("data must be an even-length hex string")
    buf = bytes.fromhex(data)
    fn = z.crc32 if r["fn"] == "crc32" else z.adler32
    return fn(init, buf, len(buf))

for line in sys.stdin:
    r = json.loads(line)
    try:
        out = {"id": r["id"], "ok": call(r)}
    except ValueError as e:
        out = {"id": r["id"], "error": f"ValueError: {e}"}
    sys.stdout.write(json.dumps(out) + "\n")
