#!/usr/bin/env python3
"""Count word frequencies from stdin. First end-to-end target for rra (M3/M4).

Usage: wordfreq.py [--top N] [--ignore-case] < text
Exit codes: 0 ok, 2 bad arguments.
"""
import argparse
import re
import sys
from collections import Counter


def main() -> int:
    p = argparse.ArgumentParser(prog="wordfreq")
    p.add_argument("--top", type=int, default=10)
    p.add_argument("--ignore-case", action="store_true")
    args = p.parse_args()
    if args.top < 1:
        print("error: --top must be >= 1", file=sys.stderr)
        return 2
    text = sys.stdin.read()
    if args.ignore_case:
        text = text.lower()
    words = re.findall(r"[\w']+", text)
    counts = Counter(words)
    # Ties broken alphabetically so output is deterministic.
    for word, n in sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))[: args.top]:
        print(f"{n}\t{word}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
