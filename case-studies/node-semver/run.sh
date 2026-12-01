#!/usr/bin/env bash
# Reproduce every number in README.md. Needs: rra, cargo, node, and a node-semver checkout:
#   git clone https://github.com/npm/node-semver /tmp/node-semver && git -C /tmp/node-semver checkout b37b033
#   SEMVER_PATH=/tmp/node-semver ./run.sh
set -euo pipefail
cd "$(dirname "$0")"
: "${SEMVER_PATH:?set SEMVER_PATH to a node-semver checkout}"
export RRA_ACTOR="${RRA_ACTOR:-claude}"
if [ -z "${RRA:-}" ]; then command -v rra >/dev/null && RRA=rra || RRA=../../target/release/rra; fi   # rra on PATH, or built at the repo root
PORT=./port/target/release/semver-driver
ORIG=(node drivers/node/driver.js)

cargo build -q --release --manifest-path port/Cargo.toml
cargo build -q --release --manifest-path drivers/nodejs-semver/Cargo.toml
cargo build -q --release --manifest-path bridges/node/Cargo.toml
cp bridges/node/target/release/libsemver_rra.so bridges/node/semver_rra.node   # .dylib on macOS
./mutants/build.sh
node gen/gen-cases.js > gen/cases.jsonl 2>/dev/null
node gen/gen-fixtures-only.js > gen/fixtures-only.jsonl 2>/dev/null
python3 gen/core-subset.py gen/cases.jsonl > gen/core-cases.jsonl
python3 gen/loose-variant.py gen/core-cases.jsonl > gen/core-loose-cases.jsonl

rm -rf .rra && $RRA init
echo "## 1. Record node-semver"
$RRA capture --suite lib        --inputs gen/cases.jsonl           -- "${ORIG[@]}"
$RRA capture --suite fixtures   --inputs gen/fixtures-only.jsonl   -- "${ORIG[@]}"
$RRA capture --suite core       --inputs gen/core-cases.jsonl      -- "${ORIG[@]}"
$RRA capture --suite core-loose --inputs gen/core-loose-cases.jsonl -- "${ORIG[@]}"

echo "## 2. Verify the Rust port"
for s in lib fixtures core core-loose; do $RRA verify --suite "$s" --candidate rust-port -- "$PORT"; done

echo "## 3. Planted bugs vs node-semver's own fixtures (they all pass: the fixtures can't see them)"
for m in mutants/bin/*; do $RRA verify --suite fixtures --candidate "fixtures-vs-$(basename "$m")" --no-fail --show 0 -- "$m"; done

echo "## 4. Same bugs, differential fuzzing that starts from the same fixtures"
for m in mutants/bin/*; do $RRA fuzz --from fixtures --into "fuzz-$(basename "$m")" --budget 30000 --seed 1 --candidate "$m" -- "${ORIG[@]}"; done
echo "## 4b. Same, plus functions the fixtures never call (--fns): all five caught"
FNS=coerce,clean,diff,minVersion,maxSatisfying,minSatisfying,toComparators,compareBuild,rsort,major,minor,patch,prerelease,parse,cmp,outside,neq,lte,gte,lt,rcompare,compareLoose,sort
for m in mutants/bin/*; do $RRA fuzz --from fixtures --into "fuzz-fns-$(basename "$m")" --budget 30000 --seed 1 --fns "$FNS" --candidate "$m" -- "${ORIG[@]}"; done
echo "## 4c. And the real port (must find nothing)"
$RRA fuzz --from fixtures --into fuzz-port --budget 60000 --seed 1 --fns "$FNS" --candidate "$PORT" -- "${ORIG[@]}"

echo "## 5. Third-party audit: nodejs-semver 7.0.0 (any error matches any error)"
$RRA verify --suite core       --candidate nodejs-semver-7.0.0 --lenient-errors --no-fail --show 0 -- ./drivers/nodejs-semver/target/release/nodejs-semver-driver
$RRA verify --suite core-loose --candidate nodejs-semver-7.0.0 --lenient-errors --no-fail --show 0 -- ./drivers/nodejs-semver/target/release/nodejs-semver-driver

echo "## 6. A real app (app/resolve.js) through the shim: original, record, shadow, rust"
rm -rf .rra/recordings .rra/shadow
for m in original record shadow rust; do (cd app && RRA_MODE=$m node resolve.js); done
(cd app && RRA_MODE=rust RRA_BRIDGE=../bridges/node/semver_rra.node node resolve.js)   # in-process bridge
$RRA capture --suite real-app --inputs .rra/recordings/semver.jsonl -- "${ORIG[@]}"
$RRA verify  --suite real-app --candidate rust-port -- "$PORT"
$RRA verify  --suite lib --candidate rust-port-via-node-bridge -- node bridges/node/driver.js
$RRA profile --from .rra/recordings/semver.jsonl

echo "## 7. HTTP: the same API as a Node server and as a Rust server"
(cd app && PORT=3000 node server.js) & NODE_PID=$!
PORT=3001 ./port/target/release/semver-server & RUST_PID=$!
trap 'kill $NODE_PID $RUST_PID 2>/dev/null || true' EXIT
sleep 1
$RRA proxy --listen 127.0.0.1:8080 --original http://127.0.0.1:3000 --mode record --max-requests 1500 & sleep 0.5
(cd app && node traffic.js http://127.0.0.1:8080 1500); sleep 0.5
$RRA capture --suite http --inputs .rra/recordings/http.jsonl -- "$RRA" http-driver --base http://127.0.0.1:3000
$RRA verify  --suite http --candidate rust-server -- "$RRA" http-driver --base http://127.0.0.1:3001
$RRA fuzz --from http --into http-fuzz --budget 10000 --batch 1000 --seed 1 --candidate "$RRA http-driver --base http://127.0.0.1:3001" -- "$RRA" http-driver --base http://127.0.0.1:3000
$RRA proxy --listen 127.0.0.1:8081 --original http://127.0.0.1:3000 --candidate http://127.0.0.1:3001 --mode shadow --max-requests 1500 & sleep 0.5
(cd app && node traffic.js http://127.0.0.1:8081 1500); sleep 0.5
echo "shadow differences: $(cat .rra/shadow/http.jsonl 2>/dev/null | wc -l)"
$RRA proxy --listen 127.0.0.1:8082 --original http://127.0.0.1:3000 --candidate http://127.0.0.1:3001 --mode route --route "GET /satisfies" --route "POST /resolve" --log .rra/route/http.jsonl --max-requests 1500 & sleep 0.5
(cd app && node traffic.js http://127.0.0.1:8082 1500); sleep 0.5
echo "route mode, Rust up: fallbacks to the original: $(cat .rra/route/http.jsonl 2>/dev/null | wc -l)"
kill $RUST_PID; sleep 0.5
$RRA proxy --listen 127.0.0.1:8083 --original http://127.0.0.1:3000 --candidate http://127.0.0.1:3001 --mode route --route "GET /satisfies" --route "POST /resolve" --log .rra/route/http-down.jsonl --max-requests 300 & sleep 0.5
(cd app && node traffic.js http://127.0.0.1:8083 300); sleep 0.5
echo "route mode, Rust killed: fallbacks to the original: $(cat .rra/route/http-down.jsonl 2>/dev/null | wc -l)"

echo "## 8. Gate"
$RRA gate

echo "## 9. Mutation testing: would the suites notice a bug? (slow: one build per mutant)"
$RRA mutants
$RRA verify --suite lib-mutants --candidate rust-port -- "$PORT"

$RRA report
$RRA ledger verify
