//! `rra shrink`: reduce every kind of disagreement to the simplest call that still shows it.
//!
//! Fuzzing finds a bug with whatever input it happened to mutate, such as
//! `normalize("00Hello World\u{3000}")`. The bug is easier to understand from `normalize("0a")`.
//! For each kind of disagreement in a suite ([`divergence_class`]), `shrink` takes the simplest
//! example and keeps trying simpler variants of its arguments: shorter strings, plainer
//! characters, numbers with fewer digits, fewer array elements and object keys. A variant replaces
//! the example only if the original and the candidate still disagree *in the same way* (the same
//! error class or JSON type on each side), and only if it is strictly simpler by [`cost`], so
//! shrinking always ends.
//!
//! This is the shrinking of property-based testing and delta debugging, without instrumentation:
//! it only needs the two drivers, so it works whatever the original's language. All kinds are
//! shrunk together, one batch per round, so a round costs two driver runs however many bugs there
//! are.

use crate::{divergence_class, error_class};
use rra_capture::{Case, Outcome, Request};
use rra_verify::{Comparator, NumericDrift, Policy};
use serde::Serialize;
use serde_json::{Map, Number, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

/// Variants tried per argument value in one round.
const PER_VALUE: usize = 64;
/// Variants tried per call in one round.
const PER_CALL: usize = 192;
/// Variants generated before choosing the simplest ones; keeps long strings cheap.
const GENERATED: usize = 512;

/// How complex a value is; shrinking only ever moves to a lower cost. Each character counts
/// (1 for a lowercase letter or digit, 2 for other ASCII, 3 for anything else, so `é` → `a` and
/// `H` → `h` are simplifications), a number counts its written digits, and containers count
/// their contents plus one.
#[must_use]
pub fn cost(v: &Value) -> usize {
    match v {
        Value::Null => 1,
        Value::Bool(b) => 1 + usize::from(*b),
        Value::Number(n) => 1 + n.to_string().len(),
        Value::String(s) => 1 + s.chars().map(char_cost).sum::<usize>(),
        Value::Array(xs) => 1 + xs.iter().map(cost).sum::<usize>(),
        Value::Object(m) => {
            1 + m
                .iter()
                .map(|(k, x)| k.chars().map(char_cost).sum::<usize>() + cost(x))
                .sum::<usize>()
        }
    }
}

fn char_cost(c: char) -> usize {
    if c.is_ascii_lowercase() || c.is_ascii_digit() {
        1
    } else if c.is_ascii() {
        2
    } else {
        3
    }
}

fn args_cost(args: &[Value]) -> usize {
    args.iter().map(cost).sum()
}

/// Shrinking order: [`cost`] first, then the JSON text. The tie-break makes equally complex
/// examples of one bug converge on the same call (`"0h"`, `"1f"` and `"١e"` all become `"0a"`),
/// so they can be merged; the order is still well-founded, so shrinking ends.
fn key(v: &Value) -> (usize, String) {
    (cost(v), v.to_string())
}

fn args_key(args: &[Value]) -> (usize, String) {
    (args_cost(args), serde_json::to_string(args).unwrap_or_default())
}

/// Shorter and plainer versions of a text: chunks removed (halves first, then quarters, … then
/// single characters) and characters made plainer (`H` → `h`, anything → `a`, `0` or `1`).
fn text_variants(s: &str) -> Vec<String> {
    let cs: Vec<char> = s.chars().collect();
    let n = cs.len();
    let mut out = Vec::new();
    let mut size = n;
    while size > 0 && out.len() < GENERATED {
        let mut i = 0;
        while i < n && out.len() < GENERATED {
            out.push(cs[..i].iter().chain(&cs[(i + size).min(n)..]).collect());
            i += size;
        }
        size /= 2;
    }
    for (i, &c) in cs.iter().enumerate().take(GENERATED) {
        let lower = c.to_ascii_lowercase();
        for plain in [lower, 'a', '0', '1'] {
            if plain != c && (plain == lower || plain < c || char_cost(c) > 1) {
                let mut t = cs.clone();
                t[i] = plain;
                out.push(t.into_iter().collect());
            }
        }
    }
    out
}

/// Elements removed in chunks, largest chunks first.
fn without_chunks<T: Clone>(xs: &[T]) -> Vec<Vec<T>> {
    let n = xs.len();
    let mut out = Vec::new();
    let mut size = n;
    while size > 0 && out.len() < GENERATED {
        let mut i = 0;
        while i < n && out.len() < GENERATED {
            out.push(xs[..i].iter().chain(&xs[(i + size).min(n)..]).cloned().collect());
            i += size;
        }
        size /= 2;
    }
    out
}

/// Strictly simpler variants of a value, simplest first, at most [`PER_VALUE`].
#[must_use]
pub fn variants(v: &Value) -> Vec<Value> {
    variants_at(v, 0)
}

fn variants_at(v: &Value, depth: u8) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    match v {
        Value::Null => {}
        Value::Bool(b) => {
            if *b {
                out.push(Value::Bool(false));
            }
        }
        // Numbers shrink as text: digits, the sign, the fraction or the exponent removed, kept
        // when the rest is still a JSON number. Works the same for a 40-digit integer.
        Value::Number(n) => {
            out.push(Value::from(0));
            out.extend(
                text_variants(&n.to_string())
                    .iter()
                    .filter_map(|t| serde_json::from_str::<Number>(t).ok())
                    .map(Value::Number),
            );
        }
        Value::String(s) => out.extend(text_variants(s).into_iter().map(Value::String)),
        Value::Array(xs) => {
            out.extend(without_chunks(xs).into_iter().map(Value::Array));
            if depth < 4 {
                for (i, x) in xs.iter().enumerate().take(16) {
                    for y in variants_at(x, depth + 1).into_iter().take(8) {
                        let mut ys = xs.clone();
                        ys[i] = y;
                        out.push(Value::Array(ys));
                    }
                }
            }
        }
        Value::Object(m) => {
            for k in m.keys() {
                let n: Map<String, Value> = m
                    .iter()
                    .filter(|(j, _)| *j != k)
                    .map(|(j, x)| (j.clone(), x.clone()))
                    .collect();
                out.push(Value::Object(n));
            }
            if depth < 4 {
                for (k, x) in m.iter().take(16) {
                    for y in variants_at(x, depth + 1).into_iter().take(8) {
                        let mut n = m.clone();
                        n.insert(k.clone(), y);
                        out.push(Value::Object(n));
                    }
                }
            }
        }
    }
    simplest(out, &key(v), key, PER_VALUE)
}

/// Keeps the distinct items below `limit` in the shrinking order, simplest first.
fn simplest<T>(
    xs: Vec<T>,
    limit: &(usize, String),
    key: impl Fn(&T) -> (usize, String),
    keep: usize,
) -> Vec<T> {
    let mut out: Vec<((usize, String), T)> = xs
        .into_iter()
        .map(|x| (key(&x), x))
        .filter(|(k, _)| k < limit)
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out.into_iter().take(keep).map(|(_, x)| x).collect()
}

/// Strictly simpler argument lists: one argument simplified at a time.
fn call_variants(args: &[Value]) -> Vec<Vec<Value>> {
    let mut out = Vec::new();
    for (i, a) in args.iter().enumerate() {
        for v in variants(a) {
            let mut b = args.to_vec();
            b[i] = v;
            out.push(b);
        }
    }
    simplest(out, &args_key(args), |a: &Vec<Value>| args_key(a), PER_CALL)
}

/// What one side did, coarsely: the error class, the HTTP status, or the JSON type. Shrinking
/// keeps this fixed on both sides, so `"00Hello World"` can become `"0a"` (a shorter string of
/// the same type) but a wrong value can't turn into a crash, which would be a different bug.
fn side_kind(o: &Outcome) -> String {
    match o {
        Outcome::Error(e) => format!("E|{}", error_class(e)),
        Outcome::Ok(v) => match (v.get("status").and_then(Value::as_u64), v.get("body")) {
            (Some(s), Some(_)) => format!("ok|http {s}"),
            _ => format!(
                "ok|{}",
                match v {
                    Value::Null => "null",
                    Value::Bool(_) => "bool",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    Value::Array(_) => "array",
                    Value::Object(_) => "object",
                }
            ),
        },
    }
}

/// How two values of the same type differ, independently of their size: for strings, which
/// one is longer and the kind of character at the first difference (`"0A"` vs `"0a"` is
/// upper → lower; `"Ss"` vs `"SS"` is lower → upper); for numbers, which one is larger; for
/// arrays, which one is longer. Without it, an example could slip from one bug to another of
/// the same types while shrinking, and the first bug would disappear from the results.
fn how_they_differ(expect: &Value, actual: &Value) -> String {
    fn rel<T: PartialOrd>(want: &T, got: &T) -> char {
        if got > want {
            '>'
        } else if got < want {
            '<'
        } else {
            '='
        }
    }
    fn class(ch: Option<&char>) -> char {
        match ch {
            None => '$',
            Some(ch) if ch.is_lowercase() => 'a',
            Some(ch) if ch.is_uppercase() => 'A',
            Some(ch) if ch.is_numeric() => '0',
            Some(ch) if ch.is_whitespace() => '_',
            Some(_) => '.',
        }
    }
    match (expect, actual) {
        (Value::String(want), Value::String(got)) => {
            let want: Vec<char> = want.chars().collect();
            let got: Vec<char> = got.chars().collect();
            let at = want
                .iter()
                .zip(&got)
                .position(|(w, g)| w != g)
                .unwrap_or_else(|| want.len().min(got.len()));
            format!(
                " {}{}{}",
                rel(&want.len(), &got.len()),
                class(want.get(at)),
                class(got.get(at))
            )
        }
        (Value::Number(want), Value::Number(got)) => match (want.as_f64(), got.as_f64()) {
            (Some(want), Some(got)) => format!(" {}", rel(&want, &got)),
            _ => String::new(),
        },
        (Value::Array(want), Value::Array(got)) => format!(" {}", rel(&want.len(), &got.len())),
        _ => String::new(),
    }
}

fn kind(func: &str, expect: &Outcome, actual: &Outcome) -> String {
    let how = match (expect, actual) {
        (Outcome::Ok(e), Outcome::Ok(a)) => how_they_differ(e, a),
        _ => String::new(),
    };
    format!("{func}|{} != {}{how}", side_kind(expect), side_kind(actual))
}

/// An outcome as the protocol writes it: `{"ok": …}` or `{"error": "…"}`.
#[must_use]
pub fn outcome_json(o: &Outcome) -> Value {
    match o {
        Outcome::Ok(v) => serde_json::json!({ "ok": v }),
        Outcome::Error(e) => serde_json::json!({ "error": e }),
    }
}

/// Shrink configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Driver for the original.
    pub original: Vec<String>,
    /// Driver for the candidate.
    pub candidate: Vec<String>,
    /// How to compare original vs candidate.
    pub policy: Policy,
    /// Most rounds (each runs both drivers once on a batch of variants).
    pub rounds: usize,
    /// Examples shrunk per kind of disagreement (the simplest ones).
    pub per_kind: usize,
    /// Deadline for one driver run.
    pub timeout: Option<Duration>,
}

/// One kind of disagreement, before and after shrinking.
#[derive(Debug, Clone, Serialize)]
pub struct Shrunk {
    /// Kind of disagreement it started from ([`divergence_class`]).
    pub class: String,
    /// Function called.
    pub func: String,
    /// Arguments of the example it started from.
    pub from: Vec<Value>,
    /// Simplest arguments found.
    pub args: Vec<Value>,
    /// What the original did with `args`.
    pub expect: Value,
    /// What the candidate did with `args`.
    pub actual: Value,
    /// [`cost`] of `from`.
    pub cost_from: usize,
    /// [`cost`] of `args`.
    pub cost: usize,
    /// Rounds in which it got simpler.
    pub steps: usize,
    /// Still disagrees the same way when replayed alone, in one fresh process per driver.
    pub confirmed: bool,
}

/// How a shrink run went.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ShrinkReport {
    /// Cases in the source suite.
    pub cases: usize,
    /// Cases where the candidate disagreed with the recorded outcome.
    pub divergent: usize,
    /// Distinct kinds of disagreement among them.
    pub classes: usize,
    /// One entry per distinct simplest call (kinds that shrank to the same call are merged).
    pub shrunk: Vec<Shrunk>,
    /// Rounds run.
    pub rounds: usize,
    /// Calls run through each driver while shrinking.
    pub calls: usize,
    /// Wall-clock milliseconds.
    pub elapsed_ms: u128,
}

struct Target {
    class: String,
    kind: String,
    from: Vec<Value>,
    current: Request,
    expect: Outcome,
    actual: Outcome,
    steps: usize,
    done: bool,
}

fn run(cmd: &[String], reqs: &[Request], timeout: Option<Duration>) -> Result<HashMap<u64, Outcome>, String> {
    rra_capture::run_driver_isolating_with(cmd, reqs, timeout)
        .map(|(m, _)| m)
        .map_err(|e| e.to_string())
}

/// Find every case of `cases` where the candidate disagrees with the recorded outcome and shrink
/// each kind of disagreement. Returns one case per simplest call (with the original's outcome,
/// ids from 1) and a report.
#[allow(clippy::too_many_lines)] // find, shrink in rounds, confirm
pub fn shrink(cases: &[Case], cfg: &Config) -> Result<(Vec<Case>, ShrinkReport), String> {
    let start = Instant::now();
    let cmp = Comparator::new(&cfg.policy)?;
    let mut rep = ShrinkReport {
        cases: cases.len(),
        ..ShrinkReport::default()
    };
    let reqs: Vec<Request> = cases.iter().map(|c| c.request.clone()).collect();
    let actual = run(&cfg.candidate, &reqs, cfg.timeout).map_err(|e| format!("candidate: {e}"))?;
    let differs =
        |func: &str, e: &Outcome, a: &Outcome| !cmp.outcome(func, e, a, &mut NumericDrift::default()).same;

    // The simplest examples of each kind of disagreement.
    let mut by_class: BTreeMap<String, Vec<(usize, &Case, Outcome)>> = BTreeMap::new();
    for c in cases {
        let Some(a) = actual.get(&c.request.id) else {
            continue;
        };
        if differs(&c.request.func, &c.expect, a) {
            rep.divergent += 1;
            by_class
                .entry(divergence_class(&c.request, &c.expect, a))
                .or_default()
                .push((args_cost(&c.request.args), c, a.clone()));
        }
    }
    rep.classes = by_class.len();
    let mut targets: Vec<Target> = Vec::new();
    for (class, mut xs) in by_class {
        xs.sort_by_key(|(cost, c, _)| (*cost, c.request.id));
        for (_, c, a) in xs.into_iter().take(cfg.per_kind.max(1)) {
            targets.push(Target {
                kind: kind(&c.request.func, &c.expect, &a),
                class: class.clone(),
                from: c.request.args.clone(),
                current: c.request.clone(),
                expect: c.expect.clone(),
                actual: a,
                steps: 0,
                done: false,
            });
        }
    }

    // Rounds: every active example proposes its simpler variants; both drivers run the whole
    // batch; each example moves to its simplest variant that still disagrees the same way.
    let mut next_id = cases.iter().map(|c| c.request.id).max().unwrap_or(0) + 1;
    while rep.rounds < cfg.rounds {
        let mut batch: Vec<Request> = Vec::new();
        let mut owner: HashMap<u64, usize> = HashMap::new();
        for (t, target) in targets.iter_mut().enumerate().filter(|(_, t)| !t.done) {
            let vs = call_variants(&target.current.args);
            if vs.is_empty() {
                target.done = true;
            }
            for args in vs {
                owner.insert(next_id, t);
                batch.push(Request {
                    id: next_id,
                    func: target.current.func.clone(),
                    args,
                });
                next_id += 1;
            }
        }
        if batch.is_empty() {
            break;
        }
        rep.rounds += 1;
        rep.calls += batch.len();
        let orig = run(&cfg.original, &batch, cfg.timeout).map_err(|e| format!("original: {e}"))?;
        let cand = run(&cfg.candidate, &batch, cfg.timeout).map_err(|e| format!("candidate: {e}"))?;
        let mut best: HashMap<usize, ((usize, String), Request, Outcome, Outcome)> = HashMap::new();
        for r in batch {
            let (Some(&t), Some(e), Some(a)) = (owner.get(&r.id), orig.get(&r.id), cand.get(&r.id)) else {
                continue;
            };
            if !differs(&r.func, e, a) || kind(&r.func, e, a) != targets[t].kind {
                continue;
            }
            let c = args_key(&r.args);
            if best.get(&t).is_none_or(|(b, ..)| c < *b) {
                best.insert(t, (c, r, e.clone(), a.clone()));
            }
        }
        for (t, target) in targets.iter_mut().enumerate().filter(|(_, t)| !t.done) {
            match best.remove(&t) {
                Some((_, r, e, a)) => {
                    target.current = r;
                    target.expect = e;
                    target.actual = a;
                    target.steps += 1;
                }
                None => target.done = true,
            }
        }
    }

    // Kinds that shrank to the same call are the same bug, seen twice.
    let mut seen = HashSet::new();
    targets.retain(|t| {
        seen.insert(format!(
            "{}|{}",
            t.current.func,
            serde_json::to_string(&t.current.args).unwrap_or_default()
        ))
    });
    let mut out: Vec<Case> = targets
        .iter()
        .zip(1u64..)
        .map(|(t, id)| Case {
            request: Request {
                id,
                func: t.current.func.clone(),
                args: t.current.args.clone(),
            },
            expect: t.expect.clone(),
        })
        .collect();

    // Replay the results alone, in fresh processes, as `verify` will: a call that only
    // disagreed because of what ran before it in a batch is not confirmed.
    let reqs: Vec<Request> = out.iter().map(|c| c.request.clone()).collect();
    let orig = run(&cfg.original, &reqs, cfg.timeout).map_err(|e| format!("original: {e}"))?;
    let cand = run(&cfg.candidate, &reqs, cfg.timeout).map_err(|e| format!("candidate: {e}"))?;
    for (c, t) in out.iter_mut().zip(&targets) {
        let (e, a) = (orig.get(&c.request.id), cand.get(&c.request.id));
        let confirmed = matches!((e, a), (Some(e), Some(a)) if differs(&c.request.func, e, a) && kind(&c.request.func, e, a) == t.kind);
        if let Some(e) = e {
            c.expect = e.clone();
        }
        rep.shrunk.push(Shrunk {
            class: t.class.clone(),
            func: t.current.func.clone(),
            from: t.from.clone(),
            args: t.current.args.clone(),
            expect: outcome_json(e.unwrap_or(&t.expect)),
            actual: outcome_json(a.unwrap_or(&t.actual)),
            cost_from: args_cost(&t.from),
            cost: args_cost(&t.current.args),
            steps: t.steps,
            confirmed,
        });
    }
    rep.elapsed_ms = start.elapsed().as_millis();
    Ok((out, rep))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn variants_are_strictly_simpler_and_simplest_first() {
        for v in [
            json!("Hello World, été"),
            json!(-123_456.789),
            json!(1e308),
            json!("12345678901234567890123456789012345678901234567890"),
            json!([1, "two", [3.5, null], {"k": true}]),
            json!({"name": "Ünïcode", "n": 42, "tags": ["a", "b"]}),
            json!(true),
        ] {
            let vs = variants(&v);
            assert!(!vs.is_empty(), "{v} has simpler versions");
            assert!(vs.iter().all(|x| key(x) < key(&v)), "{v}");
            assert!(
                vs.windows(2).all(|w| key(&w[0]) < key(&w[1])),
                "{v}: sorted, distinct"
            );
        }
        for simplest in [json!(null), json!(false), json!(""), json!(0)] {
            assert_eq!(variants(&simplest), Vec::<Value>::new(), "{simplest}");
        }
        assert!(variants(&json!("0")).iter().all(|v| v == &json!("")));
    }

    #[test]
    fn numbers_shrink_as_written_and_stay_numbers() {
        let big: Value = serde_json::from_str("123456789012345678901234567890").unwrap_or(Value::Null);
        let vs = variants(&big);
        assert!(vs.iter().all(Value::is_number));
        assert!(
            vs.iter().any(|v| v.to_string().len() == 15),
            "half the digits removed: {vs:?}"
        );
        let vs = variants(&json!(-2.5));
        for want in [json!(0), json!(2.5), json!(-2), json!(-25)] {
            assert!(vs.contains(&want), "{want} in {vs:?}");
        }
    }

    #[test]
    fn plainer_characters_are_cheaper() {
        assert!(cost(&json!("a")) < cost(&json!("A")));
        assert!(cost(&json!("A")) < cost(&json!("é")));
        assert_eq!(
            variants(&json!("É")),
            vec![json!(""), json!("0"), json!("1"), json!("a")]
        );
        assert!(
            variants(&json!("0h")).contains(&json!("0a")),
            "same cost, earlier text"
        );
        assert!(variants(&json!("0a")).iter().all(|v| key(v) < key(&json!("0a"))));
    }

    #[test]
    fn two_string_bugs_of_the_same_types_stay_apart() {
        let k = |e: &str, a: &str| kind("normalize", &Outcome::Ok(json!(e)), &Outcome::Ok(json!(a)));
        assert_eq!(
            k("0A", "0a"),
            k("00Hello World", "00hello World"),
            "same bug, any length"
        );
        assert_ne!(k("0A", "0a"), k("Ss", "SS"), "title case vs ß: different bugs");
        let n = |e: f64, a: f64| kind("f", &Outcome::Ok(json!(e)), &Outcome::Ok(json!(a)));
        assert_ne!(n(0.5, 1.0), n(1e21, 9.9e20), "too large vs too small");
    }

    #[cfg(unix)]
    #[test]
    fn each_kind_of_disagreement_shrinks_to_its_essence() -> Result<(), String> {
        // The original measures strings and doubles numbers. The candidate has three bugs:
        // it raises on any 'z', it is off by one on strings of 6 characters or more, and it
        // returns a string instead of a number from 1000 up.
        let driver = |body: &str| -> Vec<String> {
            let py = format!(
                "import json,sys\nfor l in sys.stdin:\n r=json.loads(l); x=r['args'][0]\n {body}\n print(json.dumps(o),flush=True)"
            );
            vec!["python3".into(), "-c".into(), py]
        };
        let original = driver("o={'id':r['id'],'ok':(len(x) if isinstance(x,str) else 2*x)}");
        let candidate = driver(
            "o=({'id':r['id'],'error':'ValueError: z'} if isinstance(x,str) and 'z' in x else {'id':r['id'],'ok':(len(x)+(len(x)>=6) if isinstance(x,str) else (str(2*x) if x>=1000 else 2*x))})",
        );
        let case = |id: u64, x: Value, expect: Value| Case {
            request: Request {
                id,
                func: "f".into(),
                args: vec![x],
            },
            expect: Outcome::Ok(expect),
        };
        let cases = vec![
            case(1, json!("Hello, Zürich zoo!"), json!(18)),
            case(2, json!("abcdefghijklmnop"), json!(16)),
            case(3, json!(987_654), json!(1_975_308)),
            case(4, json!("ok"), json!(2)),
        ];
        let cfg = Config {
            original,
            candidate,
            policy: Policy::default(),
            rounds: 100,
            per_kind: 1,
            timeout: None,
        };
        let (out, rep) = shrink(&cases, &cfg)?;
        assert_eq!(rep.divergent, 3);
        assert_eq!(out.len(), 3, "{:#?}", rep.shrunk);
        assert!(rep.shrunk.iter().all(|s| s.confirmed && s.cost < s.cost_from));
        let args: Vec<Value> = out.iter().map(|c| c.request.args[0].clone()).collect();
        assert_eq!(
            args,
            vec![json!("z"), json!("000000"), json!(1000)],
            "the boundary of each bug"
        );
        assert!(out.iter().zip(1..).all(|(c, id)| c.request.id == id));
        Ok(())
    }
}
