#!/usr/bin/env bash
# Reproduce every result in this folder. Needs: rra, cargo, go, ruby, php, python3 (+ numpy, numba).
set -euo pipefail
cd "$(dirname "$0")"
export RRA_ACTOR="${RRA_ACTOR:-claude}"
if [ -z "${RRA:-}" ]; then command -v rra >/dev/null && RRA=rra || RRA=../../target/release/rra; fi   # rra on PATH, or built at the repo root

(cd drivers && go build -o go_path go_path.go)
cargo build -q --release --manifest-path ports/Cargo.toml
cargo build -q --release --manifest-path numba-nbody/rust/Cargo.toml
cargo build -q --release --manifest-path bridges/python/Cargo.toml
cp bridges/python/target/release/libcolorsys_rra.so bridges/python/colorsys_rra.abi3.so   # .dylib on macOS
CARGO_TARGET_DIR=numba-nbody/rust/target-fast cargo build -q --release --features fast --manifest-path numba-nbody/rust/Cargo.toml
for s in go-path ruby-shellwords php-text py-colorsys c-zlib; do python3 gen/gen_cases.py "$s" > "gen/$s.jsonl" 2>/dev/null; done
python3 numba-nbody/gen.py > numba-nbody/cases.jsonl

rm -rf .rra && $RRA init
echo "## 1. Record the originals"
$RRA capture --suite go-path         --inputs gen/go-path.jsonl         -- ./drivers/go_path
$RRA capture --suite ruby-shellwords --inputs gen/ruby-shellwords.jsonl -- ruby drivers/ruby_shellwords.rb
$RRA capture --suite php-text        --inputs gen/php-text.jsonl        -- php drivers/php_text.php
$RRA capture --suite py-colorsys     --inputs gen/py-colorsys.jsonl     -- python3 drivers/py_colorsys.py
$RRA capture --suite c-zlib          --inputs gen/c-zlib.jsonl          -- python3 drivers/c_zlib.py
$RRA capture --suite numba-nbody     --inputs numba-nbody/cases.jsonl   -- python3 numba-nbody/driver.py
for s in 1 10 100 1000; do
  $RRA capture --suite "nbody-steps-$s" --inputs "numba-nbody/cases-steps-$s.jsonl" -- python3 numba-nbody/driver.py
done

echo "## 2. Verify the faithful Rust ports, bit for bit"
for s in go-path ruby-shellwords php-text py-colorsys c-zlib; do
  $RRA verify --suite "$s" --candidate rust-port -- ./ports/target/release/ports-driver "$s"
done
$RRA verify --suite numba-nbody --candidate rust-port -- ./numba-nbody/rust/target/release/nbody-driver

echo "## 2b. The same colorsys port through the in-process Python bridge (rra bridge python)"
$RRA verify --suite py-colorsys --candidate rust-port-via-python-bridge -- python3 bridges/python/driver.py

echo "## 2c. Differential fuzzing of every port (values keep their JSON type: these are typed APIs)"
for spec in "go-path|./drivers/go_path" "ruby-shellwords|ruby drivers/ruby_shellwords.rb" "php-text|php drivers/php_text.php" "py-colorsys|python3 drivers/py_colorsys.py" "c-zlib|python3 drivers/c_zlib.py"; do
  s=${spec%%|*}; orig=${spec#*|}
  # shellcheck disable=SC2086
  $RRA fuzz --from "$s" --into "fuzz-$s" --budget 20000 --batch 2500 --seed 1 --keep-types --candidate "./ports/target/release/ports-driver $s" -- $orig
done

echo "## 3. A 'faster' rewrite: how far does it drift as the simulation runs longer?"
for s in 1 10 100 1000; do
  $RRA verify --suite "nbody-steps-$s" --candidate rust-fast-exact --no-fail --show 0 -- ./numba-nbody/rust/target-fast/release/nbody-driver
  $RRA verify --suite "nbody-steps-$s" --candidate rust-fast-rel1e-9 --rel 1e-9 --no-fail --show 0 -- ./numba-nbody/rust/target-fast/release/nbody-driver
done

echo "## 3b. The same 'faster' rewrite, comparing the physics (energy) instead of trajectories (numba-nbody/invariants.toml)"
for s in 100 1000; do
  $RRA verify --suite "nbody-steps-$s" --candidate rust-fast-energy --rules numba-nbody/invariants.toml --no-fail --show 0 -- ./numba-nbody/rust/target-fast/release/nbody-driver
  python3 numba-nbody/energy_check.py "nbody-steps-$s" ".rra/verify/nbody-steps-$s--rust-fast-energy.json"
done

echo "## 4. Speed"
python3 numba-nbody/bench.py
./numba-nbody/rust/target/release/nbody-bench
./numba-nbody/rust/target-fast/release/nbody-bench

echo "## 5. Mutation testing: would the suites notice a bug in the ports?"
$RRA mutants
$RRA report
$RRA ledger verify
