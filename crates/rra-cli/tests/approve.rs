//! End to end: approvals are recorded, signed approvals verify, and they pin the evidence.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

fn rra(repo: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_rra"))
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn have_ssh_keygen() -> bool {
    Command::new("ssh-keygen").arg("-?").output().is_ok()
}

#[test]
fn signed_approvals_verify_and_pin_the_evidence() {
    if !have_ssh_keygen() {
        eprintln!("skipped: ssh-keygen not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    assert!(rra(repo, &["init"]).0);
    let key = repo.join("k");
    let st = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "ana", "-f"])
        .arg(&key)
        .status()
        .unwrap();
    assert!(st.success());
    let k = key.to_string_lossy().into_owned();

    let (ok, out) = rra(
        repo,
        &[
            "approve",
            "--reviewer",
            "ana",
            "--scope",
            "lib",
            "--note",
            "read the diffs",
        ],
    );
    assert!(ok, "{out}");
    assert!(out.contains("unsigned"));
    let (ok, out) = rra(repo, &["approve", "--reviewer", "ana", "--key", &k]);
    assert!(ok && out.contains("signed"), "{out}");

    let (ok, out) = rra(repo, &["ledger", "verify"]);
    assert!(ok, "{out}");
    assert!(out.contains("unsigned (anyone"), "{out}");
    assert!(out.contains("signed. Good \"rra-approve\" signature"), "{out}");

    // Allowed signers: the key belongs to ana...
    let pubkey = std::fs::read_to_string(format!("{k}.pub")).unwrap();
    let allowed = repo.join("allowed_signers");
    std::fs::write(&allowed, format!("ana {pubkey}")).unwrap();
    let a = allowed.to_string_lossy().into_owned();
    let (ok, out) = rra(repo, &["ledger", "verify", "--allowed-signers", &a]);
    assert!(ok && out.contains("key belongs to `ana`"), "{out}");
    // ...and not to bob: an approval claiming to be bob's with ana's key is flagged.
    std::fs::write(&allowed, format!("bob {pubkey}")).unwrap();
    let (ok, out) = rra(repo, &["ledger", "verify", "--allowed-signers", &a]);
    assert!(!ok && out.contains("BELONGS TO bob, NOT ana"), "{out}");

    // Rewriting history consistently (recomputing every hash) still breaks the signed approval,
    // because it signed the hash of the evidence it approved.
    let ledger = repo.join(".rra/ledger.jsonl");
    let lines: Vec<serde_json::Value> = std::fs::read_to_string(&ledger)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut prev = "0".repeat(64);
    let mut rewritten = String::new();
    for (i, mut e) in lines.into_iter().enumerate() {
        if i == 0 {
            e["data"]["forged"] = serde_json::json!(true);
        }
        e["prev"] = serde_json::json!(prev);
        // Same field order as the ledger's own hashing.
        let mut body = String::from("{");
        for k in ["seq", "ts", "step", "module", "actor", "data", "prev"] {
            if let Some(v) = e.get(k) {
                if body.len() > 1 {
                    body.push(',');
                }
                write!(body, "\"{k}\":{}", serde_json::to_string(v).unwrap()).unwrap();
            }
        }
        body.push('}');
        let mut h = blake3::Hasher::new();
        h.update(prev.as_bytes());
        h.update(body.as_bytes());
        prev = h.finalize().to_hex().to_string();
        e["hash"] = serde_json::json!(prev);
        rewritten.push_str(&serde_json::to_string(&e).unwrap());
        rewritten.push('\n');
    }
    std::fs::write(&ledger, rewritten).unwrap();
    let (ok, out) = rra(repo, &["ledger", "verify"]);
    assert!(
        out.contains("chain intact"),
        "the rewrite itself is self-consistent: {out}"
    );
    assert!(
        !ok,
        "a consistently rewritten chain must not pass with a signed approval: {out}"
    );
    assert!(out.contains("INVALID"), "{out}");
}

#[test]
fn the_gate_can_require_a_signed_approval() {
    if !have_ssh_keygen() {
        eprintln!("skipped: ssh-keygen not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    assert!(rra(repo, &["init"]).0);
    std::fs::write(repo.join("rra.toml"), "[approval]\nsigned = true\n").unwrap();
    let (ok, out) = rra(repo, &["gate"]);
    assert!(!ok && out.contains("FAIL approval"), "{out}");

    let (ok, _) = rra(repo, &["approve", "--reviewer", "ana"]);
    assert!(ok);
    let (ok, out) = rra(repo, &["gate"]);
    assert!(
        !ok && out.contains("signed = true"),
        "unsigned isn't enough: {out}"
    );

    let key = repo.join("k");
    assert!(
        Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&key)
            .status()
            .unwrap()
            .success()
    );
    let (ok, _) = rra(
        repo,
        &["approve", "--reviewer", "ana", "--key", &key.to_string_lossy()],
    );
    assert!(ok);
    let (ok, out) = rra(repo, &["gate"]);
    assert!(
        ok && out.contains("PASS approval") && out.contains("signed"),
        "{out}"
    );
}
