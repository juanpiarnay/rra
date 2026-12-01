//! Batch-oracle driver for the Rust port: JSONL requests on stdin, JSONL responses on stdout.

use serde_json::{Map, Value};
use std::io::{BufRead, BufWriter, Write};

fn main() -> std::io::Result<()> {
        let mut out = BufWriter::new(std::io::stdout().lock());
    let mut input = std::io::BufReader::new(std::io::stdin().lock());
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let name = req.get("fn").and_then(Value::as_str).unwrap_or_default();
        let empty = Vec::new();
        let args = req.get("args").and_then(Value::as_array).unwrap_or(&empty);
        let mut resp = Map::new();
        resp.insert("id".into(), id);
        match semver_port::call(name, args) {
            Ok(v) => resp.insert("ok".into(), v),
            Err(e) => resp.insert("error".into(), Value::from(e.to_string())),
        };
        serde_json::to_writer(&mut out, &Value::Object(resp))?;
        out.write_all(b"\n")?;
        // Flush when no more input is waiting: fast for batches, responsive for shims.
        if input.buffer().is_empty() {
            out.flush()?;
        }
    }
    out.flush()
}
