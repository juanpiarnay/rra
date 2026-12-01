#!/usr/bin/env bash
# Build five deliberately wrong versions of the port: the "natural Rust" mistakes.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=mutants/bin; mkdir -p "$OUT"
mutate() { # name file old new
  local d; d=$(mktemp -d); cp -r port/src port/Cargo.toml "$d/"
  python3 - "$d/src/$2" "$3" "$4" <<'PY'
import sys; p,a,b=sys.argv[1:]; s=open(p).read(); assert a in s, a; open(p,'w').write(s.replace(a,b,1))
PY
  RUSTFLAGS="-A warnings" CARGO_TARGET_DIR=mutants/target cargo build -q --release --bin semver-driver --manifest-path "$d/Cargo.toml"
  cp mutants/target/release/semver-driver "$OUT/$1"; rm -rf "$d"
}
mutate rust-trim js.rs 's.trim_matches(is_ws)' 's.trim()'
mutate rust-whitespace re.rs 'js.replace(r"\s", WS_CLASS)' 'js.to_string()'
mutate rust-digits re.rs '.replace(r"\d", "[0-9]")' ''
mutate unbounded-regex re.rs 'let safe = |name: &str| compile(&make_safe(t.s(name)));' 'let safe = |name: &str| compile(t.s(name));'
mutate rust-number-format js.rs 'if (1e-6..1e21).contains(&a) {' 'if true {'
