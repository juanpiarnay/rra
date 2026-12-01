//! The evidence ledger: an append-only, hash-chained JSONL log.
//!
//! Every `rra` step appends one entry. Each entry stores the BLAKE3 hash of
//! the previous entry plus its own body, so editing, deleting or reordering
//! any line breaks the chain and `rra ledger verify` reports it.
//!
//! This is *tamper-evident*, not *tamper-proof*: someone can rewrite the whole
//! file. Committing `.rra/` to git (and signing commits) closes that gap.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Hash used as `prev` for the very first entry.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Which `rra` step produced an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Step {
    Init,
    Map,
    Assess,
    Plan,
    Capture,
    Port,
    Verify,
    Report,
    /// A human decision (approval, override, note).
    Human,
    /// A quality gate run (`rra gate`).
    Gate,
    /// A mutation-testing run (`rra mutants`): how many planted bugs the suites catch.
    Mutants,
}

/// One line of `ledger.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// 0-based position in the ledger.
    pub seq: u64,
    /// RFC 3339 timestamp (UTC).
    pub ts: String,
    /// Step that produced the entry.
    pub step: Step,
    /// Module the entry is about, if any (e.g. `parser/tokenizer`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// Who acted: `claude-code`, `codex`, `human:<name>`, `rra`…
    pub actor: String,
    /// Step-specific payload. Keys are serialised sorted, so hashing is stable.
    pub data: serde_json::Value,
    /// Hash of the previous entry ([`GENESIS`] for the first).
    pub prev: String,
    /// BLAKE3 of `prev` + this entry's body (everything except `hash`).
    pub hash: String,
}

/// Fields the caller provides; the ledger fills in `seq`, `ts`, `prev`, `hash`.
#[derive(Debug, Clone)]
pub struct NewEntry {
    /// Step that produced the entry.
    pub step: Step,
    /// Module the entry is about, if any.
    pub module: Option<String>,
    /// Who acted.
    pub actor: String,
    /// Step-specific payload.
    pub data: serde_json::Value,
}

#[derive(Serialize)]
struct Body<'a> {
    seq: u64,
    ts: &'a str,
    step: Step,
    #[serde(skip_serializing_if = "Option::is_none")]
    module: Option<&'a str>,
    actor: &'a str,
    data: &'a serde_json::Value,
    prev: &'a str,
}

fn compute_hash(path: &Path, body: &Body<'_>) -> Result<String> {
    let bytes = serde_json::to_vec(body).map_err(|source| Error::Json {
        path: path.to_path_buf(),
        line: 0,
        source,
    })?;
    let mut h = blake3::Hasher::new();
    h.update(body.prev.as_bytes());
    h.update(&bytes);
    Ok(h.finalize().to_hex().to_string())
}

fn body_of(e: &LedgerEntry) -> Body<'_> {
    Body {
        seq: e.seq,
        ts: &e.ts,
        step: e.step,
        module: e.module.as_deref(),
        actor: &e.actor,
        data: &e.data,
        prev: &e.prev,
    }
}

/// Append-only writer over `ledger.jsonl`.
#[derive(Debug)]
pub struct Ledger {
    path: PathBuf,
    next_seq: u64,
    last_hash: String,
}

impl Ledger {
    /// Open (or lazily create) a ledger file. Verifies the existing chain first.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let entries = if path.exists() { verify(&path)? } else { Vec::new() };
        let (next_seq, last_hash) = entries
            .last()
            .map_or((0, GENESIS.to_string()), |e| (e.seq + 1, e.hash.clone()));
        Ok(Self {
            path,
            next_seq,
            last_hash,
        })
    }

    /// Append an entry and flush it to disk.
    pub fn append(&mut self, new: NewEntry) -> Result<LedgerEntry> {
        let ts = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string());
        let mut entry = LedgerEntry {
            seq: self.next_seq,
            ts,
            step: new.step,
            module: new.module,
            actor: new.actor,
            data: new.data,
            prev: self.last_hash.clone(),
            hash: String::new(),
        };
        entry.hash = compute_hash(&self.path, &body_of(&entry))?;

        let mut line = serde_json::to_vec(&entry).map_err(|source| Error::Json {
            path: self.path.clone(),
            line: 0,
            source,
        })?;
        line.push(b'\n');
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| Error::io(&self.path, e))?;
        f.write_all(&line).map_err(|e| Error::io(&self.path, e))?;

        self.next_seq += 1;
        self.last_hash.clone_from(&entry.hash);
        Ok(entry)
    }
}

/// Read every entry and check the hash chain. Returns the entries if intact.
pub fn verify(path: &Path) -> Result<Vec<LedgerEntry>> {
    let file = std::fs::File::open(path).map_err(|e| Error::io(path, e))?;
    let mut entries = Vec::new();
    let mut expected_prev = GENESIS.to_string();

    for (i, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|e| Error::io(path, e))?;
        if line.trim().is_empty() {
            continue;
        }
        let entry: LedgerEntry = serde_json::from_str(&line).map_err(|source| Error::Json {
            path: path.to_path_buf(),
            line: i + 1,
            source,
        })?;
        let seq = entries.len() as u64;
        if entry.seq != seq {
            return Err(Error::LedgerTampered {
                seq,
                reason: format!("expected seq {seq}, found {}", entry.seq),
            });
        }
        if entry.prev != expected_prev {
            return Err(Error::LedgerTampered {
                seq,
                reason: "prev hash does not match previous entry".into(),
            });
        }
        let recomputed = compute_hash(path, &body_of(&entry))?;
        if recomputed != entry.hash {
            return Err(Error::LedgerTampered {
                seq,
                reason: "entry content does not match its hash".into(),
            });
        }
        expected_prev.clone_from(&entry.hash);
        entries.push(entry);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn new(step: Step, data: serde_json::Value) -> NewEntry {
        NewEntry {
            step,
            module: None,
            actor: "test".into(),
            data,
        }
    }

    fn tmp_ledger() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"));
        let path = dir.path().join("ledger.jsonl");
        (dir, path)
    }

    #[test]
    fn append_then_verify_roundtrips() -> Result<()> {
        let (_d, path) = tmp_ledger();
        let mut l = Ledger::open(&path)?;
        let a = l.append(new(Step::Init, json!({})))?;
        let b = l.append(new(Step::Map, json!({"files": 3, "b": 1, "a": 2})))?;
        assert_eq!(a.prev, GENESIS);
        assert_eq!(b.prev, a.hash);

        // Reopening continues the chain.
        let mut l2 = Ledger::open(&path)?;
        let c = l2.append(new(Step::Human, json!({"note": "approved"})))?;
        assert_eq!(c.seq, 2);
        assert_eq!(c.prev, b.hash);

        assert_eq!(verify(&path)?.len(), 3);
        Ok(())
    }

    #[test]
    fn detects_edited_entry() -> Result<()> {
        let (_d, path) = tmp_ledger();
        let mut l = Ledger::open(&path)?;
        l.append(new(Step::Verify, json!({"matched": 10, "replayed": 12})))?;
        l.append(new(Step::Report, json!({})))?;

        let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
        std::fs::write(&path, text.replace("\"matched\":10", "\"matched\":12"))
            .map_err(|e| Error::io(&path, e))?;

        match verify(&path) {
            Err(Error::LedgerTampered { seq: 0, .. }) => Ok(()),
            other => panic!("expected tamper at seq 0, got {other:?}"),
        }
    }

    #[test]
    fn detects_deleted_entry() -> Result<()> {
        let (_d, path) = tmp_ledger();
        let mut l = Ledger::open(&path)?;
        for _ in 0..3 {
            l.append(new(Step::Port, json!({})))?;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
        let kept: Vec<&str> = text
            .lines()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(_, l)| l)
            .collect();
        std::fs::write(&path, kept.join("\n")).map_err(|e| Error::io(&path, e))?;

        assert!(matches!(verify(&path), Err(Error::LedgerTampered { seq: 1, .. })));
        Ok(())
    }
}
