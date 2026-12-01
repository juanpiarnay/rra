//! Port of `functions/*.js` and `ranges/*.js`, exposed as JSON-in / JSON-out
//! calls so the same driver protocol works for the original and the port.

use crate::js;
use crate::range::{Comparator, Range};
use crate::re::RE;
use crate::semver::{Ident, JsError, JsResult, Options, SemVer};
use serde_json::Value;

/// `compare(a, b, options)` on instances (re-parsing when options differ, like JS).
pub fn compare_sv(a: &SemVer, b: &SemVer, options: Options) -> JsResult<i32> {
    let a = a.coerce_to(options)?;
    let b = b.coerce_to(options)?;
    Ok(a.compare(&b))
}

/// `cmp(a, op, b, options)` on instances.
pub fn cmp_sv(a: &SemVer, op: &str, b: &SemVer, options: Options) -> JsResult<bool> {
    Ok(match op {
        "===" => a.version == b.version,
        "!==" => a.version != b.version,
        "" | "=" | "==" => compare_sv(a, b, options)? == 0,
        "!=" => compare_sv(a, b, options)? != 0,
        ">" => compare_sv(a, b, options)? > 0,
        ">=" => compare_sv(a, b, options)? >= 0,
        "<" => compare_sv(a, b, options)? < 0,
        "<=" => compare_sv(a, b, options)? <= 0,
        _ => return Err(JsError::type_error(format!("Invalid operator: {op}"))),
    })
}

type Args<'a> = &'a [Value];

/// The error JS throws for `x.prop(...)` when `x` isn't the expected type.
fn prop_error(v: Option<&Value>, prop: &str, var: &str) -> JsError {
    match v {
        None => JsError::type_error(format!("Cannot read properties of undefined (reading '{prop}')")),
        Some(Value::Null) => JsError::type_error(format!("Cannot read properties of null (reading '{prop}')")),
        Some(_) => JsError::type_error(format!("{var}.{prop} is not a function")),
    }
}

/// `String(value)` / template-literal conversion.
fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => js::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(xs)) => xs
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_string(Some(x)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

fn arg(a: Args<'_>, i: usize) -> Option<&Value> {
    a.get(i)
}

fn opts(a: Args<'_>, i: usize) -> Options {
    Options::from_json(arg(a, i))
}

fn sv(a: Args<'_>, i: usize, o: Options) -> JsResult<SemVer> {
    SemVer::from_json(arg(a, i), o)
}

fn range_from_json(v: Option<&Value>, o: Options) -> JsResult<Range> {
    match v {
        Some(Value::String(s)) => Range::new(s, o),
        Some(Value::Null) => Err(JsError::type_error(
            "Cannot read properties of null (reading 'trim')",
        )),
        None => Err(JsError::type_error(
            "Cannot read properties of undefined (reading 'trim')",
        )),
        Some(_) => Err(JsError::type_error("range.trim is not a function")),
    }
}

fn compare(a: Args<'_>, x: usize, y: usize, loose: Options) -> JsResult<i32> {
    let va = sv(a, x, loose)?;
    let vb = sv(a, y, loose)?;
    Ok(va.compare(&vb))
}

fn compare_build(va: &SemVer, vb: &SemVer) -> i32 {
    let c = va.compare(vb);
    if c != 0 { c } else { va.compare_build(vb) }
}

/// `Range.test(value)` for any JSON value.
fn range_test(r: &Range, v: Option<&Value>) -> JsResult<bool> {
    match v {
        Some(Value::String(s)) => r.test_str(s),
        other if !js::truthy(other) => Ok(false),
        other => Err(r.test_other(js::type_of(other))),
    }
}

fn coerce(a: Args<'_>) -> Value {
    let version = match arg(a, 0) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => js::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        _ => return Value::Null,
    };
    let raw = arg(a, 1);
    let (rtl, inc_pre) = match raw {
        Some(Value::Object(m)) => (
            js::truthy(m.get("rtl")),
            js::truthy(m.get("includePrerelease")),
        ),
        _ => (false, false),
    };
    let re = if inc_pre { &RE.coerce_full } else { &RE.coerce };
    let found = if rtl {
        // Right-most coercible string that doesn't share a terminus with a more left-ward one.
        let mut best: Option<regex::Captures<'_>> = None;
        let mut last = 0;
        while last <= version.len() {
            let Some(next) = re.captures_at(&version, last) else {
                break;
            };
            let end = |c: &regex::Captures<'_>| c.get(0).map_or(0, |m| m.end());
            if best.as_ref().is_some_and(|b| end(b) == version.len()) {
                break;
            }
            if best.as_ref().is_none_or(|b| end(&next) != end(b)) {
                last = next.get(0).map_or(0, |m| m.start())
                    + next.get(1).map_or(0, |m| m.len())
                    + next.get(2).map_or(0, |m| m.len());
                best = Some(next);
            } else {
                last = next.get(0).map_or(0, |m| m.start())
                    + next.get(1).map_or(0, |m| m.len())
                    + next.get(2).map_or(0, |m| m.len());
            }
        }
        best
    } else {
        re.captures(&version)
    };
    let Some(m) = found else { return Value::Null };
    let gs = |i: usize| m.get(i).map(|x| x.as_str()).filter(|s| !s.is_empty());
    let pre = if inc_pre {
        gs(5).map(|p| format!("-{p}")).unwrap_or_default()
    } else {
        String::new()
    };
    let build = if inc_pre {
        gs(6).map(|b| format!("+{b}")).unwrap_or_default()
    } else {
        String::new()
    };
    let s = format!(
        "{}.{}.{}{pre}{build}",
        gs(2).unwrap_or(""),
        gs(3).unwrap_or("0"),
        gs(4).unwrap_or("0")
    );
    SemVer::parse(&s, Options::from_json(raw)).map_or(Value::Null, |v| Value::from(v.version))
}

fn diff(a: Args<'_>) -> JsResult<Value> {
    let v1 = sv(a, 0, Options::default())?;
    let v2 = sv(a, 1, Options::default())?;
    let c = v1.compare(&v2);
    if c == 0 {
        return Ok(Value::Null);
    }
    let (high, low) = if c > 0 { (&v1, &v2) } else { (&v2, &v1) };
    let high_pre = !high.prerelease.is_empty();
    let low_pre = !low.prerelease.is_empty();
    if low_pre && !high_pre {
        if low.patch == 0 && low.minor == 0 {
            return Ok("major".into());
        }
        if low.compare_main(high) == 0 {
            if low.minor != 0 && low.patch == 0 {
                return Ok("minor".into());
            }
            return Ok("patch".into());
        }
    }
    let prefix = if high_pre { "pre" } else { "" };
    if v1.major != v2.major {
        return Ok(format!("{prefix}major").into());
    }
    if v1.minor != v2.minor {
        return Ok(format!("{prefix}minor").into());
    }
    if v1.patch != v2.patch {
        return Ok(format!("{prefix}patch").into());
    }
    Ok("prerelease".into())
}

fn inc(a: Args<'_>) -> Value {
    let (o, id, base) = match arg(a, 2) {
        Some(Value::String(_)) => (None, arg(a, 2), arg(a, 3)),
        _ => (arg(a, 2), arg(a, 3), arg(a, 4)),
    };
    let Some(Value::String(release)) = arg(a, 1) else {
        return Value::Null;
    };
    let Ok(mut v) = SemVer::from_json(arg(a, 0), Options::from_json(o)) else {
        return Value::Null;
    };
    match v.inc(release, id, base) {
        Ok(()) => Value::from(v.version),
        Err(_) => Value::Null,
    }
}

fn truncate(a: Args<'_>) -> Value {
    const TYPES: [&str; 7] = [
        "major",
        "premajor",
        "minor",
        "preminor",
        "patch",
        "prepatch",
        "prerelease",
    ];
    let Some(Value::String(t)) = arg(a, 1) else {
        return Value::Null;
    };
    if !TYPES.contains(&t.as_str()) {
        return Value::Null;
    }
    let Ok(mut v) = sv(a, 0, opts(a, 2)) else {
        return Value::Null;
    };
    if t.starts_with("pre") {
        return Value::from(v.version);
    }
    v.prerelease.clear();
    match t.as_str() {
        "major" => {
            v.minor = 0;
            v.patch = 0;
        }
        "minor" => v.patch = 0,
        _ => {}
    }
    Value::from(v.format())
}

fn satisfying(a: Args<'_>, want: i32) -> JsResult<Value> {
    let o = opts(a, 2);
    let Ok(r) = range_from_json(arg(a, 1), o) else {
        return Ok(Value::Null);
    };
    let Some(Value::Array(list)) = arg(a, 0) else {
        return Err(prop_error(arg(a, 0), "forEach", "versions"));
    };
    let mut best: Option<(String, SemVer)> = None;
    for v in list {
        if range_test(&r, Some(v))? {
            let Value::String(s) = v else { continue };
            let replace = match &best {
                None => true,
                Some((_, bsv)) => bsv.compare_str(s)? == want,
            };
            if replace {
                best = Some((s.clone(), SemVer::parse(s, o)?));
            }
        }
    }
    Ok(best.map_or(Value::Null, |(s, _)| Value::from(s)))
}

fn min_version(a: Args<'_>) -> JsResult<Value> {
    let r = range_from_json(arg(a, 0), opts(a, 1))?;
    let zero = SemVer::parse("0.0.0", Options::default())?;
    if r.test(&zero)? {
        return Ok(Value::from(zero.version));
    }
    let zero_pre = SemVer::parse("0.0.0-0", Options::default())?;
    if r.test(&zero_pre)? {
        return Ok(Value::from(zero_pre.version));
    }
    let mut minver: Option<SemVer> = None;
    for comparators in r.set.iter() {
        let mut set_min: Option<SemVer> = None;
        for c in comparators {
            let Some(cs) = &c.semver else {
                return Err(JsError::type_error(
                    "Invalid version. Must be a string. Got type \"undefined\".",
                ));
            };
            let mut compver = SemVer::parse(&cs.version, Options::default())?;
            match c.operator.as_str() {
                ">" | "" | ">=" => {
                    if c.operator == ">" {
                        if compver.prerelease.is_empty() {
                            compver.patch += 1;
                        } else {
                            compver.prerelease.push(Ident::Num(0));
                        }
                        compver.raw = compver.format();
                    }
                    let better = match &set_min {
                        None => true,
                        Some(m) => compare_sv(&compver, m, Options::default())? > 0,
                    };
                    if better {
                        set_min = Some(compver);
                    }
                }
                "<" | "<=" => {}
                op => return Err(JsError::error(format!("Unexpected operation: {op}"))),
            }
        }
        if let Some(sm) = set_min {
            let better = match &minver {
                None => true,
                Some(m) => compare_sv(m, &sm, Options::default())? > 0,
            };
            if better {
                minver = Some(sm);
            }
        }
    }
    if let Some(m) = minver
        && r.test(&m)?
    {
        return Ok(Value::from(m.version));
    }
    Ok(Value::Null)
}

fn outside(a: Args<'_>, hilo: Option<&Value>, oi: usize) -> JsResult<Value> {
    let o = opts(a, oi);
    let version = sv(a, 0, o)?;
    let range = range_from_json(arg(a, 1), o)?;
    let gt = |x: &SemVer, y: &SemVer, o| compare_sv(x, y, o).map(|c| c > 0);
    let lt = |x: &SemVer, y: &SemVer, o| compare_sv(x, y, o).map(|c| c < 0);
    let gte = |x: &SemVer, y: &SemVer, o| compare_sv(x, y, o).map(|c| c >= 0);
    let lte = |x: &SemVer, y: &SemVer, o| compare_sv(x, y, o).map(|c| c <= 0);
    type F = fn(&SemVer, &SemVer, Options) -> JsResult<bool>;
    let (gtfn, ltefn, ltfn, comp, ecomp): (F, F, F, &str, &str) = match hilo {
        Some(Value::String(h)) if h == ">" => (gt, lte, lt, ">", ">="),
        Some(Value::String(h)) if h == "<" => (lt, gte, gt, "<", "<="),
        _ => {
            return Err(JsError::type_error(
                "Must provide a hilo val of \"<\" or \">\"",
            ));
        }
    };
    if range.test(&version)? {
        return Ok(Value::Bool(false));
    }
    for comparators in range.set.iter() {
        let mut high: Option<Comparator> = None;
        let mut low: Option<Comparator> = None;
        for c in comparators {
            let c = if c.semver.is_none() {
                Comparator::new(">=0.0.0", Options::default())?
            } else {
                c.clone()
            };
            let h = high.get_or_insert_with(|| c.clone()).clone();
            let l = low.get_or_insert_with(|| c.clone()).clone();
            let (Some(cs), Some(hs), Some(ls)) = (&c.semver, &h.semver, &l.semver) else {
                continue;
            };
            if gtfn(cs, hs, o)? {
                high = Some(c);
            } else if ltfn(cs, ls, o)? {
                low = Some(c);
            }
        }
        let (Some(high), Some(low)) = (high, low) else {
            continue;
        };
        if high.operator == comp || high.operator == ecomp {
            return Ok(Value::Bool(false));
        }
        let Some(ls) = &low.semver else { continue };
        if ((low.operator.is_empty() || low.operator == comp)
            && ltefn(&version, ls, Options::default())?)
            || (low.operator == ecomp && ltfn(&version, ls, Options::default())?)
        {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn sort(a: Args<'_>, reverse: bool) -> JsResult<Value> {
    let Some(Value::Array(list)) = arg(a, 0) else {
        return Err(prop_error(arg(a, 0), "sort", "list"));
    };
    let o = opts(a, 1);
    if list.len() < 2 {
        return Ok(Value::Array(list.clone()));
    }
    // V8's TimSort calls compareFn(a[1], a[0]) first and then meets each new element as the
    // first argument; that decides which invalid version is reported.
    let mut order: Vec<usize> = (0..list.len()).collect();
    if !reverse {
        order.swap(0, 1);
    }
    let mut parsed: Vec<Option<SemVer>> = vec![None; list.len()];
    for i in order {
        parsed[i] = Some(SemVer::from_json(Some(&list[i]), o)?);
    }
    let parsed: Vec<SemVer> = parsed.into_iter().flatten().collect();
    let mut idx: Vec<usize> = (0..list.len()).collect();
    idx.sort_by(|&x, &y| {
        let c = if reverse {
            compare_build(&parsed[y], &parsed[x])
        } else {
            compare_build(&parsed[x], &parsed[y])
        };
        c.cmp(&0)
    });
    Ok(Value::Array(
        idx.into_iter().map(|i| list[i].clone()).collect(),
    ))
}

fn cmp_json(a: Args<'_>) -> JsResult<Value> {
    let op = match arg(a, 1) {
        Some(Value::String(s)) => s.as_str(),
        other => {
            return Err(JsError::type_error(format!("Invalid operator: {}", js_string(other))));
        }
    };
    let o = opts(a, 3);
    let r = match op {
        "===" | "!==" => {
            let eq = arg(a, 0) == arg(a, 2) && matches!(arg(a, 0), Some(Value::String(_)));
            if op == "===" { eq } else { !eq }
        }
        "" | "=" | "==" => compare(a, 0, 2, o)? == 0,
        "!=" => compare(a, 0, 2, o)? != 0,
        ">" => compare(a, 0, 2, o)? > 0,
        ">=" => compare(a, 0, 2, o)? >= 0,
        "<" => compare(a, 0, 2, o)? < 0,
        "<=" => compare(a, 0, 2, o)? <= 0,
        _ => return Err(JsError::type_error(format!("Invalid operator: {op}"))),
    };
    Ok(Value::Bool(r))
}

/// Call the node-semver function `name` with JSON `args`, as the JS driver would.
pub fn call(name: &str, a: Args<'_>) -> JsResult<Value> {
    let b = Value::Bool;
    Ok(match name {
        "valid" => sv(a, 0, opts(a, 1)).map_or(Value::Null, |v| Value::from(v.version)),
        // parse(version, options, throwErrors = false)
        "parse" => match sv(a, 0, opts(a, 1)) {
            Ok(v) => Value::from(v.version),
            Err(e) if js::truthy(arg(a, 2)) => return Err(e),
            Err(_) => Value::Null,
        },
        "clean" => {
            let Some(Value::String(s)) = arg(a, 0) else {
                return Err(prop_error(arg(a, 0), "trim", "version"));
            };
            let s = js::trim(s).trim_start_matches(['=', 'v']);
            SemVer::parse(s, opts(a, 1)).map_or(Value::Null, |v| Value::from(v.version))
        }
        "inc" => inc(a),
        "diff" => diff(a)?,
        "major" => Value::from(sv(a, 0, opts(a, 1))?.major),
        "minor" => Value::from(sv(a, 0, opts(a, 1))?.minor),
        "patch" => Value::from(sv(a, 0, opts(a, 1))?.patch),
        "prerelease" => match sv(a, 0, opts(a, 1)) {
            Ok(v) if !v.prerelease.is_empty() => {
                Value::Array(v.prerelease.iter().map(Ident::to_json).collect())
            }
            _ => Value::Null,
        },
        "compare" => Value::from(compare(a, 0, 1, opts(a, 2))?),
        "rcompare" => Value::from(compare(a, 1, 0, opts(a, 2))?),
        "compareLoose" => Value::from(compare(a, 0, 1, Options::LOOSE)?),
        "compareBuild" => {
            let o = opts(a, 2);
            let (x, y) = (sv(a, 0, o)?, sv(a, 1, o)?);
            Value::from(compare_build(&x, &y))
        }
        "gt" => b(compare(a, 0, 1, opts(a, 2))? > 0),
        "lt" => b(compare(a, 0, 1, opts(a, 2))? < 0),
        "eq" => b(compare(a, 0, 1, opts(a, 2))? == 0),
        "neq" => b(compare(a, 0, 1, opts(a, 2))? != 0),
        "gte" => b(compare(a, 0, 1, opts(a, 2))? >= 0),
        "lte" => b(compare(a, 0, 1, opts(a, 2))? <= 0),
        "cmp" => cmp_json(a)?,
        "coerce" => coerce(a),
        "truncate" => truncate(a),
        "sort" => sort(a, false)?,
        "rsort" => sort(a, true)?,
        "satisfies" => match range_from_json(arg(a, 1), opts(a, 2)) {
            Err(_) => b(false),
            Ok(r) => b(range_test(&r, arg(a, 0))?),
        },
        "maxSatisfying" => satisfying(a, -1)?,
        "minSatisfying" => satisfying(a, 1)?,
        "validRange" => match range_from_json(arg(a, 0), opts(a, 1)) {
            Err(_) => Value::Null,
            Ok(r) => {
                let s = r.range();
                Value::from(if s.is_empty() { "*".to_string() } else { s })
            }
        },
        "toComparators" => {
            let r = range_from_json(arg(a, 0), opts(a, 1))?;
            Value::Array(
                r.set
                    .iter()
                    .map(|comps| {
                        let joined = comps
                            .iter()
                            .map(|c| c.value.as_str())
                            .collect::<Vec<_>>()
                            .join(" ");
                        Value::Array(js::trim(&joined).split(' ').map(Value::from).collect())
                    })
                    .collect(),
            )
        }
        "minVersion" => min_version(a)?,
        "gtr" => outside(a, Some(&Value::from(">")), 2)?,
        "ltr" => outside(a, Some(&Value::from("<")), 2)?,
        "outside" => outside(a, arg(a, 2), 3)?,
        "intersects" => {
            let o = opts(a, 2);
            let r1 = range_from_json(arg(a, 0), o)?;
            let r2 = range_from_json(arg(a, 1), o)?;
            b(r1.intersects(&r2, o)?)
        }
        _ => return Err(JsError::error(format!("unknown fn: {name}"))),
    })
}
