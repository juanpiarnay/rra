//! `rra profile`: where does the time go, according to a recording of real use?
//!
//! The shims' `record` mode stores, for every call, how long the ORIGINAL took in process
//! (`ns`). Aggregated per function, that says what to port first, with Amdahl's law instead of
//! guesses, and warns about functions too small to be worth crossing a language boundary for.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

#[derive(Default)]
struct Agg {
    calls: u64,
    ns: u128,
}

/// Render the profile of a recording. `app_ms` is the app's total wall time, if known.
#[allow(clippy::cast_precision_loss)]
pub fn run(recording: &Path, app_ms: Option<f64>, boundary_ns: f64) -> Result<String> {
    let text = std::fs::read_to_string(recording).with_context(|| recording.display().to_string())?;
    let mut by: BTreeMap<String, Agg> = BTreeMap::new();
    let mut untimed = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line)?;
        let f = v["fn"].as_str().unwrap_or("?").to_string();
        let a = by.entry(f).or_default();
        a.calls += 1;
        match v["ns"].as_u64() {
            Some(ns) => a.ns += u128::from(ns),
            None => untimed += 1,
        }
    }
    let total: u128 = by.values().map(|a| a.ns).sum();
    let mut rows: Vec<(String, Agg)> = by.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1.ns));
    let ms = |ns: u128| ns as f64 / 1e6;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<18}{:>8}{:>11}{:>10}{:>8}  verdict",
        "function", "calls", "total ms", "mean µs", "share"
    );
    for (f, a) in &rows {
        let mean = a.ns as f64 / a.calls.max(1) as f64;
        let share = if total > 0 {
            a.ns as f64 * 100.0 / total as f64
        } else {
            0.0
        };
        let verdict = if mean < boundary_ns * 2.0 {
            "too small to cross a boundary per call: port its callers, or batch"
        } else if share >= 20.0 {
            "port first"
        } else if share >= 5.0 {
            "worth porting"
        } else {
            "low impact"
        };
        let _ = writeln!(
            out,
            "{f:<18}{:>8}{:>11.2}{:>10.2}{:>7.1}%  {verdict}",
            a.calls,
            ms(a.ns),
            mean / 1e3,
            share
        );
    }
    let _ = writeln!(
        out,
        "\ntime inside the library: {:.1} ms over {} calls",
        ms(total),
        rows.iter().map(|r| r.1.calls).sum::<u64>()
    );
    if let Some(app) = app_ms {
        let lib = ms(total);
        let frac = (lib / app).min(1.0);
        let _ = writeln!(out, "share of the app's {app:.0} ms: {:.0}%", frac * 100.0);
        for k in [2.0, 5.0, 10.0] {
            let saved = frac * (1.0 - 1.0 / k);
            let _ = writeln!(
                out,
                "  if the whole library got {k}× faster, the app would take {:.0}% less time (Amdahl)",
                saved * 100.0
            );
        }
        let _ = writeln!(
            out,
            "  upper bound, even with an infinitely fast port: {:.0}% less",
            frac * 100.0
        );
    }
    if untimed > 0 {
        let _ = writeln!(out, "({untimed} calls had no timing; record with a current shim)");
    }
    let _ = writeln!(
        out,
        "boundary cost assumed: {boundary_ns:.0} ns per call (measure yours: in-process bridge or pipe)"
    );
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fmt::Write as _;

    #[test]
    fn ranks_by_time_and_flags_tiny_functions() {
        let dir = std::env::temp_dir().join(format!("rra-profile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rec = dir.join("r.jsonl");
        let mut lines = String::new();
        for i in 0..10 {
            writeln!(lines, "{{\"id\":{i},\"fn\":\"heavy\",\"args\":[],\"ns\":900000}}").unwrap();
            writeln!(
                lines,
                "{{\"id\":{},\"fn\":\"tiny\",\"args\":[],\"ns\":300}}",
                i + 100
            )
            .unwrap();
        }
        std::fs::write(&rec, lines).unwrap();
        let out = super::run(&rec, None, 1000.0).unwrap();
        let heavy = out.lines().position(|l| l.starts_with("heavy")).unwrap();
        let tiny = out.lines().position(|l| l.starts_with("tiny")).unwrap();
        assert!(heavy < tiny, "{out}");
        assert!(out.lines().nth(heavy).unwrap().contains("port first"), "{out}");
        assert!(out.lines().nth(tiny).unwrap().contains("too small"), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
