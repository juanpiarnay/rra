//! Port of `classes/comparator.js`, `classes/range.js` and
//! `internal/trim-comparator-whitespace.js`.

use crate::functions::{cmp_sv, compare_sv};
use crate::js;
use crate::re::RE;
use crate::semver::{JsError, JsResult, Options, SemVer};
use regex::{Captures, Regex};

/// `class Comparator`. `semver: None` is `Comparator.ANY`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparator {
    /// Options.
    pub options: Options,
    /// `''`, `<`, `<=`, `>`, `>=`.
    pub operator: String,
    /// `None` = ANY.
    pub semver: Option<SemVer>,
    /// `operator + semver.version`, or `''` for ANY.
    pub value: String,
}

impl Comparator {
    /// `new Comparator(comp, options)`.
    pub fn new(comp: &str, options: Options) -> JsResult<Self> {
        let comp = js::split_ws(js::trim(comp)).join(" ");
        let invalid = || JsError::type_error(format!("Invalid comparator: {comp}"));
        let (op, ver): (&str, Option<&str>) = if options.loose {
            let m = RE.comparator_loose.captures(&comp).ok_or_else(invalid)?;
            (
                m.get(1).map_or("", |x| x.as_str()),
                m.get(2).map(|x| x.as_str()),
            )
        } else {
            strict_comparator(&comp).ok_or_else(invalid)?
        };
        let mut operator = op.to_string();
        if operator == "=" {
            operator.clear();
        }
        let semver = match ver {
            None | Some("") => None,
            Some(v) => Some(SemVer::parse(v, options.for_comparator_semver())?),
        };
        let value = semver
            .as_ref()
            .map_or_else(String::new, |s| format!("{operator}{}", s.version));
        Ok(Self {
            options,
            operator,
            semver,
            value,
        })
    }

    /// `test(version)` with an instance.
    pub fn test(&self, version: &SemVer) -> JsResult<bool> {
        match &self.semver {
            None => Ok(true),
            Some(s) => cmp_sv(version, &self.operator, s, self.options),
        }
    }

    /// `test(versionString)`.
    pub fn test_str(&self, version: &str) -> JsResult<bool> {
        if self.semver.is_none() {
            return Ok(true);
        }
        match SemVer::parse(version, self.options) {
            Ok(v) => self.test(&v),
            Err(_) => Ok(false),
        }
    }

    /// `intersects(comp, options)`.
    pub fn intersects(&self, comp: &Self, options: Options) -> JsResult<bool> {
        if self.operator.is_empty() {
            if self.value.is_empty() {
                return Ok(true);
            }
            return Range::new(&comp.value, options)?.test_str(&self.value);
        } else if comp.operator.is_empty() {
            if comp.value.is_empty() {
                return Ok(true);
            }
            let Some(cs) = &comp.semver else {
                return Ok(true);
            };
            return Range::new(&self.value, options)?.test(cs);
        }
        if options.include_prerelease && (self.value == "<0.0.0-0" || comp.value == "<0.0.0-0") {
            return Ok(false);
        }
        if !options.include_prerelease
            && (self.value.starts_with("<0.0.0") || comp.value.starts_with("<0.0.0"))
        {
            return Ok(false);
        }
        let (a_op, b_op) = (self.operator.as_str(), comp.operator.as_str());
        if a_op.starts_with('>') && b_op.starts_with('>') {
            return Ok(true);
        }
        if a_op.starts_with('<') && b_op.starts_with('<') {
            return Ok(true);
        }
        let (Some(a), Some(b)) = (&self.semver, &comp.semver) else {
            return Ok(false);
        };
        if a.version == b.version && a_op.contains('=') && b_op.contains('=') {
            return Ok(true);
        }
        if compare_sv(a, b, options)? < 0 && a_op.starts_with('>') && b_op.starts_with('<') {
            return Ok(true);
        }
        if compare_sv(a, b, options)? > 0 && a_op.starts_with('<') && b_op.starts_with('>') {
            return Ok(true);
        }
        Ok(false)
    }
}

/// Hand-written equivalent of the strict `COMPARATOR` regex, `^((?:<|>)?=?)\s{0,1}(FULLPLAIN)$|^$`.
/// The operator and the optional whitespace are unambiguous (FULLPLAIN can't start with `=`, `<`,
/// `>` or whitespace), so the greedy reading is the only one; `FULLPLAIN` is checked by `fast_full`.
fn strict_comparator(comp: &str) -> Option<(&str, Option<&str>)> {
    if comp.is_empty() {
        return Some(("", None));
    }
    let mut i = usize::from(comp.starts_with(['<', '>']));
    if comp[i..].starts_with('=') {
        i += 1;
    }
    let op = &comp[..i];
    let mut rest = &comp[i..];
    if let Some(c) = rest.chars().next().filter(|c| js::is_ws(*c)) {
        rest = &rest[c.len_utf8()..];
    }
    crate::semver::fast_full(rest).map(|_| (op, Some(rest)))
}

/// `class Range`.
#[derive(Debug, Clone)]
pub struct Range {
    /// Options.
    pub options: Options,
    /// Whitespace-collapsed input.
    pub raw: String,
    /// OR-ed sets of AND-ed comparators (shared: ranges are cached).
    pub set: std::rc::Rc<Vec<Vec<Comparator>>>,
}

fn is_null_set(c: &Comparator) -> bool {
    c.value == "<0.0.0-0"
}

impl Range {
    /// `new Range(rangeString, options)`.
    pub fn new(range: &str, options: Options) -> JsResult<Self> {
        let raw = js::collapse_ws(js::trim(range));
        let mut set = Vec::new();
        for part in raw.split("||") {
            let c = parse_range(js::trim(part), options)?;
            if !c.is_empty() {
                set.push(c);
            }
        }
        if set.is_empty() {
            return Err(JsError::type_error(format!("Invalid SemVer Range: {raw}")));
        }
        if set.len() > 1 {
            let first = set[0].clone();
            set.retain(|c| !is_null_set(&c[0]));
            if set.is_empty() {
                set = vec![first];
            } else if set.len() > 1
                && let Some(any) = set.iter().find(|c| c.len() == 1 && c[0].value.is_empty())
            {
                set = vec![any.clone()];
            }
        }
        Ok(Self {
            options,
            raw,
            set: std::rc::Rc::new(set),
        })
    }

    /// The `range` getter / `format()`.
    #[must_use]
    pub fn range(&self) -> String {
        self.set
            .iter()
            .map(|comps| {
                comps
                    .iter()
                    .map(|c| js::trim(&c.value).to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join("||")
    }

    /// `test(version)` with an instance.
    pub fn test(&self, version: &SemVer) -> JsResult<bool> {
        for s in self.set.iter() {
            if test_set(s, version, self.options)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `test(versionString)`.
    pub fn test_str(&self, version: &str) -> JsResult<bool> {
        if version.is_empty() {
            return Ok(false);
        }
        match SemVer::parse(version, self.options) {
            Ok(v) => self.test(&v),
            Err(_) => Ok(false),
        }
    }

    /// `test(value)` for a truthy non-string JSON value: JS throws from inside.
    pub fn test_other(&self, type_of: &str) -> JsError {
        if self.set[0].iter().any(|c| c.semver.is_some()) {
            JsError::type_error(format!(
                "Invalid version. Must be a string. Got type \"{type_of}\"."
            ))
        } else {
            JsError::type_error("Cannot read properties of undefined (reading 'length')")
        }
    }

    /// `intersects(range, options)`.
    pub fn intersects(&self, other: &Self, options: Options) -> JsResult<bool> {
        for tc in self.set.iter() {
            if !is_satisfiable(tc, options)? {
                continue;
            }
            for rc in other.set.iter() {
                if !is_satisfiable(rc, options)? {
                    continue;
                }
                let mut all = true;
                'outer: for a in tc {
                    for b in rc {
                        if !a.intersects(b, options)? {
                            all = false;
                            break 'outer;
                        }
                    }
                }
                if all {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn is_satisfiable(comparators: &[Comparator], options: Options) -> JsResult<bool> {
    let mut remaining: Vec<&Comparator> = comparators.iter().collect();
    let mut test = remaining.pop();
    let mut result = true;
    while result && !remaining.is_empty() {
        let Some(t) = test else { break };
        result = true;
        for o in &remaining {
            if !t.intersects(o, options)? {
                result = false;
                break;
            }
        }
        test = remaining.pop();
    }
    Ok(result)
}

fn test_set(set: &[Comparator], version: &SemVer, options: Options) -> JsResult<bool> {
    for c in set {
        if !c.test(version)? {
            return Ok(false);
        }
    }
    if !version.prerelease.is_empty() && !options.include_prerelease {
        for c in set {
            let Some(allowed) = &c.semver else { continue };
            if !allowed.prerelease.is_empty()
                && allowed.major == version.major
                && allowed.minor == version.minor
                && allowed.patch == version.patch
            {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    Ok(true)
}

/// JS `String.prototype.replace(re, fn)` for a non-global regex: first match only.
fn replace_first(s: &str, re: &Regex, f: impl FnOnce(&Captures<'_>) -> String) -> String {
    match re.captures(s) {
        None => s.to_string(),
        Some(c) => {
            let m = c.get(0).map_or(0..0, |m| m.range());
            format!("{}{}{}", &s[..m.start], f(&c), &s[m.end..])
        }
    }
}

fn g<'a>(c: &'a Captures<'_>, i: usize) -> Option<&'a str> {
    c.get(i).map(|m| m.as_str())
}

fn is_x(id: Option<&str>) -> bool {
    match id {
        None | Some("") => true,
        Some(s) => s.eq_ignore_ascii_case("x") || s == "*",
    }
}

/// node-semver's `internal/lrucache.js`, reproduced exactly (max 1000, `get` moves to the end).
#[derive(Default)]
struct Lru {
    map: std::collections::HashMap<String, (Vec<Comparator>, u64)>,
    order: std::collections::BTreeMap<u64, String>,
    clock: u64,
}

impl Lru {
    fn get(&mut self, key: &str) -> Option<Vec<Comparator>> {
        let (v, stamp) = self.map.get_mut(key)?;
        self.order.remove(stamp);
        self.clock += 1;
        *stamp = self.clock;
        self.order.insert(self.clock, key.to_string());
        Some(v.clone())
    }

    fn set(&mut self, key: String, value: Vec<Comparator>) {
        if let Some((_, stamp)) = self.map.remove(&key) {
            // JS: `set` on an existing key deletes it and does not re-add it.
            self.order.remove(&stamp);
            return;
        }
        if self.map.len() >= 1000
            && let Some((_, first)) = self.order.pop_first()
        {
            self.map.remove(&first);
        }
        self.clock += 1;
        self.order.insert(self.clock, key.clone());
        self.map.insert(key, (value, self.clock));
    }
}

thread_local! {
    static CACHE: std::cell::RefCell<Lru> = std::cell::RefCell::new(Lru::default());
}

/// `parseRange`, including its memoisation. The cache key only records whether `loose` and
/// `includePrerelease` are *truthy*, while comparators are built from the *value* of `loose`,
/// so results can depend on what was parsed before (e.g. `{loose: true}` then `{loose: {}}`).
/// Reproducing that is part of reproducing node-semver. Found by `rra fuzz`.
fn parse_range(range: &str, options: Options) -> JsResult<Vec<Comparator>> {
    let range = RE.build_unsafe.replace_all(range, "").into_owned();
    let flags = u8::from(options.include_prerelease) | (u8::from(options.loose) << 1);
    let key = format!("{flags}:{range}");
    if let Some(hit) = CACHE.with(|c| c.borrow_mut().get(&key)) {
        return Ok(hit);
    }
    let (result, cacheable) = parse_range_uncached(&range, options)?;
    if cacheable {
        CACHE.with(|c| c.borrow_mut().set(key, result.clone()));
    }
    Ok(result)
}

fn parse_range_uncached(range: &str, options: Options) -> JsResult<(Vec<Comparator>, bool)> {
    let loose = options.loose;
    let hr = if loose { &RE.hyphen_loose } else { &RE.hyphen };
    // Pre-filters below are necessary conditions for each regex (a literal it must contain),
    // so skipping the regex when the literal is absent can't change the result.
    let range = if range.contains('-') {
        replace_first(range, hr, |c| hyphen_replace(c, options.include_prerelease))
    } else {
        range.to_string()
    };
    let range = trim_comparator_whitespace(&range);
    let range = if range.contains('~') {
        RE.tilde_trim
            .replace_all(&range, |c: &Captures<'_>| {
                format!("{}~", g(c, 1).unwrap_or(""))
            })
            .into_owned()
    } else {
        range
    };
    let range = if range.contains('^') {
        RE.caret_trim
            .replace_all(&range, |c: &Captures<'_>| {
                format!("{}^", g(c, 1).unwrap_or(""))
            })
            .into_owned()
    } else {
        range
    };

    let joined = range
        .split(' ')
        .map(|comp| parse_comparator(comp, options))
        .collect::<Vec<_>>()
        .join(" ");
    let mut list: Vec<String> = js::split_ws(&joined)
        .into_iter()
        .map(|c| replace_gte0(c, options))
        .collect();
    if loose {
        list.retain(|c| RE.comparator_loose.is_match(c));
    }

    // JS builds every Comparator first (so a later invalid one still throws), then scans.
    let comparators = list
        .iter()
        .map(|c| Comparator::new(c, options))
        .collect::<JsResult<Vec<_>>>()?;
    let mut out: Vec<Comparator> = Vec::new();
    for comp in comparators {
        if is_null_set(&comp) {
            return Ok((vec![comp], false)); // JS returns early: the null set is never cached
        }
        if let Some(existing) = out.iter_mut().find(|e| e.value == comp.value) {
            *existing = comp;
        } else {
            out.push(comp);
        }
    }
    if out.len() > 1 {
        out.retain(|c| !c.value.is_empty());
    }
    Ok((out, true))
}

fn parse_comparator(comp: &str, options: Options) -> String {
    let comp = if comp.contains('+') {
        RE.build.replace(comp, "").into_owned()
    } else {
        comp.to_string()
    };
    let comp = replace_carets(&comp, options);
    let comp = replace_tildes(&comp, options);
    let comp = replace_xranges(&comp, options);
    replace_stars(&comp)
}

fn replace_tildes(comp: &str, options: Options) -> String {
    js::split_ws(js::trim(comp))
        .into_iter()
        .map(|c| replace_tilde(c, options))
        .collect::<Vec<_>>()
        .join(" ")
}

fn replace_tilde(comp: &str, options: Options) -> String {
    if !comp.starts_with('~') {
        return comp.to_string(); // TILDE is anchored on a leading `~`
    }
    let r = if options.loose {
        &RE.tilde_loose
    } else {
        &RE.tilde
    };
    let z = if options.include_prerelease { "-0" } else { "" };
    replace_first(comp, r, |c| {
        let (mj, mn, p, pr) = (g(c, 1), g(c, 2), g(c, 3), g(c, 4));
        let (big, small, patch) = (mj.unwrap_or(""), mn.unwrap_or(""), p.unwrap_or(""));
        if is_x(mj) {
            String::new()
        } else if is_x(mn) {
            format!(">={big}.0.0{z} <{}.0.0-0", js::add_one(big))
        } else if is_x(p) {
            format!(">={big}.{small}.0{z} <{big}.{}.0-0", js::add_one(small))
        } else if let Some(pr) = pr.filter(|s| !s.is_empty()) {
            format!(
                ">={big}.{small}.{patch}-{pr} <{big}.{}.0-0",
                js::add_one(small)
            )
        } else {
            format!(">={big}.{small}.{patch} <{big}.{}.0-0", js::add_one(small))
        }
    })
}

fn replace_carets(comp: &str, options: Options) -> String {
    js::split_ws(js::trim(comp))
        .into_iter()
        .map(|c| replace_caret(c, options))
        .collect::<Vec<_>>()
        .join(" ")
}

fn replace_caret(comp: &str, options: Options) -> String {
    if !comp.starts_with('^') {
        return comp.to_string(); // CARET is anchored on a leading `^`
    }
    let r = if options.loose {
        &RE.caret_loose
    } else {
        &RE.caret
    };
    let z = if options.include_prerelease { "-0" } else { "" };
    replace_first(comp, r, |c| {
        let (mj, mn, p, pr) = (g(c, 1), g(c, 2), g(c, 3), g(c, 4));
        let (big, small, patch) = (mj.unwrap_or(""), mn.unwrap_or(""), p.unwrap_or(""));
        let pr = pr.filter(|s| !s.is_empty());
        if is_x(mj) {
            String::new()
        } else if is_x(mn) {
            format!(">={big}.0.0{z} <{}.0.0-0", js::add_one(big))
        } else if is_x(p) {
            if big == "0" {
                format!(">={big}.{small}.0{z} <{big}.{}.0-0", js::add_one(small))
            } else {
                format!(">={big}.{small}.0{z} <{}.0.0-0", js::add_one(big))
            }
        } else {
            let lower = match pr {
                Some(pr) => format!(">={big}.{small}.{patch}-{pr}"),
                None => format!(">={big}.{small}.{patch}"),
            };
            let upper = if big == "0" {
                if small == "0" {
                    format!("<{big}.{small}.{}-0", js::add_one(patch))
                } else {
                    format!("<{big}.{}.0-0", js::add_one(small))
                }
            } else {
                format!("<{}.0.0-0", js::add_one(big))
            };
            format!("{lower} {upper}")
        }
    })
}

fn replace_xranges(comp: &str, options: Options) -> String {
    js::split_ws(comp)
        .into_iter()
        .map(|c| replace_xrange(c, options))
        .collect::<Vec<_>>()
        .join(" ")
}

fn replace_xrange(comp: &str, options: Options) -> String {
    let comp = js::trim(comp);
    let r = if options.loose {
        &RE.xrange_loose
    } else {
        &RE.xrange
    };
    replace_first(comp, r, |c| {
        let full = g(c, 0).unwrap_or("").to_string();
        let mut gtlt = g(c, 1).unwrap_or("").to_string();
        let (mj, mn, p) = (g(c, 2), g(c, 3), g(c, 4));
        let invalid_order =
            (is_x(mj) && !is_x(mn)) || (is_x(mn) && p.is_some_and(|s| !s.is_empty()) && !is_x(p));
        if invalid_order {
            return comp.to_string();
        }
        let xmaj = is_x(mj);
        let xmin = xmaj || is_x(mn);
        let xpat = xmin || is_x(p);
        let any_x = xpat;
        if gtlt == "=" && any_x {
            gtlt.clear();
        }
        let mut pr = if options.include_prerelease { "-0" } else { "" };
        let mut big = mj.unwrap_or("").to_string();
        let mut small = mn.unwrap_or("").to_string();
        let mut patch;
        if xmaj {
            if gtlt == ">" || gtlt == "<" {
                "<0.0.0-0".to_string()
            } else {
                "*".to_string()
            }
        } else if !gtlt.is_empty() && any_x {
            if xmin {
                small = "0".into();
            }
            patch = "0".to_string();
            if gtlt == ">" {
                gtlt = ">=".into();
                if xmin {
                    big = js::add_one(&big);
                    small = "0".into();
                } else {
                    small = js::add_one(&small);
                }
                patch = "0".into();
            } else if gtlt == "<=" {
                gtlt = "<".into();
                if xmin {
                    big = js::add_one(&big);
                } else {
                    small = js::add_one(&small);
                }
            }
            if gtlt == "<" {
                pr = "-0";
            }
            format!("{gtlt}{big}.{small}.{patch}{pr}")
        } else if xmin {
            format!(">={big}.0.0{pr} <{}.0.0-0", js::add_one(&big))
        } else if xpat {
            format!(">={big}.{small}.0{pr} <{big}.{}.0-0", js::add_one(&small))
        } else {
            full
        }
    })
}

fn replace_stars(comp: &str) -> String {
    let comp = js::trim(comp);
    if !comp.contains('*') {
        return comp.to_string();
    }
    RE.star.replace(comp, "").into_owned()
}

fn replace_gte0(comp: &str, options: Options) -> String {
    let comp = js::trim(comp);
    if !comp.contains(">=") {
        return comp.to_string();
    }
    let r = if options.include_prerelease {
        &RE.gte0_pre
    } else {
        &RE.gte0
    };
    r.replace(comp, "").into_owned()
}

fn hyphen_replace(c: &Captures<'_>, inc_pr: bool) -> String {
    let z = if inc_pr { "-0" } else { "" };
    let (from, fmj, fmn, fp, fpr) = (g(c, 1).unwrap_or(""), g(c, 2), g(c, 3), g(c, 4), g(c, 5));
    let (to, tmj, tmn, tp, tpr) = (g(c, 7).unwrap_or(""), g(c, 8), g(c, 9), g(c, 10), g(c, 11));
    let from = if is_x(fmj) {
        String::new()
    } else if is_x(fmn) {
        format!(">={}.0.0{z}", fmj.unwrap_or(""))
    } else if is_x(fp) {
        format!(">={}.{}.0{z}", fmj.unwrap_or(""), fmn.unwrap_or(""))
    } else if fpr.is_some_and(|s| !s.is_empty()) {
        format!(">={from}")
    } else {
        format!(">={from}{z}")
    };
    let to = if is_x(tmj) {
        String::new()
    } else if is_x(tmn) {
        format!("<{}.0.0-0", js::add_one(tmj.unwrap_or("")))
    } else if is_x(tp) {
        format!(
            "<{}.{}.0-0",
            tmj.unwrap_or(""),
            js::add_one(tmn.unwrap_or(""))
        )
    } else if let Some(tpr) = tpr.filter(|s| !s.is_empty()) {
        format!(
            "<={}.{}.{}-{tpr}",
            tmj.unwrap_or(""),
            tmn.unwrap_or(""),
            tp.unwrap_or("")
        )
    } else if inc_pr {
        format!(
            "<{}.{}.{}-0",
            tmj.unwrap_or(""),
            tmn.unwrap_or(""),
            js::add_one(tp.unwrap_or(""))
        )
    } else {
        format!("<={to}")
    };
    js::trim(&format!("{from} {to}")).to_string()
}

// ---------- internal/trim-comparator-whitespace.js ----------

const MAX_LENGTH: usize = 256;
const MAX_SAFE_BUILD_LENGTH: usize = MAX_LENGTH - 6;

struct Scan<'a>(&'a [char]);

impl Scan<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.0.get(i).copied()
    }
    fn ws(&self, i: usize) -> bool {
        self.at(i).is_some_and(js::is_ws)
    }
    fn digit(&self, i: usize) -> bool {
        self.at(i).is_some_and(|c| c.is_ascii_digit())
    }
    fn letter(&self, i: usize) -> bool {
        self.at(i).is_some_and(|c| c.is_ascii_alphabetic())
    }
    fn ident_char(&self, i: usize) -> bool {
        self.digit(i) || self.letter(i) || self.at(i) == Some('-')
    }
    fn version_prefix(&self, i: usize) -> bool {
        matches!(self.at(i), Some('v' | '=')) || self.ws(i)
    }
    fn version_start(&self, i: usize) -> bool {
        self.digit(i) || matches!(self.at(i), Some('x' | 'X' | '*'))
    }
    fn digits_end(&self, start: usize, limit: usize) -> usize {
        if !self.digit(start) {
            return start;
        }
        let mut end = start + 1;
        while self.digit(end) {
            end += 1;
        }
        end.min(start + limit)
    }
    fn number_end(&self, start: usize, loose: bool) -> usize {
        if !loose && self.at(start) == Some('0') {
            return start + 1;
        }
        self.digits_end(start, if loose { MAX_LENGTH } else { MAX_LENGTH + 1 })
    }
    fn pre_ident_end(&self, start: usize, loose: bool) -> usize {
        let de = self.digits_end(start, MAX_LENGTH);
        if self.letter(de) || self.at(de) == Some('-') {
            let mut end = de + 1;
            let limit = end + MAX_SAFE_BUILD_LENGTH;
            while end < limit && self.ident_char(end) {
                end += 1;
            }
            return end;
        }
        self.number_end(start, loose)
    }
    fn pre_end(&self, start: usize, loose: bool) -> usize {
        let hyphen = self.at(start) == Some('-');
        if !loose && !hyphen {
            return start;
        }
        let is = start + usize::from(hyphen);
        let mut end = self.pre_ident_end(is, loose);
        if end == is {
            if !loose || !hyphen {
                return start;
            }
            end = self.pre_ident_end(start, loose);
        }
        while self.at(end) == Some('.') {
            let next = self.pre_ident_end(end + 1, loose);
            if next == end + 1 {
                break;
            }
            end = next;
        }
        end
    }
    fn build_ident_end(&self, start: usize) -> usize {
        let mut end = start;
        while end - start < MAX_SAFE_BUILD_LENGTH && self.ident_char(end) {
            end += 1;
        }
        end
    }
    fn build_end(&self, start: usize) -> usize {
        if self.at(start) != Some('+') {
            return start;
        }
        let mut end = self.build_ident_end(start + 1);
        if end == start + 1 {
            return start;
        }
        while self.at(end) == Some('.') {
            let next = self.build_ident_end(end + 1);
            if next == end + 1 {
                break;
            }
            end = next;
        }
        end
    }
    fn loose_full_end(&self, start: usize) -> usize {
        let mut end = start;
        for component in 0..3 {
            let next = self.number_end(end, true);
            if next == end {
                return start;
            }
            end = next;
            if component < 2 {
                if self.at(end) != Some('.') {
                    return start;
                }
                end += 1;
            }
        }
        let pe = self.pre_end(end, true);
        self.build_end(pe)
    }
    fn partial_component_end(&self, start: usize) -> usize {
        if self.digit(start) {
            return self.number_end(start, false);
        }
        if self.version_start(start) {
            start + 1
        } else {
            start
        }
    }
    fn partial_end(&self, start: usize) -> usize {
        let mut end = self.partial_component_end(start);
        for _ in 0..2 {
            if self.at(end) != Some('.') {
                return end;
            }
            let next = self.partial_component_end(end + 1);
            if next == end + 1 {
                return end;
            }
            end = next;
        }
        let pe = self.pre_end(end, false);
        self.build_end(pe)
    }
    fn version_end(&self, start: usize) -> usize {
        let f = self.loose_full_end(start);
        if f == start {
            self.partial_end(start)
        } else {
            f
        }
    }
    fn removable_ws(&self, match_start: usize) -> Option<usize> {
        let mut p = match_start;
        if self.ws(p) {
            p += 1;
        }
        if matches!(self.at(p), Some('<' | '>')) {
            p += 1;
        }
        if self.at(p) == Some('=') {
            p += 1;
        }
        self.ws(p).then_some(p)
    }
}

fn trim_comparator_whitespace(range: &str) -> String {
    let chars: Vec<char> = range.chars().collect();
    let s = Scan(&chars);
    let mut result = String::new();
    let mut copy_from = 0;
    let mut cursor = 0;
    while cursor < chars.len() {
        let match_start = cursor;
        if matches!(s.at(cursor), Some('<' | '>')) {
            cursor += 1;
        } else if !s.version_prefix(cursor) && !s.version_start(cursor) {
            cursor += 1;
            continue;
        }
        while cursor < chars.len() && s.version_prefix(cursor) {
            cursor += 1;
        }
        if !s.version_start(cursor) {
            continue;
        }
        if let Some(wp) = s.removable_ws(match_start) {
            result.extend(&chars[copy_from..wp]);
            copy_from = wp + 1;
        }
        cursor = s.version_end(cursor);
    }
    result.extend(&chars[copy_from.min(chars.len())..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_comparator_matches_regex() {
        let alphabet: Vec<char> = "0123456789..-+v<>=x \u{a0}".chars().collect();
        let mut seed: u64 = 0xc0ffee;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..300_000 {
            #[allow(clippy::cast_possible_truncation)]
            let len = (next() % 14) as usize;
            #[allow(clippy::cast_possible_truncation)]
            let s: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            let via_regex = RE.comparator.captures(&s).map(|m| {
                (
                    m.get(1).map_or("", |x| x.as_str()),
                    m.get(2).map(|x| x.as_str()),
                )
            });
            assert_eq!(strict_comparator(&s), via_regex, "input {s:?}");
        }
    }

    #[test]
    fn trims_like_js() {
        assert_eq!(trim_comparator_whitespace("> 1.2.3 < 2"), ">1.2.3 <2");
        assert_eq!(trim_comparator_whitespace("> invalid"), "> invalid");
    }

    #[test]
    fn basic_ranges() -> JsResult<()> {
        let o = Options::default();
        assert_eq!(Range::new("1.0.0 - 2.0.0", o)?.range(), ">=1.0.0 <=2.0.0");
        assert_eq!(Range::new("^1.2.3", o)?.range(), ">=1.2.3 <2.0.0-0");
        assert_eq!(
            Range::new(">=1.2.x || <0.1", o)?.range(),
            ">=1.2.0||<0.1.0-0"
        );
        assert_eq!(Range::new("||", o)?.range(), "");
        assert!(Range::new("1.2.3", o)?.test_str("1.2.3")?);
        Ok(())
    }
}
