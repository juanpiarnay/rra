# rra report: polyglot

34 ledger entries, chain intact, head `7b5d46a8ac46c8a1` (#33, 2026-12-01T23:48:34.999824961Z). Actors: claude (34).

## Parity

Latest `rra verify` per suite and candidate: recorded calls replayed against the candidate, compared with what the original did.

| suite | candidate | matched | parity | bit-exact | comparison | entry |
|---|---|---|---|---|---|---|
| c-zlib | rust-port | 17661 / 17661 | 100.00% | 17661 | 1 field rules | #15 |
| go-path | rust-port | 62485 / 62485 | 100.00% | 62485 | 1 field rules | #11 |
| nbody-steps-1 | rust-fast-exact | 128 / 240 | 53.33% | 128 | 1 field rules | #23 |
| nbody-steps-1 | rust-fast-rel1e-9 | 240 / 240 | 100.00% | 128 | rel 1e-9, 1 field rules | #24 |
| nbody-steps-10 | rust-fast-exact | 72 / 240 | 30.00% | 72 | 1 field rules | #25 |
| nbody-steps-10 | rust-fast-rel1e-9 | 240 / 240 | 100.00% | 72 | rel 1e-9, 1 field rules | #26 |
| nbody-steps-100 | rust-fast-energy | 225 / 240 | 93.75% | 24 | 3 field rules | #31 |
| nbody-steps-100 | rust-fast-exact | 24 / 240 | 10.00% | 24 | 1 field rules | #27 |
| nbody-steps-100 | rust-fast-rel1e-9 | 214 / 240 | 89.16% | 24 | rel 1e-9, 1 field rules | #28 |
| nbody-steps-1000 | rust-fast-energy | 37 / 60 | 61.66% | 0 | 3 field rules | #32 |
| nbody-steps-1000 | rust-fast-exact | 0 / 60 | 0.00% | 0 | 1 field rules | #29 |
| nbody-steps-1000 | rust-fast-rel1e-9 | 33 / 60 | 55.00% | 0 | rel 1e-9, 1 field rules | #30 |
| numba-nbody | rust-port | 780 / 780 | 100.00% | 780 | 1 field rules | #16 |
| php-text | rust-port | 61989 / 61989 | 100.00% | 61989 | 1 field rules | #13 |
| py-colorsys | rust-port | 119793 / 119793 | 100.00% | 119793 | 1 field rules | #14 |
| py-colorsys | rust-port-via-python-bridge | 119793 / 119793 | 100.00% | 119793 | 1 field rules | #17 |
| ruby-shellwords | rust-port | 36881 / 36881 | 100.00% | 36881 | 1 field rules | #12 |


## Recorded behavior

| suite | calls | source | hash | entry |
|---|---|---|---|---|
| c-zlib | 17661 | driver `python3 drivers/c_zlib.py` | `62f176cd4726edbe` | #5 |
| fuzz-c-zlib | 17704 | fuzzed from `c-zlib` (seed 1), differential | `bb153cc9a5044463` | #22 |
| fuzz-go-path | 62556 | fuzzed from `go-path` (seed 1), differential | `434ee644d0def54e` | #18 |
| fuzz-php-text | 62039 | fuzzed from `php-text` (seed 1), differential | `16e33a3c4412b19b` | #20 |
| fuzz-py-colorsys | 120001 | fuzzed from `py-colorsys` (seed 1), differential | `cedd51dab42df59a` | #21 |
| fuzz-ruby-shellwords | 37102 | fuzzed from `ruby-shellwords` (seed 1), differential | `cf3d8afb2b6a8b77` | #19 |
| go-path | 62485 | driver `./drivers/go_path` | `7dc0a79ceb53fcec` | #1 |
| nbody-steps-1 | 240 | driver `python3 numba-nbody/driver.py` | `149768baeaacc79b` | #7 |
| nbody-steps-10 | 240 | driver `python3 numba-nbody/driver.py` | `655c72aa338c9a49` | #8 |
| nbody-steps-100 | 240 | driver `python3 numba-nbody/driver.py` | `f9919e44c625dd35` | #9 |
| nbody-steps-1000 | 60 | driver `python3 numba-nbody/driver.py` | `6f48f8710ce62bfd` | #10 |
| numba-nbody | 780 | driver `python3 numba-nbody/driver.py` | `b7e31bfbeeb985fd` | #6 |
| php-text | 61989 | driver `php drivers/php_text.php` | `9c6ac5708eb87d44` | #3 |
| py-colorsys | 119793 | driver `python3 drivers/py_colorsys.py` | `e3098b939c038119` | #4 |
| ruby-shellwords | 36881 | driver `ruby drivers/ruby_shellwords.rb` | `5b9a5b6734fec029` | #2 |


## Fuzzing

| suite | generated | new behaviors | divergences | hidden-state calls | entry |
|---|---|---|---|---|---|
| fuzz-go-path | 20000 | 25 | 0 | 0 | #18 |
| fuzz-ruby-shellwords | 20000 | 174 | 0 | 0 | #19 |
| fuzz-php-text | 20000 | 4 | 0 | 0 | #20 |
| fuzz-py-colorsys | 20000 | 159 | 0 | 0 | #21 |
| fuzz-c-zlib | 20000 | 6 | 0 | 0 | #22 |


## Mutation testing

Entry #33: 200 mutants tested of 624 sites. The suites caught **86.36%** (163 killed, 8 timed out, 27 survived). 0 of the survivors were then killed by differential fuzzing; 27 remain.

| operator | killed | survived | unviable |
|---|---|---|---|
| binop | 75 | 11 | 0 |
| bool | 6 | 1 | 0 |
| literal | 80 | 15 | 2 |
| method | 2 | 0 | 0 |
| not | 8 | 0 | 0 |

Still alive (no recorded or fuzzed call notices them: untested behavior, or equivalent mutants):

- `src/c_zlib.rs:65` `>=` → `>` in adler32
- `src/go_path.rs:36` `2` → `3` in clean
- `src/go_path.rs:138` `1` → `0` in decode_rune
- `src/go_path.rs:142` `1` → `0` in decode_rune
- `src/go_path.rs:182` `1` → `2` in get_esc
- `src/go_path.rs:298` `false` → `true` in match_
- `src/lib.rs:87` `2` → `1` in call
- `src/lib.rs:87` `2` → `3` in call
- `src/lib.rs:88` `1` → `2` in call
- `src/lib.rs:106` `&&` → `||` in call
- `src/lib.rs:132` `2` → `1` in call
- `src/lib.rs:135` `0` → `1` in call
- `src/php_text.rs:5` `0` → `1` in similar_str
- `src/php_text.rs:28` `>` → `>=` in similar_char
- `src/php_text.rs:28` `&&` → `||` in similar_char
- `src/php_text.rs:31` `&&` → `||` in similar_char
- `src/php_text.rs:68` `<` → `<=` in levenshtein
- `src/php_text.rs:72` `<` → `<=` in levenshtein
- `src/php_text.rs:86` `4` → `3` in soundex
- `src/php_text.rs:86` `4` → `5` in soundex
- `src/php_text.rs:87` `1` → `0` in soundex
- `src/py_colorsys.rs:18` `<` → `<=` in py_mod
- `src/py_colorsys.rs:43` `<` → `<=` in py_min
- `src/py_colorsys.rs:109` `<` → `<=` in v
- `src/rb_shellwords.rs:72` `1` → `2` in shellsplit
- `src/rb_shellwords.rs:85` `1` → `0` in shellsplit
- `src/rb_shellwords.rs:85` `<` → `<=` in shellsplit


## Human review

No approvals recorded (`rra approve`).


## Ledger

| # | time | step | subject | actor |
|---|---|---|---|---|
| 0 | 2026-12-01T23:46:35.684851003Z | init |  | claude |
| 1 | 2026-12-01T23:46:35.904331754Z | capture | go-path | claude |
| 2 | 2026-12-01T23:46:36.170385087Z | capture | ruby-shellwords | claude |
| 3 | 2026-12-01T23:46:36.37187467Z | capture | php-text | claude |
| 4 | 2026-12-01T23:46:37.046718087Z | capture | py-colorsys | claude |
| 5 | 2026-12-01T23:46:37.841057421Z | capture | c-zlib | claude |
| 6 | 2026-12-01T23:46:38.825622505Z | capture | numba-nbody | claude |
| 7 | 2026-12-01T23:46:39.331303672Z | capture | nbody-steps-1 | claude |
| 8 | 2026-12-01T23:46:39.828722047Z | capture | nbody-steps-10 | claude |
| 9 | 2026-12-01T23:46:40.430262631Z | capture | nbody-steps-100 | claude |
| 10 | 2026-12-01T23:46:41.002331589Z | capture | nbody-steps-1000 | claude |
| 11 | 2026-12-01T23:46:41.108279464Z | verify | go-path | claude |
| 12 | 2026-12-01T23:46:41.184919464Z | verify | ruby-shellwords | claude |
| 13 | 2026-12-01T23:46:41.290152048Z | verify | php-text | claude |
| 14 | 2026-12-01T23:46:41.718252256Z | verify | py-colorsys | claude |
| 15 | 2026-12-01T23:46:41.935640548Z | verify | c-zlib | claude |
| 16 | 2026-12-01T23:46:42.11072634Z | verify | numba-nbody | claude |
| 17 | 2026-12-01T23:46:42.837451923Z | verify | py-colorsys | claude |
| 18 | 2026-12-01T23:46:43.184719507Z | capture | fuzz-go-path | claude |
| 19 | 2026-12-01T23:46:43.910545341Z | capture | fuzz-ruby-shellwords | claude |
| 20 | 2026-12-01T23:46:44.588318383Z | capture | fuzz-php-text | claude |
| 21 | 2026-12-01T23:46:45.707071633Z | capture | fuzz-py-colorsys | claude |
| 22 | 2026-12-01T23:46:46.884081342Z | capture | fuzz-c-zlib | claude |
| 23 | 2026-12-01T23:46:46.913029092Z | verify | nbody-steps-1 | claude |
| 24 | 2026-12-01T23:46:46.932616634Z | verify | nbody-steps-1 | claude |
| 25 | 2026-12-01T23:46:46.957901509Z | verify | nbody-steps-10 | claude |
| 26 | 2026-12-01T23:46:46.979742384Z | verify | nbody-steps-10 | claude |
| 27 | 2026-12-01T23:46:47.011811592Z | verify | nbody-steps-100 | claude |
| 28 | 2026-12-01T23:46:47.039706675Z | verify | nbody-steps-100 | claude |
| 29 | 2026-12-01T23:46:47.064377801Z | verify | nbody-steps-1000 | claude |
| 30 | 2026-12-01T23:46:47.087886509Z | verify | nbody-steps-1000 | claude |
| 31 | 2026-12-01T23:46:47.112216884Z | verify | nbody-steps-100 | claude |
| 32 | 2026-12-01T23:46:47.729384467Z | verify | nbody-steps-1000 | claude |
| 33 | 2026-12-01T23:48:34.999824961Z | mutants |  | claude |

