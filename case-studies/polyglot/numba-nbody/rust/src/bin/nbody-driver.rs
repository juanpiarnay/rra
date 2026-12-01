//! Batch-oracle driver for the Rust port.
use serde_json::{Value, json};
use std::io::{BufRead, BufWriter, Write};

fn v3s(v: &Value) -> Vec<[f64; 3]> {
    v.as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    let g = |k: usize| r.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    [g(0), g(1), g(2)]
                })
                .collect()
        })
        .unwrap_or_default()
}

fn main() -> std::io::Result<()> {
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut input = std::io::BufReader::new(std::io::stdin().lock());
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let Ok(r) = serde_json::from_str::<Value>(&line) else { continue };
        let a = &r["args"];
        let (mut pos, mut vel) = (v3s(&a[0]), v3s(&a[1]));
        let mass: Vec<f64> = a[2].as_array().map(|m| m.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let (dt, steps, eps2) = (a[3].as_f64().unwrap_or(0.0), a[4].as_u64().unwrap_or(0), a[5].as_f64().unwrap_or(0.0));
        nbody_port::simulate(&mut pos, &mut vel, &mass, dt, steps, eps2);
        let e = nbody_port::energy(&pos, &vel, &mass, eps2);
        serde_json::to_writer(&mut out, &json!({"id": r["id"], "ok": {"pos": pos, "vel": vel, "energy": e}}))?;
        out.write_all(b"\n")?;
        // Flush when no more input is waiting: fast for batches, responsive for shims.
        if input.buffer().is_empty() {
            out.flush()?;
        }
    }
    out.flush()
}
