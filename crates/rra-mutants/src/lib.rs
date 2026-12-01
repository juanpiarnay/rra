//! `rra mutants`: does your recorded behavior actually catch bugs in the port?
//!
//! 100% parity says the port matches on the calls you have. It doesn't say whether those calls
//! would notice a bug. `rra mutants` plants plausible bugs in the Rust port one at a time
//! (see [`discover`]), rebuilds it, and replays the suites:
//!
//! - **killed**: some recorded call now behaves differently (good: the suite sees that code);
//! - **timeout**: the mutant hangs (counted as killed);
//! - **survived**: every recorded call still matches. Either the suite never exercises that
//!   behavior (add calls there), or the mutation doesn't change behavior (an equivalent mutant);
//! - **unviable**: it doesn't compile (not counted).
//!
//! With a hunt configured, each survivor is then attacked with differential fuzzing (the
//! original against the mutant): the calls that kill it are new, meaningful cases for the suite,
//! and survivors that fuzzing can't kill are likely equivalent.
//!
//! The crate is copied to a work directory and built there with fast release settings (no LTO,
//! incremental), so the original sources are never touched.

pub mod discover;

pub use discover::{Mutant, ReplaceRule, apply, discover};

use rra_capture::{Case, Outcome, Request};
use rra_verify::{Comparator, NumericDrift, Policy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// `[mutants]` in `rra.toml`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutantsConfig {
    /// Binary of the port that speaks the driver protocol (e.g. `semver-driver`).
    pub bin: String,
    /// Extra arguments for it; `{suite}` is replaced by the suite being replayed.
    #[serde(default)]
    pub args: Vec<String>,
    /// Suites replayed against each mutant, cheapest first (a mutant stops at its first kill).
    pub suites: Vec<String>,
    /// Paths (relative to the port crate) not to mutate. Default: `src/bin`.
    #[serde(default = "default_skip")]
    pub skip: Vec<String>,
    /// Test at most this many operator mutants (rule mutants are always tested). 0 = all.
    #[serde(default)]
    pub max: usize,
    /// Seed for sampling.
    #[serde(default = "one")]
    pub seed: u64,
    /// A mutant times out after `timeout_factor` × the clean run time + 2 s.
    #[serde(default = "ten")]
    pub timeout_factor: f64,
    /// Source-language mistakes to plant.
    #[serde(default)]
    pub replace: Vec<ReplaceRule>,
    /// Attack survivors with differential fuzzing.
    pub hunt: Option<HuntConfig>,
}

fn default_skip() -> Vec<String> {
    vec!["src/bin".into()]
}
fn one() -> u64 {
    1
}
fn ten() -> f64 {
    10.0
}

/// `[mutants.hunt]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HuntConfig {
    /// Suite whose calls seed the fuzzing.
    pub from: String,
    /// Driver of the ORIGINAL program.
    pub original: Vec<String>,
    /// Calls generated per survivor.
    #[serde(default = "hunt_budget")]
    pub budget: usize,
    /// Also synthesize calls for these functions (see `rra fuzz --fns`).
    #[serde(default)]
    pub fns: Vec<String>,
    /// Suite that collects the calls that killed survivors.
    #[serde(default)]
    pub into: Option<String>,
    /// Mutate values only within their JSON type (see `rra fuzz --keep-types`).
    #[serde(default)]
    pub keep_types: bool,
}

fn hunt_budget() -> usize {
    4000
}

/// What happened to one mutant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A recorded call behaved differently (or the driver crashed on one).
    Killed,
    /// The mutant hung.
    Timeout,
    /// Every recorded call still matched.
    Survived,
    /// Survived the suites, but differential fuzzing found a call that kills it.
    KilledByFuzz,
    /// Didn't compile.
    Unviable,
}

/// One mutant's result.
#[derive(Debug, Clone, Serialize)]
pub struct MutantResult {
    /// The mutant.
    #[serde(flatten)]
    pub mutant: Mutant,
    /// Outcome.
    pub status: Status,
    /// Suite that killed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite: Option<String>,
    /// First differing call, compiler error, or crash message.
    pub detail: String,
    /// Build time.
    pub build_ms: u128,
    /// Replay time.
    pub run_ms: u128,
}

/// Tally per operator.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Tally {
    /// Killed (including timeouts and kills by fuzzing).
    pub killed: usize,
    /// Survived.
    pub survived: usize,
    /// Unviable.
    pub unviable: usize,
}

/// Summary of a run.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Mutation sites found.
    pub sites: usize,
    /// Mutants tested (after sampling).
    pub tested: usize,
    /// Killed by a suite.
    pub killed: usize,
    /// Timed out.
    pub timeout: usize,
    /// Survived the suites (before hunting).
    pub survived_suites: usize,
    /// Of those, killed by differential fuzzing.
    pub killed_by_fuzz: usize,
    /// Still alive at the end.
    pub survived: usize,
    /// Didn't compile.
    pub unviable: usize,
    /// `(killed + timeout) / (killed + timeout + survived_suites)`: how much the suites see.
    pub suite_score_pct: f64,
    /// Kills per suite.
    pub kills_by_suite: BTreeMap<String, usize>,
    /// Per operator.
    pub by_operator: BTreeMap<String, Tally>,
    /// Every result, by id.
    pub results: Vec<MutantResult>,
    /// Calls found by hunting that kill a survivor (to add to a suite).
    #[serde(skip)]
    pub killers: Vec<Request>,
    /// Wall-clock milliseconds.
    pub elapsed_ms: u128,
}

/// Everything a run needs.
pub struct Run<'a> {
    /// The port crate.
    pub crate_dir: &'a Path,
    /// Scratch directory (copy of the crate + target dir), e.g. `.rra/mutants`.
    pub work: &'a Path,
    /// Configuration.
    pub cfg: &'a MutantsConfig,
    /// Loaded suites, in replay order.
    pub suites: Vec<(String, Vec<Case>)>,
    /// How outcomes are compared.
    pub policy: Policy,
}

/// Read `[mutants]` from the text of `rra.toml`.
pub fn parse_config(text: &str) -> Result<MutantsConfig, String> {
    let table: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
    let section = table
        .get("mutants")
        .cloned()
        .ok_or("no [mutants] section in rra.toml")?;
    section
        .try_into()
        .map_err(|e: toml::de::Error| format!("[mutants]: {e}"))
}

/// Keep every rule mutant and a deterministic sample of `max` operator mutants.
#[must_use]
pub fn sample(all: &[Mutant], max: usize, seed: u64) -> Vec<Mutant> {
    let (rules, ops): (Vec<&Mutant>, Vec<&Mutant>) =
        all.iter().partition(|m| m.operator.starts_with("rule:"));
    let mut ops: Vec<&Mutant> = ops;
    if max > 0 && ops.len() > max {
        let mut rng = rra_fuzz::Rng::new(seed);
        for i in 0..max {
            let j = i + rng.below(ops.len() - i);
            ops.swap(i, j);
        }
        ops.truncate(max);
    }
    let mut out: Vec<Mutant> = rules.into_iter().chain(ops).cloned().collect();
    out.sort_by_key(|m| m.id);
    out
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if name == "target" || name == ".git" || name == ".rra" {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        if e.file_type()?.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Make the copied manifest build on its own: absolute paths for path dependencies, and an
/// empty `[workspace]` so cargo doesn't look for a parent workspace.
fn fix_manifest(original_dir: &Path, manifest: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(manifest).map_err(|e| e.to_string())?;
    if text.contains(".workspace = true") || text.contains("workspace = true") {
        return Err("the port crate inherits from a Cargo workspace; point [port] path at a standalone crate (support for workspace members is planned)".into());
    }
    let mut doc: toml::Table = toml::from_str(&text).map_err(|e| format!("Cargo.toml: {e}"))?;
    let base = std::fs::canonicalize(original_dir).map_err(|e| e.to_string())?;
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(toml::Value::Table(deps)) = doc.get_mut(key) {
            for (_, d) in deps.iter_mut() {
                if let Some(toml::Value::String(p)) = d.as_table_mut().and_then(|t| t.get_mut("path")) {
                    *p = base.join(&*p).to_string_lossy().into_owned();
                }
            }
        }
    }
    doc.entry("workspace")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    std::fs::write(manifest, toml::to_string(&doc).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

struct Bench {
    copy: PathBuf,
    target: PathBuf,
    bin: PathBuf,
}

impl Bench {
    fn new(crate_dir: &Path, work: &Path, bin: &str) -> Result<Self, String> {
        let copy = work.join("crate");
        let _ = std::fs::remove_dir_all(&copy);
        copy_dir(crate_dir, &copy).map_err(|e| format!("copying {}: {e}", crate_dir.display()))?;
        fix_manifest(crate_dir, &copy.join("Cargo.toml"))?;
        let target = work.join("target");
        let exe = format!("{bin}{}", std::env::consts::EXE_SUFFIX);
        Ok(Self {
            bin: target.join("release").join(exe),
            copy,
            target,
        })
    }

    /// Build; `Err(first compiler error)` if it doesn't compile.
    fn build(&self, bin: &str) -> Result<(), String> {
        let before = std::fs::metadata(&self.bin).and_then(|m| m.modified()).ok();
        let out = Command::new("cargo")
            .args(["build", "--release", "--quiet", "--bin", bin, "--manifest-path"])
            .arg(self.copy.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", &self.target)
            .env("CARGO_PROFILE_RELEASE_LTO", "false")
            .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16")
            .env("CARGO_PROFILE_RELEASE_INCREMENTAL", "true")
            .env("CARGO_PROFILE_RELEASE_DEBUG", "0")
            .env("RUSTFLAGS", "-A warnings")
            .output()
            .map_err(|e| format!("cargo: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let first = err
                .lines()
                .find(|l| l.starts_with("error"))
                .unwrap_or("build failed")
                .to_string();
            return Err(first);
        }
        let after = std::fs::metadata(&self.bin).and_then(|m| m.modified()).ok();
        if before.is_some() && before == after {
            return Err("rra: binary not rebuilt (stale build)".into());
        }
        Ok(())
    }

    fn cmd(&self, args: &[String]) -> Vec<String> {
        std::iter::once(self.bin.to_string_lossy().into_owned())
            .chain(args.iter().cloned())
            .collect()
    }
}

fn short(v: &str, n: usize) -> String {
    if v.chars().count() <= n {
        v.to_string()
    } else {
        format!("{}…", v.chars().take(n).collect::<String>())
    }
}

fn show(o: &Outcome) -> String {
    match o {
        Outcome::Ok(v) => v.to_string(),
        Outcome::Error(e) => format!("error {e:?}"),
    }
}

/// Replace `{suite}` in driver arguments (for a driver that serves several suites).
fn for_suite(cmd: &[String], suite: &str) -> Vec<String> {
    cmd.iter().map(|a| a.replace("{suite}", suite)).collect()
}

/// Replay every suite against `cmd`; the first difference kills.
fn judge(
    cmd: &[String],
    suites: &[(String, Vec<Request>, Vec<Case>)],
    timeouts: &[Duration],
    cmp: &Comparator,
) -> (Status, Option<String>, String) {
    for ((name, reqs, cases), t) in suites.iter().zip(timeouts) {
        let cmd = for_suite(cmd, name);
        match rra_capture::run_driver_with(&cmd, reqs, Some(*t)) {
            Err(rra_capture::Error::Driver { msg, .. }) if msg.starts_with("timed out") => {
                return (Status::Timeout, Some(name.clone()), msg);
            }
            Err(e) => {
                return (
                    Status::Killed,
                    Some(name.clone()),
                    format!("driver crashed: {}", short(&e.to_string(), 160)),
                );
            }
            Ok(run) => {
                for c in cases {
                    let missing = Outcome::Error("rra: no response".into());
                    let got = run.outcomes.get(&c.request.id).unwrap_or(&missing);
                    if !cmp
                        .outcome(&c.request.func, &c.expect, got, &mut NumericDrift::default())
                        .same
                    {
                        let args: Vec<String> = c.request.args.iter().map(ToString::to_string).collect();
                        return (
                            Status::Killed,
                            Some(name.clone()),
                            format!(
                                "{}({}) expected {} got {}",
                                c.request.func,
                                short(&args.join(", "), 80),
                                short(&show(&c.expect), 60),
                                short(&show(got), 60)
                            ),
                        );
                    }
                }
            }
        }
    }
    (Status::Survived, None, String::new())
}

/// Calls among `found` (outcomes recorded from the original) that `mutant` answers differently.
fn killers(mutant: &[String], found: &[Case], cmp: &Comparator, timeout: Duration) -> Vec<Request> {
    let reqs: Vec<Request> = found.iter().map(|c| c.request.clone()).collect();
    let Ok((outs, _)) = rra_capture::run_driver_isolating_with(mutant, &reqs, Some(timeout)) else {
        return Vec::new();
    };
    found
        .iter()
        .filter(|c| {
            outs.get(&c.request.id).is_none_or(|o| {
                !cmp.outcome(&c.request.func, &c.expect, o, &mut NumericDrift::default())
                    .same
            })
        })
        .map(|c| c.request.clone())
        .collect()
}

impl Run<'_> {
    /// Test `mutants`. `progress` is called after each one (`index` is 0-based).
    #[allow(clippy::too_many_lines)] // one loop: apply, build, judge, restore, hunt
    pub fn execute(
        &self,
        site_count: usize,
        mutants: &[Mutant],
        mut progress: impl FnMut(usize, &MutantResult),
    ) -> Result<Report, String> {
        let start = Instant::now();
        let cmp = Comparator::new(&self.policy)?;
        let bench = Bench::new(self.crate_dir, self.work, &self.cfg.bin)?;
        let suites: Vec<(String, Vec<Request>, Vec<Case>)> = self
            .suites
            .iter()
            .map(|(n, cs)| {
                (
                    n.clone(),
                    cs.iter().map(|c| c.request.clone()).collect(),
                    cs.clone(),
                )
            })
            .collect();

        // Baseline: the unmutated port must pass every suite, and sets the timeouts.
        bench
            .build(&self.cfg.bin)
            .map_err(|e| format!("the port doesn't build: {e}"))?;
        let cmd = bench.cmd(&self.cfg.args);
        let mut timeouts = Vec::new();
        for (name, reqs, cases) in &suites {
            let t = Instant::now();
            let run = rra_capture::run_driver(&for_suite(&cmd, name), reqs)
                .map_err(|e| format!("clean run of `{name}`: {e}"))?;
            let ms = t.elapsed();
            let bad = cases
                .iter()
                .filter(|c| {
                    run.outcomes.get(&c.request.id).is_none_or(|o| {
                        !cmp.outcome(&c.request.func, &c.expect, o, &mut NumericDrift::default())
                            .same
                    })
                })
                .count();
            if bad > 0 {
                return Err(format!(
                    "the unmutated port fails {bad} calls of suite `{name}`: reach 100% with `rra verify` first"
                ));
            }
            timeouts.push(ms.mul_f64(self.cfg.timeout_factor) + Duration::from_secs(2));
        }

        let survivors_dir = self.work.join("survivors");
        let _ = std::fs::remove_dir_all(&survivors_dir);
        std::fs::create_dir_all(&survivors_dir).map_err(|e| e.to_string())?;
        // Keep the clean build: a call only "kills" a mutant if the unmutated port gets it right.
        let clean = survivors_dir.join(format!("clean{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(&bench.bin, &clean).map_err(|e| e.to_string())?;
        let mut clean_cmd = vec![clean.to_string_lossy().into_owned()];
        clean_cmd.extend(self.cfg.args.iter().cloned());
        if let Some(h) = &self.cfg.hunt {
            clean_cmd = for_suite(&clean_cmd, &h.from);
        }
        let mut originals: BTreeMap<String, String> = BTreeMap::new();
        let mut results = Vec::new();
        for (i, m) in mutants.iter().enumerate() {
            let path = bench.copy.join(&m.file);
            let src = if let Some(s) = originals.get(&m.file) {
                s.clone()
            } else {
                let s = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", m.file))?;
                originals.insert(m.file.clone(), s.clone());
                s
            };
            std::fs::write(&path, apply(&src, m)).map_err(|e| e.to_string())?;
            let t = Instant::now();
            let mut built = bench.build(&self.cfg.bin);
            if matches!(&built, Err(e) if e.contains("stale build")) {
                std::thread::sleep(Duration::from_millis(1100));
                std::fs::write(&path, apply(&src, m)).map_err(|e| e.to_string())?;
                built = bench.build(&self.cfg.bin);
            }
            let build_ms = t.elapsed().as_millis();
            let t = Instant::now();
            let (status, suite, detail) = match built {
                Err(e) => (Status::Unviable, None, e),
                Ok(()) => judge(&cmd, &suites, &timeouts, &cmp),
            };
            if status == Status::Survived {
                let keep = survivors_dir.join(format!("m{}{}", m.id, std::env::consts::EXE_SUFFIX));
                std::fs::copy(&bench.bin, &keep).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, &src).map_err(|e| e.to_string())?;
            let r = MutantResult {
                mutant: m.clone(),
                status,
                suite,
                detail,
                build_ms,
                run_ms: t.elapsed().as_millis(),
            };
            progress(i, &r);
            results.push(r);
        }

        // Hunt: fuzz the original against each survivor.
        let mut killers_all: Vec<Request> = Vec::new();
        let hunt_timeout = timeouts.iter().max().copied().unwrap_or(Duration::from_secs(10));
        if let Some(h) = &self.cfg.hunt {
            let seeds = self
                .suites
                .iter()
                .find(|(n, _)| *n == h.from)
                .map(|(_, c)| c.clone())
                .ok_or_else(|| format!("hunt: suite `{}` is not among [mutants] suites", h.from))?;
            for (i, r) in results.iter_mut().enumerate() {
                if r.status != Status::Survived {
                    continue;
                }
                let exe = survivors_dir.join(format!("m{}{}", r.mutant.id, std::env::consts::EXE_SUFFIX));
                let mut cand = vec![exe.to_string_lossy().into_owned()];
                cand.extend(self.cfg.args.iter().cloned());
                let cand = for_suite(&cand, &h.from);
                let fc = rra_fuzz::Config {
                    budget: h.budget,
                    batch: 2000,
                    seed: self.cfg.seed.wrapping_add(r.mutant.id as u64),
                    keep_rate: 0.0,
                    original: h.original.clone(),
                    candidate: Some(cand.clone()),
                    policy: self.policy.clone(),
                    extra_fns: h.fns.clone(),
                    keep_types: h.keep_types,
                    keep_per_divergence: 0,
                    candidate_timeout: Some(hunt_timeout),
                };
                let (cases, rep) = match rra_fuzz::explore(&seeds, &fc) {
                    Ok(x) => x,
                    Err(e) if e.contains("timed out") => {
                        r.status = Status::KilledByFuzz;
                        r.detail = "hangs on a fuzzed call that the original answers".into();
                        progress(i, r);
                        continue;
                    }
                    Err(e) => {
                        r.detail = format!("hunt failed: {}", short(&e, 160));
                        progress(i, r);
                        continue;
                    }
                };
                if rep.divergent == 0 {
                    r.detail = format!(
                        "fuzzing found no call that kills it ({} generated)",
                        rep.generated
                    );
                    progress(i, r);
                    continue;
                }
                let found: Vec<Case> = cases[seeds.len()..].to_vec();
                // Drop calls the clean port gets wrong too (unported functions, known gaps).
                let clean_wrong: std::collections::HashSet<u64> =
                    killers(&clean_cmd, &found, &cmp, hunt_timeout)
                        .into_iter()
                        .map(|q| q.id)
                        .collect();
                let found: Vec<Case> = found
                    .into_iter()
                    .filter(|c| !clean_wrong.contains(&c.request.id))
                    .collect();
                let k = killers(&cand, &found, &cmp, hunt_timeout);
                if let Some(first) = k.first() {
                    r.status = Status::KilledByFuzz;
                    r.detail = format!(
                        "{} calls, e.g. {}({})",
                        k.len(),
                        first.func,
                        short(
                            &first
                                .args
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(", "),
                            80
                        )
                    );
                    killers_all.extend(k.into_iter().take(5));
                }
                progress(i, r);
            }
        }

        let mut rep = Report {
            sites: site_count,
            tested: results.len(),
            killed: 0,
            timeout: 0,
            survived_suites: 0,
            killed_by_fuzz: 0,
            survived: 0,
            unviable: 0,
            suite_score_pct: 0.0,
            kills_by_suite: BTreeMap::new(),
            by_operator: BTreeMap::new(),
            results,
            killers: killers_all,
            elapsed_ms: 0,
        };
        for r in &rep.results {
            let t = rep.by_operator.entry(r.mutant.operator.clone()).or_default();
            match r.status {
                Status::Killed | Status::Timeout => {
                    t.killed += 1;
                    if r.status == Status::Killed {
                        rep.killed += 1;
                    } else {
                        rep.timeout += 1;
                    }
                    if let Some(s) = &r.suite {
                        *rep.kills_by_suite.entry(s.clone()).or_default() += 1;
                    }
                }
                Status::KilledByFuzz => {
                    t.killed += 1;
                    rep.survived_suites += 1;
                    rep.killed_by_fuzz += 1;
                }
                Status::Survived => {
                    t.survived += 1;
                    rep.survived_suites += 1;
                    rep.survived += 1;
                }
                Status::Unviable => {
                    t.unviable += 1;
                    rep.unviable += 1;
                }
            }
        }
        let caught = rep.killed + rep.timeout;
        let viable = caught + rep.survived_suites;
        #[allow(clippy::cast_precision_loss)]
        {
            rep.suite_score_pct = if viable == 0 {
                100.0
            } else {
                (caught as f64 * 10_000.0 / viable as f64).floor() / 100.0
            };
        }
        rep.elapsed_ms = start.elapsed().as_millis();
        Ok(rep)
    }
}
