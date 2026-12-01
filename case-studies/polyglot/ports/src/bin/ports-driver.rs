//! Batch-oracle driver for the Rust ports. Usage: `ports-driver <suite>`.
use serde_json::{Map, Value};
use std::io::{BufRead, BufWriter, Write};

fn main() -> std::io::Result<()> {
    let suite = std::env::args().nth(1).unwrap_or_default();
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut input = std::io::BufReader::new(std::io::stdin().lock());
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        let empty = Vec::new();
        let args = req.get("args").and_then(Value::as_array).unwrap_or(&empty);
        let name = req.get("fn").and_then(Value::as_str).unwrap_or_default();
        let mut m = Map::new();
        m.insert("id".into(), req.get("id").cloned().unwrap_or(Value::Null));
        match polyglot_ports::call(&suite, name, args) {
            Ok(v) => m.insert("ok".into(), v),
            Err(e) => m.insert("error".into(), e.into()),
        };
        serde_json::to_writer(&mut out, &Value::Object(m))?;
        out.write_all(b"\n")?;
        // Flush when no more input is waiting: fast for batches, responsive for shims.
        if input.buffer().is_empty() {
            out.flush()?;
        }
    }
    out.flush()
}
