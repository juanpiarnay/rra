//! `rra gate`: one command that says whether a port is ready, and records why.
//!
//! Configured in `rra.toml` at the repo root:
//!
//! ```toml
//! [port]
//! path = "port"          # the Rust crate of the port
//! clippy = true          # `cargo clippy --all-targets -- -D warnings` must pass
//! unsafe = "deny"        # "deny" or "report"
//! panics = "deny"        # unwrap/expect/panic!/todo!/unimplemented!/unreachable! outside tests,
//!                        # unless the line (or the one above) says `// rra: <why it can't fail>`
//!
//! [[suite]]
//! name = "lib"
//! candidate = ["./port/target/release/driver"]
//! min_parity = 100.0     # optional; also: abs, rel, ulps, lenient_errors
//!
//! [fuzz]                 # optional: differential fuzzing must find no divergence
//! from = "fixtures"
//! original = ["node", "driver.js"]
//! candidate = ["./port/target/release/driver"]
//! budget = 20000
//!
//! [[compare]]            # optional, any number: per-field rules (see `rra_verify::CompareRule`)
//! fn = "simulate"
//! path = "/energy"
//! rel = 1e-9
//! ```
//!
//! Static checks find *possible* panics; the parity and fuzz checks also catch *actual* ones,
//! because a crashing driver is isolated and reported per call.

use proc_macro2::Span;
use rra_verify::{CompareRule, Policy, Tolerance};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use syn::visit::Visit;

/// `rra.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct GateConfig {
    /// The port crate.
    pub port: Option<PortConfig>,
    /// Suites to verify.
    #[serde(default, rename = "suite")]
    pub suites: Vec<SuiteConfig>,
    /// Differential fuzzing.
    pub fuzz: Option<FuzzConfig>,
    /// Per-field comparison rules, used by every parity and fuzz check (and by `rra verify` /
    /// `rra fuzz` run in this repo).
    #[serde(default, rename = "compare")]
    pub compare: Vec<CompareRule>,
    /// Require a human approval (`rra approve`) newer than the last capture of the gated suites.
    pub approval: Option<ApprovalConfig>,
}

/// `[approval]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalConfig {
    /// The approval must carry a valid SSH signature.
    #[serde(default)]
    pub signed: bool,
    /// And the signing key must belong to the reviewer in this allowed-signers file.
    #[serde(default)]
    pub allowed_signers: Option<PathBuf>,
}

/// Parse `rra.toml`.
pub fn parse_config(text: &str) -> Result<GateConfig, String> {
    toml::from_str(text).map_err(|e| e.to_string())
}

/// `[port]`.
#[derive(Debug, Clone, Deserialize)]
pub struct PortConfig {
    /// Path of the Rust crate, relative to the repo.
    pub path: PathBuf,
    /// Run clippy with `-D warnings`.
    #[serde(default = "yes")]
    pub clippy: bool,
    /// `"deny"` (default) or `"report"`.
    #[serde(default = "deny", rename = "unsafe")]
    pub unsafe_policy: String,
    /// `"deny"` (default) or `"report"`.
    #[serde(default = "deny")]
    pub panics: String,
}

fn yes() -> bool {
    true
}
fn deny() -> String {
    "deny".into()
}
fn hundred() -> f64 {
    100.0
}

/// `[[suite]]`.
#[derive(Debug, Clone, Deserialize)]
pub struct SuiteConfig {
    /// Suite name.
    pub name: String,
    /// Candidate driver command.
    pub candidate: Vec<String>,
    /// Minimum parity in percent.
    #[serde(default = "hundred")]
    pub min_parity: f64,
    /// Numeric tolerance.
    #[serde(default)]
    pub abs: f64,
    /// Numeric tolerance.
    #[serde(default)]
    pub rel: f64,
    /// Numeric tolerance.
    #[serde(default)]
    pub ulps: u64,
    /// Any error matches any error.
    #[serde(default)]
    pub lenient_errors: bool,
}

/// `[fuzz]`.
#[derive(Debug, Clone, Deserialize)]
pub struct FuzzConfig {
    /// Seed suite.
    pub from: String,
    /// Original driver.
    pub original: Vec<String>,
    /// Candidate driver.
    pub candidate: Vec<String>,
    /// Calls to generate.
    #[serde(default = "default_budget")]
    pub budget: usize,
    /// PRNG seed.
    #[serde(default = "one")]
    pub seed: u64,
    /// Functions to explore even if the seed suite never calls them.
    #[serde(default)]
    pub fns: Vec<String>,
    /// Mutate values only within their JSON type (statically typed APIs).
    #[serde(default)]
    pub keep_types: bool,
}

fn default_budget() -> usize {
    20_000
}
fn one() -> u64 {
    1
}

/// One check's result.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// Short name.
    pub name: String,
    /// Passed?
    pub pass: bool,
    /// Human-readable detail.
    pub detail: String,
}

/// Whole gate result.
#[derive(Debug, Clone, Serialize)]
pub struct GateReport {
    /// All checks, in order.
    pub checks: Vec<Check>,
    /// True if every check passed.
    pub pass: bool,
}

/// A place in the port that can panic or is `unsafe`.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// File.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// What it is (`unwrap`, `panic!`, `unsafe`…).
    pub what: String,
    /// Has a `// rra: …` justification.
    pub justified: bool,
}

struct Scan<'a> {
    file: String,
    lines: &'a [&'a str],
    in_test: usize,
    out: Vec<Finding>,
}

fn is_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        let p = a.path();
        if p.is_ident("test") {
            return true;
        }
        if p.is_ident("cfg") {
            let mut test = false;
            let _ = a.parse_nested_meta(|m| {
                if m.path.is_ident("test") {
                    test = true;
                }
                Ok(())
            });
            return test;
        }
        false
    })
}

impl Scan<'_> {
    fn add(&mut self, span: Span, what: &str) {
        if self.in_test > 0 {
            return;
        }
        let line = span.start().line;
        let near = |l: usize| {
            self.lines
                .get(l.wrapping_sub(1))
                .is_some_and(|t| t.contains("rra:"))
        };
        let justified = near(line) || near(line.wrapping_sub(1));
        self.out.push(Finding {
            file: self.file.clone(),
            line,
            what: what.into(),
            justified,
        });
    }
}

impl<'ast> Visit<'ast> for Scan<'_> {
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let t = is_test_attr(&m.attrs);
        self.in_test += usize::from(t);
        syn::visit::visit_item_mod(self, m);
        self.in_test -= usize::from(t);
    }
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        let t = is_test_attr(&f.attrs);
        self.in_test += usize::from(t);
        if f.sig.unsafety.is_some() {
            self.add(f.sig.fn_token.span, "unsafe fn");
        }
        syn::visit::visit_item_fn(self, f);
        self.in_test -= usize::from(t);
    }
    fn visit_expr_method_call(&mut self, c: &'ast syn::ExprMethodCall) {
        let m = c.method.to_string();
        if m == "unwrap" || m == "expect" {
            self.add(c.method.span(), &format!(".{m}()"));
        }
        syn::visit::visit_expr_method_call(self, c);
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Some(seg) = mac.path.segments.last() {
            let n = seg.ident.to_string();
            if matches!(n.as_str(), "panic" | "todo" | "unimplemented" | "unreachable") {
                self.add(seg.ident.span(), &format!("{n}!"));
            }
        }
        syn::visit::visit_macro(self, mac);
    }
    fn visit_expr_unsafe(&mut self, u: &'ast syn::ExprUnsafe) {
        self.add(u.unsafe_token.span, "unsafe block");
        syn::visit::visit_expr_unsafe(self, u);
    }
    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        if let Some(u) = i.unsafety {
            self.add(u.span, "unsafe impl");
        }
        syn::visit::visit_item_impl(self, i);
    }
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !name.starts_with("target") && name != ".git" && name != "tests" && name != "benches" {
                rs_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Find possible panics and `unsafe` in a crate's `src/`, ignoring tests.
pub fn scan_crate(path: &Path) -> Result<Vec<Finding>, String> {
    let mut files = Vec::new();
    rs_files(&path.join("src"), &mut files);
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let ast = syn::parse_file(&text).map_err(|e| format!("{}: {e}", f.display()))?;
        let lines: Vec<&str> = text.lines().collect();
        let mut s = Scan {
            file: f.display().to_string(),
            lines: &lines,
            in_test: 0,
            out: Vec::new(),
        };
        s.visit_file(&ast);
        out.extend(s.out);
    }
    Ok(out)
}

fn clippy(path: &Path) -> Check {
    let out = Command::new("cargo")
        .args([
            "clippy",
            "--quiet",
            "--release",
            "--all-targets",
            "--manifest-path",
        ])
        .arg(path.join("Cargo.toml"))
        .args(["--", "-D", "warnings"])
        .output();
    match out {
        Ok(o) if o.status.success() => Check {
            name: "clippy".into(),
            pass: true,
            detail: "no warnings".into(),
        },
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            let n = err.lines().filter(|l| l.starts_with("error")).count();
            let first = err
                .lines()
                .find(|l| l.starts_with("error"))
                .unwrap_or("failed")
                .to_string();
            Check {
                name: "clippy".into(),
                pass: false,
                detail: format!("{n} errors; first: {first}"),
            }
        }
        Err(e) => Check {
            name: "clippy".into(),
            pass: false,
            detail: format!("cannot run cargo: {e}"),
        },
    }
}

/// Run every configured check. `captures_dir` is `.rra/captures`; `repo` is the repo root.
#[must_use]
#[allow(clippy::too_many_lines)] // one linear list of checks reads better than five helpers
pub fn run(repo: &Path, captures_dir: &Path, cfg: &GateConfig) -> GateReport {
    let mut checks = Vec::new();

    for s in &cfg.suites {
        let name = format!("parity:{}", s.name);
        let check = match rra_capture::load_capture(captures_dir, &s.name) {
            Err(e) => Check {
                name,
                pass: false,
                detail: e.to_string(),
            },
            Ok((cases, hash)) => {
                let policy = Policy {
                    lenient_errors: s.lenient_errors,
                    tolerance: Tolerance {
                        abs: s.abs,
                        rel: s.rel,
                        ulps: s.ulps,
                    },
                    rules: cfg.compare.clone(),
                };
                match rra_verify::verify(&s.name, "gate", &hash, &cases, &s.candidate, policy) {
                    Err(e) => Check {
                        name,
                        pass: false,
                        detail: e.to_string(),
                    },
                    Ok(r) => Check {
                        name,
                        pass: r.parity_pct >= s.min_parity && r.crashed == 0,
                        detail: format!(
                            "{}/{} ({:.2}%, need {:.2}%), {} bit-exact, {} crashes",
                            r.matched, r.total, r.parity_pct, s.min_parity, r.exact, r.crashed
                        ),
                    },
                }
            }
        };
        checks.push(check);
    }

    if let Some(f) = &cfg.fuzz {
        let check = match rra_capture::load_capture(captures_dir, &f.from) {
            Err(e) => Check {
                name: "fuzz".into(),
                pass: false,
                detail: e.to_string(),
            },
            Ok((seeds, _)) => {
                let fc = rra_fuzz::Config {
                    budget: f.budget,
                    batch: 2000,
                    seed: f.seed,
                    keep_rate: 0.0,
                    original: f.original.clone(),
                    candidate: Some(f.candidate.clone()),
                    policy: Policy {
                        rules: cfg.compare.clone(),
                        ..Policy::default()
                    },
                    extra_fns: f.fns.clone(),
                    keep_types: f.keep_types,
                    keep_per_divergence: 3,
                    candidate_timeout: None,
                };
                match rra_fuzz::explore(&seeds, &fc) {
                    Err(e) => Check {
                        name: "fuzz".into(),
                        pass: false,
                        detail: e,
                    },
                    Ok((_, rep)) => Check {
                        name: "fuzz".into(),
                        pass: rep.divergent == 0,
                        detail: format!(
                            "{} generated from `{}` (seed {}): {} divergences, {} new behaviors",
                            rep.generated, f.from, f.seed, rep.divergent, rep.novel
                        ),
                    },
                }
            }
        };
        checks.push(check);
    }

    if let Some(p) = &cfg.port {
        let path = repo.join(&p.path);
        match scan_crate(&path) {
            Err(e) => checks.push(Check {
                name: "scan".into(),
                pass: false,
                detail: e,
            }),
            Ok(found) => {
                let unsafe_n = found.iter().filter(|f| f.what.starts_with("unsafe")).count();
                let panics: Vec<&Finding> = found
                    .iter()
                    .filter(|f| !f.what.starts_with("unsafe") && !f.justified)
                    .collect();
                let justified = found
                    .iter()
                    .filter(|f| !f.what.starts_with("unsafe") && f.justified)
                    .count();
                checks.push(Check {
                    name: "unsafe".into(),
                    pass: unsafe_n == 0 || p.unsafe_policy != "deny",
                    detail: format!("{unsafe_n} unsafe items"),
                });
                let first = panics
                    .first()
                    .map(|f| format!("; first: {} at {}:{}", f.what, f.file, f.line));
                checks.push(Check {
                    name: "panics".into(),
                    pass: panics.is_empty() || p.panics != "deny",
                    detail: format!(
                        "{} possible panics without `// rra:` justification, {justified} justified{}",
                        panics.len(),
                        first.unwrap_or_default()
                    ),
                });
            }
        }
        if p.clippy {
            checks.push(clippy(&path));
        }
    }

    let pass = !checks.is_empty() && checks.iter().all(|c| c.pass);
    GateReport { checks, pass }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_finds_unjustified_panics_and_skips_tests() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(dir.path().join("src")).map_err(|e| e.to_string())?;
        std::fs::write(
            dir.path().join("src/lib.rs"),
            r#"
pub fn a(x: Option<u8>) -> u8 { x.unwrap() }
pub fn b(x: Option<u8>) -> u8 {
    // rra: callers always pass Some
    x.expect("some")
}
pub fn c() { unsafe { } }
pub fn d() -> u8 { todo!() }
#[cfg(test)]
mod tests { #[test] fn t() { None::<u8>.unwrap(); } }
"#,
        )
        .map_err(|e| e.to_string())?;
        let f = scan_crate(dir.path())?;
        let what: Vec<(&str, bool)> = f.iter().map(|x| (x.what.as_str(), x.justified)).collect();
        assert_eq!(
            what,
            vec![
                (".unwrap()", false),
                (".expect()", true),
                ("unsafe block", false),
                ("todo!", false)
            ]
        );
        Ok(())
    }
}
