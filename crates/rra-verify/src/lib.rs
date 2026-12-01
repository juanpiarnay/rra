//! `rra verify`: replay recorded behavior against a candidate and diff it.
//!
//! Comparison is exact by default. Numeric code (physics, graphics, finance with floats)
//! almost never reproduces bit-for-bit across languages, compilers or instruction sets
//! (operation order, FMA, libm differences), so a [`Policy`] can allow a numeric tolerance.
//! Every tolerated difference is still measured: the report says how many results were
//! bit-exact, how many only matched within tolerance, and the worst error seen.
//!
//! Per-field rules ([`CompareRule`], `[[compare]]` in `rra.toml`) say what "the same" means
//! for parts of a result: a tolerance for one field, a field not to compare at all (a timestamp,
//! positions after a chaotic simulation diverged), or a normalisation of error messages.

use rra_capture::{Case, Outcome, Request};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// How close two numbers must be to count as equal. All zero means "exact".
///
/// Two numbers match if ANY enabled criterion holds (like `numpy.isclose`, plus ULPs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Tolerance {
    /// `|a - b| <= abs`
    pub abs: f64,
    /// `|a - b| <= rel * max(|a|, |b|)`
    pub rel: f64,
    /// Distance in units in the last place (adjacent representable doubles) `<= ulps`.
    pub ulps: u64,
}

impl Tolerance {
    /// True when no tolerance is enabled.
    #[must_use]
    pub fn is_exact(&self) -> bool {
        self.abs == 0.0 && self.rel == 0.0 && self.ulps == 0
    }
}

/// What counts as "the same behavior".
#[derive(Debug, Clone, Default, Serialize)]
pub struct Policy {
    /// Any error matches any error (ignore messages), for third-party audits.
    pub lenient_errors: bool,
    /// Numeric tolerance.
    pub tolerance: Tolerance,
    /// Per-field rules, applied in order (the last matching rule wins for a field).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<CompareRule>,
}

/// A per-field comparison rule (`[[compare]]` in `rra.toml`).
///
/// ```toml
/// [[compare]]                 # after many steps, positions are chaos: compare the invariant
/// fn = "simulate"
/// path = "/pos"               # JSON pointer into the result; `*` matches any key or index
/// ignore = true
///
/// [[compare]]
/// fn = "simulate"
/// path = "/energy"
/// rel = 1e-9                  # this field's tolerance (replaces the global one below it)
///
/// [[compare]]                 # compare error classes, not messages
/// error_pattern = "^(\\w+): .*$"
/// error_replace = "$1"
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareRule {
    /// Function the rule applies to; absent or `*` = every function.
    #[serde(default, rename = "fn", skip_serializing_if = "Option::is_none")]
    pub func: Option<String>,
    /// JSON pointer of the field (`/a/0/b`, `*` as a wildcard segment); absent = the whole value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Don't compare this field (or anything under it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignore: bool,
    /// Absolute tolerance for numbers in this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abs: Option<f64>,
    /// Relative tolerance for numbers in this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<f64>,
    /// ULP tolerance for numbers in this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ulps: Option<u64>,
    /// Regex applied to both error messages before comparing them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_pattern: Option<String>,
    /// Replacement for `error_pattern` (`$1` etc.); default empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_replace: Option<String>,
    /// Regex applied to string values at `path` on both sides before comparing (random ids,
    /// UUIDs, timestamps). Use `**` in the path to match any depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// Replacement for `pattern`; default empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<String>,
}

impl CompareRule {
    fn segments(&self) -> Vec<String> {
        self.path
            .as_deref()
            .unwrap_or("")
            .split('/')
            .skip(1)
            .map(|s| s.replace("~1", "/").replace("~0", "~"))
            .collect()
    }

    fn tolerance(&self) -> Option<Tolerance> {
        (self.abs.is_some() || self.rel.is_some() || self.ulps.is_some()).then(|| Tolerance {
            abs: self.abs.unwrap_or(0.0),
            rel: self.rel.unwrap_or(0.0),
            ulps: self.ulps.unwrap_or(0),
        })
    }
}

struct FieldRule {
    func: Option<String>,
    segments: Vec<String>,
    ignore: bool,
    tolerance: Option<Tolerance>,
    normalise: Option<(regex::Regex, String)>,
}

struct ErrorRule {
    func: Option<String>,
    re: regex::Regex,
    with: String,
}

/// A [`Policy`] ready to compare outcomes (rules parsed, regexes compiled).
pub struct Comparator {
    policy: Policy,
    fields: Vec<FieldRule>,
    errors: Vec<ErrorRule>,
}

/// How one pair of outcomes compared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Match {
    /// Counted as the same behavior.
    pub same: bool,
    /// Bit-for-bit identical (no tolerance, no ignored field, no normalisation needed).
    pub exact: bool,
    /// Errors that matched only because messages were ignored or normalised.
    pub lenient: bool,
    /// Fields skipped by an `ignore` rule.
    pub ignored: usize,
}

fn applies(func: Option<&String>, f: &str) -> bool {
    func.is_none_or(|x| x == "*" || x == f)
}

impl Comparator {
    /// Compile a policy. Fails on an invalid regex.
    pub fn new(policy: &Policy) -> Result<Self, String> {
        let mut fields = Vec::new();
        let mut errors = Vec::new();
        for r in &policy.rules {
            if let Some(p) = &r.error_pattern {
                let re =
                    regex::Regex::new(p).map_err(|e| format!("compare rule error_pattern `{p}`: {e}"))?;
                errors.push(ErrorRule {
                    func: r.func.clone(),
                    re,
                    with: r.error_replace.clone().unwrap_or_default(),
                });
            }
            if r.path.is_some() || r.ignore || r.tolerance().is_some() || r.pattern.is_some() {
                if let Some(p) = &r.path {
                    if !p.is_empty() && !p.starts_with('/') {
                        return Err(format!(
                            "compare rule path `{p}` must be a JSON pointer starting with `/`"
                        ));
                    }
                }
                let normalise = match &r.pattern {
                    Some(p) => Some((
                        regex::Regex::new(p).map_err(|e| format!("compare rule pattern `{p}`: {e}"))?,
                        r.replace.clone().unwrap_or_default(),
                    )),
                    None => None,
                };
                fields.push(FieldRule {
                    func: r.func.clone(),
                    segments: r.segments(),
                    ignore: r.ignore,
                    tolerance: r.tolerance(),
                    normalise,
                });
            }
        }
        Ok(Self {
            policy: policy.clone(),
            fields,
            errors,
        })
    }

    /// The policy this comparator was built from.
    #[must_use]
    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    fn normalise(&self, func: &str, e: &str) -> String {
        let mut s = e.to_string();
        for r in self.errors.iter().filter(|r| applies(r.func.as_ref(), func)) {
            s = r.re.replace_all(&s, r.with.as_str()).into_owned();
        }
        s
    }

    /// Compare what the original did (`expect`) with what the candidate did (`actual`).
    pub fn outcome(&self, func: &str, expect: &Outcome, actual: &Outcome, drift: &mut NumericDrift) -> Match {
        match (expect, actual) {
            (Outcome::Ok(e), Outcome::Ok(a)) => {
                let rules: Vec<&FieldRule> = self
                    .fields
                    .iter()
                    .filter(|r| applies(r.func.as_ref(), func))
                    .collect();
                if rules.is_empty() {
                    let (same, exact) = values_match(e, a, self.policy.tolerance, drift);
                    return Match {
                        same,
                        exact,
                        ..Match::default()
                    };
                }
                let mut ignored = 0;
                let mut path = Vec::new();
                let (same, exact) = match_at(
                    e,
                    a,
                    &mut path,
                    &rules,
                    self.policy.tolerance,
                    drift,
                    &mut ignored,
                );
                Match {
                    same,
                    exact,
                    lenient: false,
                    ignored,
                }
            }
            (Outcome::Error(e), Outcome::Error(a)) => {
                if e == a {
                    return Match {
                        same: true,
                        exact: true,
                        ..Match::default()
                    };
                }
                let same = self.policy.lenient_errors
                    || (!self.errors.is_empty() && self.normalise(func, e) == self.normalise(func, a));
                Match {
                    same,
                    exact: false,
                    lenient: same,
                    ignored: 0,
                }
            }
            _ => Match::default(),
        }
    }
}

/// Does a rule's path (with `*` = one segment, `**` = any number) match `path`?
fn path_matches(rule: &[String], path: &[String]) -> bool {
    match rule.split_first() {
        None => path.is_empty(),
        Some((s, rest)) if s == "**" => (0..=path.len()).any(|i| path_matches(rest, &path[i..])),
        Some((s, rest)) => path
            .split_first()
            .is_some_and(|(p, prest)| (s == "*" || s == p) && path_matches(rest, prest)),
    }
}

fn rule_for<'a>(path: &[String], rules: &[&'a FieldRule]) -> Option<&'a FieldRule> {
    rules
        .iter()
        .rev()
        .copied()
        .find(|r| path_matches(&r.segments, path))
}

/// [`values_match`] with per-field rules; `path` is the current JSON pointer as segments.
#[allow(clippy::many_single_char_names)]
fn match_at(
    a: &Value,
    b: &Value,
    path: &mut Vec<String>,
    rules: &[&FieldRule],
    inherited: Tolerance,
    drift: &mut NumericDrift,
    ignored: &mut usize,
) -> (bool, bool) {
    let mut t = inherited;
    if let Some(r) = rule_for(path, rules) {
        if r.ignore {
            *ignored += 1;
            return (true, a == b);
        }
        if let Some(rt) = r.tolerance {
            t = rt;
        }
        if let (Some((re, with)), Value::String(x), Value::String(y)) = (&r.normalise, a, b) {
            if x != y {
                let same = re.replace_all(x, with.as_str()) == re.replace_all(y, with.as_str());
                return (same, false);
            }
        }
    }
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return (false, false);
            }
            let mut exact = true;
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                path.push(i.to_string());
                let (m, e) = match_at(p, q, path, rules, t, drift, ignored);
                path.pop();
                if !m {
                    return (false, false);
                }
                exact &= e;
            }
            (true, exact)
        }
        (Value::Object(x), Value::Object(y)) => {
            if x.len() != y.len() {
                return (false, false);
            }
            let mut exact = true;
            for (k, p) in x {
                let Some(q) = y.get(k) else { return (false, false) };
                path.push(k.clone());
                let (m, e) = match_at(p, q, path, rules, t, drift, ignored);
                path.pop();
                if !m {
                    return (false, false);
                }
                exact &= e;
            }
            (true, exact)
        }
        _ => values_match(a, b, t, drift),
    }
}

/// Worst numeric differences seen among results accepted within tolerance.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct NumericDrift {
    /// Results that matched only thanks to the tolerance (not bit-exact).
    pub within_tolerance: usize,
    /// Largest `|a - b|`.
    pub max_abs_err: f64,
    /// Largest `|a - b| / max(|a|, |b|)`.
    pub max_rel_err: f64,
    /// Largest ULP distance.
    pub max_ulps: u64,
}

/// ULP distance between two finite doubles (monotonic integer mapping of IEEE-754 bits).
#[must_use]
pub fn ulp_distance(a: f64, b: f64) -> u64 {
    fn key(x: f64) -> i64 {
        #[allow(clippy::cast_possible_wrap)]
        let i = x.to_bits() as i64;
        if i < 0 { i64::MIN - i } else { i }
    }
    key(a).abs_diff(key(b))
}

fn numbers_close(a: f64, b: f64, t: Tolerance, drift: &mut NumericDrift) -> bool {
    #[allow(clippy::float_cmp)]
    if a == b {
        return true;
    }
    if t.is_exact() || !a.is_finite() || !b.is_finite() {
        return false;
    }
    let diff = (a - b).abs();
    let scale = a.abs().max(b.abs());
    let rel = if scale > 0.0 { diff / scale } else { 0.0 };
    let ulps = ulp_distance(a, b);
    let ok =
        (t.abs > 0.0 && diff <= t.abs) || (t.rel > 0.0 && rel <= t.rel) || (t.ulps > 0 && ulps <= t.ulps);
    if ok {
        drift.max_abs_err = drift.max_abs_err.max(diff);
        drift.max_rel_err = drift.max_rel_err.max(rel);
        drift.max_ulps = drift.max_ulps.max(ulps);
    }
    ok
}

/// Structural comparison of two JSON values under a tolerance.
/// Returns `(matches, exact)`; drift statistics are updated only for tolerated numbers.
#[allow(clippy::many_single_char_names)]
pub fn values_match(a: &Value, b: &Value, t: Tolerance, drift: &mut NumericDrift) -> (bool, bool) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            if x == y {
                return (true, true);
            }
            match (x.as_f64(), y.as_f64()) {
                (Some(p), Some(q)) => {
                    #[allow(clippy::float_cmp)]
                    let exact = p == q;
                    (exact || numbers_close(p, q, t, drift), exact)
                }
                _ => (false, false),
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return (false, false);
            }
            let mut exact = true;
            for (p, q) in x.iter().zip(y) {
                let (m, e) = values_match(p, q, t, drift);
                if !m {
                    return (false, false);
                }
                exact &= e;
            }
            (true, exact)
        }
        (Value::Object(x), Value::Object(y)) => {
            if x.len() != y.len() {
                return (false, false);
            }
            let mut exact = true;
            for (k, p) in x {
                let Some(q) = y.get(k) else { return (false, false) };
                let (m, e) = values_match(p, q, t, drift);
                if !m {
                    return (false, false);
                }
                exact &= e;
            }
            (true, exact)
        }
        _ => {
            let same = a == b;
            (same, same)
        }
    }
}

/// One behavior where the candidate differs from the original.
#[derive(Debug, Clone, Serialize)]
pub struct Mismatch {
    /// Request id.
    pub id: u64,
    /// Function called.
    #[serde(rename = "fn")]
    pub func: String,
    /// Arguments.
    pub args: Vec<Value>,
    /// What the original did.
    pub expected: Value,
    /// What the candidate did.
    pub actual: Value,
}

/// Per-function tally.
#[derive(Debug, Clone, Default, Serialize)]
pub struct FnStats {
    /// Cases replayed.
    pub total: usize,
    /// Cases that matched.
    pub matched: usize,
    /// Of the matched, how many were bit-exact.
    pub exact: usize,
}

/// Outcome of a verification.
#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    /// Suite name.
    pub suite: String,
    /// Candidate label (e.g. `rust-port`, `nodejs-semver`).
    pub candidate: String,
    /// Driver command line.
    pub driver: String,
    /// BLAKE3 of the capture file replayed.
    pub capture_hash: String,
    /// Cases replayed.
    pub total: usize,
    /// Cases matched (exactly or within tolerance).
    pub matched: usize,
    /// Cases matched bit-exactly.
    pub exact: usize,
    /// `matched / total * 100`, rounded down to two decimals (never rounds up to 100).
    pub parity_pct: f64,
    /// The comparison policy used.
    pub policy: Policy,
    /// Numeric drift among tolerated matches.
    pub drift: NumericDrift,
    /// Errors accepted only because of `lenient_errors` or an `error_pattern` rule (different messages).
    pub lenient_error_matches: usize,
    /// Fields not compared because of an `ignore` rule.
    pub ignored_fields: usize,
    /// Calls on which the candidate's driver crashed (panic, abort, exit). Each one is a mismatch.
    pub crashed: usize,
    /// Wall-clock milliseconds for the candidate run.
    pub elapsed_ms: u128,
    /// Tally per function, sorted by name.
    pub by_fn: BTreeMap<String, FnStats>,
    /// Every mismatch, in request order.
    pub mismatches: Vec<Mismatch>,
}

fn json(o: &Outcome) -> Value {
    match o {
        Outcome::Ok(v) => serde_json::json!({ "ok": v }),
        Outcome::Error(e) => serde_json::json!({ "error": e }),
    }
}

/// Run `cmd` over the recorded `cases` and compare outcomes under `policy`.
#[allow(clippy::cast_precision_loss)]
pub fn verify(
    suite: &str,
    candidate: &str,
    capture_hash: &str,
    cases: &[Case],
    cmd: &[String],
    policy: Policy,
) -> rra_capture::Result<VerifyReport> {
    let cmp = Comparator::new(&policy).map_err(|msg| rra_capture::Error::BadLine {
        what: "compare rules".into(),
        line: 0,
        msg,
    })?;
    let requests: Vec<Request> = cases.iter().map(|c| c.request.clone()).collect();
    let start = std::time::Instant::now();
    let (outcomes, crashed) = rra_capture::run_driver_isolating(cmd, &requests)?;

    let mut by_fn: BTreeMap<String, FnStats> = BTreeMap::new();
    let mut mismatches = Vec::new();
    let mut drift = NumericDrift::default();
    let mut exact_total = 0;
    let mut lenient = 0;
    let mut ignored_fields = 0;
    for c in cases {
        let missing = Outcome::Error("rra: no response".into());
        let actual = outcomes.get(&c.request.id).unwrap_or(&missing);
        let m = cmp.outcome(&c.request.func, &c.expect, actual, &mut drift);
        ignored_fields += m.ignored;
        let s = by_fn.entry(c.request.func.clone()).or_default();
        s.total += 1;
        if m.same {
            s.matched += 1;
            if m.exact {
                s.exact += 1;
                exact_total += 1;
            } else if m.lenient {
                lenient += 1;
            } else {
                drift.within_tolerance += 1;
            }
        } else {
            mismatches.push(Mismatch {
                id: c.request.id,
                func: c.request.func.clone(),
                args: c.request.args.clone(),
                expected: json(&c.expect),
                actual: json(actual),
            });
        }
    }
    let total = cases.len();
    let matched = total - mismatches.len();
    let parity_pct = if total == 0 {
        100.0
    } else {
        (matched as f64 * 10_000.0 / total as f64).floor() / 100.0
    };
    Ok(VerifyReport {
        suite: suite.into(),
        candidate: candidate.into(),
        driver: cmd.join(" "),
        capture_hash: capture_hash.into(),
        total,
        matched,
        exact: exact_total,
        parity_pct,
        policy,
        drift,
        lenient_error_matches: lenient,
        ignored_fields,
        crashed: crashed.len(),
        elapsed_ms: start.elapsed().as_millis(),
        by_fn,
        mismatches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[allow(clippy::needless_pass_by_value)]
    fn m(a: Value, b: Value, t: Tolerance) -> (bool, bool) {
        values_match(&a, &b, t, &mut NumericDrift::default())
    }

    #[test]
    fn exact_by_default() {
        let t = Tolerance::default();
        assert_eq!(m(json!(1.0), json!(1.0), t), (true, true));
        assert_eq!(m(json!(0.1 + 0.2), json!(0.3), t), (false, false));
        assert_eq!(m(json!([1, "a", null]), json!([1, "a", null]), t), (true, true));
    }

    #[test]
    fn tolerance_is_measured() {
        let t = Tolerance {
            abs: 0.0,
            rel: 0.0,
            ulps: 4,
        };
        let mut d = NumericDrift::default();
        let (ok, exact) = values_match(&json!([0.1 + 0.2, 2.0]), &json!([0.3, 2.0]), t, &mut d);
        assert!(ok && !exact);
        assert_eq!(d.max_ulps, 1);
        assert_eq!(m(json!(1.0), json!(1.001), t), (false, false));
        assert_eq!(
            m(json!(1.0), json!(1.001), Tolerance { rel: 1e-2, ..t }),
            (true, false)
        );
    }

    fn rule(toml_like: serde_json::Value) -> CompareRule {
        serde_json::from_value(toml_like).unwrap_or_default()
    }

    #[test]
    fn per_field_rules_ignore_and_tolerate() {
        let policy = Policy {
            rules: vec![
                rule(json!({"fn": "simulate", "path": "/pos", "ignore": true})),
                rule(json!({"fn": "simulate", "path": "/energy", "rel": 1e-6})),
            ],
            ..Policy::default()
        };
        let cmp = Comparator::new(&policy).unwrap_or_else(|e| panic!("{e}"));
        let e = Outcome::Ok(json!({"pos": [[1.0, 2.0]], "energy": -0.5, "steps": 3}));
        let a = Outcome::Ok(json!({"pos": [[9.0, 9.0]], "energy": -0.500_000_1, "steps": 3}));
        let mut d = NumericDrift::default();
        let m = cmp.outcome("simulate", &e, &a, &mut d);
        assert!(m.same && !m.exact);
        assert_eq!(m.ignored, 1);
        // Not for other functions, and not for other fields.
        assert!(!cmp.outcome("other", &e, &a, &mut d).same);
        let a2 = Outcome::Ok(json!({"pos": [[1.0, 2.0]], "energy": -0.5, "steps": 4}));
        assert!(!cmp.outcome("simulate", &e, &a2, &mut d).same);
        // Identical values under an ignore rule are still exact.
        assert!(cmp.outcome("simulate", &e, &e, &mut d).exact);
    }

    #[test]
    fn value_normalisation_at_any_depth() {
        let policy = Policy {
            rules: vec![rule(
                json!({"path": "/body/**/id", "pattern": "^[A-Za-z0-9_-]{11}$", "replace": "<random>"}),
            )],
            ..Policy::default()
        };
        let cmp = Comparator::new(&policy).unwrap_or_else(|e| panic!("{e}"));
        let mut d = NumericDrift::default();
        let e = Outcome::Ok(json!({"body": [{"id": "RVI3KbE-QGg", "t": "x"}, {"id": "1"}]}));
        let a = Outcome::Ok(json!({"body": [{"id": "Zq9_k2LmP0a", "t": "x"}, {"id": "1"}]}));
        let m = cmp.outcome("GET", &e, &a, &mut d);
        assert!(m.same && !m.exact);
        let a2 = Outcome::Ok(json!({"body": [{"id": "Zq9_k2LmP0a", "t": "x"}, {"id": "2"}]}));
        assert!(
            !cmp.outcome("GET", &e, &a2, &mut d).same,
            "short ids are not normalised"
        );
        assert!(path_matches(&["**".into()], &[]));
        assert!(path_matches(
            &["a".into(), "**".into(), "id".into()],
            &["a".into(), "0".into(), "x".into(), "id".into()]
        ));
        assert!(!path_matches(
            &["a".into(), "**".into(), "id".into()],
            &["a".into(), "name".into()]
        ));
    }

    #[test]
    fn wildcard_segments_and_error_normalisation() {
        let policy = Policy {
            rules: vec![
                rule(json!({"path": "/*/ts", "ignore": true})),
                rule(json!({"error_pattern": "^(\\w+): .*$", "error_replace": "$1"})),
            ],
            ..Policy::default()
        };
        let cmp = Comparator::new(&policy).unwrap_or_else(|e| panic!("{e}"));
        let mut d = NumericDrift::default();
        let e = Outcome::Ok(json!([{"ts": 1, "v": "a"}, {"ts": 2, "v": "b"}]));
        let a = Outcome::Ok(json!([{"ts": 7, "v": "a"}, {"ts": 8, "v": "b"}]));
        assert_eq!(cmp.outcome("f", &e, &a, &mut d).ignored, 2);
        assert!(cmp.outcome("f", &e, &a, &mut d).same);
        let m = cmp.outcome(
            "f",
            &Outcome::Error("TypeError: bad thing".into()),
            &Outcome::Error("TypeError: other words".into()),
            &mut d,
        );
        assert!(m.same && m.lenient && !m.exact);
        let m = cmp.outcome(
            "f",
            &Outcome::Error("TypeError: x".into()),
            &Outcome::Error("RangeError: x".into()),
            &mut d,
        );
        assert!(!m.same);
        assert!(
            Comparator::new(&Policy {
                rules: vec![rule(json!({"path": "pos", "ignore": true}))],
                ..Policy::default()
            })
            .is_err()
        );
    }

    #[test]
    fn ulp_distance_across_zero() {
        assert_eq!(ulp_distance(0.0, -0.0), 0);
        assert_eq!(ulp_distance(1.0, f64::from_bits(1.0f64.to_bits() + 3)), 3);
        assert_eq!(ulp_distance(f64::from_bits(1), -f64::from_bits(1)), 2);
    }
}
