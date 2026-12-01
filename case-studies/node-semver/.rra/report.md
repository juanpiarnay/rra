# rra report: node-semver

37 ledger entries, chain intact, head `0b9d4cffad286aa3` (#36, 2026-12-01T20:42:52.771776934Z). Actors: claude (37).

## Gate: PASS

Latest `rra gate` run, entry #33 (2026-12-01T20:34:45.162848469Z, by claude).

| result | check | detail |
|---|---|---|
| PASS | parity:lib | 206086/206086 (100.00%, need 100.00%), 206086 bit-exact, 0 crashes |
| PASS | parity:fixtures | 2074/2074 (100.00%, need 100.00%), 2074 bit-exact, 0 crashes |
| PASS | fuzz | 30000 generated from `fixtures` (seed 7): 0 divergences, 197 new behaviors |
| PASS | unsafe | 0 unsafe items |
| PASS | panics | 0 possible panics without `// rra:` justification, 1 justified |
| PASS | clippy | no warnings |


## Parity

Latest `rra verify` per suite and candidate: recorded calls replayed against the candidate, compared with what the original did.

| suite | candidate | matched | parity | bit-exact | comparison | entry |
|---|---|---|---|---|---|---|
| core | nodejs-semver-7.0.0 | 36779 / 39674 | 92.70% | 35796 | any error matches | #25 |
| core | rust-port | 39674 / 39674 | 100.00% | 39674 | exact | #7 |
| core-loose | nodejs-semver-7.0.0 | 36935 / 39674 | 93.09% | 36296 | any error matches | #26 |
| core-loose | rust-port | 39674 / 39674 | 100.00% | 39674 | exact | #8 |
| fixtures | fixtures-vs-rust-digits | 2074 / 2074 | 100.00% | 2074 | exact | #9 |
| fixtures | fixtures-vs-rust-number-format | 2074 / 2074 | 100.00% | 2074 | exact | #10 |
| fixtures | fixtures-vs-rust-trim | 2074 / 2074 | 100.00% | 2074 | exact | #11 |
| fixtures | fixtures-vs-rust-whitespace | 2074 / 2074 | 100.00% | 2074 | exact | #12 |
| fixtures | fixtures-vs-unbounded-regex | 2074 / 2074 | 100.00% | 2074 | exact | #13 |
| fixtures | rust-port | 2074 / 2074 | 100.00% | 2074 | exact | #6 |
| http | rust-server | 1500 / 1500 | 100.00% | 1500 | exact | #31 |
| lib | rust-port | 206086 / 206086 | 100.00% | 206086 | exact | #5 |
| lib | rust-port-via-node-bridge | 206086 / 206086 | 100.00% | 206086 | exact | #29 |
| lib-mutants | rust-port | 13 / 13 | 100.00% | 13 | exact | #36 |
| real-app | rust-port | 1986 / 1986 | 100.00% | 1986 | exact | #28 |


## Recorded behavior

| suite | calls | source | hash | entry |
|---|---|---|---|---|
| core | 39674 | driver `node drivers/node/driver.js` | `d2f0557c2acd1e3d` | #3 |
| core-loose | 39674 | driver `node drivers/node/driver.js` | `b430141decb722f9` | #4 |
| fixtures | 2074 | driver `node drivers/node/driver.js` | `8304362da836f819` | #2 |
| fuzz-fns-rust-digits | 2560 | fuzzed from `fixtures` (seed 1), differential | `b53d590235450254` | #19 |
| fuzz-fns-rust-number-format | 2342 | fuzzed from `fixtures` (seed 1), differential | `2eb1128a62b4722f` | #20 |
| fuzz-fns-rust-trim | 2485 | fuzzed from `fixtures` (seed 1), differential | `48426846fdbed8bb` | #21 |
| fuzz-fns-rust-whitespace | 2399 | fuzzed from `fixtures` (seed 1), differential | `b6d4efa5061dfcb9` | #22 |
| fuzz-fns-unbounded-regex | 2338 | fuzzed from `fixtures` (seed 1), differential | `cb6fa03484beaef4` | #23 |
| fuzz-port | 2443 | fuzzed from `fixtures` (seed 1), differential | `c3a4482bd844c887` | #24 |
| fuzz-rust-digits | 2259 | fuzzed from `fixtures` (seed 1), differential | `48d0abe0170dd561` | #14 |
| fuzz-rust-number-format | 2205 | fuzzed from `fixtures` (seed 1), differential | `b46015118101b6e6` | #15 |
| fuzz-rust-trim | 2323 | fuzzed from `fixtures` (seed 1), differential | `fab44712a31130fb` | #16 |
| fuzz-rust-whitespace | 2237 | fuzzed from `fixtures` (seed 1), differential | `66ac9dbeedb766ee` | #17 |
| fuzz-unbounded-regex | 2208 | fuzzed from `fixtures` (seed 1), differential | `374f6150456d363e` | #18 |
| http | 1500 | driver `rra http-driver --base http://127.0.0.1:3000` | `408d43256fe654f7` | #30 |
| http-fuzz | 1519 | fuzzed from `http` (seed 1), differential | `20c1e2ea49ca9186` | #32 |
| lib | 206086 | driver `node drivers/node/driver.js` | `e1d30d7dc9d85560` | #1 |
| lib-mutants | 13 | calls that killed surviving mutants | `cfd412130c92d3ed` | #34 |
| real-app | 1986 | driver `node drivers/node/driver.js` | `61ba76e7322861de` | #27 |


## Fuzzing

| suite | generated | new behaviors | divergences | hidden-state calls | entry |
|---|---|---|---|---|---|
| fuzz-rust-digits | 30000 | 57 | 75 | 0 | #14 |
| fuzz-rust-number-format | 30000 | 64 | 0 | 0 | #15 |
| fuzz-rust-trim | 30000 | 60 | 146 | 0 | #16 |
| fuzz-rust-whitespace | 30000 | 60 | 57 | 0 | #17 |
| fuzz-unbounded-regex | 30000 | 66 | 18 | 0 | #18 |
| fuzz-fns-rust-digits | 30000 | 217 | 229 | 0 | #19 |
| fuzz-fns-rust-number-format | 30000 | 212 | 18 | 0 | #20 |
| fuzz-fns-rust-trim | 30000 | 210 | 149 | 0 | #21 |
| fuzz-fns-rust-whitespace | 30000 | 215 | 48 | 0 | #22 |
| fuzz-fns-unbounded-regex | 30000 | 215 | 3 | 0 | #23 |
| fuzz-port | 60000 | 245 | 0 | 0 | #24 |
| http-fuzz | 10000 | 2 | 0 | 0 | #32 |


## Mutation testing

Entry #35: 155 mutants tested of 1003 sites. The suites caught **81.81%** (122 killed, 4 timed out, 28 survived). 4 of the survivors were then killed by differential fuzzing; 24 remain.

| operator | killed | survived | unviable |
|---|---|---|---|
| binop | 36 | 10 | 1 |
| bool | 15 | 4 | 0 |
| literal | 63 | 9 | 0 |
| method | 3 | 1 | 0 |
| not | 8 | 0 | 0 |
| rule:rust-digits | 1 | 0 | 0 |
| rule:rust-number-format | 1 | 0 | 0 |
| rule:rust-trim | 1 | 0 | 0 |
| rule:rust-whitespace | 1 | 0 | 0 |
| rule:unbounded-regex | 1 | 0 | 0 |

Still alive (no recorded or fuzzed call notices them: untested behavior, or equivalent mutants):

- `src/functions.rs:139` `1` → `2` in coerce
- `src/functions.rs:322` `>` → `>=` in min_version
- `src/js.rs:96` `2` → `3` in str_to_number
- `src/js.rs:112` `+=` → `-=` in str_to_number
- `src/js.rs:122` `==` → `!=` in str_to_number
- `src/js.rs:122` `||` → `&&` in str_to_number
- `src/js.rs:128` `<` → `<=` in str_to_number
- `src/range.rs:107` `false` → `true` in Comparator::intersects
- `src/range.rs:355` `1` → `0` in Lru::set
- `src/range.rs:371` `1` → `2` in parse_range
- `src/range.rs:436` `find` → `rfind` in parse_range_uncached
- `src/range.rs:445` `true` → `false` in parse_range_uncached
- `src/range.rs:732` `==` → `!=` in Scan::number_end
- `src/range.rs:735` `1` → `2` in Scan::number_end
- `src/range.rs:782` `1` → `2` in Scan::build_end
- `src/range.rs:783` `==` → `!=` in Scan::build_end
- `src/range.rs:783` `1` → `0` in Scan::build_end
- `src/range.rs:788` `==` → `!=` in Scan::build_end
- `src/range.rs:799` `==` → `!=` in Scan::loose_full_end
- `src/range.rs:815` `false` → `true` in Scan::partial_component_end
- `src/range.rs:829` `1` → `2` in Scan::partial_end
- `src/range.rs:875` `<` → `<=` in trim_comparator_whitespace
- `src/semver.rs:91` `false` → `true` in Options::from_json
- `src/semver.rs:383` `16` → `17` in SemVer::format


## Human review

No approvals recorded (`rra approve`).


## Ledger

| # | time | step | subject | actor |
|---|---|---|---|---|
| 0 | 2026-12-01T20:33:12.523522711Z | init |  | claude |
| 1 | 2026-12-01T20:33:15.932168602Z | capture | lib | claude |
| 2 | 2026-12-01T20:33:16.112921457Z | capture | fixtures | claude |
| 3 | 2026-12-01T20:33:16.693741971Z | capture | core | claude |
| 4 | 2026-12-01T20:33:17.198116009Z | capture | core-loose | claude |
| 5 | 2026-12-01T20:33:18.559802587Z | verify | lib | claude |
| 6 | 2026-12-01T20:33:18.68504611Z | verify | fixtures | claude |
| 7 | 2026-12-01T20:33:18.864816781Z | verify | core | claude |
| 8 | 2026-12-01T20:33:19.081774874Z | verify | core-loose | claude |
| 9 | 2026-12-01T20:33:19.948371323Z | verify | fixtures | claude |
| 10 | 2026-12-01T20:33:19.990877063Z | verify | fixtures | claude |
| 11 | 2026-12-01T20:33:20.037378057Z | verify | fixtures | claude |
| 12 | 2026-12-01T20:33:20.078881104Z | verify | fixtures | claude |
| 13 | 2026-12-01T20:33:20.107159351Z | verify | fixtures | claude |
| 14 | 2026-12-01T20:33:35.485817491Z | capture | fuzz-rust-digits | claude |
| 15 | 2026-12-01T20:33:38.177140051Z | capture | fuzz-rust-number-format | claude |
| 16 | 2026-12-01T20:33:40.907305212Z | capture | fuzz-rust-trim | claude |
| 17 | 2026-12-01T20:33:43.706528405Z | capture | fuzz-rust-whitespace | claude |
| 18 | 2026-12-01T20:33:46.145931097Z | capture | fuzz-unbounded-regex | claude |
| 19 | 2026-12-01T20:34:01.468489433Z | capture | fuzz-fns-rust-digits | claude |
| 20 | 2026-12-01T20:34:03.797216297Z | capture | fuzz-fns-rust-number-format | claude |
| 21 | 2026-12-01T20:34:06.334713358Z | capture | fuzz-fns-rust-trim | claude |
| 22 | 2026-12-01T20:34:09.336519111Z | capture | fuzz-fns-rust-whitespace | claude |
| 23 | 2026-12-01T20:34:11.871816426Z | capture | fuzz-fns-unbounded-regex | claude |
| 24 | 2026-12-01T20:34:17.00766145Z | capture | fuzz-port | claude |
| 25 | 2026-12-01T20:34:17.154477355Z | verify | core | claude |
| 26 | 2026-12-01T20:34:17.302020576Z | verify | core-loose | claude |
| 27 | 2026-12-01T20:34:18.94197405Z | capture | real-app | claude |
| 28 | 2026-12-01T20:34:19.117460325Z | verify | real-app | claude |
| 29 | 2026-12-01T20:34:21.061515209Z | verify | lib | claude |
| 30 | 2026-12-01T20:34:25.50412397Z | capture | http | claude |
| 31 | 2026-12-01T20:34:25.783320896Z | verify | http | claude |
| 32 | 2026-12-01T20:34:29.150158372Z | capture | http-fuzz | claude |
| 33 | 2026-12-01T20:34:45.162848469Z | gate |  | claude |
| 34 | 2026-12-01T20:42:52.585608347Z | capture | lib-mutants | claude |
| 35 | 2026-12-01T20:42:52.586374314Z | mutants |  | claude |
| 36 | 2026-12-01T20:42:52.771776934Z | verify | lib-mutants | claude |

