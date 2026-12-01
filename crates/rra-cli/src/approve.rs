//! `rra approve`: a human review, recorded in the ledger and optionally signed with an SSH key.
//!
//! An approval names the evidence it approves: the hash of the latest ledger entry when it was
//! made (`head`). Signing uses `ssh-keygen -Y sign` (OpenSSH ≥ 8.1), the same signatures git
//! uses, so a reviewer's identity can be checked against the keys they already publish, e.g.
//! `https://github.com/<user>.keys` turned into an `allowed_signers` file.
//!
//! `actor` in a ledger entry is self-declared; a signature is not. Unsigned approvals are
//! recorded but reported as such.

use anyhow::{Context, Result, bail};
use rra_core::ledger::{LedgerEntry, NewEntry};
use rra_core::{Ledger, Step};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// SSH signature namespace for approvals.
pub const NAMESPACE: &str = "rra-approve";

/// The exact bytes signed: a version line plus canonical JSON (keys sorted by `serde_json`).
fn message(d: &Value) -> String {
    let m = json!({
        "head": d["head"],
        "head_seq": d["head_seq"],
        "note": d["note"],
        "reviewer": d["reviewer"],
        "scope": d["scope"],
    });
    format!("rra-approve-v1\n{m}\n")
}

fn tmp(name: &str) -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("rra-{}-{n}-{name}", std::process::id()))
}

fn ssh_keygen(args: &[&str], stdin: &str) -> Result<(bool, String, String)> {
    let mut child = Command::new("ssh-keygen")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("ssh-keygen not found: install OpenSSH (8.1 or later) to sign or check approvals")?;
    if let Some(mut i) = child.stdin.take() {
        // Some modes (find-principals) don't read stdin: a broken pipe there is fine.
        let _ = i.write_all(stdin.as_bytes());
    }
    let out = child.wait_with_output()?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).trim().to_string(),
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    ))
}

/// Result of checking one approval.
pub enum Check {
    /// No signature.
    Unsigned,
    /// Valid signature; key fingerprint and, with an allowed-signers file, the matching principals.
    Valid {
        /// `ssh-keygen`'s confirmation line (includes the key fingerprint).
        detail: String,
        /// Principals in the allowed-signers file this key belongs to (empty without a file).
        principals: Vec<String>,
    },
    /// Signature present but invalid, or the approval points at evidence that isn't in the ledger.
    Invalid(String),
}

/// Check an approval entry against the ledger it belongs to.
pub fn check(e: &LedgerEntry, all: &[LedgerEntry], allowed: Option<&Path>) -> Result<Check> {
    let d = &e.data;
    let seq = d["head_seq"].as_u64().unwrap_or(u64::MAX);
    let points_at = all
        .iter()
        .find(|x| x.seq == seq)
        .is_some_and(|x| Some(x.hash.as_str()) == d["head"].as_str() && x.seq < e.seq);
    if !points_at {
        return Ok(Check::Invalid(
            "approves evidence that isn't earlier in this ledger".into(),
        ));
    }
    let Some(sig) = d["signature"]["sig"].as_str() else {
        return Ok(Check::Unsigned);
    };
    let path = tmp("approval.sig");
    std::fs::write(&path, sig)?;
    let p = path.to_string_lossy().into_owned();
    let msg = message(d);
    let (ok, out, err) = ssh_keygen(&["-Y", "check-novalidate", "-n", NAMESPACE, "-s", &p], &msg)?;
    let both = format!("{out}\n{err}");
    let result = if ok {
        let mut principals = Vec::new();
        if let Some(a) = allowed {
            let a = a.to_string_lossy().into_owned();
            let (found, out, _) = ssh_keygen(&["-Y", "find-principals", "-f", &a, "-s", &p], &msg)?;
            if found {
                principals = out.lines().map(str::to_string).collect();
            }
        }
        Check::Valid {
            detail: both
                .lines()
                .find(|l| l.starts_with("Good"))
                .unwrap_or("valid signature")
                .to_string(),
            principals,
        }
    } else {
        Check::Invalid(
            both.lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("bad signature")
                .to_string(),
        )
    };
    let _ = std::fs::remove_file(&path);
    Ok(result)
}

/// Is this ledger entry an approval?
#[must_use]
pub fn is_approval(e: &LedgerEntry) -> bool {
    e.step == Step::Human && e.data["kind"] == "approve"
}

fn evidence(entries: &[LedgerEntry]) -> Value {
    let mut verify = serde_json::Map::new();
    let mut gate = Value::Null;
    let mut mutants = Value::Null;
    for e in entries {
        match e.step {
            Step::Verify => {
                let key = format!(
                    "{} vs {}",
                    e.module.as_deref().unwrap_or("?"),
                    e.data["candidate"].as_str().unwrap_or("?")
                );
                verify.insert(key, e.data["parity_pct"].clone());
            }
            Step::Gate => gate = json!({ "seq": e.seq, "pass": e.data["pass"] }),
            Step::Mutants => {
                mutants = json!({ "seq": e.seq, "suite_score_pct": e.data["suite_score_pct"], "tested": e.data["tested"] });
            }
            _ => {}
        }
    }
    json!({ "verify": verify, "gate": gate, "mutants": mutants })
}

/// Record an approval.
pub fn approve(
    ledger: &Path,
    reviewer: &str,
    scope: &str,
    note: &str,
    key: Option<&Path>,
) -> Result<LedgerEntry> {
    if reviewer.trim().is_empty() {
        bail!("--reviewer is required");
    }
    let entries = rra_core::ledger::verify(ledger).context("ledger verification failed")?;
    let Some(head) = entries.last() else {
        bail!("the ledger is empty: nothing to approve yet");
    };
    let mut data = json!({
        "kind": "approve",
        "scope": scope,
        "reviewer": reviewer,
        "note": note,
        "head": head.hash,
        "head_seq": head.seq,
        "evidence": evidence(&entries),
    });
    if let Some(k) = key {
        let msg = message(&data);
        let ks = k.to_string_lossy().into_owned();
        let (ok, sig, err) = ssh_keygen(&["-Y", "sign", "-f", &ks, "-n", NAMESPACE], &msg)?;
        if !ok {
            bail!("ssh-keygen -Y sign failed: {err}");
        }
        let pubkey = std::fs::read_to_string(format!("{ks}.pub")).unwrap_or_default();
        data["signature"] = json!({
            "format": "sshsig",
            "namespace": NAMESPACE,
            "sig": sig,
            "public_key": pubkey.trim(),
        });
    }
    let mut l = Ledger::open(ledger)?;
    Ok(l.append(NewEntry {
        step: Step::Human,
        module: Some(scope.to_string()),
        actor: format!("human:{reviewer}"),
        data,
    })?)
}

/// Print a line per approval; returns how many are invalid.
pub fn report(entries: &[LedgerEntry], allowed: Option<&Path>) -> Result<usize> {
    let mut bad = 0;
    for e in entries.iter().filter(|e| is_approval(e)) {
        let who = e.data["reviewer"].as_str().unwrap_or("?");
        let scope = e.data["scope"].as_str().unwrap_or("?");
        let head = e.data["head_seq"].as_u64().unwrap_or(0);
        let what = format!(
            "approval #{} by {who} of `{scope}` (evidence up to entry #{head})",
            e.seq
        );
        match check(e, entries, allowed)? {
            Check::Unsigned => {
                println!("  {what}: unsigned (anyone who can write the ledger could have added it)");
            }
            Check::Valid { detail, principals } => {
                let id = if allowed.is_none() {
                    "; pass --allowed-signers to check whose key it is".to_string()
                } else if principals.iter().any(|p| p == who) {
                    format!("; key belongs to `{who}` in allowed signers")
                } else if principals.is_empty() {
                    bad += 1;
                    "; KEY NOT IN ALLOWED SIGNERS".to_string()
                } else {
                    bad += 1;
                    format!("; KEY BELONGS TO {}, NOT {who}", principals.join(", "))
                };
                println!("  {what}: signed. {detail}{id}");
            }
            Check::Invalid(why) => {
                bad += 1;
                println!("  {what}: INVALID: {why}");
            }
        }
    }
    Ok(bad)
}

/// Gate check: is there an approval newer than the last capture of `suites`?
pub fn gate_check(
    entries: &[LedgerEntry],
    suites: &[String],
    cfg: &rra_gate::ApprovalConfig,
    repo: &Path,
) -> rra_gate::Check {
    let last_capture = entries
        .iter()
        .filter(|e| {
            e.step == Step::Capture
                && (suites.is_empty() || e.module.as_ref().is_some_and(|m| suites.contains(m)))
        })
        .map(|e| e.seq)
        .max();
    let allowed = cfg.allowed_signers.as_ref().map(|p| repo.join(p));
    let mut why = "no approval".to_string();
    for e in entries.iter().rev().filter(|e| is_approval(e)) {
        let head = e.data["head_seq"].as_u64().unwrap_or(0);
        if last_capture.is_some_and(|c| head < c) {
            why = format!(
                "latest approval (#{}) predates the capture at entry #{}",
                e.seq,
                last_capture.unwrap_or(0)
            );
            break;
        }
        let who = e.data["reviewer"].as_str().unwrap_or("?").to_string();
        let ok = match check(e, entries, allowed.as_deref()) {
            Ok(Check::Valid { principals, .. }) => allowed.is_none() || principals.contains(&who),
            Ok(Check::Unsigned) => !cfg.signed,
            Ok(Check::Invalid(w)) => {
                why = format!("approval #{} is invalid: {w}", e.seq);
                false
            }
            Err(err) => {
                why = err.to_string();
                false
            }
        };
        if ok {
            return rra_gate::Check {
                name: "approval".into(),
                pass: true,
                detail: format!(
                    "#{} by {who}{}",
                    e.seq,
                    if e.data.get("signature").is_some() {
                        ", signed"
                    } else {
                        ", unsigned"
                    }
                ),
            };
        }
        if why == "no approval" {
            why = format!(
                "approval #{} doesn't meet [approval] (signed = {}, allowed signers: {})",
                e.seq,
                cfg.signed,
                allowed.is_some()
            );
        }
    }
    rra_gate::Check {
        name: "approval".into(),
        pass: false,
        detail: format!(
            "{why}; run `rra approve --reviewer <you>{}`",
            if cfg.signed {
                " --key ~/.ssh/id_ed25519"
            } else {
                ""
            }
        ),
    }
}
