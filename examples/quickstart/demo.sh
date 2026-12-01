#!/usr/bin/env bash
# The 30-second version of rra: a port whose tests pass, and what rra finds anyway.
set -e
cd "$(dirname "$0")"
RRA=${RRA:-rra}
rm -rf .rra && $RRA init >/dev/null
(cd port && cargo build -q --release)
echo '$ cargo test        # the four Python tests, ported to Rust'
(cd port && cargo test -q 2>&1 | grep -E '^test result: ok. [1-9]')
echo
echo '$ rra capture --suite tests --inputs calls.jsonl -- python3 original/driver.py'
$RRA capture --suite tests --inputs calls.jsonl -- python3 original/driver.py
echo '$ rra verify --suite tests --candidate port -- port/target/release/textkit-driver'
$RRA verify --suite tests --candidate port -- port/target/release/textkit-driver | head -1
echo
echo '$ rra fuzz --from tests --into fuzz --candidate port/target/release/textkit-driver -- python3 original/driver.py'
$RRA fuzz --from tests --into fuzz --budget 20000 --candidate port/target/release/textkit-driver -- python3 original/driver.py | head -2
echo '$ rra verify --suite fuzz --candidate port -- port/target/release/textkit-driver'
$RRA verify --suite fuzz --candidate port --show 40 --no-fail -- port/target/release/textkit-driver
