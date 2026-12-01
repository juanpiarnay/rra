//! Small Rust ports of code from five languages, each verified with `rra` against the original.

pub mod c_zlib;
pub mod go_path;
pub mod php_text;
pub mod py_colorsys;
pub mod rb_shellwords;

use serde_json::{Value, json};

fn s(a: &[Value], i: usize) -> Result<&str, String> {
    a.get(i).and_then(Value::as_str).ok_or_else(|| format!("arg {i} must be a string"))
}
/// A Python float argument: numbers, and `True`/`False` (Python's bool is an int). Anything
/// else raises a `TypeError` in CPython; the message depends on the first operation that touches
/// it, so only the class is reproduced (see the `[[compare]]` rule in rra.toml).
fn f(a: &[Value], i: usize) -> Result<f64, String> {
    match a.get(i) {
        Some(Value::Bool(b)) => Ok(f64::from(u8::from(*b))),
        Some(v) => v.as_f64().ok_or_else(|| format!("TypeError: arg {i} is not a number")),
        None => Err(format!("TypeError: missing argument {i}")),
    }
}

/// JSON can't carry NaN or infinities: send them as strings, like the Python driver
/// (docs/PROTOCOL.md, rule 4).
fn num(x: f64) -> Value {
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        x.into()
    }
}
fn i(a: &[Value], k: usize) -> Result<i64, String> {
    a.get(k).and_then(Value::as_i64).ok_or_else(|| format!("arg {k} must be an integer"))
}
fn strings(a: &[Value], k: usize) -> Result<Vec<String>, String> {
    a.get(k)
        .and_then(Value::as_array)
        .map(|v| v.iter().map(|x| x.as_str().unwrap_or_default().to_string()).collect())
        .ok_or_else(|| format!("arg {k} must be an array"))
}

/// Dispatch one request of `suite`. `Err` is the error string the original would report.
pub fn call(suite: &str, name: &str, a: &[Value]) -> Result<Value, String> {
    Ok(match (suite, name) {
        ("go-path", "Clean") => go_path::clean(s(a, 0)?).into(),
        ("go-path", "Base") => go_path::base(s(a, 0)?).into(),
        ("go-path", "Dir") => go_path::dir(s(a, 0)?).into(),
        ("go-path", "Ext") => go_path::ext(s(a, 0)?).into(),
        ("go-path", "IsAbs") => go_path::is_abs(s(a, 0)?).into(),
        ("go-path", "Split") => {
            let (d, f) = go_path::split(s(a, 0)?);
            json!([d, f])
        }
        ("go-path", "Join") => go_path::join(&strings(a, 0)?).into(),
        ("go-path", "Match") => {
            let (m, e) = go_path::match_(s(a, 0)?, s(a, 1)?);
            json!({"matched": m, "err": e})
        }
        ("ruby-shellwords", "shellsplit") => {
            rb_shellwords::shellsplit(s(a, 0)?).map_err(|e| format!("ArgumentError: {e}"))?.into()
        }
        ("ruby-shellwords", "shellescape") => rb_shellwords::shellescape(s(a, 0)?).into(),
        ("ruby-shellwords", "shelljoin") => rb_shellwords::shelljoin(&strings(a, 0)?).into(),
        ("php-text", "similar_text") => {
            let (sim, pct) = php_text::similar_text(s(a, 0)?, s(a, 1)?);
            json!([sim, pct])
        }
        ("php-text", "levenshtein") => {
            let (x, y) = (s(a, 0)?, s(a, 1)?);
            if a.len() > 2 { php_text::levenshtein(x, y, i(a, 2)?, i(a, 3)?, i(a, 4)?) } else { php_text::levenshtein(x, y, 1, 1, 1) }
                .into()
        }
        ("php-text", "soundex") => php_text::soundex(s(a, 0)?).into(),
        ("py-colorsys", fun) => {
            // `if s == 0.0: return l, l, l` runs before `h` is touched, so in Python `h` can be
            // anything (even None) and `l`/`v` is returned as given.
            let zero = |k: usize| match a.get(k) {
                Some(Value::Bool(b)) => !b,
                Some(v) => v.as_f64() == Some(0.0),
                None => false,
            };
            match fun {
                "hls_to_rgb" if zero(2) => return Ok(json!([a[1], a[1], a[1]])),
                "hsv_to_rgb" if zero(1) => return Ok(json!([a[2], a[2], a[2]])),
                _ => {}
            }
            let (x, y, z) = (f(a, 0)?, f(a, 1)?, f(a, 2)?);
            let r = match fun {
                "rgb_to_hsv" => py_colorsys::rgb_to_hsv(x, y, z).map_err(|e| {
                    // `rangec / maxc` is int / int when max() and min() picked int arguments:
                    // CPython then says "division by zero", not "float division by zero".
                    let pick = |better: fn(f64, f64) -> bool| {
                        let v = [x, y, z];
                        let mut k = 0;
                        for j in 1..3 {
                            if better(v[j], v[k]) {
                                k = j;
                            }
                        }
                        a[k].is_i64() || a[k].is_u64()
                    };
                    if pick(|p, q| p > q) && pick(|p, q| p < q) {
                        e.replace("float division by zero", "division by zero")
                    } else {
                        e
                    }
                })?,
                "hsv_to_rgb" => py_colorsys::hsv_to_rgb(x, y, z)?,
                "rgb_to_hls" => py_colorsys::rgb_to_hls(x, y, z)?,
                "hls_to_rgb" => py_colorsys::hls_to_rgb(x, y, z),
                "rgb_to_yiq" => py_colorsys::rgb_to_yiq(x, y, z),
                "yiq_to_rgb" => py_colorsys::yiq_to_rgb(x, y, z),
                _ => return Err(format!("unknown fn: {fun}")),
            };
            Value::Array(r.iter().copied().map(num).collect())
        }
        ("c-zlib", fun) => {
            // Same input contract as drivers/c_zlib.py.
            if fun != "crc32" && fun != "adler32" {
                return Err(format!("ValueError: unknown fn: {fun}"));
            }
            if a.len() != 2 {
                return Err("ValueError: expected [init, data]".into());
            }
            let init = a[0].as_u64().ok_or("ValueError: init must be an integer in [0, 2^64)")?;
            let hex = a[1]
                .as_str()
                .filter(|h| h.len() % 2 == 0 && h.bytes().all(|c| c.is_ascii_hexdigit()))
                .ok_or("ValueError: data must be an even-length hex string")?;
            let buf: Vec<u8> = (0..hex.len() / 2)
                .map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).unwrap_or(0))
                .collect();
            match fun {
                #[allow(clippy::cast_possible_truncation)]
                "crc32" => c_zlib::crc32(init as u32, &buf).into(),
                _ => c_zlib::adler32(init, &buf).into(),
            }
        }
        _ => return Err(format!("unknown fn: {name}")),
    })
}
