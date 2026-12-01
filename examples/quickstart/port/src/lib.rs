//! textkit.py, ported to Rust the way most of us would write it on the first try.
//! Its four tests pass. See ../README.md for what rra finds anyway.

pub fn to_roman(mut n: i64) -> Result<String, String> {
    if !(1..4000).contains(&n) {
        return Err("ValueError: number out of range (must be 1..3999)".into());
    }
    let mut out = String::new();
    for (value, sym) in [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
        (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ] {
        while n >= value {
            out.push_str(sym);
            n -= value;
        }
    }
    Ok(out)
}

/// Python's `x // size` rounds towards negative infinity. `div_euclid` does too... for positive `size`.
pub fn bucket(x: i64, size: i64) -> Result<i64, String> {
    if size == 0 {
        return Err("ZeroDivisionError: bucket size must not be zero".into());
    }
    Ok(x.div_euclid(size))
}

/// "Collapse whitespace and title-case."
pub fn normalize(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn average(xs: &[f64]) -> Result<f64, String> {
    if xs.is_empty() {
        return Err("ValueError: average of an empty list".into());
    }
    let mean = xs.iter().sum::<f64>() / xs.len() as f64;
    Ok((mean * 100.0).round() / 100.0)
}
