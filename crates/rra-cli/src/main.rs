//! `rra`: rust-rewrite-anything command-line interface.
//!
//! Thin layer: parse args, call library crates, print results, append to the
//! ledger. No business logic lives here, so the MCP server (`rra mcp`) exposes
//! exactly the same operations.

mod approve;
mod bridge;
mod mapview;
mod mcp;
mod migrate;
mod mutants;
mod profile;
mod setup;
mod shim;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use rra_core::ledger::{self, NewEntry};
use rra_core::{Ledger, RraDir, Step};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "rra",
    version,
    about = "Rewrite anything in Rust, with an AI agent, and prove it still works."
)]
struct Cli {
    /// Repository to operate on.
    #[arg(long, short = 'C', global = true, default_value = ".")]
    repo: PathBuf,

    /// Who is acting (recorded in the ledger): claude-code, codex, human:<name>…
    #[arg(long, global = true, env = "RRA_ACTOR", default_value = "rra")]
    actor: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create the .rra/ directory in the target repo.
    Init,
    /// Parse the repo (tree-sitter): files, functions, imports, the dependency graph between
    /// source files, external packages, entry points and porting risks. Writes `.rra/map.json`.
    Map {
        /// Print the full map as JSON instead of a summary.
        #[arg(long)]
        json: bool,
        /// Print the dependency graph as Graphviz DOT.
        #[arg(long)]
        dot: bool,
        /// Print the dependency graph as a Mermaid flowchart.
        #[arg(long)]
        mermaid: bool,
    },
    /// Port, keep or defer each source module, with value, risk, effort and reasons.
    /// Writes `.rra/assessment.json` and `assessment.md`.
    Assess {
        #[command(subcommand)]
        cmd: Option<AssessCmd>,
        /// Profile of real use: an rra shim recording (JSONL), or CSV `function,seconds` /
        /// `file,function,seconds` (e.g. exported from Python's cProfile).
        #[arg(long)]
        profile: Option<PathBuf>,
    },
    /// Migration waves from the dependency graph: what each wave exposes to code that stays,
    /// calls back into the original, how callers reach Rust. Writes `.rra/plan.json`/`plan.md`.
    Plan,
    /// Record the original's behavior through a batch-oracle driver.
    ///
    /// Example: `rra capture --suite lib --inputs cases.jsonl -- node driver.js`
    Capture {
        /// Suite name (file `.rra/captures/<suite>.jsonl`).
        #[arg(long)]
        suite: String,
        /// JSONL file of requests: `{"id":1,"fn":"name","args":[...]}`.
        #[arg(long)]
        inputs: PathBuf,
        /// Driver command for the ORIGINAL implementation (after `--`).
        #[arg(last = true, required = true)]
        driver: Vec<String>,
    },
    /// Write the context pack for one wave (or the wave of a module): what to expose, callers,
    /// callbacks, risks, sources, generated drivers for the original, steps to prove the port.
    Port {
        /// A module of the plan (or use --wave).
        module: Option<String>,
        /// Wave number.
        #[arg(long)]
        wave: Option<usize>,
    },
    /// Replay a captured suite against a candidate driver and diff every outcome.
    ///
    /// Example: `rra verify --suite lib --candidate rust-port -- ./target/release/driver`
    Verify {
        /// Suite to replay.
        #[arg(long)]
        suite: String,
        /// Label for the candidate (recorded in the ledger and report file name).
        #[arg(long, default_value = "candidate")]
        candidate: String,
        /// How many mismatches to print.
        #[arg(long, default_value_t = 10)]
        show: usize,
        /// Exit 0 even when there are mismatches (e.g. when auditing a third-party port).
        #[arg(long)]
        no_fail: bool,
        /// Count any error as matching any error (ignore error messages).
        #[arg(long)]
        lenient_errors: bool,
        /// Numeric tolerance: absolute difference allowed (e.g. 1e-12).
        #[arg(long, default_value_t = 0.0)]
        abs: f64,
        /// Numeric tolerance: relative difference allowed (e.g. 1e-9).
        #[arg(long, default_value_t = 0.0)]
        rel: f64,
        /// Numeric tolerance: distance in units-in-the-last-place allowed (e.g. 4).
        #[arg(long, default_value_t = 0)]
        ulps: u64,
        /// Per-field comparison rules (`[[compare]]`) from this TOML file. Default: `rra.toml` in the repo, if it exists.
        #[arg(long)]
        rules: Option<PathBuf>,
        /// Ignore `[[compare]]` rules: compare everything, exactly (or with the flags above).
        #[arg(long)]
        no_rules: bool,
        /// Driver command for the CANDIDATE implementation (after `--`).
        #[arg(last = true, required = true)]
        driver: Vec<String>,
    },
    /// Write what was checked, how and by whom, from the ledger: `<out>.md` and a
    /// self-contained `<out>.html`.
    Report {
        /// Output path without extension, relative to the repo.
        #[arg(long, default_value = ".rra/report")]
        out: PathBuf,
        /// Check approval signatures against this allowed-signers file.
        #[arg(long)]
        allowed_signers: Option<PathBuf>,
    },
    /// Grow a suite automatically: mutate recorded calls, keep the ones that make the original
    /// behave in a new way (and, with --candidate, every call where the port disagrees).
    ///
    /// Example: `rra fuzz --from lib --into lib-fuzz --budget 50000 -- node driver.js`
    Fuzz {
        /// Suite to start from (seeds).
        #[arg(long)]
        from: String,
        /// Suite to write (seeds + kept calls, with the original's outcomes).
        #[arg(long)]
        into: String,
        /// Mutated calls to run through the original.
        #[arg(long, default_value_t = 20_000)]
        budget: usize,
        /// Calls per driver process.
        #[arg(long, default_value_t = 2_000)]
        batch: usize,
        /// PRNG seed (same seed, same suite).
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Probability of keeping a call that showed nothing new.
        #[arg(long, default_value_t = 0.002)]
        keep_rate: f64,
        /// Candidate driver command line (whitespace-separated) for differential fuzzing.
        #[arg(long)]
        candidate: Option<String>,
        /// Also explore these functions (comma-separated) even if no seed calls them.
        #[arg(long, value_delimiter = ',')]
        fns: Vec<String>,
        /// Mutate values only within their JSON type (strings stay strings, integers stay
        /// integers, no null or `{}`): for statically typed APIs (Go, Rust, C, Java…).
        #[arg(long)]
        keep_types: bool,
        /// With --candidate: examples kept per kind of disagreement (0 = all). Without a cap,
        /// one bug that shows on most inputs takes the whole budget and hides the others.
        #[arg(long, default_value_t = 3)]
        keep_per_divergence: usize,
        /// Count any error as matching any error when comparing with the candidate.
        #[arg(long)]
        lenient_errors: bool,
        /// Numeric tolerance (see `verify`).
        #[arg(long, default_value_t = 0.0)]
        abs: f64,
        /// Numeric tolerance (see `verify`).
        #[arg(long, default_value_t = 0.0)]
        rel: f64,
        /// Numeric tolerance (see `verify`).
        #[arg(long, default_value_t = 0)]
        ulps: u64,
        /// Per-field comparison rules (`[[compare]]`) from this TOML file. Default: `rra.toml` in the repo, if it exists.
        #[arg(long)]
        rules: Option<PathBuf>,
        /// Ignore `[[compare]]` rules: compare everything, exactly (or with the flags above).
        #[arg(long)]
        no_rules: bool,
        /// Driver command for the ORIGINAL implementation (after `--`).
        #[arg(last = true, required = true)]
        driver: Vec<String>,
    },
    /// Reduce every kind of disagreement in a suite to the simplest call that still shows it:
    /// shorter strings, plainer characters, fewer digits, fewer elements. Writes one case per
    /// bug, ready for `verify`.
    ///
    /// Example: `rra shrink --from lib-fuzz --into lib-min --candidate "./port-driver" -- node driver.js`
    Shrink {
        /// Suite to shrink (usually the output of `fuzz` or `promote`).
        #[arg(long)]
        from: String,
        /// Suite to write: one simplest case per kind of disagreement.
        #[arg(long)]
        into: String,
        /// Candidate driver command line (whitespace-separated).
        #[arg(long)]
        candidate: String,
        /// Most rounds (each runs both drivers once).
        #[arg(long, default_value_t = 200)]
        rounds: usize,
        /// Examples shrunk per kind of disagreement.
        #[arg(long, default_value_t = 1)]
        per_kind: usize,
        /// Count any error as matching any error when comparing with the candidate.
        #[arg(long)]
        lenient_errors: bool,
        /// Numeric tolerance (see `verify`).
        #[arg(long, default_value_t = 0.0)]
        abs: f64,
        /// Numeric tolerance (see `verify`).
        #[arg(long, default_value_t = 0.0)]
        rel: f64,
        /// Numeric tolerance (see `verify`).
        #[arg(long, default_value_t = 0)]
        ulps: u64,
        /// Per-field comparison rules (`[[compare]]`) from this TOML file. Default: `rra.toml` in the repo, if it exists.
        #[arg(long)]
        rules: Option<PathBuf>,
        /// Ignore `[[compare]]` rules: compare everything, exactly (or with the flags above).
        #[arg(long)]
        no_rules: bool,
        /// Driver command for the ORIGINAL implementation (after `--`).
        #[arg(last = true, required = true)]
        driver: Vec<String>,
    },
    /// Turn calls logged by a shim in shadow mode (`.rra/shadow/<name>.jsonl`) into recorded
    /// cases of a suite, so every divergence seen in real use becomes a permanent test.
    Promote {
        /// Shadow log to read.
        #[arg(long)]
        from: PathBuf,
        /// Suite to create or extend.
        #[arg(long)]
        into: String,
    },
    /// Is the port ready? Runs every check in `rra.toml` (parity per suite, crashes,
    /// differential fuzzing, unsafe, possible panics, clippy) and records the verdict.
    Gate {
        /// Config file, relative to the repo.
        #[arg(long, default_value = "rra.toml")]
        config: PathBuf,
    },
    /// Plant plausible bugs in the port one at a time (porting traps, boundary and logic flips,
    /// off-by-ones, your own `[[mutants.replace]]` rules) and check that the suites catch them;
    /// with `[mutants.hunt]`, attack survivors with differential fuzzing.
    Mutants {
        /// Config file, relative to the repo (`[port]`, `[mutants]`, `[[compare]]`).
        #[arg(long, default_value = "rra.toml")]
        config: PathBuf,
        /// Test at most this many operator mutants (rule mutants always run); 0 = all.
        #[arg(long)]
        max: Option<usize>,
        /// Sampling seed.
        #[arg(long)]
        seed: Option<u64>,
        /// Only `rules`, one operator (`binop`, `method`, `literal`, `not`, `bool`, a rule name),
        /// or mutants whose file or function contains this text.
        #[arg(long)]
        only: Option<String>,
        /// List the mutants that would run, and stop.
        #[arg(long)]
        list: bool,
        /// Skip `[mutants.hunt]`.
        #[arg(long)]
        no_hunt: bool,
    },
    /// Generate an in-process binding (Python via `PyO3`, Node via `napi-rs`) exposing the port's
    /// `call(fn, args)` with the driver protocol's semantics, for the shims' `rust` mode.
    Bridge {
        /// `python` or `node`.
        lang: String,
        /// Path of the port crate, relative to --out (or absolute).
        #[arg(long)]
        port: String,
        /// Package name of the port crate.
        #[arg(long)]
        package: String,
        /// Rust expression using `name: &str` and `args: &[Value]`, returning `Result<Value, impl Display>`.
        #[arg(long)]
        call: String,
        /// Module name for `import` / `require`.
        #[arg(long)]
        module: String,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
    },
    /// Where does the time go? Aggregates a shim recording (real use, timed in process) per
    /// function and says what to port first (Amdahl), and what's too small to port alone.
    Profile {
        /// Recording written by a shim in `record` mode.
        #[arg(long)]
        from: PathBuf,
        /// The app's total wall time in ms, for whole-app estimates.
        #[arg(long)]
        app_ms: Option<f64>,
        /// Cost of crossing into Rust per call, in ns (in-process JSON bridge ≈ 2000).
        #[arg(long, default_value_t = 2000.0)]
        boundary_ns: f64,
    },
    /// HTTP driver: speaks the driver protocol and replays each request against a server, so
    /// capture/verify/fuzz/gate work on any HTTP server. Requests: `{"fn": "GET", "args": ["/path?q", body?]}`.
    HttpDriver {
        /// Base URL of the server, e.g. `http://127.0.0.1:3000`.
        #[arg(long)]
        base: String,
    },
    /// Put a proxy in front of the original server: record traffic, shadow it to the Rust
    /// server (log differences), or route chosen endpoints to Rust with fallback.
    Proxy {
        /// Address to listen on.
        #[arg(long, default_value = "127.0.0.1:8080")]
        listen: String,
        /// Original server base URL.
        #[arg(long)]
        original: String,
        /// Rust server base URL (shadow / route).
        #[arg(long)]
        candidate: Option<String>,
        /// record | shadow | route
        #[arg(long, default_value = "record")]
        mode: String,
        /// Route rule for `route` mode, `"METHOD /prefix"` (repeatable; `*` = any method).
        #[arg(long = "route")]
        routes: Vec<String>,
        /// Log file (default: .rra/recordings/http.jsonl or .rra/shadow/http.jsonl).
        #[arg(long)]
        log: Option<PathBuf>,
        /// Exit after N requests (0 = never).
        #[arg(long, default_value_t = 0)]
        max_requests: u64,
    },
    /// Serve the Model Context Protocol on stdio, so coding agents can drive rra.
    Mcp,
    /// Write a shim (`js` or `python`) into a project: wrap the original module to record real
    /// calls, shadow the port, or route calls to it, per function.
    Shim {
        /// `js` or `python`.
        lang: String,
        /// Directory to write it to.
        #[arg(long, default_value = ".")]
        out: PathBuf,
        /// Replace a shim that was edited locally.
        #[arg(long)]
        force: bool,
    },
    /// Register `rra mcp` with a coding agent: claude-code, codex, cursor, gemini, or print.
    Setup {
        /// Which agent.
        agent: String,
        /// Remove the registration instead.
        #[arg(long)]
        remove: bool,
    },
    /// Inspect the evidence ledger.
    Ledger {
        #[command(subcommand)]
        cmd: LedgerCmd,
    },
    /// Record a human review of the evidence so far, optionally signed with an SSH key
    /// (`ssh-keygen -Y sign`, the same signatures git uses).
    Approve {
        /// Who reviews (recorded as `human:<name>`; with a signature, checkable against
        /// an allowed-signers file).
        #[arg(long)]
        reviewer: String,
        /// What is approved: a suite, a module, `gate`, or `all`.
        #[arg(long, default_value = "all")]
        scope: String,
        /// Free text: what was reviewed, conditions, links.
        #[arg(long, default_value = "")]
        note: String,
        /// SSH private key to sign with (e.g. `~/.ssh/id_ed25519`).
        #[arg(long)]
        key: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum AssessCmd {
    /// Record verdicts decided by an agent or a person: a JSON array of
    /// `{"path": "...", "verdict": "port|keep|defer|skip", "reasons": ["..."]}`.
    Submit {
        /// The JSON file.
        file: PathBuf,
    },
}

#[derive(Subcommand)]
enum LedgerCmd {
    /// Check the hash chain and every approval's signature; non-zero exit if tampered.
    Verify {
        /// OpenSSH allowed-signers file (`name key` per line, e.g. from github.com/<user>.keys):
        /// also check that each signed approval's key belongs to the reviewer it names.
        #[arg(long)]
        allowed_signers: Option<PathBuf>,
    },
}

/// True for the panic `println!` raises when stdout is a closed pipe (`rra verify … | head`).
fn is_closed_stdout(message: &str) -> bool {
    message.contains("failed printing to stdout") && message.contains("Broken pipe")
}

fn main() -> ExitCode {
    // Behave like other Unix tools when the reader of our output goes away: stop quietly with
    // the status a SIGPIPE would give, instead of a panic and a backtrace.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or_default();
        if is_closed_stdout(message) {
            std::process::exit(141);
        }
        default_hook(info);
    }));
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn args_display(args: &[serde_json::Value]) -> String {
    let s = serde_json::to_string(args).unwrap_or_default();
    s.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&s)
        .to_string()
}

fn toml_parse(text: &str) -> Result<rra_gate::GateConfig> {
    rra_gate::parse_config(text).map_err(anyhow::Error::msg)
}

/// `[[compare]]` rules: from `--rules FILE`, else `rra.toml` in the repo if it exists.
fn compare_rules(repo: &Path, file: Option<&Path>, none: bool) -> Result<Vec<rra_verify::CompareRule>> {
    if none {
        return Ok(Vec::new());
    }
    let path = if let Some(f) = file {
        f.to_path_buf()
    } else {
        let p = repo.join("rra.toml");
        if !p.exists() {
            return Ok(Vec::new());
        }
        p
    };
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    let rules = toml_parse(&text)
        .with_context(|| path.display().to_string())?
        .compare;
    if !rules.is_empty() {
        eprintln!("  {} compare rule(s) from {}", rules.len(), path.display());
    }
    Ok(rules)
}

#[allow(clippy::too_many_lines)] // one arm per command
fn run(cli: Cli) -> Result<ExitCode> {
    let repo = cli.repo;
    match cli.command {
        Command::Init => {
            let dir = RraDir::init(&repo)?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Init,
                module: None,
                actor: cli.actor,
                data: json!({}),
            })?;
            println!("initialised {}", dir.root().display());
        }
        Command::Map { json, dot, mermaid } => {
            let dir = RraDir::open(&repo)?;
            let t = std::time::Instant::now();
            let map = rra_map::map_repo(&repo);
            let ms = t.elapsed().as_millis();
            dir.write_json(&dir.map_path(), &map)?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Map,
                module: None,
                actor: cli.actor,
                data: json!({
                    "files": map.total_files(),
                    "lines": map.total_lines(),
                    "languages": map.languages.keys().collect::<Vec<_>>(),
                    "source_files": map.modules.len(),
                    "edges": map.edges.len(),
                    "cycles": map.cycles.len(),
                    "map_hash": blake3::hash(&serde_json::to_vec(&map)?).to_hex().to_string(),
                }),
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&map)?);
            } else if dot {
                print!("{}", mapview::dot(&map));
            } else if mermaid {
                print!("{}", mapview::mermaid(&map));
            } else {
                print!("{}", mapview::summary(&map));
                println!("mapped in {ms} ms -> {}", dir.map_path().display());
            }
        }
        Command::Ledger {
            cmd: LedgerCmd::Verify { allowed_signers },
        } => {
            let dir = RraDir::open(&repo)?;
            let entries = ledger::verify(&dir.ledger_path()).context("ledger verification failed")?;
            println!("ledger OK: {} entries, chain intact", entries.len());
            if approve::report(&entries, allowed_signers.as_deref())? > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Approve {
            reviewer,
            scope,
            note,
            key,
        } => {
            let dir = RraDir::open(&repo)?;
            let e = approve::approve(&dir.ledger_path(), &reviewer, &scope, &note, key.as_deref())?;
            println!(
                "approval #{} by {reviewer} of `{scope}`, evidence up to entry #{}{}",
                e.seq,
                e.data["head_seq"],
                if e.data.get("signature").is_some() {
                    ", signed"
                } else {
                    ", unsigned"
                }
            );
        }
        Command::Fuzz {
            from,
            into,
            budget,
            batch,
            seed,
            keep_rate,
            candidate,
            fns,
            keep_types,
            keep_per_divergence,
            lenient_errors,
            abs,
            rel,
            ulps,
            rules,
            no_rules,
            driver,
        } => {
            let dir = RraDir::open(&repo)?;
            let rules = compare_rules(&repo, rules.as_deref(), no_rules)?;
            let (seeds, seed_hash) = rra_capture::load_capture(&dir.captures_dir(), &from)?;
            let cfg = rra_fuzz::Config {
                budget,
                batch,
                seed,
                keep_rate,
                original: driver.clone(),
                candidate: candidate
                    .as_deref()
                    .map(|c| c.split_whitespace().map(String::from).collect()),
                policy: rra_verify::Policy {
                    lenient_errors,
                    tolerance: rra_verify::Tolerance { abs, rel, ulps },
                    rules,
                },
                extra_fns: fns,
                keep_types,
                keep_per_divergence,
                candidate_timeout: None,
            };
            let (cases, rep) = rra_fuzz::explore(&seeds, &cfg).map_err(anyhow::Error::msg)?;
            let hash = rra_capture::write_cases(&dir.captures_dir(), &into, &cases)?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Capture,
                module: Some(into.clone()),
                actor: cli.actor,
                data: json!({
                    "kind": "fuzz",
                    "from": from,
                    "from_hash": seed_hash,
                    "capture_hash": hash,
                    "cases": cases.len(),
                    "driver": driver.join(" "),
                    "candidate": candidate,
                    "seed": seed,
                    "report": rep,
                }),
            })?;
            println!(
                "fuzz: {} seeds + {} generated -> kept {} new ({} novel behaviors, {} divergences, {} sampled, {} driver crashes); {} distinct behaviors; {} ms",
                rep.seeds,
                rep.generated,
                rep.novel + rep.divergent + rep.sampled,
                rep.novel,
                rep.divergent,
                rep.sampled,
                rep.crashed,
                rep.signatures,
                rep.elapsed_ms
            );
            if rep.history_dependent > 0 {
                println!(
                    "  warning: {} calls answered differently depending on what ran before them (hidden state in the original); recorded in replay order",
                    rep.history_dependent
                );
            }
            if rep.divergence_classes > 0 {
                println!(
                    "  {} kinds of disagreement; {} more calls disagreed the same way and were not kept (--keep-per-divergence {keep_per_divergence})",
                    rep.divergence_classes, rep.divergent_repeats
                );
            }
            for (f, n) in &rep.divergent_by_fn {
                println!("  divergences in {f}: {n}");
            }
            println!(
                "suite `{into}`: {} cases -> {}",
                cases.len(),
                rra_capture::capture_path(&dir.captures_dir(), &into).display()
            );
        }
        Command::Shrink {
            from,
            into,
            candidate,
            rounds,
            per_kind,
            lenient_errors,
            abs,
            rel,
            ulps,
            rules,
            no_rules,
            driver,
        } => {
            let dir = RraDir::open(&repo)?;
            let rules = compare_rules(&repo, rules.as_deref(), no_rules)?;
            let (cases, from_hash) = rra_capture::load_capture(&dir.captures_dir(), &from)?;
            let cfg = rra_fuzz::shrink::Config {
                original: driver.clone(),
                candidate: candidate.split_whitespace().map(String::from).collect(),
                policy: rra_verify::Policy {
                    lenient_errors,
                    tolerance: rra_verify::Tolerance { abs, rel, ulps },
                    rules,
                },
                rounds,
                per_kind,
                timeout: None,
            };
            let (out, rep) = rra_fuzz::shrink::shrink(&cases, &cfg).map_err(anyhow::Error::msg)?;
            let hash = rra_capture::write_cases(&dir.captures_dir(), &into, &out)?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Capture,
                module: Some(into.clone()),
                actor: cli.actor,
                data: json!({
                    "kind": "shrink",
                    "from": from,
                    "from_hash": from_hash,
                    "capture_hash": hash,
                    "cases": out.len(),
                    "driver": driver.join(" "),
                    "candidate": candidate,
                    "report": rep,
                }),
            })?;
            println!(
                "shrink: {} of {} calls disagree, {} kinds -> {} simplest calls; {} rounds, {} calls, {} ms",
                rep.divergent,
                rep.cases,
                rep.classes,
                rep.shrunk.len(),
                rep.rounds,
                rep.calls,
                rep.elapsed_ms
            );
            let call = |func: &str, args: &[serde_json::Value]| {
                let a: Vec<String> = args.iter().map(ToString::to_string).collect();
                format!("{func}({})", a.join(", "))
            };
            let said = |o: &serde_json::Value| match (o.get("ok"), o.get("error")) {
                (Some(v), _) => v.to_string(),
                (_, Some(e)) => format!("error {e}"),
                _ => o.to_string(),
            };
            for s in &rep.shrunk {
                println!();
                println!("  {}", call(&s.func, &s.args));
                println!("    expected {}", said(&s.expect));
                println!("    got      {}", said(&s.actual));
                if s.args != s.from {
                    let was = call(&s.func, &s.from);
                    let short: String = was.chars().take(100).collect();
                    let more = if short.len() < was.len() { "…" } else { "" };
                    println!("    shrunk from {short}{more}");
                }
                if !s.confirmed {
                    println!("    warning: agrees when replayed alone (hidden state?)");
                }
            }
            println!();
            println!(
                "suite `{into}`: {} cases -> {}",
                out.len(),
                rra_capture::capture_path(&dir.captures_dir(), &into).display()
            );
        }
        Command::Mcp => mcp::serve()?,
        Command::HttpDriver { base } => rra_http::serve_driver(&base)?,
        Command::Proxy {
            listen,
            original,
            candidate,
            mode,
            routes,
            log,
            max_requests,
        } => {
            let mode = match mode.as_str() {
                "record" => rra_http::Mode::Record,
                "shadow" => rra_http::Mode::Shadow,
                "route" => rra_http::Mode::Route,
                m => anyhow::bail!("unknown mode `{m}` (record, shadow, route)"),
            };
            if mode != rra_http::Mode::Record && candidate.is_none() {
                anyhow::bail!("--candidate is required for shadow and route");
            }
            let routes = routes
                .iter()
                .map(|r| match r.split_once(' ') {
                    Some((m, p)) => (m.to_string(), p.to_string()),
                    None => ("*".to_string(), r.clone()),
                })
                .collect();
            let log = log.unwrap_or_else(|| {
                repo.join(".rra")
                    .join(if mode == rra_http::Mode::Record {
                        "recordings"
                    } else {
                        "shadow"
                    })
                    .join("http.jsonl")
            });
            eprintln!(
                "rra proxy on http://{listen} -> {original} ({mode:?}), log {}",
                log.display()
            );
            let n = rra_http::proxy(&rra_http::ProxyConfig {
                listen,
                original,
                candidate,
                mode,
                routes,
                log,
                max_requests,
            })
            .map_err(anyhow::Error::msg)?;
            eprintln!("handled {n} requests");
        }
        Command::Profile {
            from,
            app_ms,
            boundary_ns,
        } => print!("{}", profile::run(&from, app_ms, boundary_ns)?),
        Command::Bridge {
            lang,
            port,
            package,
            call,
            module,
            out,
        } => {
            let howto = bridge::generate(
                &bridge::Spec {
                    lang: &lang,
                    port_path: &port,
                    port_package: &package,
                    call_expr: &call,
                    module: &module,
                },
                &out,
            )?;
            println!("wrote {}\n{howto}", out.display());
        }
        Command::Setup { agent, remove } => println!("{}", setup::run(&agent, remove)?),
        Command::Shim { lang, out, force } => {
            let path = shim::write(&lang, &repo.join(out), force)?;
            println!("wrote {}", path.display());
        }
        Command::Promote { from, into } => {
            let dir = RraDir::open(&repo)?;
            let mut cases = match rra_capture::load_capture(&dir.captures_dir(), &into) {
                Ok((c, _)) => c,
                Err(_) => Vec::new(),
            };
            let mut seen: std::collections::HashSet<String> = cases
                .iter()
                .map(|c| {
                    format!(
                        "{}{}",
                        c.request.func,
                        serde_json::Value::from(c.request.args.clone())
                    )
                })
                .collect();
            let mut next = cases.iter().map(|c| c.request.id).max().unwrap_or(0) + 1;
            let text = std::fs::read_to_string(&from).with_context(|| from.display().to_string())?;
            let (mut added, mut skipped) = (0, 0);
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let v: serde_json::Value = serde_json::from_str(line)?;
                let (Some(func), Some(args), Some(expect)) = (
                    v.get("fn").and_then(serde_json::Value::as_str),
                    v.get("args").and_then(serde_json::Value::as_array),
                    v.get("expect").and_then(serde_json::Value::as_object),
                ) else {
                    skipped += 1;
                    continue;
                };
                let key = format!("{func}{}", serde_json::Value::from(args.clone()));
                if !seen.insert(key) {
                    continue;
                }
                let outcome = if let Some(e) = expect.get("error") {
                    rra_capture::Outcome::Error(e.as_str().unwrap_or_default().to_string())
                } else {
                    rra_capture::Outcome::Ok(expect.get("ok").cloned().unwrap_or(serde_json::Value::Null))
                };
                cases.push(rra_capture::Case {
                    request: rra_capture::Request {
                        id: next,
                        func: func.to_string(),
                        args: args.clone(),
                    },
                    expect: outcome,
                });
                next += 1;
                added += 1;
            }
            let hash = rra_capture::write_cases(&dir.captures_dir(), &into, &cases)?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Capture,
                module: Some(into.clone()),
                actor: cli.actor,
                data: json!({ "kind": "promote", "from": from, "added": added, "cases": cases.len(), "capture_hash": hash }),
            })?;
            println!(
                "promoted {added} new cases into `{into}` ({} total, {skipped} lines without an expected outcome skipped)",
                cases.len()
            );
        }
        Command::Gate { config } => {
            let dir = RraDir::open(&repo)?;
            let path = repo.join(&config);
            let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
            let cfg: rra_gate::GateConfig = toml_parse(&text).with_context(|| path.display().to_string())?;
            let mut rep = rra_gate::run(&repo, &dir.captures_dir(), &cfg);
            if let Some(a) = &cfg.approval {
                let entries = ledger::verify(&dir.ledger_path()).context("ledger verification failed")?;
                let suites: Vec<String> = cfg.suites.iter().map(|s| s.name.clone()).collect();
                rep.checks.push(approve::gate_check(&entries, &suites, a, &repo));
                rep.pass = rep.checks.iter().all(|c| c.pass);
            }
            let body = serde_json::to_vec_pretty(&rep)?;
            let out = dir.root().join("gate.json");
            std::fs::write(&out, &body).with_context(|| out.display().to_string())?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Gate,
                module: None,
                actor: cli.actor,
                data: json!({ "pass": rep.pass, "checks": rep.checks, "config_hash": blake3::hash(text.as_bytes()).to_hex().to_string() }),
            })?;
            for c in &rep.checks {
                println!(
                    "  {} {:<22} {}",
                    if c.pass { "PASS" } else { "FAIL" },
                    c.name,
                    c.detail
                );
            }
            println!("gate: {}", if rep.pass { "PASS" } else { "FAIL" });
            if !rep.pass {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Mutants {
            config,
            max,
            seed,
            only,
            list,
            no_hunt,
        } => {
            return mutants::run(
                &repo,
                cli.actor,
                &mutants::Opts {
                    config,
                    max,
                    seed,
                    only,
                    list,
                    no_hunt,
                },
            );
        }
        Command::Assess { cmd, profile } => match cmd {
            Some(AssessCmd::Submit { file }) => migrate::submit(&repo, cli.actor, &file)?,
            None => migrate::assess(&repo, cli.actor, profile.as_deref())?,
        },
        Command::Capture {
            suite,
            inputs,
            driver,
        } => {
            let dir = RraDir::open(&repo)?;
            let requests = rra_capture::read_requests(&inputs)?;
            let s = rra_capture::capture(&dir.captures_dir(), &suite, &driver, &requests)?;
            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Capture,
                module: Some(suite.clone()),
                actor: cli.actor,
                data: serde_json::to_value(&s)?,
            })?;
            println!(
                "captured {} behaviors ({} raise errors) in {} ms -> {}",
                s.cases,
                s.errors,
                s.elapsed_ms,
                rra_capture::capture_path(&dir.captures_dir(), &suite).display()
            );
        }
        Command::Verify {
            suite,
            candidate,
            show,
            no_fail,
            lenient_errors,
            abs,
            rel,
            ulps,
            rules,
            no_rules,
            driver,
        } => {
            let dir = RraDir::open(&repo)?;
            let rules = compare_rules(&repo, rules.as_deref(), no_rules)?;
            let (cases, hash) = rra_capture::load_capture(&dir.captures_dir(), &suite)?;
            let r = rra_verify::verify(
                &suite,
                &candidate,
                &hash,
                &cases,
                &driver,
                rra_verify::Policy {
                    lenient_errors,
                    tolerance: rra_verify::Tolerance { abs, rel, ulps },
                    rules,
                },
            )?;

            let reports = dir.root().join("verify");
            std::fs::create_dir_all(&reports).with_context(|| reports.display().to_string())?;
            let report_path = reports.join(format!("{suite}--{candidate}.json"));
            let body = serde_json::to_vec_pretty(&r)?;
            std::fs::write(&report_path, &body).with_context(|| report_path.display().to_string())?;

            let mut l = Ledger::open(dir.ledger_path())?;
            l.append(NewEntry {
                step: Step::Verify,
                module: Some(suite.clone()),
                actor: cli.actor,
                data: json!({
                    "candidate": r.candidate,
                    "driver": r.driver,
                    "capture_hash": r.capture_hash,
                    "total": r.total,
                    "matched": r.matched,
                    "mismatched": r.mismatches.len(),
                    "parity_pct": r.parity_pct,
                    "exact": r.exact,
                    "policy": r.policy,
                    "drift": r.drift,
                    "elapsed_ms": r.elapsed_ms,
                    "report_hash": blake3::hash(&body).to_hex().to_string(),
                }),
            })?;

            println!(
                "{candidate}: {}/{} behaviors match ({:.2}%) in {} ms",
                r.matched, r.total, r.parity_pct, r.elapsed_ms
            );
            if r.lenient_error_matches > 0 {
                println!(
                    "  {} errors matched only because messages were ignored or normalised",
                    r.lenient_error_matches
                );
            }
            if r.ignored_fields > 0 {
                println!("  {} fields not compared (ignore rules)", r.ignored_fields);
            }
            if r.drift.within_tolerance > 0 || !r.policy.tolerance.is_exact() {
                println!(
                    "  bit-exact: {}  within tolerance: {}  worst error: abs {:e}, rel {:e}, {} ulps",
                    r.exact,
                    r.drift.within_tolerance,
                    r.drift.max_abs_err,
                    r.drift.max_rel_err,
                    r.drift.max_ulps
                );
            }
            let mut worst: Vec<_> = r.by_fn.iter().filter(|(_, s)| s.matched < s.total).collect();
            worst.sort_by_key(|(_, s)| std::cmp::Reverse(s.total - s.matched));
            for (f, s) in worst.iter().take(15) {
                println!("  {f:<16} {:>6} / {:<6} mismatches", s.total - s.matched, s.total);
            }
            for m in r.mismatches.iter().take(show) {
                println!(
                    "  #{} {}({}) expected {} got {}",
                    m.id,
                    m.func,
                    args_display(&m.args),
                    m.expected,
                    m.actual
                );
            }
            println!("report: {}", report_path.display());
            if !r.mismatches.is_empty() && !no_fail {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Plan => migrate::plan(&repo, cli.actor)?,
        Command::Port { module, wave } => migrate::port(&repo, cli.actor, wave, module.as_deref())?,
        Command::Report { out, allowed_signers } => {
            let dir = RraDir::open(&repo)?;
            let entries = ledger::verify(&dir.ledger_path()).context("ledger verification failed")?;
            let approvals = entries
                .iter()
                .filter(|e| approve::is_approval(e))
                .map(|e| rra_report::ApprovalStatus {
                    seq: e.seq,
                    status: match approve::check(e, &entries, allowed_signers.as_deref()) {
                        Ok(approve::Check::Unsigned) => "unsigned".into(),
                        Ok(approve::Check::Valid { principals, .. }) if principals.is_empty() => {
                            "signature valid".into()
                        }
                        Ok(approve::Check::Valid { principals, .. }) => {
                            format!("signature valid, key of {}", principals.join(", "))
                        }
                        Ok(approve::Check::Invalid(w)) => format!("INVALID: {w}"),
                        Err(err) => format!("not checked: {err}"),
                    },
                })
                .collect();
            let name = std::fs::canonicalize(&repo)
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "repo".into());
            let inp = rra_report::Input {
                project: &name,
                entries: &entries,
                rra_dir: dir.root(),
                approvals,
            };
            let base = repo.join(&out);
            if let Some(p) = base.parent() {
                std::fs::create_dir_all(p)?;
            }
            let md = base.with_extension("md");
            let html = base.with_extension("html");
            std::fs::write(&md, rra_report::markdown(&inp)).with_context(|| md.display().to_string())?;
            std::fs::write(&html, rra_report::html(&inp)).with_context(|| html.display().to_string())?;
            println!("report: {} and {}", md.display(), html.display());
        }
    }
    Ok(ExitCode::SUCCESS)
}
