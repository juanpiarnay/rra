# Quickstart: tests pass, rra finds the bugs anyway

`original/textkit.py` is a 30-line Python module with four tests. `port/` is its Rust port, written
the way most of us would write it on the first try (`div_euclid` for `//`, capitalize each word for
`str.title()`, `round()` for `round(x, 2)`), with the four tests ported too. They pass.

```bash
./demo.sh      # needs rra, cargo and python3; about 10 seconds
```

1. `rra capture` records what the original answers to the four test calls.
2. `rra verify` replays them against the port: 4/4.
3. `rra fuzz` starts from those four calls, mutates them (negative numbers, digits and
   punctuation inside words, floats where ints were, huge values, wrong types) and runs the
   original and the port side by side. In under a second it finds every kind of disagreement and
   keeps three examples of each.
4. `rra verify` on the new suite lists them. Fix the port until it says 100%, then run the fuzzer
   again with a new `--seed`.

The drivers (`original/driver.py`, `port/src/bin/driver.rs`) are what rra talks to: one JSON call
per line in, one answer per line out. Note that the Rust driver reproduces Python's error
messages; that's part of the behavior.
