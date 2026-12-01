//! Batch-oracle driver for the `nodejs-semver` crate (third-party audit).
//! Maps the subset of node-semver's API the crate exposes, called without options.
//! Version strings are printed the way node-semver's `.version` is (no build metadata).

use nodejs_semver::{Range, Version};
use serde_json::{Map, Value};
use std::io::{BufRead, BufWriter, Write};

fn vstr(v: &Version) -> String {
    let mut s = format!("{}.{}.{}", v.major(), v.minor(), v.patch());
    let pre: Vec<String> = v.pre_release().iter().map(ToString::to_string).collect();
    if !pre.is_empty() {
        s.push('-');
        s.push_str(&pre.join("."));
    }
    s
}

fn s<'a>(a: &'a [Value], i: usize) -> Result<&'a str, String> {
    a.get(i)
        .and_then(Value::as_str)
        .ok_or_else(|| "unsupported arg".to_string())
}

fn ver(a: &[Value], i: usize) -> Result<Version, String> {
    Version::parse(s(a, i)?).map_err(|e| format!("SemverError: {e}"))
}

fn cmp(a: &[Value]) -> Result<std::cmp::Ordering, String> {
    let x = ver(a, 0)?;
    let y = ver(a, 1)?;
    Ok(x.cmp(&y))
}

fn call(name: &str, a: &[Value]) -> Result<Value, String> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    Ok(match name {
        "valid" => Version::parse(s(a, 0)?).map_or(Value::Null, |v| vstr(&v).into()),
        "satisfies" => match (Version::parse(s(a, 0)?), Range::parse(s(a, 1)?)) {
            (Ok(v), Ok(r)) => v.satisfies(&r).into(),
            _ => false.into(),
        },
        "compare" => match cmp(a)? {
            Less => -1,
            Equal => 0,
            Greater => 1,
        }
        .into(),
        "gt" => (cmp(a)? == Greater).into(),
        "lt" => (cmp(a)? == Less).into(),
        "eq" => (cmp(a)? == Equal).into(),
        "neq" => (cmp(a)? != Equal).into(),
        "gte" => (cmp(a)? != Less).into(),
        "lte" => (cmp(a)? != Greater).into(),
        "maxSatisfying" | "minSatisfying" => {
            let Ok(r) = Range::parse(s(a, 1)?) else {
                return Ok(Value::Null);
            };
            let list = a
                .first()
                .and_then(Value::as_array)
                .ok_or("unsupported arg")?;
            let parsed: Vec<(String, Version)> = list
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .and_then(|x| Version::parse(x).ok().map(|p| (x.to_string(), p)))
                })
                .collect();
            let versions: Vec<Version> = parsed.iter().map(|(_, p)| p.clone()).collect();
            let pick = if name == "maxSatisfying" {
                r.max_satisfying(&versions)
            } else {
                r.min_satisfying(&versions)
            };
            pick.and_then(|p| parsed.iter().find(|(_, q)| q == p))
                .map_or(Value::Null, |(orig, _)| orig.clone().into())
        }
        "minVersion" => {
            let r = Range::parse(s(a, 0)?).map_err(|e| format!("SemverError: {e}"))?;
            r.min_version().map_or(Value::Null, |v| vstr(&v).into())
        }
        "intersects" => {
            let r1 = Range::parse(s(a, 0)?).map_err(|e| format!("SemverError: {e}"))?;
            let r2 = Range::parse(s(a, 1)?).map_err(|e| format!("SemverError: {e}"))?;
            r1.allows_any(&r2).into()
        }
        _ => return Err(format!("unsupported fn: {name}")),
    })
}

fn main() -> std::io::Result<()> {
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let empty = Vec::new();
        let args = req.get("args").and_then(Value::as_array).unwrap_or(&empty);
        let name = req.get("fn").and_then(Value::as_str).unwrap_or_default();
        let mut m = Map::new();
        m.insert("id".into(), req.get("id").cloned().unwrap_or(Value::Null));
        // A panic in the crate is reported as an error, not a crashed driver.
        match std::panic::catch_unwind(|| call(name, args)) {
            Ok(Ok(v)) => m.insert("ok".into(), v),
            Ok(Err(e)) => m.insert("error".into(), e.into()),
            Err(_) => m.insert("error".into(), "panic".into()),
        };
        serde_json::to_writer(&mut out, &Value::Object(m))?;
        out.write_all(b"\n")?;
    }
    out.flush()
}
