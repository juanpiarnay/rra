//! Tiny JavaScript-semantics helpers. node-semver leans on JS behaviour
//! (what `\s` means, `String.prototype.trim`, `Number(...)`, number printing),
//! and parity depends on reproducing it exactly, not on Rust's defaults.

use serde_json::Value;

/// `MAX_SAFE_INTEGER` from JS.
pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// ECMAScript `WhiteSpace` + `LineTerminator`: what `\s` and `trim()` mean in JS.
/// Note: unlike Rust's `char::is_whitespace`, this includes U+FEFF and excludes U+0085.
#[must_use]
pub fn is_ws(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// Regex character class equivalent to JS `\s`.
pub const WS_CLASS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

/// `String.prototype.trim`.
#[must_use]
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}

/// `s.split(/\s+/)`, including JS's empty leading/trailing pieces.
#[must_use]
pub fn split_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_ws = false;
    let mut ws_start = 0;
    for (i, c) in s.char_indices() {
        if is_ws(c) {
            if !in_ws {
                in_ws = true;
                ws_start = i;
            }
        } else if in_ws {
            out.push(&s[start..ws_start]);
            start = i;
            in_ws = false;
        }
    }
    if in_ws {
        out.push(&s[start..ws_start]);
        out.push("");
    } else {
        out.push(&s[start..]);
    }
    out
}

/// `s.replace(/\s+/g, ' ')`.
#[must_use]
pub fn collapse_ws(s: &str) -> String {
    split_ws(s).join(" ")
}

/// Length in UTF-16 code units (`str.length`).
#[must_use]
pub fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `Number(string)`.
#[must_use]
pub fn str_to_number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let radix = |p: &str, r: u32| -> f64 {
        if p.is_empty() || !p.chars().all(|c| c.is_digit(r)) {
            return f64::NAN;
        }
        p.chars().fold(0.0, |acc, c| {
            acc * f64::from(r) + f64::from(c.to_digit(r).unwrap_or(0))
        })
    };
    let lower = t.get(..2).map(str::to_ascii_lowercase);
    match lower.as_deref() {
        Some("0x") => return radix(&t[2..], 16),
        Some("0o") => return radix(&t[2..], 8),
        Some("0b") => return radix(&t[2..], 2),
        _ => {}
    }
    // StrDecimalLiteral: [+-] (digits [. digits] | . digits) [e [+-] digits]
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        digits += i - f;
    }
    if digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let e = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e {
            return f64::NAN;
        }
    }
    if i != b.len() {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Number(value)` for a JSON value (`undefined` is `None`).
#[must_use]
pub fn to_number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => str_to_number(s),
        Some(Value::Array(a)) => match a.as_slice() {
            [] => 0.0,
            [x] => to_number(Some(x)),
            _ => f64::NAN,
        },
        Some(Value::Object(_)) => f64::NAN,
    }
}

/// JS truthiness of a JSON value (`undefined` is `None`).
#[must_use]
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `typeof value` for a JSON value.
#[must_use]
pub fn type_of(v: Option<&Value>) -> &'static str {
    match v {
        None => "undefined",
        Some(Value::Null | Value::Array(_) | Value::Object(_)) => "object",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
    }
}

/// `String(number)`: JS's shortest round-trip formatting.
#[must_use]
pub fn number_to_string(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if f == 0.0 {
        return "0".into();
    }
    let a = f.abs();
    if (1e-6..1e21).contains(&a) {
        return format!("{f}");
    }
    let s = format!("{f:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

/// `+digits + 1`, printed the JS way.
#[must_use]
pub fn add_one(digits: &str) -> String {
    number_to_string(str_to_number(digits) + 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_matches_js_not_rust() {
        assert!(is_ws('\u{FEFF}'));
        assert!(!is_ws('\u{85}'));
        assert_eq!(trim("\u{FEFF} 1.2.3\u{85}"), "1.2.3\u{85}");
        assert_eq!(split_ws(" a  b "), vec!["", "a", "b", ""]);
        assert_eq!(split_ws(""), vec![""]);
    }

    #[test]
    fn numbers_print_like_js() {
        assert_eq!(number_to_string(1e21), "1e+21");
        assert_eq!(number_to_string(1.5), "1.5");
        assert_eq!(number_to_string(1e20), "100000000000000000000");
        assert_eq!(add_one("99999999999999999999"), "100000000000000000000");
        assert_eq!(add_one("9007199254740992"), "9007199254740992");
    }

    #[test]
    fn number_parsing_like_js() {
        assert!((str_to_number("0x10") - 16.0).abs() < f64::EPSILON);
        assert!((str_to_number("1e5") - 100_000.0).abs() < f64::EPSILON);
        assert!(str_to_number("inf").is_nan());
        assert!(str_to_number("NaN").is_nan());
        assert!(str_to_number("Infinity").is_infinite());
        assert!(str_to_number("1-2").is_nan());
    }
}
