# ADR 0003: Evidence ledger is hash-chained JSONL

- Status: accepted
- Date: 2026-11-09

## Context
The value of `rra` is trust in AI-made rewrites. Evidence must be easy to diff in git, easy to read, and detectably tamper-free.

## Decision
`.rra/ledger.jsonl`: one JSON object per line, append-only. Each entry stores `prev` (previous hash) and `hash = BLAKE3(prev ‖ canonical JSON of the entry without hash)`. `rra ledger verify` walks the chain.

## Consequences
- Edits, deletions and reordering are detected. Full rewrites are not; commit `.rra/` to git (ideally signed) for that.
- `data` keys are serialised sorted (serde_json without `preserve_order`) so hashes are stable. Enabling `preserve_order` anywhere in the workspace would break verification; CI should guard this.
