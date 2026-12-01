//! In-process benchmark twin of bench/bench.js: same requests, same functions, no JSON/IPC in the timed loop.
use serde_json::Value;
use std::time::Instant;

fn main() -> std::io::Result<()> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "gen/cases.jsonl".into());
    let text = std::fs::read_to_string(path)?;
    let reqs: Vec<Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let mut out = serde_json::Map::new();
    for f in [
        "satisfies",
        "valid",
        "compare",
        "inc",
        "validRange",
        "maxSatisfying",
        "coerce",
        "sort",
    ] {
        let calls: Vec<Vec<Value>> = reqs
            .iter()
            .filter(|r| r["fn"] == f)
            .map(|r| r["args"].as_array().cloned().unwrap_or_default())
            .collect();
        let run = || {
            for a in &calls {
                std::hint::black_box(semver_port::call(f, std::hint::black_box(a)).ok());
            }
        };
        for _ in 0..2 {
            run();
        }
        let iters = (200_000 / calls.len().max(1)).max(3);
        let t0 = Instant::now();
        for _ in 0..iters {
            run();
        }
        #[allow(clippy::cast_precision_loss)]
        let ns = t0.elapsed().as_nanos() as f64 / (iters * calls.len()) as f64;
        out.insert(
            f.into(),
            serde_json::json!({"calls": calls.len(), "ns_per_op": ns.round()}),
        );
    }
    println!("{}", Value::Object(out));
    Ok(())
}
