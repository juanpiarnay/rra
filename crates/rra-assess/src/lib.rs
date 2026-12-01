//! `rra assess`: for every source module, should it be ported to Rust, kept in its language,
//! or does it need a decision first? With the reasons, so a person or an agent can disagree.
//!
//! The verdict is a heuristic over facts from the map (and, if given, a profile of real use):
//!
//! - **keep**: bound to a GUI, a web framework or an ML framework; heavily dynamic
//!   (eval, metaprogramming, reflection) and not hot; or thin I/O glue. Porting those buys
//!   little and costs a lot; port what they call instead.
//! - **port**: logic Rust can own: low porting risk, or hot, or central (many modules use it).
//!   Numeric kernels (numba, Cython) are ported only for determinism, distribution or start-up:
//!   they are already machine code, so expect speed from algorithms, not from the rewrite.
//! - **defer**: a decision is needed first: hot but risky, or caught in a dependency cycle with
//!   modules that stay.
//! - **skip**: tests, benchmarks, examples, build scripts, generated and vendored code. Tests
//!   are capture material: their calls become suites.
//!
//! Agents and humans override verdicts with `rra assess submit` (ADR 0002: `rra` never calls a
//! model; it hands context to whoever decides).

use rra_map::{FileFacts, FileKind, RepoMap};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// The decision for one module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Rewrite in Rust.
    Port,
    /// Stay in the original language.
    Keep,
    /// Needs a decision before anything happens.
    Defer,
    /// Not part of the program (tests, examples, build, generated, vendored).
    Skip,
}

/// Assessment of one module.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleAssessment {
    /// Path.
    pub path: String,
    /// Verdict.
    pub verdict: Verdict,
    /// Why.
    pub reasons: Vec<String>,
    /// 0–100: how much porting it is worth (hotness, centrality).
    pub value: u32,
    /// 0–100: how risky the port is.
    pub risk: u32,
    /// Lines of code.
    pub code_lines: usize,
    /// `S` (< 100 lines of code), `M` (< 400), `L` (< 1500), `XL`.
    pub effort: String,
    /// Share of profiled time spent in this module, if a profile was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hot_pct: Option<f64>,
    /// Risk tags and counts.
    pub risks: BTreeMap<String, usize>,
    /// Functions that are numeric kernels (numba, Cython…).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kernels: Vec<String>,
    /// Imported by at least one test.
    pub tested: bool,
    /// Graph level (0 = no dependencies in the repo).
    pub level: usize,
    /// Modules that import it / it imports.
    pub fan_in: usize,
    /// Modules it imports.
    pub fan_out: usize,
    /// Index into `cycles` of the map, if in a dependency cycle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle: Option<usize>,
    /// `heuristic`, or who submitted the verdict.
    pub source: String,
}

/// An external package and what to use in Rust.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalAssessment {
    /// `ecosystem:package`.
    pub package: String,
    /// Source files using it.
    pub files: usize,
    /// Suggested Rust crate(s) or approach.
    pub rust: Option<String>,
}

/// The output of `rra assess` (`.rra/assessment.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assessment {
    /// Schema version.
    pub schema: u32,
    /// Per source module, ordered by verdict then value.
    pub modules: Vec<ModuleAssessment>,
    /// Files skipped, by kind.
    pub skipped: BTreeMap<String, usize>,
    /// Third-party packages.
    pub externals: Vec<ExternalAssessment>,
    /// Lines of code per verdict.
    pub lines_by_verdict: BTreeMap<Verdict, usize>,
    /// Whether a profile was used.
    pub profiled: bool,
    /// With a profile: where the time goes, by verdict of the code it was spent in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_split: Option<TimeSplit>,
}

/// Share of profiled time (self time) by where it was spent. `port` is the most a port can
/// speed up (Amdahl): time in code that stays, or outside the repo, doesn't change.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TimeSplit {
    /// In modules marked `port`.
    pub port_pct: f64,
    /// In modules that stay (`keep`, `defer`).
    pub stay_pct: f64,
    /// Outside the repo's source modules (libraries, the runtime, tests).
    pub outside_pct: f64,
    /// Largest outside contributors (`package` → %), when the profile has file paths.
    pub outside_top: Vec<(String, f64)>,
    /// Caveats about what the profile can't see.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// A verdict submitted by an agent or a person (`rra assess submit`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submitted {
    /// Module path.
    pub path: String,
    /// Verdict.
    pub verdict: Verdict,
    /// Why (required: a verdict without a reason is not evidence).
    pub reasons: Vec<String>,
    /// Who decided (filled in by `rra`).
    #[serde(default)]
    pub by: String,
}

/// Rust counterparts for common packages. Not a recommendation to replace blindly: semantics
/// differ (node-semver vs the `semver` crate is the case study's whole point). Verify.
/// `(package, Rust counterpart, portable)`. `portable = false`: no Rust equivalent good enough
/// to port code built on it (keep that code, port what it calls).
const RUST_EQUIVALENTS: &[(&str, &str, bool)] = &[
    (
        "pypi:numpy",
        "ndarray or nalgebra (arrays), plain slices for small fixed sizes",
        true,
    ),
    (
        "pypi:scipy",
        "partial: nalgebra, argmin (optimisation), statrs (statistics), rustfft",
        true,
    ),
    (
        "pypi:numba",
        "nothing to replace: port the @jit kernels to plain Rust loops",
        true,
    ),
    ("pypi:pandas", "polars", true),
    ("pypi:requests", "reqwest or ureq", true),
    ("pypi:aiohttp", "reqwest + tokio", true),
    ("pypi:yaml", "serde_yaml", true),
    ("pypi:toml", "toml", true),
    ("pypi:click", "clap", true),
    ("pypi:pydantic", "serde + validator", true),
    ("pypi:pillow", "image", true),
    (
        "pypi:matplotlib",
        "plotters, but plotting code is usually best kept in Python",
        false,
    ),
    ("pypi:plotly", "keep plotting in Python", false),
    (
        "pypi:pygame",
        "macroquad or bevy if the whole game moves; otherwise keep the game loop in Python",
        false,
    ),
    (
        "pypi:astropy",
        "no equivalent: hifitime (time) and uom (units) cover fragments; keep code built on it",
        false,
    ),
    ("pypi:astroquery", "no equivalent; keep", false),
    (
        "pypi:erfa",
        "no crate; keep, or bind ERFA (C) with bindgen",
        false,
    ),
    (
        "pypi:torch",
        "keep in Python, or burn / candle for inference only",
        false,
    ),
    ("pypi:tensorflow", "keep in Python", false),
    ("pypi:django", "keep (web framework)", false),
    (
        "pypi:flask",
        "axum if the whole service moves; otherwise keep",
        false,
    ),
    ("npm:lodash", "std iterators", true),
    (
        "npm:semver",
        "semver crate: different semantics from node-semver; verify with rra",
        true,
    ),
    (
        "npm:express",
        "axum if the whole service moves; otherwise keep",
        false,
    ),
    ("npm:react", "keep (UI)", false),
    ("npm:axios", "reqwest", true),
    ("npm:commander", "clap", true),
    ("npm:yargs", "clap", true),
    ("npm:chalk", "owo-colors", true),
    ("npm:zod", "serde + validator", true),
    ("npm:uuid", "uuid", true),
    ("npm:date-fns", "chrono or jiff", true),
    ("npm:moment", "chrono or jiff", true),
    ("go:github.com/spf13/cobra", "clap", true),
    ("go:gopkg.in/yaml.v3", "serde_yaml", true),
    ("go:github.com/BurntSushi/toml", "toml", true),
    ("go:github.com/stretchr/testify", "(tests only)", true),
    ("gem:rails", "keep (framework)", false),
    ("gem:action_controller", "keep (Rails)", false),
    (
        "gem:rack",
        "axum / hyper if the whole server moves; keep Rack apps in Ruby",
        false,
    ),
    ("gem:nokogiri", "scraper / html5ever", true),
    ("composer:Psr\\Http", "http crate types", true),
    ("c:\"zlib.h\"", "flate2 (or zlib-rs)", true),
    ("c:<zlib.h>", "flate2 (or zlib-rs)", true),
    ("c:<pthread.h>", "std::thread, rayon", true),
];

fn weight(tag: &str) -> u32 {
    match tag {
        "gui" | "ml-framework" | "framework" => 40,
        "dynamic-code" | "metaprogramming" => 30,
        "ffi" | "inline-asm" => 25,
        "reflection" | "dynamic-import" | "control-flow" => 20,
        "concurrency" | "manual-memory" | "unsafe" | "goto" => 15,
        "global-state" | "process" | "network" | "database" | "pointers" | "macros" | "serialization" => 8,
        "numeric-kernel" | "numeric" | "filesystem" | "templates" | "varargs" => 4,
        _ => 5,
    }
}

const BINDING: &[&str] = &["gui", "ml-framework", "framework"];
const DYNAMIC: &[&str] = &["dynamic-code", "metaprogramming", "reflection", "dynamic-import"];
const IO: &[&str] = &["process", "network", "database", "filesystem"];

/// A profile row: time spent in `function` (optionally in `file`).
#[derive(Debug, Clone)]
pub struct ProfileRow {
    /// File as the profiler reported it (absolute or relative), if known.
    pub file: Option<String>,
    /// Function name.
    pub function: String,
    /// Seconds (self time).
    pub seconds: f64,
}

/// Parse a profile: an `rra` shim recording (JSONL with `fn` and `ns`), or CSV
/// `function,seconds` / `file,function,seconds` (e.g. exported from Python's cProfile).
pub fn parse_profile(text: &str) -> Result<Vec<ProfileRow>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if l.starts_with('{') {
            let v: serde_json::Value = serde_json::from_str(l).map_err(|e| format!("line {}: {e}", i + 1))?;
            if let (Some(f), Some(ns)) = (v["fn"].as_str(), v["ns"].as_f64()) {
                out.push(ProfileRow {
                    file: None,
                    function: f.to_string(),
                    seconds: ns / 1e9,
                });
            }
            continue;
        }
        let cols: Vec<&str> = l.split(',').map(str::trim).collect();
        let parsed = match cols.as_slice() {
            [f, s] => s.parse::<f64>().ok().map(|s| (None, *f, s)),
            [file, f, s, ..] => s.parse::<f64>().ok().map(|s| (Some((*file).to_string()), *f, s)),
            _ => None,
        };
        match parsed {
            Some((file, f, s)) => out.push(ProfileRow {
                file,
                function: f.to_string(),
                seconds: s,
            }),
            None if i == 0 => {} // header
            None => {
                return Err(format!(
                    "line {}: expected `function,seconds` or `file,function,seconds`",
                    i + 1
                ));
            }
        }
    }
    Ok(out)
}

fn owner_of<'a>(map: &'a RepoMap, r: &ProfileRow) -> Option<&'a FileFacts> {
    map.files.iter().filter(|f| f.kind == FileKind::Source).find(|f| {
        r.file
            .as_ref()
            .is_none_or(|p| p.replace('\\', "/").ends_with(&f.path))
            && f.functions
                .iter()
                .any(|x| x.name == r.function || x.qualified == r.function)
    })
}

/// Group a profile path outside the repo by package (`.../site-packages/astropy/units/x.py` → `astropy`).
fn package_of(path: &str) -> String {
    let p = path.replace('\\', "/");
    for marker in [
        "site-packages/",
        "dist-packages/",
        "node_modules/",
        "/gems/",
        "/pkg/mod/",
    ] {
        if let Some((_, rest)) = p.split_once(marker) {
            let rest = rest.trim_start_matches('@');
            return rest
                .split('/')
                .next()
                .unwrap_or(rest)
                .split('-')
                .next()
                .unwrap_or(rest)
                .to_string();
        }
    }
    if p == "~" || p.starts_with('<') || p.is_empty() {
        "runtime built-ins".into()
    } else {
        "other".into()
    }
}

fn time_split(map: &RepoMap, profile: &[ProfileRow], verdicts: &HashMap<String, Verdict>) -> TimeSplit {
    let total: f64 = profile.iter().map(|r| r.seconds).sum();
    if total <= 0.0 {
        return TimeSplit::default();
    }
    let (mut port, mut stay) = (0.0, 0.0);
    let mut outside: HashMap<String, f64> = HashMap::new();
    for r in profile {
        match owner_of(map, r).and_then(|f| verdicts.get(&f.path)) {
            Some(Verdict::Port) => port += r.seconds,
            Some(Verdict::Keep | Verdict::Defer) => stay += r.seconds,
            _ => {
                *outside
                    .entry(
                        r.file
                            .as_deref()
                            .map_or_else(|| "unattributed".into(), package_of),
                    )
                    .or_default() += r.seconds;
            }
        }
    }
    let out: f64 = outside.values().sum();
    let mut top: Vec<(String, f64)> = outside.into_iter().map(|(k, v)| (k, v * 100.0 / total)).collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(5);
    TimeSplit {
        port_pct: port * 100.0 / total,
        stay_pct: stay * 100.0 / total,
        outside_pct: out * 100.0 / total,
        outside_top: top,
        notes: Vec::new(),
    }
}

fn hot_shares(map: &RepoMap, profile: &[ProfileRow]) -> HashMap<String, f64> {
    let mut by: HashMap<String, f64> = HashMap::new();
    let mut total = 0.0;
    for r in profile {
        total += r.seconds;
        if let Some(f) = owner_of(map, r) {
            *by.entry(f.path.clone()).or_default() += r.seconds;
        }
    }
    if total > 0.0 {
        for v in by.values_mut() {
            *v = *v * 100.0 / total;
        }
    }
    by
}

fn effort(lines: usize) -> &'static str {
    match lines {
        0..100 => "S",
        100..400 => "M",
        400..1500 => "L",
        _ => "XL",
    }
}

#[allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn judge(
    f: &FileFacts,
    map: &RepoMap,
    hot: Option<f64>,
    max_fan_in: usize,
    cycle: Option<usize>,
) -> ModuleAssessment {
    let info = map.modules.get(&f.path).cloned().unwrap_or_default();
    let mut risks: BTreeMap<String, usize> = BTreeMap::new();
    for r in &f.risks {
        *risks.entry(r.tag.clone()).or_default() += 1;
    }
    let has = |tags: &[&str]| tags.iter().any(|t| risks.contains_key(*t));
    let count = |tags: &[&str]| {
        tags.iter()
            .map(|t| risks.get(*t).copied().unwrap_or(0))
            .sum::<usize>()
    };
    let tested = !info.tested_by.is_empty();
    let mut kernels: Vec<String> = f
        .risks
        .iter()
        .filter(|r| r.tag == "numeric-kernel")
        .filter_map(|r| {
            r.function.clone().or_else(|| {
                // a decorator sits on the line before its function
                f.functions
                    .iter()
                    .find(|x| x.line == r.line + 1 || x.line == r.line)
                    .map(|x| x.qualified.clone())
            })
        })
        .collect();
    kernels.sort();
    kernels.dedup();

    let mut risk: u32 = risks
        .iter()
        .map(|(t, n)| weight(t) * (*n).min(3) as u32)
        .sum::<u32>()
        .min(70);
    if !tested {
        risk += 15;
    }
    if cycle.is_some() {
        risk += 10;
    }
    let risk = risk.min(100);
    let centrality = if max_fan_in == 0 {
        0.0
    } else {
        info.fan_in as f64 / max_fan_in as f64
    };
    let value = match hot {
        Some(h) => (h.min(100.0) * 0.7 + centrality * 30.0) as u32,
        None => {
            (centrality * 60.0
                + if kernels.is_empty() { 0.0 } else { 25.0 }
                + if tested { 15.0 } else { 0.0 }) as u32
        }
    }
    .min(100);
    let hot_enough = hot.is_some_and(|h| h >= 5.0);
    let functions = f.functions.len();
    let avg_cx = if functions == 0 {
        0.0
    } else {
        f.functions.iter().map(|x| x.complexity).sum::<usize>() as f64 / functions as f64
    };

    let mut blocking: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for imp in &f.imports {
        if let rra_map::Resolved::External {
            ecosystem,
            package,
            stdlib: false,
        } = &imp.resolved
        {
            let key = format!("{ecosystem}:{package}");
            match RUST_EQUIVALENTS.iter().find(|(p, _, _)| *p == key) {
                Some((_, _, false)) => blocking.push(package.clone()),
                Some(_) => {}
                None => unknown.push(package.clone()),
            }
        }
    }
    blocking.sort();
    blocking.dedup();
    unknown.sort();
    unknown.dedup();
    let mut reasons = Vec::new();
    let verdict = if !blocking.is_empty() && kernels.is_empty() {
        reasons.push(format!(
            "built on {} (no Rust equivalent good enough): keep it, port the computation it calls",
            blocking.join(", ")
        ));
        if hot_enough {
            reasons.push("hot: move its heavy computation into a ported module".into());
        }
        Verdict::Keep
    } else if has(BINDING) {
        let what: Vec<&str> = BINDING
            .iter()
            .filter(|t| risks.contains_key(**t))
            .copied()
            .collect();
        reasons.push(format!(
            "bound to a {} library: keep it, port what it calls",
            what.join("/")
        ));
        if hot_enough {
            reasons.push("hot: move its heavy computation into a ported module".into());
        }
        Verdict::Keep
    } else if count(DYNAMIC) >= 3 || has(&["dynamic-code"]) {
        let what: Vec<String> = DYNAMIC
            .iter()
            .filter_map(|t| risks.get(*t).map(|n| format!("{t} ×{n}")))
            .collect();
        reasons.push(format!(
            "dynamic behavior Rust can't mirror directly ({})",
            what.join(", ")
        ));
        if hot_enough {
            reasons.push("but hot: decide whether to redesign it".into());
            Verdict::Defer
        } else {
            Verdict::Keep
        }
    } else if f.code_lines < 40 && functions <= 2 && has(IO) && !hot_enough {
        reasons.push("thin I/O glue: little logic to gain".into());
        Verdict::Keep
    } else if f.code_lines == 0 {
        reasons.push("empty".into());
        Verdict::Skip
    } else if functions == 0 && f.types.is_empty() {
        reasons.push(
            "no functions or types (constants, re-exports, package glue): trivial to carry along".into(),
        );
        Verdict::Port
    } else if f.entry && f.code_lines < 80 && functions <= 3 {
        reasons.push("small entry point: keep it as the launcher and call the ported code".into());
        Verdict::Keep
    } else {
        if !kernels.is_empty() {
            reasons.push(format!(
                "numeric kernels ({}): already compiled by numba/Cython, so port for determinism, one binary or start-up time, not raw speed; verify with a tolerance or bit-exact",
                kernels.len()
            ));
        }
        if let Some(h) = hot {
            reasons.push(format!("{h:.1}% of profiled time"));
        }
        if !unknown.is_empty() {
            reasons.push(format!(
                "uses {} (no known Rust equivalent: check before porting)",
                unknown.join(", ")
            ));
        }
        if !blocking.is_empty() {
            reasons.push(format!(
                "kernels sit next to {} code: split them out first",
                blocking.join(", ")
            ));
        }
        if info.fan_in > 0 {
            reasons.push(format!("used by {} module(s)", info.fan_in));
        }
        if tested {
            reasons.push(format!(
                "covered by {} test file(s): their calls can be recorded",
                info.tested_by.len()
            ));
        } else {
            reasons.push("no test imports it: record real use before porting".into());
        }
        if avg_cx > 8.0 {
            reasons.push(format!("complex (average cyclomatic complexity {avg_cx:.1})"));
        }
        Verdict::Port
    };
    ModuleAssessment {
        path: f.path.clone(),
        verdict,
        reasons,
        value,
        risk,
        code_lines: f.code_lines,
        effort: effort(f.code_lines).into(),
        hot_pct: hot,
        risks,
        kernels,
        tested,
        level: info.level,
        fan_in: info.fan_in,
        fan_out: info.fan_out,
        cycle,
        source: "heuristic".into(),
    }
}

/// Assess every source module of `map`.
#[allow(clippy::too_many_lines)] // judge, then the rules that need all verdicts
#[must_use]
pub fn assess(map: &RepoMap, profile: Option<&[ProfileRow]>, submitted: &[Submitted]) -> Assessment {
    let hot = profile.map(|p| hot_shares(map, p));
    let max_fan_in = map.modules.values().map(|m| m.fan_in).max().unwrap_or(0);
    let cycle_of: HashMap<&str, usize> = map
        .cycles
        .iter()
        .enumerate()
        .flat_map(|(i, c)| c.iter().map(move |p| (p.as_str(), i)))
        .collect();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut modules = Vec::new();
    for f in &map.files {
        if f.kind != FileKind::Source {
            *skipped.entry(format!("{:?}", f.kind).to_lowercase()).or_default() += 1;
            continue;
        }
        if !map.modules.contains_key(&f.path) {
            continue;
        }
        let h = hot.as_ref().map(|h| h.get(&f.path).copied().unwrap_or(0.0));
        modules.push(judge(
            f,
            map,
            h,
            max_fan_in,
            cycle_of.get(f.path.as_str()).copied(),
        ));
    }
    // Glue (re-exports, constants) follows what it points at: it can only move if all of it does.
    let glue: std::collections::HashSet<&str> = map
        .files
        .iter()
        .filter(|f| {
            f.kind == FileKind::Source && f.functions.is_empty() && f.types.is_empty() && f.code_lines > 0
        })
        .map(|f| f.path.as_str())
        .collect();
    for _ in 0..4 {
        let verdict: HashMap<String, Verdict> = modules.iter().map(|m| (m.path.clone(), m.verdict)).collect();
        for m in modules
            .iter_mut()
            .filter(|m| glue.contains(m.path.as_str()) && m.verdict == Verdict::Port)
        {
            let staying: Vec<&str> = map
                .edges
                .iter()
                .filter(|e| {
                    e.from == m.path && matches!(verdict.get(&e.to), Some(Verdict::Keep | Verdict::Defer))
                })
                .map(|e| e.to.as_str())
                .collect();
            if !staying.is_empty() {
                m.verdict = Verdict::Keep;
                m.reasons = vec![format!(
                    "re-exports or reads modules that stay ({}): it stays with them",
                    staying.join(", ")
                )];
            }
        }
    }
    // A cycle moves as one: if part of it stays, the rest can't be ported on its own.
    for (i, c) in map.cycles.iter().enumerate() {
        let stays: Vec<String> = modules
            .iter()
            .filter(|m| m.cycle == Some(i) && m.verdict != Verdict::Port)
            .map(|m| m.path.clone())
            .collect();
        if stays.is_empty() {
            continue;
        }
        for m in modules
            .iter_mut()
            .filter(|m| m.cycle == Some(i) && m.verdict == Verdict::Port)
        {
            m.verdict = Verdict::Defer;
            m.reasons.insert(
                0,
                format!(
                    "in a dependency cycle ({} files) with modules that stay ({}): break the cycle or port them together",
                    c.len(),
                    stays.join(", ")
                ),
            );
        }
    }
    for s in submitted {
        if let Some(m) = modules.iter_mut().find(|m| m.path == s.path) {
            m.verdict = s.verdict;
            m.reasons.clone_from(&s.reasons);
            m.source = if s.by.is_empty() {
                "submitted".into()
            } else {
                s.by.clone()
            };
        }
    }
    modules.sort_by(|a, b| {
        (a.verdict, std::cmp::Reverse(a.value), &a.path).cmp(&(
            b.verdict,
            std::cmp::Reverse(b.value),
            &b.path,
        ))
    });
    let mut lines_by_verdict: BTreeMap<Verdict, usize> = BTreeMap::new();
    for m in &modules {
        *lines_by_verdict.entry(m.verdict).or_default() += m.code_lines;
    }
    let externals = map
        .externals
        .iter()
        .filter(|(_, e)| !e.stdlib)
        .map(|(k, e)| ExternalAssessment {
            package: k.clone(),
            files: e.files,
            rust: RUST_EQUIVALENTS
                .iter()
                .find(|(p, _, _)| p == k)
                .map(|(_, r, _)| (*r).to_string()),
        })
        .collect();
    let time_split = profile.map(|p| {
        let v: HashMap<String, Verdict> = modules.iter().map(|m| (m.path.clone(), m.verdict)).collect();
        let mut t = time_split(map, p, &v);
        if modules.iter().any(|m| m.verdict == Verdict::Port && !m.kernels.is_empty()) {
            t.notes.push(
                "compiled kernels (numba, Cython) are invisible to Python profilers: their time is counted in their callers. \
                 Wrap them with the rra shim in `record` mode to time them directly"
                    .into(),
            );
        }
        t
    });
    Assessment {
        schema: 1,
        time_split,
        modules,
        skipped,
        externals,
        lines_by_verdict,
        profiled: profile.is_some(),
    }
}

/// Validate submitted verdicts against the map.
pub fn validate(map: &RepoMap, subs: &[Submitted]) -> Result<(), String> {
    for s in subs {
        if !map.modules.contains_key(&s.path) {
            return Err(format!(
                "`{}` is not a source module of the map (run `rra map` first?)",
                s.path
            ));
        }
        if s.reasons.iter().all(|r| r.trim().is_empty()) {
            return Err(format!("`{}`: a verdict needs at least one reason", s.path));
        }
    }
    Ok(())
}

/// Markdown summary (`.rra/assessment.md`).
#[must_use]
pub fn markdown(a: &Assessment) -> String {
    let mut o = String::from("# Assessment\n\n");
    let total: usize = a.lines_by_verdict.values().sum();
    let _ = writeln!(
        o,
        "| verdict | modules | lines of code | share |\n|---|---:|---:|---:|"
    );
    for (v, lines) in &a.lines_by_verdict {
        let n = a.modules.iter().filter(|m| m.verdict == *v).count();
        #[allow(clippy::cast_precision_loss)]
        let share = if total == 0 {
            0.0
        } else {
            *lines as f64 * 100.0 / total as f64
        };
        let _ = writeln!(
            o,
            "| {} | {n} | {lines} | {share:.0}% |",
            format!("{v:?}").to_lowercase()
        );
    }
    if !a.skipped.is_empty() {
        let s: Vec<String> = a.skipped.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let _ = writeln!(
            o,
            "\nNot part of the port: {} files ({}).",
            a.skipped.values().sum::<usize>(),
            s.join(", ")
        );
    }
    for v in [Verdict::Port, Verdict::Defer, Verdict::Keep] {
        let ms: Vec<&ModuleAssessment> = a.modules.iter().filter(|m| m.verdict == v).collect();
        if ms.is_empty() {
            continue;
        }
        let _ = writeln!(
            o,
            "\n## {v:?}\n\n| module | value | risk | lines | why |\n|---|---:|---:|---:|---|"
        );
        for m in ms {
            let _ = writeln!(
                o,
                "| `{}` | {} | {} | {} {} | {} |",
                m.path,
                m.value,
                m.risk,
                m.code_lines,
                m.effort,
                m.reasons.join("; ").replace('|', "\\|")
            );
        }
    }
    if !a.externals.is_empty() {
        let _ = writeln!(
            o,
            "\n## Third-party packages\n\n| package | files | in Rust |\n|---|---:|---|"
        );
        for e in &a.externals {
            let _ = writeln!(
                o,
                "| `{}` | {} | {} |",
                e.package,
                e.files,
                e.rust.as_deref().unwrap_or("?")
            );
        }
    }
    o
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    fn game() -> (tempfile::TempDir, RepoMap) {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        fs::create_dir_all(r.join("game")).unwrap();
        fs::create_dir_all(r.join("tests")).unwrap();
        fs::write(r.join("game/__init__.py"), "").unwrap();
        fs::write(
            r.join("game/physics.py"),
            "import numpy as np\nfrom numba import njit\n\n@njit\ndef step(p, v, dt):\n    for i in range(len(p)):\n        p[i] += v[i] * dt\n    return p\n\ndef energy(v):\n    return (v * v).sum()\n",
        )
        .unwrap();
        fs::write(
            r.join("game/render.py"),
            "import pygame\nfrom game.physics import step\n\ndef draw(screen, p):\n    for x in p:\n        pygame.draw.circle(screen, (255, 0, 0), x, 3)\n",
        )
        .unwrap();
        fs::write(
            r.join("game/plugins.py"),
            "import importlib\n\ndef load(name):\n    return importlib.import_module(name)\n\ndef run(code):\n    exec(code)\n",
        )
        .unwrap();
        fs::write(
            r.join("tests/test_physics.py"),
            "from game.physics import step, energy\n",
        )
        .unwrap();
        let m = rra_map::map_repo(r);
        (tmp, m)
    }

    #[test]
    fn physics_is_ported_render_kept_plugins_kept() {
        let (_t, m) = game();
        let a = assess(&m, None, &[]);
        let v = |p: &str| a.modules.iter().find(|x| x.path == p).unwrap();
        let phys = v("game/physics.py");
        assert_eq!(phys.verdict, Verdict::Port, "{:?}", phys.reasons);
        assert_eq!(phys.kernels, vec!["step"]);
        assert!(phys.tested);
        assert!(phys.reasons.iter().any(|r| r.contains("numeric kernels")));
        assert_eq!(v("game/render.py").verdict, Verdict::Keep);
        assert_eq!(v("game/plugins.py").verdict, Verdict::Keep);
        assert!(
            a.externals
                .iter()
                .any(|e| e.package == "pypi:pygame" && e.rust.is_some())
        );
        assert_eq!(a.skipped["test"], 1);
    }

    #[test]
    fn a_profile_and_submissions_change_the_picture() {
        let (_t, m) = game();
        let prof = parse_profile(
            "file,function,seconds\n/abs/game/plugins.py,run,9.0\n/abs/game/physics.py,step,1.0\n",
        )
        .unwrap();
        let a = assess(&m, Some(&prof), &[]);
        let plugins = a.modules.iter().find(|x| x.path == "game/plugins.py").unwrap();
        assert_eq!(
            plugins.verdict,
            Verdict::Defer,
            "hot and dynamic: {:?}",
            plugins.reasons
        );
        assert!((plugins.hot_pct.unwrap() - 90.0).abs() < 1e-9);
        let sub = vec![Submitted {
            path: "game/render.py".into(),
            verdict: Verdict::Port,
            reasons: vec!["we move to macroquad".into()],
            by: "human:ana".into(),
        }];
        validate(&m, &sub).unwrap();
        let a = assess(&m, None, &sub);
        let r = a.modules.iter().find(|x| x.path == "game/render.py").unwrap();
        assert_eq!((r.verdict, r.source.as_str()), (Verdict::Port, "human:ana"));
        assert!(
            validate(
                &m,
                &[Submitted {
                    path: "nope.py".into(),
                    verdict: Verdict::Port,
                    reasons: vec!["x".into()],
                    by: String::new()
                }]
            )
            .is_err()
        );
        let md = markdown(&a);
        assert!(md.contains("## Port") && md.contains("game/physics.py"));
    }
}
