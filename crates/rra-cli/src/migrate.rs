//! `rra assess`, `rra assess submit`, `rra plan`, `rra port`: CLI glue.

use anyhow::{Context, Result, bail};
use rra_assess::{Assessment, Submitted, Verdict};
use rra_core::ledger::NewEntry;
use rra_core::{Ledger, RraDir, Step};
use rra_map::RepoMap;
use serde_json::json;
use std::path::Path;

fn hash<T: serde::Serialize>(v: &T) -> Result<String> {
    Ok(blake3::hash(&serde_json::to_vec(v)?).to_hex().to_string())
}

fn read<T: serde::de::DeserializeOwned>(path: &Path, hint: &str) -> Result<T> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("{} (run `{hint}` first)", path.display()))?;
    serde_json::from_str(&text).with_context(|| path.display().to_string())
}

fn verdicts_path(dir: &RraDir) -> std::path::PathBuf {
    dir.root().join("verdicts.json")
}

/// `rra assess`: map the repo again (it's fast), assess, write `.rra/assessment.{json,md}`.
#[allow(clippy::too_many_lines)] // run, record, print
pub fn assess(repo: &Path, actor: String, profile: Option<&Path>) -> Result<()> {
    let dir = RraDir::open(repo)?;
    let map = rra_map::map_repo(repo);
    dir.write_json(&dir.map_path(), &map)?;
    let prof = match profile {
        Some(p) => {
            let text = std::fs::read_to_string(p).with_context(|| p.display().to_string())?;
            Some(rra_assess::parse_profile(&text).map_err(anyhow::Error::msg)?)
        }
        None => None,
    };
    let subs: Vec<Submitted> = if verdicts_path(&dir).exists() {
        read(&verdicts_path(&dir), "rra assess submit")?
    } else {
        Vec::new()
    };
    let a = rra_assess::assess(&map, prof.as_deref(), &subs);
    dir.write_json(&dir.assessment_path(), &a)?;
    std::fs::write(dir.root().join("assessment.md"), rra_assess::markdown(&a))?;
    let count = |v: Verdict| a.modules.iter().filter(|m| m.verdict == v).count();
    let lines = |v: Verdict| a.lines_by_verdict.get(&v).copied().unwrap_or(0);
    Ledger::open(dir.ledger_path())?.append(NewEntry {
        step: Step::Assess,
        module: None,
        actor,
        data: json!({
            "map_hash": hash(&map)?, "assessment_hash": hash(&a)?, "profiled": a.profiled, "submitted": subs.len(),
            "port": count(Verdict::Port), "keep": count(Verdict::Keep), "defer": count(Verdict::Defer),
            "lines_port": lines(Verdict::Port), "lines_keep": lines(Verdict::Keep), "lines_defer": lines(Verdict::Defer),
        }),
    })?;
    let total: usize = a.lines_by_verdict.values().sum();
    println!(
        "{} source modules, {total} lines of code{}",
        a.modules.len(),
        if a.profiled { ", with a profile" } else { "" }
    );
    for v in [Verdict::Port, Verdict::Defer, Verdict::Keep] {
        #[allow(clippy::cast_precision_loss)]
        let pct = if total == 0 {
            0.0
        } else {
            lines(v) as f64 * 100.0 / total as f64
        };
        println!(
            "  {:<6} {:>4} modules {:>7} lines ({pct:.0}%)",
            format!("{v:?}").to_lowercase(),
            count(v),
            lines(v)
        );
    }
    let skipped: usize = a.skipped.values().sum();
    if skipped > 0 {
        println!(
            "  not part of the port: {skipped} files ({})",
            a.skipped
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if let Some(t) = &a.time_split {
        println!(
            "profiled time: {:.1}% in code to port (the most a port can speed up), {:.1}% in code that stays, {:.1}% outside the repo",
            t.port_pct, t.stay_pct, t.outside_pct
        );
        if !t.outside_top.is_empty() {
            let list: Vec<String> = t
                .outside_top
                .iter()
                .map(|(k, v)| format!("{k} {v:.1}%"))
                .collect();
            println!("  outside: {}", list.join(", "));
        }
        for n in &t.notes {
            println!("  note: {n}");
        }
    }
    let top: Vec<_> = a
        .modules
        .iter()
        .filter(|m| m.verdict == Verdict::Port)
        .take(5)
        .collect();
    if !top.is_empty() {
        println!("most valuable to port:");
        for m in top {
            println!(
                "  {:>3} value {:>3} risk  {}  {}",
                m.value,
                m.risk,
                m.path,
                m.reasons.first().cloned().unwrap_or_default()
            );
        }
    }
    for m in a.modules.iter().filter(|m| m.verdict == Verdict::Defer).take(5) {
        println!(
            "  defer: {}  {}",
            m.path,
            m.reasons.first().cloned().unwrap_or_default()
        );
    }
    println!("details: {} and assessment.md", dir.assessment_path().display());
    Ok(())
}

/// `rra assess submit FILE`: record verdicts from an agent or a person.
pub fn submit(repo: &Path, actor: String, file: &Path) -> Result<()> {
    let dir = RraDir::open(repo)?;
    let map: RepoMap = read(&dir.map_path(), "rra map")?;
    let text = std::fs::read_to_string(file).with_context(|| file.display().to_string())?;
    let mut new: Vec<Submitted> =
        serde_json::from_str(&text).context("expected a JSON array of {path, verdict, reasons}")?;
    rra_assess::validate(&map, &new).map_err(anyhow::Error::msg)?;
    for s in &mut new {
        s.by.clone_from(&actor);
    }
    let mut all: Vec<Submitted> = if verdicts_path(&dir).exists() {
        read(&verdicts_path(&dir), "rra assess submit")?
    } else {
        Vec::new()
    };
    all.retain(|s| !new.iter().any(|n| n.path == s.path));
    all.extend(new.iter().cloned());
    dir.write_json(&verdicts_path(&dir), &all)?;
    Ledger::open(dir.ledger_path())?.append(NewEntry {
        step: Step::Assess,
        module: None,
        actor,
        data: json!({ "kind": "submit", "verdicts": new }),
    })?;
    println!(
        "{} verdict(s) recorded; run `rra assess` to apply them",
        new.len()
    );
    Ok(())
}

/// `rra plan`.
pub fn plan(repo: &Path, actor: String) -> Result<()> {
    let dir = RraDir::open(repo)?;
    let map: RepoMap = read(&dir.map_path(), "rra assess")?;
    let a: Assessment = read(&dir.assessment_path(), "rra assess")?;
    let p = rra_plan::plan(&map, &a);
    dir.write_json(&dir.plan_path(), &p)?;
    std::fs::write(dir.root().join("plan.md"), rra_plan::markdown(&p))?;
    Ledger::open(dir.ledger_path())?.append(NewEntry {
        step: Step::Plan,
        module: None,
        actor,
        data: json!({
            "assessment_hash": hash(&a)?, "plan_hash": hash(&p)?, "waves": p.waves.len(),
            "ported_lines": p.ported_lines, "staying_lines": p.staying_lines, "final_boundary": p.final_boundary.len(),
        }),
    })?;
    println!(
        "{} waves: {} lines of code move to Rust, {} stay; after the last wave {} dependencies cross into Rust",
        p.waves.len(),
        p.ported_lines,
        p.staying_lines,
        p.final_boundary.len()
    );
    for w in &p.waves {
        let api: usize = w.api.values().map(Vec::len).sum();
        let shown: Vec<&str> = w.modules.iter().take(4).map(String::as_str).collect();
        println!(
            "  wave {:>2}: {:>3} modules {:>6} lines, exposes {:>3} symbols to {:>2} callers, {} callbacks  {}{}",
            w.index,
            w.modules.len(),
            w.code_lines,
            api,
            w.callers.len(),
            w.callbacks.len(),
            shown.join(", "),
            if w.modules.len() > 4 { ", …" } else { "" }
        );
    }
    if !p.deferred.is_empty() {
        println!("  waiting for a decision: {}", p.deferred.join(", "));
    }
    println!(
        "details: {} and plan.md; next: `rra port --wave 1`",
        dir.plan_path().display()
    );
    Ok(())
}

/// `rra port --wave N` or `rra port <module>`.
pub fn port(repo: &Path, actor: String, wave: Option<usize>, module: Option<&str>) -> Result<()> {
    let dir = RraDir::open(repo)?;
    let map: RepoMap = read(&dir.map_path(), "rra assess")?;
    let a: Assessment = read(&dir.assessment_path(), "rra assess")?;
    let p: rra_plan::Plan = read(&dir.plan_path(), "rra plan")?;
    let w = match (wave, module) {
        (Some(n), _) => p.waves.iter().find(|w| w.index == n).with_context(|| format!("no wave {n} (the plan has {})", p.waves.len()))?,
        (None, Some(m)) => p
            .waves
            .iter()
            .find(|w| w.modules.iter().any(|x| x == m))
            .with_context(|| format!("`{m}` is in no wave: its verdict isn't `port` (see .rra/assessment.md, or `rra assess submit`)"))?,
        (None, None) => bail!("give a module or --wave N"),
    };
    let pack = rra_plan::pack(&map, &a, &p, w, repo);
    let out = dir.root().join("port").join(&w.suite);
    for (name, body) in &pack.files {
        let path = out.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, body).with_context(|| path.display().to_string())?;
    }
    let bytes: Vec<u8> = pack
        .files
        .iter()
        .flat_map(|(n, b)| n.bytes().chain(b.bytes()))
        .collect();
    Ledger::open(dir.ledger_path())?.append(NewEntry {
        step: Step::Port,
        module: Some(w.suite.clone()),
        actor,
        data: json!({ "wave": w.index, "modules": w.modules, "pack_hash": blake3::hash(&bytes).to_hex().to_string() }),
    })?;
    println!(
        "wave {}: {} module(s), context pack in {}",
        w.index,
        w.modules.len(),
        out.display()
    );
    for (name, _) in &pack.files {
        println!("  {name}");
    }
    Ok(())
}
