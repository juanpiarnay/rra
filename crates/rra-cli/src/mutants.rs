//! `rra mutants`: CLI glue (config, suites, printing, ledger).

use anyhow::{Context, Result, bail};
use rra_core::ledger::NewEntry;
use rra_core::{Ledger, RraDir, Step};
use rra_mutants::{MutantResult, Status};
use serde_json::json;
use std::path::Path;

/// Options from the command line (override `[mutants]`).
pub struct Opts {
    pub config: std::path::PathBuf,
    pub max: Option<usize>,
    pub seed: Option<u64>,
    pub only: Option<String>,
    pub list: bool,
    pub no_hunt: bool,
}

fn line(r: &MutantResult) -> String {
    let m = &r.mutant;
    let what = format!(
        "{}:{}:{}  `{}` → `{}`  ({}{})",
        m.file,
        m.line,
        m.column,
        m.original,
        m.replacement,
        m.operator,
        if m.function.is_empty() {
            String::new()
        } else {
            format!(", in {}", m.function)
        }
    );
    let status = match r.status {
        Status::Killed => "killed  ",
        Status::Timeout => "timeout ",
        Status::Survived => "SURVIVED",
        Status::KilledByFuzz => "fuzzed  ",
        Status::Unviable => "unviable",
    };
    let how = match (r.status, &r.suite) {
        (Status::Killed | Status::Timeout, Some(s)) => format!("\n             by {s}: {}", r.detail),
        (Status::KilledByFuzz, _) => format!("\n             by fuzzing: {}", r.detail),
        (Status::Survived, _) if !r.detail.is_empty() => format!("\n             {}", r.detail),
        _ => String::new(),
    };
    format!("{status} {what}{how}")
}

#[allow(clippy::too_many_lines, clippy::cast_precision_loss)] // config → run → print, one place
pub fn run(repo: &Path, actor: String, o: &Opts) -> Result<std::process::ExitCode> {
    let dir = RraDir::open(repo)?;
    let path = repo.join(&o.config);
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    let gate = rra_gate::parse_config(&text).map_err(anyhow::Error::msg)?;
    let mut cfg = rra_mutants::parse_config(&text).map_err(anyhow::Error::msg)?;
    if let Some(m) = o.max {
        cfg.max = m;
    }
    if let Some(s) = o.seed {
        cfg.seed = s;
    }
    if o.no_hunt {
        cfg.hunt = None;
    }
    let Some(port) = gate.port.as_ref() else {
        bail!("rra.toml needs [port] path = \"…\" (the Rust crate to mutate)");
    };
    let crate_dir = repo.join(&port.path);

    let all = rra_mutants::discover(&crate_dir, &cfg.skip, &cfg.replace).map_err(anyhow::Error::msg)?;
    let mut picked: Vec<_> = match o.only.as_deref() {
        None => all.clone(),
        Some("rules") => all
            .iter()
            .filter(|m| m.operator.starts_with("rule:"))
            .cloned()
            .collect(),
        Some(f) => all
            .iter()
            .filter(|m| {
                m.operator == f
                    || m.operator == format!("rule:{f}")
                    || m.file.contains(f)
                    || m.function.contains(f)
            })
            .cloned()
            .collect(),
    };
    picked = rra_mutants::sample(&picked, cfg.max, cfg.seed);
    let rules = all.iter().filter(|m| m.operator.starts_with("rule:")).count();
    eprintln!(
        "{} mutation sites in {} ({} from rules); testing {}",
        all.len(),
        port.path.display(),
        rules,
        picked.len()
    );
    if o.list {
        for m in &picked {
            println!(
                "#{:<5} {}:{}:{}  `{}` → `{}`  ({}, in {})",
                m.id, m.file, m.line, m.column, m.original, m.replacement, m.operator, m.function
            );
        }
        return Ok(std::process::ExitCode::SUCCESS);
    }

    let mut suites = Vec::new();
    for s in &cfg.suites {
        let (cases, _) = rra_capture::load_capture(&dir.captures_dir(), s)?;
        suites.push((s.clone(), cases));
    }
    let work = dir.root().join("mutants");
    let run = rra_mutants::Run {
        crate_dir: &crate_dir,
        work: &work,
        cfg: &cfg,
        suites,
        policy: rra_verify::Policy {
            rules: gate.compare.clone(),
            ..rra_verify::Policy::default()
        },
    };
    let n = picked.len();
    let rep = run
        .execute(all.len(), &picked, |i, r| {
            println!("[{:>4}/{n}] {}", i + 1, line(r));
        })
        .map_err(anyhow::Error::msg)?;

    // Calls that killed survivors become a suite, recorded from the original in replay order.
    let mut added = None;
    if let (Some(h), false) = (&cfg.hunt, rep.killers.is_empty()) {
        let into = h.into.clone().unwrap_or_else(|| format!("{}-mutants", h.from));
        let mut seen = std::collections::HashSet::new();
        let reqs: Vec<rra_capture::Request> = rep
            .killers
            .iter()
            .filter(|r| seen.insert((r.func.clone(), serde_json::to_string(&r.args).unwrap_or_default())))
            .enumerate()
            .map(|(i, r)| rra_capture::Request {
                id: i as u64 + 1,
                func: r.func.clone(),
                args: r.args.clone(),
            })
            .collect();
        let s = rra_capture::capture(&dir.captures_dir(), &into, &h.original, &reqs)?;
        let mut l = Ledger::open(dir.ledger_path())?;
        l.append(NewEntry {
            step: Step::Capture,
            module: Some(into.clone()),
            actor: actor.clone(),
            data: json!({ "kind": "mutant-killers", "cases": s.cases, "capture_hash": s.capture_hash, "driver": s.driver }),
        })?;
        added = Some((into, s.cases));
    }

    let body = serde_json::to_vec_pretty(&rep)?;
    let out = dir.root().join("mutants.json");
    std::fs::write(&out, &body).with_context(|| out.display().to_string())?;
    let mut l = Ledger::open(dir.ledger_path())?;
    l.append(NewEntry {
        step: Step::Mutants,
        module: None,
        actor,
        data: json!({
            "sites": rep.sites, "tested": rep.tested, "killed": rep.killed, "timeout": rep.timeout,
            "survived_suites": rep.survived_suites, "killed_by_fuzz": rep.killed_by_fuzz,
            "survived": rep.survived, "unviable": rep.unviable, "suite_score_pct": rep.suite_score_pct,
            "suites": cfg.suites, "seed": cfg.seed, "kills_by_suite": rep.kills_by_suite,
            "report_hash": blake3::hash(&body).to_hex().to_string(),
        }),
    })?;

    println!();
    println!(
        "mutants: {} tested of {} sites; {} killed, {} timed out, {} survived the suites, {} unviable; {:.1} s",
        rep.tested,
        rep.sites,
        rep.killed,
        rep.timeout,
        rep.survived_suites,
        rep.unviable,
        rep.elapsed_ms as f64 / 1000.0
    );
    println!(
        "suite score: {:.2}% ({} of {} viable mutants caught by the suites)",
        rep.suite_score_pct,
        rep.killed + rep.timeout,
        rep.killed + rep.timeout + rep.survived_suites
    );
    let by: Vec<String> = rep
        .kills_by_suite
        .iter()
        .map(|(s, n)| format!("{s} {n}"))
        .collect();
    if !by.is_empty() {
        println!("  first killed by: {}", by.join(", "));
    }
    for (op, t) in &rep.by_operator {
        println!(
            "  {op:<24} killed {:>4}  survived {:>4}  unviable {:>4}",
            t.killed, t.survived, t.unviable
        );
    }
    if cfg.hunt.is_some() {
        println!(
            "hunt: differential fuzzing killed {} of {} survivors",
            rep.killed_by_fuzz, rep.survived_suites
        );
        if let Some((into, n)) = &added {
            println!(
                "  {n} calls that kill them -> suite `{into}` (replay it with `rra verify --suite {into}`)"
            );
        }
    }
    let alive: Vec<&MutantResult> = rep
        .results
        .iter()
        .filter(|r| r.status == Status::Survived)
        .collect();
    if !alive.is_empty() {
        println!(
            "still alive ({}): behavior no recorded call reaches, or equivalent mutants:",
            alive.len()
        );
        for r in alive.iter().take(40) {
            let m = &r.mutant;
            println!(
                "  #{:<5} {}:{}:{}  `{}` → `{}`{}",
                m.id,
                m.file,
                m.line,
                m.column,
                m.original,
                m.replacement,
                if m.function.is_empty() {
                    String::new()
                } else {
                    format!("  in {}", m.function)
                }
            );
        }
    }
    println!("report: {}", out.display());
    Ok(std::process::ExitCode::SUCCESS)
}
