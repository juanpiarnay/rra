#!/usr/bin/env python3
"""Deterministic request suites for the polyglot examples. Usage: gen_cases.py <suite> > cases.jsonl"""
import json, random, sys

suite = sys.argv[1]
rnd = random.Random(0x5EED)
out, seen = [], set()

def emit(fn, *args):
    key = json.dumps([fn, args], ensure_ascii=False)
    if key in seen:
        return
    seen.add(key)
    out.append(json.dumps({"id": len(out) + 1, "fn": fn, "args": list(args)}, ensure_ascii=False))

def rstr(alphabet, lo, hi):
    return "".join(rnd.choice(alphabet) for _ in range(rnd.randint(lo, hi)))

if suite == "go-path":
    A = ["/", "/", ".", ".", "..", "a", "b", "c", "é", "🦀", " ", "x.y", "-"]
    for _ in range(6000):
        p = "".join(rnd.choice(A) for _ in range(rnd.randint(0, 9)))
        for fn in ("Clean", "Base", "Dir", "Ext", "IsAbs", "Split"):
            emit(fn, p)
    for _ in range(4000):
        emit("Join", ["".join(rnd.choice(A) for _ in range(rnd.randint(0, 4))) for _ in range(rnd.randint(0, 4))])
    P = list("abc/*?*[]^-\\é🦀") + ["[a-c]", "[^a]", "\\*", "[\\]]", "[é-🦀]"]
    N = list("abc/-*?[]\\é🦀")
    for _ in range(40000):
        emit("Match", "".join(rnd.choice(P) for _ in range(rnd.randint(0, 6))), rstr(N, 0, 6))
elif suite == "ruby-shellwords":
    A = list("ab c'\"\\$`#{}\t\n\0é🦀") + ["  ", "\\\n", "\\'", "\\\"", "''", '""']
    for _ in range(40000):
        emit("shellsplit", "".join(rnd.choice(A) for _ in range(rnd.randint(0, 10))))
    E = list("aZ09_-.,:+/@ \n'\"\\$é🦀*\t")
    for _ in range(8000):
        emit("shellescape", rstr(E, 0, 8))
    for _ in range(3000):
        emit("shelljoin", [rstr(E, 0, 5) for _ in range(rnd.randint(0, 4))])
elif suite == "php-text":
    W = ["Hello", "World", "PHP", "IT", "Ashcraft", "Tymczak", "Pfister", "Robert", "Rupert", "Honeyman", "", "é", "🦀"]
    L = list("abcAB é")
    for _ in range(25000):
        a = rnd.choice(W) if rnd.random() < 0.2 else rstr(L, 0, 9)
        b = rnd.choice(W) if rnd.random() < 0.2 else rstr(L, 0, 9)
        emit("similar_text", a, b)
        emit("levenshtein", a, b)
        if rnd.random() < 0.3:
            emit("levenshtein", a, b, rnd.randint(0, 5), rnd.randint(0, 5), rnd.randint(0, 5))
    S = list("abcdefghijklmnopqrstuvwxyzAEIOUHWY -'é")
    for w in W:
        emit("soundex", w)
    for _ in range(15000):
        emit("soundex", rstr(S, 0, 10))
elif suite == "py-colorsys":
    edge = [0.0, 1.0, 0.5, 1 / 3, 2 / 3, 1 / 6, -0.0, -0.25, 1.25, 1e-9, 1 - 1e-12]
    def f():
        return rnd.choice(edge) if rnd.random() < 0.25 else rnd.uniform(-0.2, 1.2)
    for _ in range(20000):
        for fn in ("rgb_to_hsv", "hsv_to_rgb", "rgb_to_hls", "hls_to_rgb", "rgb_to_yiq", "yiq_to_rgb"):
            emit(fn, float(f()), float(f()), float(f()))
elif suite == "c-zlib":
    for _ in range(20000):
        data = bytes(rnd.randrange(256) for _ in range(rnd.choice([0, 1, 3, 15, 16, 17, 100, 3000, 6000])))
        init = rnd.choice([0, 1, 0xFFFFFFFF, rnd.randrange(2**32)])
        emit(rnd.choice(["crc32", "adler32"]), init, data.hex())
else:
    sys.exit(f"unknown suite {suite}")
sys.stdout.write("\n".join(out) + "\n")
print(f"{suite}: {len(out)} requests", file=sys.stderr)
