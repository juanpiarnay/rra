//! `rra capture`: record what the original program does.
//!
//! # The batch oracle protocol
//!
//! `rra` talks to a **driver**: any program, in any language, that reads JSON
//! Lines requests on stdin and writes one JSON Lines response per request on
//! stdout (in any order):
//!
//! ```text
//! request : {"id": 1, "fn": "satisfies", "args": ["1.2.3", "^1.0.0"]}
//! response: {"id": 1, "ok": true}                        // returned a value
//!           {"id": 1, "error": "TypeError: Invalid ..."} // raised / threw
//! ```
//!
//! A driver for a new language is ~30 lines, which is what makes capture
//! language-agnostic. Thousands of calls go through one process, so we measure
//! the code, not process start-up.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Errors from capture / replay.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Filesystem error.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path involved.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A line could not be parsed.
    #[error("{what} line {line}: {msg}")]
    BadLine {
        /// Which stream or file.
        what: String,
        /// 1-based line number.
        line: usize,
        /// Problem.
        msg: String,
    },
    /// The driver could not be started or misbehaved.
    #[error("driver `{cmd}`: {msg}")]
    Driver {
        /// Command line.
        cmd: String,
        /// Problem.
        msg: String,
    },
}

/// Convenience alias.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// One call to make against a driver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Unique id within a suite.
    pub id: u64,
    /// Function / operation name, interpreted by the driver.
    #[serde(rename = "fn")]
    pub func: String,
    /// Positional arguments.
    #[serde(default)]
    pub args: Vec<Value>,
}

/// What a call produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Returned a value (`null` included).
    Ok(Value),
    /// Raised / threw, with a `Name: message` string.
    Error(String),
}

impl Outcome {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        match self {
            Self::Ok(v) => m.insert("ok".into(), v.clone()),
            Self::Error(e) => m.insert("error".into(), Value::String(e.clone())),
        };
        Value::Object(m)
    }

    fn from_map(m: &Map<String, Value>) -> Option<Self> {
        if let Some(e) = m.get("error") {
            return Some(Self::Error(
                e.as_str().map_or_else(|| e.to_string(), str::to_string),
            ));
        }
        m.get("ok").map(|v| Self::Ok(v.clone()))
    }
}

/// A recorded request with the original's outcome.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// The request.
    pub request: Request,
    /// What the original did.
    pub expect: Outcome,
}

impl Case {
    fn to_json(&self) -> Value {
        serde_json::json!({
            "id": self.request.id,
            "fn": self.request.func,
            "args": self.request.args,
            "expect": self.expect.to_json(),
        })
    }
}

/// Result of running a driver over a batch of requests.
#[derive(Debug)]
pub struct Run {
    /// Outcome per request id.
    pub outcomes: HashMap<u64, Outcome>,
    /// Wall-clock time for the whole batch (spawn to exit).
    pub elapsed: Duration,
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Read a JSONL file of [`Request`]s.
pub fn read_requests(path: &Path) -> Result<Vec<Request>> {
    let f = std::fs::File::open(path).map_err(|e| io(path, e))?;
    let mut out = Vec::new();
    for (i, line) in BufReader::new(f).lines().enumerate() {
        let line = line.map_err(|e| io(path, e))?;
        if line.trim().is_empty() {
            continue;
        }
        let r: Request = serde_json::from_str(&line).map_err(|e| Error::BadLine {
            what: path.display().to_string(),
            line: i + 1,
            msg: e.to_string(),
        })?;
        out.push(r);
    }
    Ok(out)
}

fn read_responses(stdout: std::process::ChildStdout, shown: &str) -> Result<HashMap<u64, Outcome>> {
    let mut outcomes = HashMap::new();
    for (i, line) in BufReader::new(stdout).lines().enumerate() {
        let line = line.map_err(|e| Error::Driver {
            cmd: shown.to_string(),
            msg: e.to_string(),
        })?;
        if line.trim().is_empty() {
            continue;
        }
        let bad = |msg: String| Error::BadLine {
            what: format!("driver `{shown}` stdout"),
            line: i + 1,
            msg,
        };
        let v: Value = serde_json::from_str(&line).map_err(|e| bad(e.to_string()))?;
        let m = v.as_object().ok_or_else(|| bad("not a JSON object".into()))?;
        let id = m
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("missing numeric id".into()))?;
        let outcome = Outcome::from_map(m).ok_or_else(|| bad("needs `ok` or `error`".into()))?;
        outcomes.insert(id, outcome);
    }
    Ok(outcomes)
}

/// Run `cmd` as a driver over `requests`.
pub fn run_driver(cmd: &[String], requests: &[Request]) -> Result<Run> {
    run_driver_with(cmd, requests, None)
}

/// [`run_driver`] with a deadline: past `timeout`, the driver is killed and the run fails with
/// a `timed out` error (used by `rra mutants`, where a mutation can make a loop infinite).
pub fn run_driver_with(cmd: &[String], requests: &[Request], timeout: Option<Duration>) -> Result<Run> {
    let shown = cmd.join(" ");
    let derr = |msg: String| Error::Driver {
        cmd: shown.clone(),
        msg,
    };
    let (prog, rest) = cmd.split_first().ok_or_else(|| derr("empty command".into()))?;

    let mut payload = Vec::with_capacity(requests.len() * 64);
    for r in requests {
        serde_json::to_writer(&mut payload, r).map_err(|e| derr(e.to_string()))?;
        payload.push(b'\n');
    }

    let start = Instant::now();
    let mut child = Command::new(prog)
        .args(rest)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if timeout.is_some() {
            Stdio::null()
        } else {
            Stdio::inherit()
        })
        .spawn()
        .map_err(|e| derr(format!("cannot start: {e}")))?;

    let mut stdin = child.stdin.take().ok_or_else(|| derr("no stdin".into()))?;
    let writer = std::thread::spawn(move || stdin.write_all(&payload));
    let stdout = child.stdout.take().ok_or_else(|| derr("no stdout".into()))?;

    // Read on another thread so a deadline can be enforced even if the driver (or a process it
    // spawned and that still holds the pipe) never closes stdout.
    let (tx, rx) = std::sync::mpsc::channel();
    let shown_r = shown.clone();
    std::thread::spawn(move || {
        let _ = tx.send(read_responses(stdout, &shown_r));
    });
    let read = match timeout {
        Some(t) => rx.recv_timeout(t).ok(),
        None => rx.recv().ok(),
    };
    let Some(read) = read else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(derr(format!(
            "timed out after {:.1} s",
            timeout.unwrap_or_default().as_secs_f64()
        )));
    };
    let outcomes = match read {
        Ok(o) => o,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let status = child.wait().map_err(|e| derr(e.to_string()))?;
    let elapsed = start.elapsed();
    match writer.join() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(derr(format!("writing requests: {e}"))),
        Err(_) => return Err(derr("writer thread panicked".into())),
    }
    if !status.success() {
        return Err(derr(format!("exited with {status}")));
    }
    if let Some(r) = requests.iter().find(|r| !outcomes.contains_key(&r.id)) {
        return Err(derr(format!("no response for id {}", r.id)));
    }
    Ok(Run { outcomes, elapsed })
}

/// Like [`run_driver`], but a request that makes the driver crash (panic, segfault, exit) only
/// fails itself: the batch is split in halves until the culprit is isolated. Crashed requests
/// get an `Error("rra: driver crashed: …")` outcome and are listed in the second value.
///
/// A driver that can't even start is an error, not N crashes.
pub fn run_driver_isolating(
    cmd: &[String],
    requests: &[Request],
) -> Result<(HashMap<u64, Outcome>, Vec<u64>)> {
    run_driver_isolating_with(cmd, requests, None)
}

/// [`run_driver_isolating`] with a deadline per driver run. A run that times out is an error
/// (not bisected: a hang is a property of the program, and bisecting it would cost one
/// timeout per step).
pub fn run_driver_isolating_with(
    cmd: &[String],
    requests: &[Request],
    timeout: Option<Duration>,
) -> Result<(HashMap<u64, Outcome>, Vec<u64>)> {
    let mut crashed = Vec::new();
    let outcomes = isolate(cmd, requests, &mut crashed, true, timeout)?;
    Ok((outcomes, crashed))
}

fn isolate(
    cmd: &[String],
    reqs: &[Request],
    crashed: &mut Vec<u64>,
    top: bool,
    timeout: Option<Duration>,
) -> Result<HashMap<u64, Outcome>> {
    match run_driver_with(cmd, reqs, timeout) {
        Ok(run) => Ok(run.outcomes),
        Err(Error::Driver { msg, .. })
            if msg.starts_with("cannot start") || msg == "empty command" || msg.starts_with("timed out") =>
        {
            Err(Error::Driver {
                cmd: cmd.join(" "),
                msg,
            })
        }
        Err(e) => {
            // A driver that fails on its first AND last call alone is broken (missing module,
            // bad config…), not crashing on specific inputs: report it instead of bisecting
            // thousands of processes.
            if top && reqs.len() > 1 {
                let first = run_driver(cmd, &reqs[..1]);
                let last = run_driver(cmd, &reqs[reqs.len() - 1..]);
                if first.is_err() && last.is_err() {
                    return Err(Error::Driver {
                        cmd: cmd.join(" "),
                        msg: format!("fails even on single calls (first error: {e})"),
                    });
                }
            }
            if reqs.len() <= 1 {
                let mut m = HashMap::new();
                if let Some(r) = reqs.first() {
                    crashed.push(r.id);
                    m.insert(r.id, Outcome::Error(format!("rra: driver crashed: {e}")));
                }
                return Ok(m);
            }
            let (a, b) = reqs.split_at(reqs.len() / 2);
            let mut m = isolate(cmd, a, crashed, false, timeout)?;
            m.extend(isolate(cmd, b, crashed, false, timeout)?);
            Ok(m)
        }
    }
}

/// Summary of a capture, recorded in the ledger.
#[derive(Debug, Clone, Serialize)]
pub struct CaptureSummary {
    /// Suite name.
    pub suite: String,
    /// Number of recorded cases.
    pub cases: usize,
    /// How many of them raised an error.
    pub errors: usize,
    /// BLAKE3 of the capture file.
    pub capture_hash: String,
    /// Driver command line.
    pub driver: String,
    /// Wall-clock milliseconds.
    pub elapsed_ms: u128,
}

/// Path of a suite's capture file inside `captures_dir`.
#[must_use]
pub fn capture_path(captures_dir: &Path, suite: &str) -> PathBuf {
    captures_dir.join(format!("{suite}.jsonl"))
}

/// Run the original's driver over `requests` and write the capture file.
pub fn capture(
    captures_dir: &Path,
    suite: &str,
    cmd: &[String],
    requests: &[Request],
) -> Result<CaptureSummary> {
    let run = run_driver(cmd, requests)?;
    let mut buf = Vec::new();
    let mut errors = 0;
    for r in requests {
        let expect = run.outcomes[&r.id].clone();
        if matches!(expect, Outcome::Error(_)) {
            errors += 1;
        }
        let case = Case {
            request: r.clone(),
            expect,
        };
        serde_json::to_writer(&mut buf, &case.to_json()).map_err(|e| Error::BadLine {
            what: "capture".into(),
            line: 0,
            msg: e.to_string(),
        })?;
        buf.push(b'\n');
    }
    let path = capture_path(captures_dir, suite);
    std::fs::write(&path, &buf).map_err(|e| io(&path, e))?;
    Ok(CaptureSummary {
        suite: suite.to_string(),
        cases: requests.len(),
        errors,
        capture_hash: blake3::hash(&buf).to_hex().to_string(),
        driver: cmd.join(" "),
        elapsed_ms: run.elapsed.as_millis(),
    })
}

/// Write recorded cases as a suite's capture file. Returns the file's BLAKE3 hash.
pub fn write_cases(captures_dir: &Path, suite: &str, cases: &[Case]) -> Result<String> {
    let mut buf = Vec::new();
    for c in cases {
        serde_json::to_writer(&mut buf, &c.to_json()).map_err(|e| Error::BadLine {
            what: "capture".into(),
            line: 0,
            msg: e.to_string(),
        })?;
        buf.push(b'\n');
    }
    let path = capture_path(captures_dir, suite);
    std::fs::write(&path, &buf).map_err(|e| io(&path, e))?;
    Ok(blake3::hash(&buf).to_hex().to_string())
}

/// Load a suite's recorded cases. Returns them with the file's BLAKE3 hash.
pub fn load_capture(captures_dir: &Path, suite: &str) -> Result<(Vec<Case>, String)> {
    let path = capture_path(captures_dir, suite);
    let bytes = std::fs::read(&path).map_err(|e| io(&path, e))?;
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let mut cases = Vec::new();
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let bad = |msg: String| Error::BadLine {
            what: path.display().to_string(),
            line: i + 1,
            msg,
        };
        let v: Value = serde_json::from_slice(line).map_err(|e| bad(e.to_string()))?;
        let expect = v
            .get("expect")
            .and_then(Value::as_object)
            .and_then(Outcome::from_map)
            .ok_or_else(|| bad("missing expect".into()))?;
        // Parse the request from the text, not from `v`: `from_value` turns numbers that don't fit
        // in 64 bits into f64 even with `arbitrary_precision`, and the port would be sent `1e+40`
        // where the original got `10000000000000000000000000000000000000000`.
        let request: Request = serde_json::from_slice(line).map_err(|e| bad(e.to_string()))?;
        cases.push(Case { request, expect });
    }
    Ok((cases, hash))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replayed_requests_keep_numbers_exactly_as_recorded() -> Result<()> {
        let dir = tempfile::tempdir().map_err(|e| io(Path::new("tmp"), e))?;
        let big = "10000000000000000000000000000000000000000";
        let line = format!(
            r#"{{"id":1,"fn":"f","args":[{big},-170141183460469231731687303715884105728,0.30000000000000004,1e400],"expect":{{"ok":{big}}}}}"#
        );
        std::fs::write(capture_path(dir.path(), "s"), line + "\n").map_err(|e| io(dir.path(), e))?;
        let (cases, _) = load_capture(dir.path(), "s")?;
        let sent = serde_json::to_string(&cases[0].request.args).unwrap_or_default();
        assert_eq!(
            sent,
            format!("[{big},-170141183460469231731687303715884105728,0.30000000000000004,1e+400]")
        );
        assert_eq!(
            cases[0].expect,
            Outcome::Ok(serde_json::from_str(big).unwrap_or_default())
        );
        Ok(())
    }

    #[test]
    fn outcome_distinguishes_null_from_error() {
        let m = serde_json::json!({"id": 1, "ok": null});
        assert_eq!(
            Outcome::from_map(m.as_object().unwrap_or(&Map::new())),
            Some(Outcome::Ok(Value::Null))
        );
        let m = serde_json::json!({"id": 1, "error": "TypeError: x"});
        assert_eq!(
            Outcome::from_map(m.as_object().unwrap_or(&Map::new())),
            Some(Outcome::Error("TypeError: x".into()))
        );
        let m = serde_json::json!({"id": 1});
        assert_eq!(Outcome::from_map(m.as_object().unwrap_or(&Map::new())), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_driver_that_hangs_is_killed_at_the_deadline() {
        let cmd: Vec<String> = ["sh", "-c", "sleep 30"].iter().map(ToString::to_string).collect();
        let reqs = vec![Request {
            id: 1,
            func: "f".into(),
            args: vec![],
        }];
        let t = Instant::now();
        let r = run_driver_with(&cmd, &reqs, Some(Duration::from_millis(300)));
        assert!(
            matches!(r, Err(Error::Driver { ref msg, .. }) if msg.starts_with("timed out")),
            "{r:?}"
        );
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn capture_roundtrip_with_a_shell_echo_driver() -> Result<()> {
        // A "driver" that answers every request with ok:true, written in awk.
        let cmd: Vec<String> = [
            "awk",
            r#"{ match($0, /"id":[0-9]+/); print "{" substr($0, RSTART, RLENGTH) ",\"ok\":true}" }"#,
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        let reqs = vec![
            Request {
                id: 1,
                func: "f".into(),
                args: vec![],
            },
            Request {
                id: 2,
                func: "g".into(),
                args: vec![Value::from(3)],
            },
        ];
        let dir = tempfile::tempdir().map_err(|e| io(Path::new("tmp"), e))?;
        let s = capture(dir.path(), "t", &cmd, &reqs)?;
        assert_eq!((s.cases, s.errors), (2, 0));
        let (cases, hash) = load_capture(dir.path(), "t")?;
        assert_eq!(hash, s.capture_hash);
        assert_eq!(cases[1].request, reqs[1]);
        assert_eq!(cases[1].expect, Outcome::Ok(Value::Bool(true)));
        Ok(())
    }
}
