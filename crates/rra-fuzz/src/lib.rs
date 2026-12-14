//! `rra fuzz`: grow a recorded suite automatically, for any language.
//!
//! Hand-written edge-case lists only find the traps you already know about. `rra fuzz` starts
//! from a recorded suite (seeds), mutates the arguments of real calls with a dictionary of
//! cross-language traps (Unicode whitespace, BOM, NEL, non-ASCII digits, 2^53±1, -0, huge
//! strings, type confusion, …), runs the mutants through the **original**, and keeps a mutant
//! when it makes the original do something it hadn't done before: a new *outcome signature*
//! (error class, value shape, "returned one of its inputs"…). No instrumentation is needed, so
//! it works the same for JavaScript, Go, Ruby, PHP, Python or C.
//!
//! With a candidate, each batch also runs through the port and every divergence is kept and
//! mutated further (differential fuzzing): the search concentrates where the port is wrong.

use rra_capture::{Case, Outcome, Request};
use rra_verify::{Comparator, NumericDrift, Policy};
use serde::Serialize;
use serde_json::{Map, Number, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

pub mod shrink;

/// Small, fast, deterministic PRNG (xorshift64*).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeded generator (a zero seed is replaced).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `0..n` (n > 0).
    pub fn below(&mut self, n: usize) -> usize {
        #[allow(clippy::cast_possible_truncation)]
        let r = (self.next_u64() % (n.max(1) as u64)) as usize;
        r
    }
    /// True with probability `p`.
    #[allow(clippy::cast_precision_loss)]
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

/// Strings that break ports in practice, across languages.
pub const STRING_TRAPS: &[&str] = &[
    "",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\u{0B}",
    "\u{0C}",
    "\u{A0}",
    "\u{FEFF}",
    "\u{85}",
    "\u{2028}",
    "\u{3000}",
    "\u{200B}",
    "\0",
    "é",
    "e\u{301}",
    "ß",
    "İ",
    "🦀",
    "\u{661}",
    "\u{FF11}",
    "-",
    "+",
    ".",
    "..",
    "/",
    "\\",
    "'",
    "\"",
    "`",
    "$",
    "%",
    "*",
    "?",
    "[",
    "]",
    "{",
    "}",
    "(",
    ")",
    "^",
    "~",
    "<",
    ">",
    "=",
    "|",
    "||",
    "&",
    ",",
    ":",
    ";",
    "#",
    "@",
    "_",
    "0",
    "00",
    "01",
    "9",
    "-0",
    "1e5",
    "0x1f",
    "NaN",
    "Infinity",
    "null",
    "true",
    "x",
    "X",
    "v",
    "V",
    "9007199254740991",
    "9007199254740992",
    "9007199254740993",
    "18446744073709551616",
    "99999999999999999999",
];

#[allow(clippy::unreadable_literal)]
const NUMBER_TRAPS: &[f64] = &[
    0.0,
    -0.0,
    1.0,
    -1.0,
    2.0,
    255.0,
    256.0,
    65535.0,
    65536.0,
    2147483647.0,
    2147483648.0,
    4294967295.0,
    4294967296.0,
    9007199254740991.0,
    9007199254740992.0,
    1e21,
    1e-7,
    0.1,
    0.5,
    1.5,
    -1.5,
    1e308,
    -1e308,
];

fn num(f: f64) -> Value {
    #[allow(clippy::cast_possible_truncation, clippy::float_cmp)]
    if f.fract() == 0.0 && f.abs() < 9.0e15 && !(f == 0.0 && f.is_sign_negative()) {
        return Value::from(f as i64);
    }
    Number::from_f64(f).map_or(Value::Null, Value::Number)
}

/// Values seen in the corpus, per (function, argument position), for crossover.
#[derive(Debug, Default)]
pub struct Pool {
    by_slot: HashMap<(String, usize), Vec<Value>>,
    strings: Vec<String>,
    any: Vec<Value>,
    /// Mutate values only within their JSON type (strings stay strings, integers stay
    /// integers, no `null`/`{}` substitutions): for statically typed APIs, where a bool in a
    /// string parameter is a driver error, not a behavior of the original.
    pub keep_types: bool,
}

impl Pool {
    fn add(&mut self, r: &Request) {
        for (i, a) in r.args.iter().enumerate() {
            let slot = self.by_slot.entry((r.func.clone(), i)).or_default();
            if slot.len() < 4096 {
                slot.push(a.clone());
            }
            if self.any.len() < 8192 {
                self.any.push(a.clone());
            }
            if let Value::String(s) = a {
                if self.strings.len() < 4096 && s.chars().count() < 64 {
                    self.strings.push(s.clone());
                }
            }
        }
    }
}

fn char_positions(s: &str) -> Vec<usize> {
    let mut v: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    v.push(s.len());
    v
}

/// Mutate a string with one random operator.
#[allow(clippy::many_single_char_names)]
pub fn mutate_str(s: &str, rng: &mut Rng, pool: &Pool) -> String {
    let pos = char_positions(s);
    let at = *rng.pick(&pos);
    let trap = *rng.pick(STRING_TRAPS);
    match rng.below(11) {
        0..=2 => format!("{}{trap}{}", &s[..at], &s[at..]),
        3 => {
            // replace one char
            let i = rng.below(pos.len().max(2) - 1);
            let (a, b) = (pos[i], pos.get(i + 1).copied().unwrap_or(s.len()));
            format!("{}{trap}{}", &s[..a], &s[b..])
        }
        4 => {
            // delete a range
            let i = rng.below(pos.len());
            let j = (i + 1 + rng.below(3)).min(pos.len() - 1);
            format!("{}{}", &s[..pos[i]], &s[pos[j].max(pos[i])..])
        }
        5 => s[..at].to_string(),
        6 => {
            // grow past common length limits (255, 256, 1024…)
            let target = *rng.pick(&[255usize, 256, 257, 300, 1100]);
            let unit = if s.is_empty() { "a" } else { s };
            let mut out = s.to_string();
            while out.len() < target {
                out.push_str(unit);
            }
            out
        }
        7 => {
            if rng.chance(0.5) {
                s.to_uppercase()
            } else {
                s.to_lowercase()
            }
        }
        8 => {
            // splice with another corpus string
            if pool.strings.is_empty() {
                return format!("{s}{trap}");
            }
            let o = rng.pick(&pool.strings);
            let op = char_positions(o);
            let cut = *rng.pick(&op);
            format!("{}{}", &s[..at], &o[cut..])
        }
        9 => format!("{trap}{s}{trap}"),
        _ => {
            // duplicate a slice
            let i = rng.below(pos.len());
            let j = (i + 1 + rng.below(4)).min(pos.len() - 1);
            let (a, b) = (pos[i], pos[j].max(pos[i]));
            format!("{}{}{}", &s[..b], &s[a..b], &s[b..])
        }
    }
}

fn mutate_num(n: &Number, rng: &mut Rng) -> Value {
    let f = n.as_f64().unwrap_or(0.0);
    match rng.below(6) {
        0 | 1 => num(*rng.pick(NUMBER_TRAPS)),
        2 => num(f + 1.0),
        3 => num(f - 1.0),
        4 => num(-f),
        _ => {
            // one ULP away
            let bits = f.to_bits();
            let g = f64::from_bits(if rng.chance(0.5) {
                bits.wrapping_add(1)
            } else {
                bits.wrapping_sub(1)
            });
            if g.is_finite() { num(g) } else { num(f) }
        }
    }
}

fn type_confusion(rng: &mut Rng) -> Value {
    match rng.below(6) {
        0 => Value::Null,
        1 => Value::Bool(true),
        2 => Value::from(0),
        3 => Value::from(""),
        4 => Value::Array(vec![]),
        _ => Value::Object(Map::new()),
    }
}

fn is_int(n: &Number) -> bool {
    n.is_i64() || n.is_u64()
}

/// A number mutation that stays a JSON number, and an integer if `n` is one.
fn mutate_num_typed(n: &Number, rng: &mut Rng) -> Value {
    for _ in 0..8 {
        if let Value::Number(m) = mutate_num(n, rng) {
            if !is_int(n) || is_int(&m) {
                return Value::Number(m);
            }
        }
    }
    match (n.as_i64(), n.as_u64()) {
        (Some(i), _) => Value::from(i.saturating_add(1)),
        (None, Some(u)) => Value::from(u.saturating_sub(1)),
        _ => Value::Number(n.clone()),
    }
}

/// Mutate any JSON value (recursively for arrays and objects).
pub fn mutate_value(v: &Value, rng: &mut Rng, pool: &Pool, depth: u8) -> Value {
    if !pool.keep_types && rng.chance(0.03) {
        return type_confusion(rng);
    }
    match v {
        Value::String(s) => Value::String(mutate_str(s, rng, pool)),
        Value::Number(n) if pool.keep_types => mutate_num_typed(n, rng),
        Value::Number(n) => mutate_num(n, rng),
        Value::Bool(b) if pool.keep_types => Value::Bool(!b),
        Value::Null if pool.keep_types => Value::Null,
        Value::Bool(b) => {
            if rng.chance(0.8) {
                Value::Bool(!b)
            } else {
                Value::Null
            }
        }
        Value::Null => {
            if rng.chance(0.5) {
                Value::Bool(true)
            } else {
                type_confusion(rng)
            }
        }
        Value::Array(xs) => {
            let mut xs = xs.clone();
            match rng.below(5) {
                0 if !xs.is_empty() => {
                    xs.remove(rng.below(xs.len()));
                }
                1 if !xs.is_empty() => {
                    let e = xs[rng.below(xs.len())].clone();
                    xs.insert(rng.below(xs.len() + 1), e);
                }
                2 if xs.len() > 1 => {
                    let (i, j) = (rng.below(xs.len()), rng.below(xs.len()));
                    xs.swap(i, j);
                }
                3 => xs.clear(),
                _ if !xs.is_empty() && depth < 4 => {
                    let i = rng.below(xs.len());
                    xs[i] = mutate_value(&xs[i], rng, pool, depth + 1);
                }
                _ => {}
            }
            Value::Array(xs)
        }
        Value::Object(m) => {
            let mut m = m.clone();
            let keys: Vec<String> = m.keys().cloned().collect();
            if keys.is_empty() || rng.chance(0.2) {
                return Value::Object(m);
            }
            let k = rng.pick(&keys).clone();
            if rng.chance(0.25) {
                m.remove(&k);
            } else if depth < 4 {
                let nv = mutate_value(&m[&k], rng, pool, depth + 1);
                m.insert(k, nv);
            }
            Value::Object(m)
        }
    }
}

/// Invent a call to a function no seed calls: 1–3 arguments drawn from values seen anywhere
/// in the corpus plus a few typed primitives. Fuzzing then grows from whatever sticks.
pub fn synthesize(func: &str, id: u64, rng: &mut Rng, pool: &Pool) -> Request {
    let n = 1 + rng.below(3);
    let args = (0..n)
        .map(|_| {
            if !pool.any.is_empty() && rng.chance(0.6) {
                rng.pick(&pool.any).clone()
            } else {
                match rng.below(5) {
                    0 => Value::from(*rng.pick(STRING_TRAPS)),
                    1 => num(*rng.pick(NUMBER_TRAPS)),
                    2 => Value::Bool(rng.chance(0.5)),
                    3 => Value::Null,
                    _ => Value::Object(Map::new()),
                }
            }
        })
        .collect();
    Request {
        id,
        func: func.to_string(),
        args,
    }
}

/// Mutate one request: change one argument (or cross it over from another call).
pub fn mutate_request(r: &Request, id: u64, rng: &mut Rng, pool: &Pool) -> Request {
    let mut args = r.args.clone();
    if args.is_empty() {
        return Request {
            id,
            func: r.func.clone(),
            args,
        };
    }
    let k = rng.below(args.len());
    let crossed = pool
        .by_slot
        .get(&(r.func.clone(), k))
        .filter(|v| !v.is_empty() && rng.chance(0.15));
    args[k] = match crossed {
        Some(vals) => rng.pick(vals).clone(),
        None => mutate_value(&args[k], rng, pool, 0),
    };
    if rng.chance(0.1) {
        let k2 = rng.below(args.len());
        args[k2] = mutate_value(&args[k2], rng, pool, 0);
    }
    Request {
        id,
        func: r.func.clone(),
        args,
    }
}

fn len_bucket(n: usize) -> &'static str {
    match n {
        0 => "0",
        1 => "1",
        2..=8 => "s",
        9..=64 => "m",
        _ => "L",
    }
}

/// For an HTTP error response (`{"status": 4xx/5xx, "body": "<text>"}`, what `rra http-driver`
/// returns), the first two words of the message, digits folded: "Unexpected token…" and "Bad
/// escaped character…" are different bugs although both are short strings in a 500. Anything
/// else is folded to its shape: data ("Hello World") says nothing about which bug it is.
fn http_message(v: &Value) -> String {
    let status = v.get("status").and_then(Value::as_u64).unwrap_or(0);
    let Some(body) = v.get("body").and_then(Value::as_str) else {
        return String::new();
    };
    if status < 400 {
        return String::new();
    }
    let lead: Vec<String> = body
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(2)
        .map(|w| {
            w.chars()
                .map(|c| if c.is_ascii_digit() { '#' } else { c })
                .take(24)
                .collect()
        })
        .collect();
    format!("|'{}'", lead.join(" "))
}

fn shape(v: &Value, depth: u8) -> String {
    match v {
        Value::Null => "n".into(),
        Value::Bool(b) => if *b { "t" } else { "f" }.into(),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            let mut s = String::from(if f == 0.0 {
                "0"
            } else if f < 0.0 {
                "-"
            } else {
                "+"
            });
            s.push(if f.fract() == 0.0 { 'i' } else { 'f' });
            if f.abs() > 9_007_199_254_740_991.0 {
                s.push('B');
            }
            s
        }
        Value::String(s) => format!(
            "s{}{}",
            len_bucket(s.chars().count()),
            if s.is_ascii() { "" } else { "u" }
        ),
        Value::Array(xs) => {
            if depth > 2 {
                return format!("a{}", len_bucket(xs.len()));
            }
            let inner: Vec<String> = xs.iter().take(3).map(|x| shape(x, depth + 1)).collect();
            format!("a{}[{}]", len_bucket(xs.len()), inner.join(","))
        }
        Value::Object(m) => {
            if depth > 2 {
                return "o".into();
            }
            let inner: Vec<String> = m
                .iter()
                .map(|(k, x)| format!("{k}:{}", shape(x, depth + 1)))
                .collect();
            format!("o{{{}}}", inner.join(","))
        }
    }
}

/// Error class: the first two `": "`-separated parts, with digits folded.
pub(crate) fn error_class(e: &str) -> String {
    let head: Vec<&str> = e.splitn(3, ": ").take(2).collect();
    let mut s: String = head
        .join(": ")
        .chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect();
    s.truncate(80);
    s
}

/// What kind of thing a call did, independent of the exact values.
#[must_use]
pub fn signature(r: &Request, o: &Outcome) -> String {
    match o {
        Outcome::Error(e) => format!("{}|E|{}", r.func, error_class(e)),
        Outcome::Ok(v) => {
            let echo = r
                .args
                .iter()
                .position(|a| a == v)
                .map_or(String::new(), |i| format!("|=arg{i}"));
            format!("{}|ok|{}{echo}", r.func, shape(v, 0))
        }
    }
}

/// The kind of disagreement between the original and a candidate on one call: what each did,
/// folded like [`signature`] (plus the lead words of an HTTP error message). Calls in the same
/// class are almost always the same bug.
#[must_use]
pub fn divergence_class(r: &Request, expect: &Outcome, actual: &Outcome) -> String {
    let side = |o: &Outcome| match o {
        Outcome::Error(e) => format!("E|{}", error_class(e)),
        Outcome::Ok(v) => match http_message(v) {
            m if m.is_empty() => format!("ok|{}", shape(v, 0)),
            m => format!("ok|http {}{m}", v["status"]),
        },
    };
    format!("{}|{} != {}", r.func, side(expect), side(actual))
}

/// How a fuzz run went.
#[derive(Debug, Clone, Default, Serialize)]
pub struct FuzzReport {
    /// Seed calls (from the source suite).
    pub seeds: usize,
    /// Calls generated and run through the original.
    pub generated: usize,
    /// Kept because the original did something new.
    pub novel: usize,
    /// Kept because the candidate disagreed with the original.
    pub divergent: usize,
    /// Distinct kinds of disagreement ([`divergence_class`]): roughly, distinct bugs.
    pub divergence_classes: usize,
    /// Disagreements seen but not kept: their class already had enough examples.
    pub divergent_repeats: usize,
    /// Kept at random, for breadth.
    pub sampled: usize,
    /// Calls the original driver couldn't answer (crash/exit); kept as errors.
    pub crashed: usize,
    /// Distinct outcome signatures seen.
    pub signatures: usize,
    /// Calls whose outcome changed when the final suite was re-recorded in replay order:
    /// the original has hidden state (a cache, a global, the clock…). Their recorded outcome is
    /// the one from replay order, which is what `verify` will reproduce.
    pub history_dependent: usize,
    /// Novel kept per function.
    pub novel_by_fn: BTreeMap<String, usize>,
    /// Divergent kept per function.
    pub divergent_by_fn: BTreeMap<String, usize>,
    /// Wall-clock milliseconds.
    pub elapsed_ms: u128,
}

/// Fuzz configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// How many mutated calls to run through the original.
    pub budget: usize,
    /// Calls per driver process.
    pub batch: usize,
    /// PRNG seed (runs are reproducible).
    pub seed: u64,
    /// Probability of keeping a non-novel call anyway.
    pub keep_rate: f64,
    /// Driver for the original.
    pub original: Vec<String>,
    /// Optional driver for the candidate (differential mode).
    pub candidate: Option<Vec<String>>,
    /// How to compare original vs candidate.
    pub policy: Policy,
    /// Functions to explore even though no seed calls them (calls are synthesized).
    pub extra_fns: Vec<String>,
    /// Mutate values only within their JSON type (see [`Pool::keep_types`]).
    pub keep_types: bool,
    /// Examples kept per divergence class (0 = all). One bug can disagree on most inputs;
    /// without a cap it fills the suite and the budget, and other bugs go unfound.
    pub keep_per_divergence: usize,
    /// Deadline for one candidate batch; a candidate that hangs makes `explore` fail with a
    /// `timed out` error (used to hunt mutants that loop forever).
    pub candidate_timeout: Option<std::time::Duration>,
}

fn run_resilient(
    cmd: &[String],
    reqs: &[Request],
    crashed: &mut usize,
    timeout: Option<std::time::Duration>,
) -> Result<HashMap<u64, Outcome>, String> {
    let (m, c) = rra_capture::run_driver_isolating_with(cmd, reqs, timeout).map_err(|e| e.to_string())?;
    *crashed += c.len();
    Ok(m)
}

/// Grow `seeds` into a larger suite. Returns all cases to keep (seeds first) and a report.
#[allow(clippy::too_many_lines)] // one loop: generate, run, compare, keep
pub fn explore(seeds: &[Case], cfg: &Config) -> Result<(Vec<Case>, FuzzReport), String> {
    let start = Instant::now();
    let cmp = Comparator::new(&cfg.policy)?;
    let mut rng = Rng::new(cfg.seed);
    let mut pool = Pool {
        keep_types: cfg.keep_types,
        ..Pool::default()
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut corpus: Vec<Request> = Vec::new();
    let mut hot: Vec<Request> = Vec::new(); // divergent: mutated more often
    let mut classes: HashMap<String, usize> = HashMap::new();
    for c in seeds {
        pool.add(&c.request);
        seen.insert(signature(&c.request, &c.expect));
        corpus.push(c.request.clone());
    }
    let mut out: Vec<Case> = seeds.to_vec();
    let mut rep = FuzzReport {
        seeds: seeds.len(),
        ..FuzzReport::default()
    };
    if corpus.is_empty() {
        return Ok((out, rep));
    }
    let mut next_id = seeds.iter().map(|c| c.request.id).max().unwrap_or(0) + 1;

    let seeded: HashSet<&str> = seeds.iter().map(|c| c.request.func.as_str()).collect();
    let unseeded: Vec<&String> = cfg
        .extra_fns
        .iter()
        .filter(|f| !seeded.contains(f.as_str()))
        .collect();
    let mut first = true;
    while rep.generated < cfg.budget {
        let n = cfg.batch.min(cfg.budget - rep.generated).max(1);
        // The first batch introduces unseeded functions; later batches keep a trickle of fresh
        // synthesized calls for them until fuzzing has material of its own.
        let synth_share = if unseeded.is_empty() {
            0.0
        } else if first {
            0.5
        } else {
            0.05
        };
        first = false;
        let batch: Vec<Request> = (0..n)
            .map(|_| {
                if synth_share > 0.0 && rng.chance(synth_share) {
                    let f = *rng.pick(&unseeded);
                    let r = synthesize(f, next_id, &mut rng, &pool);
                    next_id += 1;
                    return r;
                }
                let parent = if !hot.is_empty() && rng.chance(0.5) {
                    rng.pick(&hot)
                } else {
                    rng.pick(&corpus)
                };
                let r = mutate_request(parent, next_id, &mut rng, &pool);
                next_id += 1;
                r
            })
            .collect();
        rep.generated += batch.len();
        let orig = run_resilient(&cfg.original, &batch, &mut rep.crashed, None)
            .map_err(|e| format!("original: {e}"))?;
        let cand = match cfg.candidate.as_ref() {
            Some(c) => {
                let mut ignored = 0;
                Some(
                    run_resilient(c, &batch, &mut ignored, cfg.candidate_timeout)
                        .map_err(|e| format!("candidate: {e}"))?,
                )
            }
            None => None,
        };
        for r in batch {
            let Some(expect) = orig.get(&r.id).cloned() else {
                continue;
            };
            let sig = signature(&r, &expect);
            let class = cand.as_ref().and_then(|m| m.get(&r.id)).and_then(|actual| {
                (!cmp
                    .outcome(&r.func, &expect, actual, &mut NumericDrift::default())
                    .same)
                    .then(|| divergence_class(&r, &expect, actual))
            });
            let divergent = class.is_some();
            if let Some(class) = class {
                let n = classes.entry(class).or_default();
                *n += 1;
                if cfg.keep_per_divergence > 0 && *n > cfg.keep_per_divergence {
                    rep.divergent_repeats += 1;
                    seen.insert(sig);
                    continue;
                }
            }
            let novel = seen.insert(sig);
            if divergent {
                rep.divergent += 1;
                *rep.divergent_by_fn.entry(r.func.clone()).or_default() += 1;
                if hot.len() < 10_000 {
                    hot.push(r.clone());
                }
            } else if novel {
                rep.novel += 1;
                *rep.novel_by_fn.entry(r.func.clone()).or_default() += 1;
            } else if !rng.chance(cfg.keep_rate) {
                continue;
            } else {
                rep.sampled += 1;
            }
            pool.add(&r);
            corpus.push(r.clone());
            out.push(Case { request: r, expect });
        }
    }
    // Re-record the final suite in one process, in the order `verify` will replay it.
    // Fuzzing ran in many short batches; an original with hidden state can answer differently.
    let reqs: Vec<Request> = out.iter().map(|c| c.request.clone()).collect();
    let mut ignored = 0;
    let replay =
        run_resilient(&cfg.original, &reqs, &mut ignored, None).map_err(|e| format!("original: {e}"))?;
    for c in &mut out {
        if let Some(o) = replay.get(&c.request.id) {
            if *o != c.expect {
                rep.history_dependent += 1;
                c.expect = o.clone();
            }
        }
    }
    rep.signatures = seen.len();
    rep.divergence_classes = classes.len();
    rep.elapsed_ms = start.elapsed().as_millis();
    Ok((out, rep))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mutations_are_deterministic_and_valid_utf8() {
        let pool = Pool::default();
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..10_000 {
            let x = mutate_str("1.2.3-é🦀", &mut a, &pool);
            let y = mutate_str("1.2.3-é🦀", &mut b, &pool);
            assert_eq!(x, y);
        }
    }

    #[test]
    fn keep_types_never_changes_a_json_type() {
        let pool = Pool {
            keep_types: true,
            ..Pool::default()
        };
        let mut rng = Rng::new(3);
        let kind = |v: &Value| match v {
            Value::Number(n) if n.is_i64() || n.is_u64() => "int",
            Value::Number(_) => "float",
            Value::String(_) => "str",
            Value::Bool(_) => "bool",
            Value::Null => "null",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        for v in [
            json!("a/b"),
            json!(7),
            json!(-2),
            json!(0.5),
            json!(true),
            json!(null),
            json!(["x", "y"]),
        ] {
            for _ in 0..2000 {
                let m = mutate_value(&v, &mut rng, &pool, 0);
                let ok = kind(&m) == kind(&v) || (kind(&v) == "float" && kind(&m) == "int");
                assert!(ok, "{v} became {m}");
                if let (Value::Array(a), Value::Array(b)) = (&v, &m) {
                    assert!(b.iter().all(Value::is_string) || a.is_empty(), "{m}");
                }
            }
        }
    }

    #[test]
    fn signatures_fold_values_but_keep_shape() {
        let r = Request {
            id: 1,
            func: "valid".into(),
            args: vec![json!("1.2.3")],
        };
        assert_eq!(signature(&r, &Outcome::Ok(json!("1.2.3"))), "valid|ok|ss|=arg0");
        assert_eq!(signature(&r, &Outcome::Ok(json!("1.2.4"))), "valid|ok|ss");
        assert_eq!(
            signature(&r, &Outcome::Error("TypeError: Invalid Version: 12".into())),
            "valid|E|TypeError: Invalid Version"
        );
    }

    #[test]
    fn divergence_classes_keep_lead_words_and_fold_the_rest() {
        let r = Request {
            id: 1,
            func: "POST".into(),
            args: vec![json!("/posts")],
        };
        let body = |s: &str| Outcome::Ok(json!({"status": 500, "body": s}));
        let a = divergence_class(
            &r,
            &body("Unexpected token 'x', \"\\x\" is not valid JSON"),
            &body("Bad escaped character in JSON at position 2"),
        );
        let b = divergence_class(
            &r,
            &body("Unexpected token 'é', \"\\é\" is not valid JSON"),
            &body("Bad escaped character in JSON at position 17"),
        );
        let c = divergence_class(
            &r,
            &body("Unexpected end of JSON input"),
            &body("Unterminated string in JSON at position 2"),
        );
        assert_eq!(a, b, "same bug, different values");
        let data = |x: &str, y: &str| divergence_class(&r, &Outcome::Ok(json!(x)), &Outcome::Ok(json!(y)));
        assert_eq!(
            data("00Hello World", "00hello World"),
            data("Hello Wor*D", "Hello Wor*d"),
            "data strings fold to their shape, not their words"
        );
        assert_ne!(a, c, "different messages, different bugs");
    }

    #[cfg(unix)]
    #[test]
    fn one_noisy_bug_does_not_take_the_whole_budget() -> Result<(), String> {
        // The original returns the string's length. The candidate is off by one on every input
        // (bug 1, everywhere) and fails outright on strings with a 'z' (bug 2, rare).
        let driver = |body: &str| -> Vec<String> {
            let py = format!(
                "import json,sys\nfor l in sys.stdin:\n r=json.loads(l); s=str(r['args'][0])\n {body}\n print(json.dumps(o),flush=True)"
            );
            vec!["python3".into(), "-c".into(), py]
        };
        let original = driver("o={'id':r['id'],'ok':len(s)}");
        let candidate =
            driver("o={'id':r['id'],'error':'ValueError: z'} if 'z' in s else {'id':r['id'],'ok':len(s)+1}");
        let seeds: Vec<Case> = ["abc", "xyz"]
            .iter()
            .enumerate()
            .map(|(i, s)| Case {
                request: Request {
                    id: i as u64 + 1,
                    func: "len".into(),
                    args: vec![json!(s)],
                },
                expect: Outcome::Ok(json!(s.len())),
            })
            .collect();
        let cfg = |keep| Config {
            budget: 400,
            batch: 400,
            seed: 5,
            keep_rate: 0.0,
            original: original.clone(),
            candidate: Some(candidate.clone()),
            policy: Policy::default(),
            extra_fns: vec![],
            keep_types: false,
            keep_per_divergence: keep,
            candidate_timeout: None,
        };
        let (_, all) = explore(&seeds, &cfg(0))?;
        let (_, capped) = explore(&seeds, &cfg(3))?;
        assert!(
            all.divergent > 300,
            "uncapped keeps nearly every call: {}",
            all.divergent
        );
        // Off by one shows as two shapes (0 -> 1 and n -> n+1), the 'z' bug as a third.
        assert_eq!(capped.divergence_classes, 3, "every kind of disagreement found");
        assert!(
            capped.divergent <= 9,
            "at most 3 examples per kind: {}",
            capped.divergent
        );
        assert_eq!(
            capped.divergent + capped.divergent_repeats,
            all.divergent + all.divergent_repeats
        );
        Ok(())
    }
}
