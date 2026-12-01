# ADR 0004: New ledger steps for mutation testing and signed human approvals

- Status: accepted
- Date: 2026-11-18

## Context
Two things were missing from the evidence:

1. **How good the suites are.** 100% parity says the port matches on the recorded calls, not that those calls would notice a bug. Mutation testing measures that, but its result needs a place in the ledger.
2. **Who reviewed it.** `actor` is self-declared, so a ledger written by an agent can claim anything. ADR 0003 also noted that a consistent *full rewrite* of the chain is not detected.

## Decision
- Add `Step::Mutants` (additive: older ledgers still parse). `rra mutants` records the counts, the suite score and the hash of `.rra/mutants.json`.
- Approvals use the existing `Step::Human` with `data.kind = "approve"`, `actor = "human:<reviewer>"`, and `head`/`head_seq`: the hash and number of the latest entry at approval time.
- An approval can be signed with `ssh-keygen -Y sign` (namespace `rra-approve`) over `rra-approve-v1\n` + canonical JSON of `{head, head_seq, note, reviewer, scope}`. These are the signatures git already uses, so identity can be checked against keys people already publish (an `allowed_signers` file built from `github.com/<user>.keys`).
- `rra ledger verify` checks every approval: it must point at an earlier entry with that exact hash, and a signature must verify. With `--allowed-signers`, the key must belong to the named reviewer.
- `ssh-keygen` is optional (Tier 2): without it, approvals can be recorded unsigned and signatures are reported as unchecked.
- Approvals are not exposed over MCP. An agent can run every other step; a human runs `rra approve`.

## Consequences
- A signed approval pins every entry before it: rewriting earlier history, even consistently, changes the hash the approval signed and makes it invalid. That closes ADR 0003's full-rewrite gap for everything up to the latest signed approval.
- `[approval]` in `rra.toml` can make the gate require an approval newer than the last capture of the gated suites, optionally signed and from an allowed signer.
- Mutation testing is slow (a build per mutant), so it is a separate command, not a gate check.
